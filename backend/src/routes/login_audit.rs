use crate::config::AppConfig;
use crate::db::login_security::{self, Decision, Location};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use std::sync::Arc;

use super::ClientIpKeyExtractor;

/// Record the same trusted client address used by the limiter, without reading
/// credentials, cookies or raw headers. Keep the full IPv6 address in the log.
pub(super) async fn log_attempt(
    State(client_ips): State<ClientIpKeyExtractor>,
    Extension(config): Extension<Arc<AppConfig>>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let client_ip = client_ips.client_ip(&request);
    let peer_ip = ClientIpKeyExtractor::peer_ip(&request);
    let location = location(&client_ips, &request);
    let decision = login_security::run(config.data_dir.clone(), move |conn| {
        login_security::begin(
            conn,
            client_ip,
            peer_ip,
            &location,
            login_security::now_ms(),
        )
    })
    .await;
    let banned = matches!(decision, Ok(Decision::Banned));
    let response = match decision {
        Ok(Decision::Allow) => next.run(request).await,
        Ok(Decision::Banned) => (StatusCode::FORBIDDEN, Json(serde_json::json!({"error":{"code":"IP_BANNED","message":"Sign-in from this IP address is blocked","status":403}}))).into_response(),
        Ok(Decision::Limited(seconds)) => {
            let mut response = (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error":{"code":"RATE_LIMITED","message":"Too many sign-in attempts. Please wait and try again.","status":429}}))).into_response();
            if let Ok(value) = seconds.to_string().parse() { response.headers_mut().insert("retry-after", value); }
            response
        },
        Err(error) => error.into_response(),
    };
    let status = response.status();
    let outcome = if banned {
        "banned"
    } else {
        match status {
            StatusCode::TOO_MANY_REQUESTS => "rate_limited",
            StatusCode::UNAUTHORIZED => "invalid_credentials",
            status if status.is_success() => "success",
            status if status.is_server_error() => "error",
            _ => "rejected",
        }
    };
    tracing::info!(
        target: "auth_audit",
        event = "login_attempt",
        %client_ip,
        %peer_ip,
        %outcome,
        status = status.as_u16(),
        "Login attempt"
    );
    if let Err(error) = login_security::run(config.data_dir.clone(), move |conn| {
        login_security::finish(conn, client_ip, outcome, status.as_u16())
    })
    .await
    {
        tracing::error!(target: "auth_audit", %error, "Could not save login outcome");
    }
    response
}

fn location(extractor: &ClientIpKeyExtractor, request: &Request) -> Location {
    let peer = ClientIpKeyExtractor::peer_ip(request);
    let cloudflare_ip = request
        .headers()
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<std::net::IpAddr>().ok());
    if !extractor.is_trusted(peer)
        || cloudflare_ip.map(|ip| ip.to_canonical()) != Some(extractor.client_ip(request))
    {
        return Location::default();
    }
    let field = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty() && v.len() <= 128 && !v.chars().any(char::is_control))
            .map(str::to_string)
    };
    Location {
        country: field("cf-ipcountry")
            .filter(|v| v.len() == 2 && v.chars().all(|c| c.is_ascii_alphanumeric())),
        region: field("cf-region"),
        city: field("cf-ipcity"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, extract::ConnectInfo};
    use std::net::SocketAddr;
    #[test]
    fn locations_require_a_trusted_proxy_and_matching_cloudflare_ip() {
        let ex = ClientIpKeyExtractor {
            trusted_proxies: Arc::new(super::super::parse_trusted_proxies(Some("172.28.0.0/16"))),
        };
        let mut req = Request::builder()
            .header("x-forwarded-for", "198.51.100.9")
            .header("cf-connecting-ip", "198.51.100.9")
            .header("cf-ipcountry", "CH")
            .header("cf-ipcity", "Lausanne")
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(
            "172.28.0.9:40000".parse::<SocketAddr>().unwrap(),
        ));
        assert_eq!(location(&ex, &req).country.as_deref(), Some("CH"));
        assert_eq!(location(&ex, &req).city.as_deref(), Some("Lausanne"));
        req.headers_mut()
            .insert("cf-connecting-ip", "198.51.100.10".parse().unwrap());
        assert!(location(&ex, &req).country.is_none());
        req.headers_mut()
            .insert("cf-connecting-ip", "198.51.100.9".parse().unwrap());
        req.extensions_mut().insert(ConnectInfo(
            "198.51.100.9:40000".parse::<SocketAddr>().unwrap(),
        ));
        assert!(location(&ex, &req).country.is_none());
    }
}
