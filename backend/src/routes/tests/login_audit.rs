use super::*;
use std::io::Write;
use std::sync::Mutex;
use tracing::instrument::WithSubscriber;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LogBuffer {
    fn events(&self) -> Vec<serde_json::Value> {
        let bytes = self.0.lock().unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(!text.contains("never-log-password"));
        assert!(!text.contains("never-log-cookie"));
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

fn capture() -> (tracing::Dispatch, LogBuffer) {
    let output = LogBuffer::default();
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_env_filter("auth_audit=info")
        .with_writer(move || writer.clone())
        .finish();
    (tracing::Dispatch::new(subscriber), output)
}

fn attempt(peer: &str, forwarded: &str) -> Request<Body> {
    let mut request = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header("content-type", "application/json")
        .header("x-requested-with", "XMLHttpRequest")
        .header("x-forwarded-for", forwarded)
        .header("cookie", "session=never-log-cookie")
        .body(Body::from(
            r#"{"email":"","password":"never-log-password"}"#,
        ))
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 40000)));
    request
}

#[tokio::test]
async fn login_audit_records_outcomes_and_respects_proxy_trust() {
    let temp = TempDir::new().unwrap();
    let config = test_config_with_imap("nonexistent", temp.path().to_str().unwrap());
    let (dispatch, output) = capture();
    for (status, outcome, peer, forwarded, expected_ip) in [
        (
            StatusCode::CREATED,
            "success",
            "172.28.0.9",
            "1.1.1.1, 198.51.100.9",
            "198.51.100.9",
        ),
        (
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "203.0.113.7",
            "198.51.100.9",
            "203.0.113.7",
        ),
        (
            StatusCode::FORBIDDEN,
            "rejected",
            "172.28.0.9",
            "invalid",
            "172.28.0.9",
        ),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "error",
            "172.28.0.9",
            "2001:db8:1:2:aaaa::1",
            "2001:db8:1:2:aaaa::1",
        ),
    ] {
        let app = Router::new()
            .route("/api/auth/login", post(move || async move { status }))
            .layer(middleware::from_fn_with_state(
                ClientIpKeyExtractor {
                    trusted_proxies: Arc::new(parse_trusted_proxies(Some("172.28.0.0/16"))),
                },
                super::super::login_audit::log_attempt,
            ))
            .layer(Extension(config.clone()));
        let response = app
            .oneshot(attempt(peer, forwarded))
            .with_subscriber(dispatch.clone())
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let events = output.events();
        let event = events.last().unwrap();
        assert_eq!(event["target"], "auth_audit");
        assert_eq!(event["fields"]["event"], "login_attempt");
        assert_eq!(event["fields"]["client_ip"], expected_ip);
        assert_eq!(event["fields"]["peer_ip"], peer);
        assert_eq!(event["fields"]["outcome"], outcome);
        assert_eq!(event["fields"]["status"], status.as_u16());
    }
    assert_eq!(output.events().len(), 4);
}

#[tokio::test]
async fn login_audit_includes_rate_limited_requests_in_the_real_router() {
    let temp = TempDir::new().unwrap();
    let mut config = (*test_config_with_imap("nonexistent", temp.path().to_str().unwrap())).clone();
    config.trusted_proxies = Some("172.28.0.0/16".into());
    let app = create_router(
        Arc::new(config),
        test_store(),
        test_imap_client(),
        test_smtp_client(),
        test_search_engine(temp.path().to_str().unwrap()),
        test_event_bus(),
        test_idle_manager(),
    );
    let (dispatch, output) = capture();
    for index in 0..6 {
        let response = app
            .clone()
            .oneshot(attempt("172.28.0.9", "198.51.100.9"))
            .with_subscriber(dispatch.clone())
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            if index < 5 {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
    }
    let events = output.events();
    assert_eq!(events.len(), 6);
    assert_eq!(events[5]["fields"]["outcome"], "rate_limited");
    assert_eq!(events[5]["fields"]["status"], 429);
    assert_eq!(events[5]["fields"]["client_ip"], "198.51.100.9");
    assert_eq!(events[5]["fields"]["peer_ip"], "172.28.0.9");
    // Another visitor through the same tunnel has a separate limit and log IP.
    let response = app
        .oneshot(attempt("172.28.0.9", "198.51.100.10"))
        .with_subscriber(dispatch)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(output.events()[6]["fields"]["client_ip"], "198.51.100.10");
}
