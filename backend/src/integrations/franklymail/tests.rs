use super::*;
use crate::smtp::client::mock::MockSmtpClient;
use std::sync::Mutex as StdMutex;

#[test]
fn email_requests_use_french_by_default_and_accept_english() {
    for (extra, expected) in [(json!({}), Language::Fr), (json!({"language":"en"}), Language::En), (json!({"language":"de"}), Language::Fr)] {
        let mut body = json!({"email":"user@example.com", "personal_email":"personal@example.org"});
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let invitation: CreateMailbox = serde_json::from_value(body).unwrap();
        assert_eq!(invitation.language, expected);
        assert!(invitation.send_invitation);
    }
}

struct RecordingSmtp {
    messages: MockSmtpClient,
    credentials: StdMutex<Vec<SmtpCredentials>>,
    all: StdMutex<Vec<SendableMessage>>,
}
impl RecordingSmtp {
    fn new() -> Self {
        Self {
            messages: MockSmtpClient::new(),
            credentials: StdMutex::new(vec![]),
            all: StdMutex::new(vec![]),
        }
    }
    /// (recipient, subject) of every message so far, then forget them.
    fn take(&self) -> Vec<(String, String)> {
        self.all
            .lock()
            .unwrap()
            .drain(..)
            .map(|m| (m.to.join(","), m.subject))
            .collect()
    }
}
#[async_trait::async_trait]
impl SmtpClient for RecordingSmtp {
    async fn send_message(
        &self,
        creds: &SmtpCredentials,
        message: &SendableMessage,
    ) -> Result<String, crate::smtp::client::SmtpError> {
        self.credentials.lock().unwrap().push(creds.clone());
        self.all.lock().unwrap().push(message.clone());
        self.messages.send_message(creds, message).await
    }
}

fn session(store: &SessionStore, email: &str) -> SessionState {
    let browser = store.create_browser();
    let (token, account) = store.add_account_to_browser(
        &browser,
        email.into(),
        "password".into(),
        crate::auth::user_data::hash_email(email),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    store
        .get_account_session(&browser, &account, &token)
        .unwrap()
}

fn integration(base: String, temp: &tempfile::TempDir, config: config::Config) -> Arc<Integration> {
    Arc::new(
        Integration::new(
            config,
            client::ManagementClient::test_client(base),
            storage::Storage::new(temp.path().to_str().unwrap()).unwrap(),
        )
        .unwrap(),
    )
}

fn recovery_config(admins: &str) -> config::Config {
    config::Config {
        enabled: true,
        api_key: "test-secret".into(),
        domains: "example.com".into(),
        public_url: "https://mail.example.com".into(),
        mail_from: "noreply@example.com".into(),
        smtp_username: "noreply@example.com".into(),
        smtp_password: "sender-secret".into(),
        admin_emails: admins.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn automatic_emails_use_the_generated_sender_name_and_keep_smtp_login() {
    let temp = tempfile::tempdir().unwrap();
    let mut config = recovery_config("admin@example.com");
    config.mail_from = "no-reply@example.com".into();
    let i = integration("http://127.0.0.1:1".into(), &temp, config);
    for (affiliation, expected) in [
        (None, "No-reply"),
        (Some("PEPS VBC"), "No-reply - PEPS VBC"),
        (Some("Club, Lausanne"), "No-reply - Club, Lausanne"),
    ] {
        let app: AppConfig = serde_json::from_value(json!({
            "smtp_host": "smtp.example.com", "affiliation": affiliation,
        })).unwrap();
        let smtp = RecordingSmtp::new();
        deliver(&i, &app, &smtp, "person@example.org", "Test", "Text".into(), "<p>Text</p>".into())
            .await.unwrap();
        let message = smtp.messages.last_sent().unwrap();
        let from: lettre::message::Mailbox = message.from.parse().unwrap();
        assert_eq!(from.name.as_deref(), Some(expected));
        assert_eq!(from.email.to_string(), "no-reply@example.com");
        assert_eq!(smtp.credentials.lock().unwrap()[0].email, "noreply@example.com");
    }
}

#[tokio::test]
async fn welcome_link_sets_password_once_without_exposing_initial_credentials() {
    for (forward, fail_forwarding) in [(false, false), (true, false), (true, true)] {
        for (send_now, delivery_ready) in [(true, true), (false, true), (false, false)] {
            check_welcome_invitation(forward, fail_forwarding, send_now, delivery_ready).await;
        }
    }
}

async fn check_welcome_invitation(forward: bool, fail_forwarding: bool, send_now: bool, delivery_ready: bool) {
    let provisioned = Arc::new(StdMutex::new(Vec::<Value>::new()));
    let passwords = Arc::new(StdMutex::new(Vec::<Value>::new()));
    let list_state = provisioned.clone();
    let create_state = provisioned.clone();
    let password_state = passwords.clone();
    let script = Arc::new(StdMutex::new(String::new()));
    let read = script.clone();
    let write = script.clone();
    let provider = Router::new()
        .route("/domains", get(|| async { Json(json!({"domains":[{"id":"00000000-0000-0000-0000-000000000001","domain":"example.com"}]})) }))
        .route("/mailboxes", get(move || {
            let exists = !list_state.lock().unwrap().is_empty();
            async move { Json(if exists {json!({"mailboxes":[{"id":"00000000-0000-0000-0000-000000000002","address":"new@example.com"}]})} else { json!({"mailboxes":[]}) }) }
        }).post(move |Json(body): Json<Value>| {
            create_state.lock().unwrap().push(body);
            async { Json(json!({"status":"provisioning","password":"upstream-password"})) }
        }))
        .route("/mailboxes/{id}/sieve", get(move || {
            let script = read.lock().unwrap().clone();
            async move { Json(json!({"script":script,"managedRulesPresent":false})) }
        }).put(move |Json(body): Json<Value>| {
            *write.lock().unwrap() = body["script"].as_str().unwrap().to_string();
            async { Json(json!({"ok":true})) }
        }))
        .route("/sieve/validate", post(move || async move { Json(json!({"valid":!fail_forwarding})) }))
        .route("/mailboxes/{id}/password", post(move |Json(body): Json<Value>| {
            password_state.lock().unwrap().push(body);
            async { Json(json!({"status":"provisioning","password":"upstream-password"})) }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    let temp = tempfile::tempdir().unwrap();
    let app: AppConfig = serde_json::from_value(
        json!({"data_dir":temp.path().to_str().unwrap(),"imap_host":"imap.example.com","smtp_host":"smtp.shared.example.com","smtp_port":465,"allowed_email_domains":"example.com"}),
    )
    .unwrap();
    let app = Arc::new(app);
    let config = config::Config {
        domains: " EXAMPLE.COM, excluded.example ".into(),
        public_url: "https://mail.example.com/mail".into(),
        ..recovery_config("admin@example.com")
    };
    let mut initial_config = config.clone();
    if !delivery_ready {
        initial_config.public_url.clear();
        initial_config.mail_from.clear();
        initial_config.smtp_username.clear();
        initial_config.smtp_password.clear();
    }
    let mut i = integration(base.clone(), &temp, initial_config);
    let smtp = Arc::new(RecordingSmtp::new());
    let smtp_client: Arc<dyn SmtpClient> = smtp.clone();
    let admin_store = SessionStore::new(std::time::Duration::from_secs(3600));
    let admin = session(&admin_store, "admin@example.com");
    // A former owner's cache under the same address must not survive.
    let stale = temp
        .path()
        .join(crate::auth::user_data::hash_email("new@example.com"));
    std::fs::create_dir_all(stale.join("tantivy")).unwrap();
    std::fs::write(stale.join("db.sqlite"), "former owner").unwrap();
    let response = create_mailbox(
        Extension(i.clone()),
        Extension(app.clone()),
        Extension(admin.clone()),
        Extension(smtp_client.clone()),
        Json(CreateMailbox {
                send_invitation: send_now,
                forward_to_personal: forward,
                language: Language::default(),
            email: "new@example.com".into(),
            personal_email: "person@personal.org".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.0["ok"], true);
    assert_eq!(response.0["invitation_sent"], send_now);
    if forward {
        assert_eq!(response.0["forwarding_configured"], !fail_forwarding);
    }
    let (_, rule) = sieve::split(&script.lock().unwrap()).unwrap();
    assert_eq!(rule.enabled, forward && !fail_forwarding);
    if rule.enabled {
        assert_eq!(rule.address, "person@personal.org");
        assert!(rule.keep_copy);
    }
    assert!(i.storage.onboarding_pending("new@example.com").unwrap());
    assert!(!stale.exists());
    let available = mailboxes(Extension(i.clone()), Extension(app.clone()), Extension(admin.clone()))
        .await
        .unwrap();
    assert_eq!(available.0["domains"], json!(["example.com"]));
    assert_eq!(available.0["mailboxes"][0]["protected"], false);

    if !send_now {
        assert!(smtp.take().is_empty(), "preparing a mailbox must not send any email");
        assert_eq!(i.storage.recovery("new@example.com").unwrap().as_deref(), Some("person@personal.org"));
        let conn = rusqlite::Connection::open(temp.path().join("integrations/franklymail.sqlite")).unwrap();
        for table in ["tokens", "cooldowns"] {
            let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0)).unwrap();
            assert_eq!(count, 0, "no links or cooldowns until sending");
        }
        if !delivery_ready {
            assert!(send_invitation_inner(&i, &app, &admin, smtp.as_ref(), Target {
                email: "new@example.com".into(), language: Language::Fr,
            }).await.is_err());
            assert!(smtp.take().is_empty());
        }
        // Restart with delivery configured: the saved owner and setup state survive.
        i = integration(base.clone(), &temp, config);
        let response = send_invitation(
            Extension(i.clone()), Extension(app.clone()), Extension(admin.clone()), Extension(smtp_client.clone()),
            Json(Target { email: "new@example.com".into(), language: Language::Fr }),
        ).await.unwrap();
        assert_eq!(response.0["invitation_sent"], true);
        assert_eq!(smtp.all.lock().unwrap().len(), 1);
        assert_eq!(provisioned.lock().unwrap().len(), 1, "sending must not recreate the mailbox");
        assert!(send_invitation_inner(&i, &app, &admin, smtp.as_ref(), Target {
            email: "new@example.com".into(), language: Language::Fr,
        }).await.is_err(), "repeated invitations respect the cooldown");
        assert_eq!(smtp.all.lock().unwrap().len(), 1);
    }

    let message = smtp.messages.last_sent().unwrap();
    {
        let credentials = smtp.credentials.lock().unwrap();
        assert_eq!(credentials[0].host, "smtp.shared.example.com");
        assert_eq!(credentials[0].port, 465);
        assert!(credentials[0].tls);
        assert_eq!(credentials[0].email, "noreply@example.com");
    }
    assert_eq!(message.from, "Noreply <noreply@example.com>");
    assert_eq!(message.to, vec!["person@personal.org"]);
    assert!(message.text_body.contains("new@example.com"));
    assert!(message.text_body.contains("24 heures"));
    assert_eq!(message.subject, "Bienvenue — choisissez votre mot de passe");
    assert!(!message.text_body.contains("upstream-password"));
    let initial = provisioned.lock().unwrap()[0]["password"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(initial.len() >= 32);
    assert!(!message.text_body.contains(&initial));
    let link = message
        .text_body
        .lines()
        .find(|s| s.starts_with("https://"))
        .unwrap();
    assert!(link.starts_with("https://mail.example.com/mail/franklymail-recovery#token="));
    let html = message
        .html_body
        .as_ref()
        .expect("welcome HTML alternative");
    assert!(html.contains("Choisir mon mot de passe"));
    assert!(html.contains("24 heures"));
    assert_eq!(html.matches(link).count(), 3);
    assert!(!html.contains(&initial));
    send_link(
        &i,
        &app,
        smtp.as_ref(),
        LinkEmail {
            mailbox: "new@example.com",
            destination: "person@personal.org",
            token: "reset-example-token",
            welcome: false,
            language: Language::En,
        },
    )
    .await
    .unwrap();
    let reset_message = smtp.messages.last_sent().unwrap();
    assert!(reset_message.text_body.contains("15 minutes"));
    assert!(
        reset_message
            .text_body
            .contains("#token=reset-example-token")
    );
    assert!(
        reset_message
            .html_body
            .as_ref()
            .unwrap()
            .contains("Reset my password")
    );
    assert_eq!(
        reset_message
            .html_body
            .as_ref()
            .unwrap()
            .matches("#token=reset-example-token")
            .count(),
        3
    );
    let token = link.split_once("#token=").unwrap().1.to_string();
    // The actual invitation issued by mailbox creation must still work an hour later.
    let conn = rusqlite::Connection::open(temp.path().join("integrations/franklymail.sqlite"))
        .unwrap();
    let ttl: i64 = conn
        .query_row(
            "SELECT expires - issued FROM tokens WHERE email='new@example.com'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(ttl, 24 * 60 * 60);
    conn.execute("UPDATE tokens SET expires = expires - 3600", [])
        .unwrap();
    let store = Arc::new(SessionStore::new(std::time::Duration::from_secs(3600)));
    let browser = store.create_browser();
    let (_, account) = store.add_account_to_browser(
        &browser,
        "new@example.com".into(),
        "old-password".into(),
        "hash".into(),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    let response = reset_password(
        Extension(i.clone()),
        Extension(app.clone()),
        Extension(store.clone()),
        Json(ResetPassword {
            token: token.clone(),
            new_password: "chosen-by-recipient".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(response.0, json!({"ok":true}));
    assert!(!store.remove_account(&account));
    assert_eq!(
        passwords.lock().unwrap()[0],
        json!({"password":"chosen-by-recipient"})
    );
    assert!(
        reset_password(
            Extension(i),
            Extension(app),
            Extension(store),
            Json(ResetPassword {
                token,
                new_password: "another-password".into()
            })
        )
        .await
        .is_err()
    );
    assert_eq!(passwords.lock().unwrap().len(), 1);
    server.abort();
}

#[tokio::test]
async fn self_service_password_requires_reauthentication_and_revokes_sessions_and_links() {
    use crate::imap::client::mock::MockImapClient;
    let passwords = Arc::new(StdMutex::new(Vec::<Value>::new()));
    let recorded = passwords.clone();
    let provider = Router::new()
        .route("/mailboxes", get(|| async { Json(json!({"mailboxes":[{"id":"00000000-0000-0000-0000-000000000002","address":"member@example.com"}]})) }))
        .route("/mailboxes/{id}/password", post(move |Json(body): Json<Value>| {
            recorded.lock().unwrap().push(body);
            async { Json(json!({"status":"provisioning"})) }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    let temp = tempfile::tempdir().unwrap();
    let app = Arc::new(
        serde_json::from_value::<AppConfig>(
            json!({"data_dir":temp.path().to_str().unwrap(),"imap_host":"imap.example.com"}),
        )
        .unwrap(),
    );
    let i = integration(
        base,
        &temp,
        config::Config {
            enabled: true,
            domains: "example.com".into(),
            ..Default::default()
        },
    );
    let store = Arc::new(SessionStore::new(std::time::Duration::from_secs(3600)));
    let browser = store.create_browser();
    let (token, account) = store.add_account_to_browser(
        &browser,
        "member@example.com".into(),
        "old-password".into(),
        "hash".into(),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    let (_, duplicate) = store.add_account_to_browser(
        &store.create_browser(),
        "member@example.com".into(),
        "old-password".into(),
        "hash".into(),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    let (_, other) = store.add_account_to_browser(
        &browser,
        "other@example.com".into(),
        "other-password".into(),
        "hash2".into(),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    let s = store
        .get_account_session(&browser, &account, &token)
        .unwrap();
    let reset = i
        .storage
        .issue("member@example.com", "person@other.org", "reset", Origin::Admin)
        .unwrap()
        .unwrap();
    for error in [
        ImapError::AuthenticationFailed,
        ImapError::ConnectionFailed("private server detail".into()),
    ] {
        let expected_auth_error = matches!(error, ImapError::AuthenticationFailed);
        let result = change_password(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(s.clone()),
            Extension(store.clone()),
            Extension(Arc::new(MockImapClient::new().with_error(error))),
            Json(ChangePassword {
                current_password: "wrong-password".into(),
                new_password: "new-secret-password".into(),
            }),
        )
        .await;
        assert!(if expected_auth_error {
            matches!(result, Err(AppError::BadRequest(_)))
        } else {
            matches!(result, Err(AppError::ServiceUnavailable(_)))
        });
        assert!(passwords.lock().unwrap().is_empty());
        assert!(
            store
                .get_account_session(&browser, &account, &token)
                .is_some()
        );
    }
    let result = change_password(
        Extension(i.clone()),
        Extension(app),
        Extension(s),
        Extension(store.clone()),
        Extension(Arc::new(MockImapClient::new())),
        Json(ChangePassword {
            current_password: "old-password".into(),
            new_password: "new-secret-password".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(result.0, json!({"ok":true}));
    assert_eq!(
        *passwords.lock().unwrap(),
        vec![json!({"password":"new-secret-password"})]
    );
    assert!(!store.remove_account(&account));
    assert!(!store.remove_account(&duplicate));
    assert!(store.remove_account(&other));
    assert!(i.storage.consume(&reset, "reset").is_err());
    server.abort();
}

#[tokio::test]
async fn deleting_a_mailbox_checks_identity_and_confirmation_and_clears_access() {
    use axum::http::StatusCode;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let deletes = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(AtomicBool::new(false));
    let recorded = deletes.clone();
    let failing = fail.clone();
    let id = uuid::Uuid::from_u128(2);
    let provider = Router::new()
        .route(
            "/mailboxes",
            get(move || async move {
                Json(json!({"mailboxes":[{"id":id,"address":"member@example.com"}]}))
            }),
        )
        .route(
            "/mailboxes/{id}",
            axum::routing::delete(move |request: Request| {
                recorded.fetch_add(1, Ordering::SeqCst);
                let fail = failing.load(Ordering::SeqCst);
                async move {
                    assert!(
                        request.uri().query().is_none(),
                        "Never request mail destruction"
                    );
                    assert_eq!(request.headers()["authorization"], "Bearer test-secret");
                    assert!(
                        axum::body::to_bytes(request.into_body(), 1024)
                            .await
                            .unwrap()
                            .is_empty()
                    );
                    if fail {
                        StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        StatusCode::NO_CONTENT
                    }
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    let temp = tempfile::tempdir().unwrap();
    let app = Arc::new(
        serde_json::from_value::<AppConfig>(
            json!({"data_dir":temp.path().to_str().unwrap(),"imap_host":"imap.example.com"}),
        )
        .unwrap(),
    );
    let i = integration(
        base,
        &temp,
        config::Config {
            enabled: true,
            domains: "example.com".into(),
            admin_emails: "admin@example.com".into(),
            ..Default::default()
        },
    );
    let store = Arc::new(SessionStore::new(std::time::Duration::from_secs(3600)));
    let browser = store.create_browser();
    let (token, admin) = store.add_account_to_browser(
        &browser,
        "admin@example.com".into(),
        "password".into(),
        "hash".into(),
        "imap.example.com".into(),
        993,
        true,
        "smtp.example.com".into(),
        587,
        true,
    );
    let s = store.get_account_session(&browser, &admin, &token).unwrap();
    for (email, confirmation, mailbox_id) in [
        ("member@example.com", "wrong@example.com", id),
        ("admin@example.com", "admin@example.com", id),
        ("outside@elsewhere.org", "outside@elsewhere.org", id),
        (
            "member@example.com",
            "member@example.com",
            uuid::Uuid::from_u128(3),
        ),
    ] {
        assert!(
            delete_mailbox(
                Extension(i.clone()),
                Extension(app.clone()),
                Extension(s.clone()),
                Extension(store.clone()),
                Json(DeleteMailbox {
                    email: email.into(),
                    confirmation: confirmation.into(),
                    mailbox_id
                })
            )
            .await
            .is_err()
        );
        assert_eq!(deletes.load(Ordering::SeqCst), 0);
    }
    for should_fail in [false, true] {
        fail.store(should_fail, Ordering::SeqCst);
        let (_, member) = store.add_account_to_browser(
            &browser,
            "member@example.com".into(),
            "password".into(),
            "hash2".into(),
            "imap.example.com".into(),
            993,
            true,
            "smtp.example.com".into(),
            587,
            true,
        );
        i.storage
            .set_recovery("member@example.com", "personal@other.org")
            .unwrap();
        let reset = i
            .storage
            .issue("member@example.com", "personal@other.org", "reset", Origin::Admin)
            .unwrap()
            .unwrap();
        let caches: Vec<_> = ["member@example.com", "Member@example.com"]
            .iter()
            .map(|spelling| temp.path().join(crate::auth::user_data::hash_email(spelling)))
            .collect();
        for cache in &caches {
            std::fs::create_dir_all(cache.join("tantivy")).unwrap();
            std::fs::write(cache.join("db.sqlite"), "cached mail").unwrap();
        }
        let result = delete_mailbox(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(s.clone()),
            Extension(store.clone()),
            Json(DeleteMailbox {
                email: "Member@example.com".into(),
                confirmation: "MEMBER@example.com".into(),
                mailbox_id: id,
            }),
        )
        .await;
        assert_eq!(result.is_err(), should_fail);
        // Local data goes only once the provider confirms deletion.
        for cache in &caches {
            assert_eq!(cache.exists(), should_fail);
            let _ = std::fs::remove_dir_all(cache);
        }
        assert!(
            std::fs::read_dir(temp.path())
                .unwrap()
                .all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".deleted-"))
        );
        assert!(!store.remove_account(&member));
        assert!(
            store
                .get_account_session(&browser, &admin, &token)
                .is_some()
        );
        assert!(i.storage.recovery("member@example.com").unwrap().is_none());
        assert!(i.storage.consume(&reset, "reset").is_err());
    }
    assert_eq!(deletes.load(Ordering::SeqCst), 2);
    server.abort();
}

/// Provider with three mailboxes and one shared Sieve script.
async fn sieve_provider() -> (String, tokio::task::JoinHandle<()>) {
    let script = Arc::new(StdMutex::new(String::new()));
    let (read, write) = (script.clone(), script);
    let provider = Router::new()
        .route(
            "/mailboxes",
            get(|| async {
                Json(json!({"mailboxes":[
                    {"id":uuid::Uuid::from_u128(2),"address":"member@example.com"},
                    {"id":uuid::Uuid::from_u128(3),"address":"boss@example.com"},
                    {"id":uuid::Uuid::from_u128(4),"address":"admin@example.com"},
                ]}))
            }),
        )
        .route(
            "/mailboxes/{id}/sieve",
            get(move || {
                let script = read.lock().unwrap().clone();
                async move { Json(json!({"script":script,"managedRulesPresent":false})) }
            })
            .put(move |Json(body): Json<Value>| {
                *write.lock().unwrap() = body["script"].as_str().unwrap().to_string();
                async { Json(json!({"ok":true})) }
            }),
        )
        .route(
            "/sieve/validate",
            post(|| async { Json(json!({"valid":true})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    (base, server)
}

fn shared_app(temp: &tempfile::TempDir) -> Arc<AppConfig> {
    Arc::new(
        serde_json::from_value(json!({"data_dir":temp.path().to_str().unwrap(),"imap_host":"imap.example.com","smtp_host":"smtp.example.com"}))
            .unwrap(),
    )
}

#[tokio::test]
async fn list_sharing_directory_includes_new_club_accounts_and_excludes_other_domains() {
    let provider = Router::new().route("/mailboxes", get(|| async {
        Json(json!({"mailboxes":[
            {"id":uuid::Uuid::from_u128(1),"address":"new@example.com"},
            {"id":uuid::Uuid::from_u128(2),"address":"NEW@example.com"},
            {"id":uuid::Uuid::from_u128(3),"address":"outside@other.org"},
            {"id":uuid::Uuid::from_u128(4),"address":"excluded@excluded.example"}
        ]}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, provider).await.unwrap(); });
    let temp = tempfile::tempdir().unwrap();
    let mut app = (*shared_app(&temp)).clone();
    app.admin_emails = Some("lists@example.com".into());
    app.allowed_email_domains = Some("example.com".into());
    let app = Arc::new(app);
    let i = integration(base, &temp, config::Config {
        domains: "example.com,excluded.example".into(),
        ..recovery_config("provider-admin@example.com")
    });
    i.storage.set_recovery("new@example.com", "private@personal.org").unwrap();
    let store = SessionStore::new(std::time::Duration::from_secs(3600));
    let admin = session(&store, "lists@example.com");
    assert!(!i.config.is_admin(&admin.email));
    let response = list_users(Extension(i.clone()), Extension(app.clone()), Extension(admin)).await.unwrap();
    assert_eq!(response.0, json!({"users":[{"email":"new@example.com"}]}));
    for email in ["member@example.com", "provider-admin@example.com"] {
        assert!(matches!(list_users(Extension(i.clone()), Extension(app.clone()), Extension(session(&store, email))).await, Err(AppError::Forbidden(_))));
    }
    server.abort();
}

#[tokio::test]
async fn owner_can_disable_forwarding_and_dismiss_only_their_own_onboarding() {
    let (base, server) = sieve_provider().await;
    let temp = tempfile::tempdir().unwrap();
    let app = shared_app(&temp);
    let i = integration(base, &temp, recovery_config("admin@example.com"));
    let store = SessionStore::new(std::time::Duration::from_secs(3600));
    let member = session(&store, "member@example.com");
    let smtp: Arc<dyn SmtpClient> = Arc::new(RecordingSmtp::new());
    i.storage.start_onboarding("member@example.com").unwrap();
    i.storage.start_onboarding("boss@example.com").unwrap();
    onboarding::enable_initial_forwarding(&i, "member@example.com", "personal@example.org").await.unwrap();
    let capabilities = account_capabilities(Extension(i.clone()), Extension(app.clone()), Extension(member.clone())).await.unwrap();
    assert_eq!(capabilities.0["onboarding_pending"], true);
    let current = onboarding::account_settings(Extension(i.clone()), Extension(app.clone()), Extension(member.clone())).await.unwrap();
    assert_eq!(current.0["forwarding"]["address"], "personal@example.org");
    assert_eq!(current.0["forwarding"]["keep_copy"], true);
    let body = json!({"revision":current.0["revision"],"forwarding":{"enabled":false,"address":"personal@example.org","keep_copy":true}});
    let mut forged = body.clone();
    forged["email"] = json!("boss@example.com");
    assert!(serde_json::from_value::<onboarding::OwnForwarding>(forged).is_err());
    let mut wrong_server = member.clone();
    wrong_server.imap_host = "another.example.org".into();
    assert!(onboarding::account_settings(Extension(i.clone()), Extension(app.clone()), Extension(wrong_server)).await.is_err());
    let _ = onboarding::account_forwarding(Extension(i.clone()), Extension(app.clone()), Extension(member.clone()), Extension(smtp), Json(serde_json::from_value(body).unwrap())).await.unwrap();
    let current = onboarding::account_settings(Extension(i.clone()), Extension(app.clone()), Extension(member.clone())).await.unwrap();
    assert_eq!(current.0["forwarding"]["enabled"], false);
    let _ = onboarding::finish_onboarding(Extension(i.clone()), Extension(app), Extension(member)).await.unwrap();
    assert!(!i.storage.onboarding_pending("member@example.com").unwrap());
    assert!(i.storage.onboarding_pending("boss@example.com").unwrap());
    server.abort();
}

#[tokio::test]
async fn other_admins_are_protected_and_owners_are_told_about_changes() {
    let (base, server) = sieve_provider().await;
    let temp = tempfile::tempdir().unwrap();
    let app = shared_app(&temp);
    let i = integration(
        base,
        &temp,
        recovery_config("admin@example.com, boss@example.com, chief@example.com"),
    );
    let store = Arc::new(SessionStore::new(std::time::Duration::from_secs(3600)));
    let admin = session(&store, "admin@example.com");
    let smtp = Arc::new(RecordingSmtp::new());
    let smtp_client: Arc<dyn SmtpClient> = smtp.clone();
    let recovery = |email: &str, personal: &str| {
        admin_recovery(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(admin.clone()),
            Extension(smtp_client.clone()),
            Json(Invitation {
                language: Language::En,
                email: email.into(),
                personal_email: personal.into(),
            }),
        )
    };
    let forward = |email: &str, revision: String, address: &str, keep_copy: bool| {
        forwarding(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(admin.clone()),
            Extension(smtp_client.clone()),
            Json(ForwardRequest {
                language: Language::En,
                email: email.into(),
                revision,
                forwarding: sieve::Forwarding {
                    enabled: true,
                    address: address.into(),
                    keep_copy,
                },
            }),
        )
    };
    let revision = |email: &str| {
        settings(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(admin.clone()),
            Query(Target {
                language: Language::En,
                email: email.into(),
            }),
        )
    };

    // Another administrator's mailbox: no recovery, forwarding, deletion or
    // creation (for a listed address that does not exist yet).
    assert!(matches!(
        recovery("boss@example.com", "attacker@other.org").await,
        Err(AppError::Forbidden(_))
    ));
    let boss = revision("BOSS@example.com").await.unwrap().0;
    assert_eq!(boss["protected"], true);
    let boss_revision = boss["revision"].as_str().unwrap().to_string();
    assert!(matches!(
        forward("boss@example.com", boss_revision, "attacker@other.org", true).await,
        Err(AppError::Forbidden(_))
    ));
    assert!(matches!(
        delete_mailbox(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(admin.clone()),
            Extension(store.clone()),
            Json(DeleteMailbox {
                email: "boss@example.com".into(),
                mailbox_id: uuid::Uuid::from_u128(3),
                confirmation: "boss@example.com".into(),
            }),
        )
        .await,
        Err(AppError::Forbidden(_))
    ));
    assert!(matches!(
        create_mailbox(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(admin.clone()),
            Extension(smtp_client.clone()),
            Json(CreateMailbox {
                send_invitation: true,
                forward_to_personal: false,
                language: Language::En,
                email: "Chief@example.com".into(),
                personal_email: "attacker@other.org".into(),
            }),
        )
        .await,
        Err(AppError::Forbidden(_))
    ));
    assert!(matches!(send_invitation_inner(&i, &app, &admin, smtp.as_ref(), Target {
        email: "boss@example.com".into(), language: Language::En,
    }).await, Err(AppError::Forbidden(_))));
    let listed = mailboxes(
        Extension(i.clone()),
        Extension(app.clone()),
        Extension(admin.clone()),
    )
    .await
    .unwrap()
    .0;
    let protected: Vec<_> = listed["mailboxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["address"].as_str().unwrap(), m["protected"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        protected,
        vec![
            ("member@example.com", false),
            ("boss@example.com", true),
            ("admin@example.com", false)
        ]
    );
    assert!(smtp.take().is_empty());
    assert!(i.storage.recovery("boss@example.com").unwrap().is_none());

    // The recovery address must differ from the normalized mailbox.
    assert!(matches!(
        recovery("Member@Example.com", " MEMBER@example.COM ").await,
        Err(AppError::BadRequest(_))
    ));

    // First address: the mailbox is told, the link goes to the new address.
    let _ = recovery("member@example.com", "first@other.org").await.unwrap();
    let reset = "Reset your mailbox password".to_string();
    let changed = "Your mailbox recovery address was changed".to_string();
    assert_eq!(
        smtp.take(),
        vec![
            ("member@example.com".into(), changed.clone()),
            ("first@other.org".into(), reset.clone()),
        ]
    );
    // Changing it tells the mailbox and the previous address. The new address
    // gets a link at once despite the administrator cooldown.
    let _ = recovery("member@example.com", "second@other.org").await.unwrap();
    assert_eq!(
        smtp.take(),
        vec![
            ("member@example.com".into(), changed.clone()),
            ("first@other.org".into(), changed),
            ("second@other.org".into(), reset),
        ]
    );
    // Resending to the same address changes nothing and is throttled.
    assert!(matches!(
        recovery("member@example.com", "second@other.org").await,
        Err(AppError::BadRequest(_))
    ));
    assert!(smtp.take().is_empty());

    // New forwarding: the mailbox and its recovery address are told.
    let rev = revision("member@example.com").await.unwrap().0["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let _ = forward("member@example.com", rev, "Elsewhere@other.org", false)
        .await
        .unwrap();
    let forwarded = "Automatic forwarding was changed for your mailbox".to_string();
    let sent = smtp.all.lock().unwrap().clone();
    assert!(sent[0].text_body.contains("elsewhere@other.org"));
    assert_eq!(
        smtp.take(),
        vec![
            ("member@example.com".into(), forwarded.clone()),
            ("second@other.org".into(), forwarded),
        ]
    );
    // Saving the same rule again is not a change.
    let rev = revision("member@example.com").await.unwrap().0["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let _ = forward("member@example.com", rev, "elsewhere@other.org", false)
        .await
        .unwrap();
    assert!(smtp.take().is_empty());

    // Administrators still manage their own mailbox.
    let _ = recovery("admin@example.com", "mine@other.org").await.unwrap();
    // Locks are released and their entries removed.
    assert!(i.locks.is_empty());
    server.abort();
}

#[tokio::test]
async fn anonymous_requests_do_not_block_or_revoke_administrator_links() {
    let (base, server) = sieve_provider().await;
    let temp = tempfile::tempdir().unwrap();
    let app = shared_app(&temp);
    let i = integration(base, &temp, recovery_config("admin@example.com"));
    let store = Arc::new(SessionStore::new(std::time::Duration::from_secs(3600)));
    let admin = session(&store, "admin@example.com");
    let smtp = Arc::new(RecordingSmtp::new());
    let smtp_client: Arc<dyn SmtpClient> = smtp.clone();
    let _ = admin_recovery(
        Extension(i.clone()),
        Extension(app.clone()),
        Extension(admin.clone()),
        Extension(smtp_client.clone()),
        Json(Invitation {
                language: Language::En,
            email: "member@example.com".into(),
            personal_email: "owner@other.org".into(),
        }),
    )
    .await
    .unwrap();
    let admin_link = smtp.all.lock().unwrap().last().unwrap().text_body.clone();
    let admin_token = admin_link
        .split_once("#token=")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    smtp.take();
    for _ in 0..3 {
        let response = request_reset(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(smtp_client.clone()),
            Json(Target {
                language: Language::En,
                email: "member@example.com".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.0, json!({"ok":true}));
    }
    // Requests for unknown or foreign addresses look the same.
    for email in ["nobody@example.com", "victim@elsewhere.org", "not an address"] {
        let response = request_reset(
            Extension(i.clone()),
            Extension(app.clone()),
            Extension(smtp_client.clone()),
            Json(Target {
                language: Language::En,
                email: email.into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(response.0, json!({"ok":true}));
    }
    // Wait for the background deliveries to finish.
    for _ in 0..100 {
        if i.recovery_tasks.available_permits() == MAX_RECOVERY_TASKS {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Only one public email: later requests hit the public cooldown.
    assert_eq!(
        smtp.take(),
        vec![(
            "owner@other.org".into(),
            "Reset your mailbox password".into()
        )]
    );
    // The administrator link still works.
    assert_eq!(
        i.storage.consume(&admin_token, "reset").unwrap().email,
        "member@example.com"
    );
    server.abort();
}

#[test]
fn account_capabilities_report_franklymail_admins_only() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = (*shared_app(&temp)).clone();
    // ADMIN_EMAILS (distribution lists) grants nothing here.
    app.admin_emails = Some("lists@example.com".into());
    let i = Integration::new(
        recovery_config("Admin@Example.com"),
        client::ManagementClient::test_client("http://127.0.0.1:9".into()),
        storage::Storage::new(temp.path().to_str().unwrap()).unwrap(),
    )
    .unwrap();
    let store = SessionStore::new(std::time::Duration::from_secs(3600));
    assert!(is_admin_session(&i, &app, &session(&store, "admin@example.com")));
    assert!(!is_admin_session(&i, &app, &session(&store, "lists@example.com")));
    assert!(!is_admin_session(&i, &app, &session(&store, "member@example.com")));
    let mut other_port = session(&store, "admin@example.com");
    other_port.imap_port = 143;
    assert!(!is_admin_session(&i, &app, &other_port));
}

#[tokio::test]
async fn user_backup_previews_then_imports_missing_owners_without_overwriting_or_exporting_secrets() {
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    let router = Router::new().route("/mailboxes", get(|| async {
        Json(json!({"mailboxes":[
            {"id":"00000000-0000-0000-0000-000000000001","address":"new@example.com"},
            {"id":"00000000-0000-0000-0000-000000000002","address":"existing@example.com"},
            {"id":"00000000-0000-0000-0000-000000000003","address":"boss@example.com"}
        ]}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap(); });
    let temp = tempfile::tempdir().unwrap();
    let i = integration(base, &temp, recovery_config("admin@example.com,boss@example.com"));
    let app: AppConfig = serde_json::from_value(json!({"imap_host":"imap.example.com","smtp_host":"smtp.example.com"})).unwrap();
    let store = SessionStore::new(std::time::Duration::from_secs(3600));
    let s = session(&store, "admin@example.com");
    i.storage.set_recovery("existing@example.com", "original@example.org").unwrap();
    i.storage.set_recovery("boss@example.com", "boss-personal@example.org").unwrap();
    i.storage.issue_welcome("existing@example.com", "original@example.org").unwrap();
    let backup = json!({"format":"peps-mail-users","version":1,"exported_at":0,"users":[
        {"email":" NEW@example.com ","personal_email":"personal@example.org","onboarding_pending":true},
        {"email":"existing@example.com","personal_email":"replacement@example.org","onboarding_pending":true},
        {"email":"boss@example.com","personal_email":"replacement@example.org","onboarding_pending":true},
        {"email":"missing@example.com","personal_email":"missing@example.org","onboarding_pending":false},
        {"email":"outside@elsewhere.org","personal_email":"outside@example.org","onboarding_pending":false}
    ]});
    let preview = backup::process(&i, &app, &s, serde_json::from_value(backup.clone()).unwrap(), false).await.unwrap().0;
    let status = |value: &Value, email: &str| value["rows"].as_array().unwrap().iter().find(|r| r["email"] == email).unwrap()["status"].as_str().unwrap().to_string();
    assert_eq!(status(&preview,"new@example.com"), "ready");
    assert_eq!(status(&preview,"existing@example.com"), "conflict");
    assert_eq!(status(&preview,"boss@example.com"), "protected");
    assert_eq!(status(&preview,"missing@example.com"), "unknown_mailbox");
    assert_eq!(status(&preview,"outside@elsewhere.org"), "unknown_mailbox");
    assert!(i.storage.recovery("new@example.com").unwrap().is_none());
    let mut with_forwarding=backup.clone(); with_forwarding["version"]=json!(2);
    for row in with_forwarding["users"].as_array_mut().unwrap() {
        row["forwarding"]=json!({"enabled":true,"address":"forward@example.org","keep_copy":true});
    }
    let preview=backup::process(&i,&app,&s,serde_json::from_value(with_forwarding).unwrap(),false).await.unwrap().0;
    let forwarding_status=|email:&str| preview["rows"].as_array().unwrap().iter().find(|r| r["email"]==email).unwrap()["forwarding_status"].clone();
    assert_eq!(forwarding_status("boss@example.com"),"protected");
    assert_eq!(forwarding_status("existing@example.com"),"owner_conflict");
    assert_eq!(forwarding_status("missing@example.com"),"unknown_mailbox");
    let imported = backup::process(&i, &app, &s, serde_json::from_value(backup.clone()).unwrap(), true).await.unwrap().0;
    assert_eq!(status(&imported,"new@example.com"), "imported");
    assert_eq!(i.storage.recovery("existing@example.com").unwrap().as_deref(),Some("original@example.org"));
    assert!(i.storage.onboarding_pending("new@example.com").unwrap());
    i.storage.finish_onboarding("new@example.com").unwrap();
    let repeated = backup::process(&i, &app, &s, serde_json::from_value(backup.clone()).unwrap(), true).await.unwrap().0;
    assert_eq!(status(&repeated,"new@example.com"), "unchanged");
    assert!(!i.storage.onboarding_pending("new@example.com").unwrap());
    let response = backup::export(Extension(i.clone()), Extension(Arc::new(app)), Extension(s)).await.unwrap().into_response();
    assert_eq!(response.headers()["cache-control"],"private, no-store");
    let bytes=response.into_body().collect().await.unwrap().to_bytes();
    let exported: Value=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(exported["users"].as_array().unwrap().len(),2);
    let text=String::from_utf8(bytes.to_vec()).unwrap();
    for secret in ["boss-personal", "token", "password", "test-secret", "sender-secret"] { assert!(!text.contains(secret)); }
    server.abort();
}

#[tokio::test]
async fn backup_rejects_duplicates_and_invalid_records_before_writes() {
    let temp=tempfile::tempdir().unwrap();
    let i=integration("http://127.0.0.1:1".into(), &temp, recovery_config("admin@example.com"));
    let app: AppConfig=serde_json::from_value(json!({"imap_host":"imap.example.com","smtp_host":"smtp.example.com"})).unwrap();
    let s=session(&SessionStore::new(std::time::Duration::from_secs(3600)), "admin@example.com");
    let row=json!({"email":"user@example.com","personal_email":"personal@example.org","onboarding_pending":true});
    for users in [json!([row.clone(),row]),json!([{"email":"user@example.com","personal_email":"user@example.com","onboarding_pending":true}])] {
        let file=serde_json::from_value(json!({"format":"peps-mail-users","version":1,"exported_at":0,"users":users})).unwrap();
        assert!(matches!(backup::process(&i,&app,&s,file,true).await,Err(AppError::BadRequest(_))));
    }
    let unsupported=serde_json::from_value(json!({"format":"peps-mail-users","version":3,"exported_at":0,"users":[]})).unwrap();
    assert!(matches!(backup::process(&i,&app,&s,unsupported,true).await,Err(AppError::BadRequest(_))));
    assert!(serde_json::from_value::<backup::Backup>(json!({"format":"peps-mail-users","version":1,"exported_at":0,"users":[],"tokens":[]})).is_err());
    assert!(i.storage.export_recovery().unwrap().is_empty());
}

#[tokio::test]
async fn backup_validates_all_forwarding_destinations_before_writes() {
    let temp=tempfile::tempdir().unwrap();
    let i=integration("http://127.0.0.1:1".into(),&temp,recovery_config("admin@example.com"));
    let app=shared_app(&temp);
    let s=session(&SessionStore::new(Duration::from_secs(3600)),"admin@example.com");
    for address in ["", "invalid", "member@example.com", "bad@example.org\nstop;"] {
        let file=json!({"format":"peps-mail-users","version":2,"exported_at":0,"users":[
            {"email":"first@example.com","personal_email":"personal@example.org","onboarding_pending":false},
            {"email":"member@example.com","personal_email":"personal@example.org","onboarding_pending":false,
             "forwarding":{"enabled":true,"address":address,"keep_copy":true}}
        ]});
        assert!(matches!(backup::process(&i,&app,&s,serde_json::from_value(file).unwrap(),true).await,Err(AppError::BadRequest(_))));
        assert!(i.storage.export_recovery().unwrap().is_empty());
    }
}

#[tokio::test]
async fn save_user_settings_checks_conflicts_then_saves_both_without_issuing_a_password_link() {
    let script = Arc::new(StdMutex::new(String::new()));
    let read = script.clone();
    let write = script.clone();
    let router = Router::new()
        .route("/mailboxes", get(|| async { Json(json!({"mailboxes":[{"id":"00000000-0000-0000-0000-000000000001","address":"member@example.com"}]})) }))
        .route("/mailboxes/{id}/sieve", get(move || { let read=read.clone(); async move { Json(json!({"script":read.lock().unwrap().clone(),"managedRulesPresent":false})) } }).put(move |Json(body):Json<Value>| { let write=write.clone(); async move { *write.lock().unwrap()=body["script"].as_str().unwrap().into(); Json(json!({"ok":true})) } }))
        .route("/sieve/validate", post(|| async { Json(json!({"valid":true})) }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move { axum::serve(listener,router).await.unwrap(); });
    let temp=tempfile::tempdir().unwrap();
    let mut config=recovery_config("admin@example.com");
    config.public_url.clear(); // Saving must work before invitation delivery is configured.
    let i=integration(base,&temp,config);
    let app=shared_app(&temp);
    let s=session(&SessionStore::new(Duration::from_secs(3600)),"admin@example.com");
    let smtp=RecordingSmtp::new();
    i.storage.set_recovery("member@example.com","old@example.org").unwrap();
    let token=i.storage.issue_welcome("member@example.com","old@example.org").unwrap().unwrap();
    let base=json!({"email":"member@example.com","revision":sieve::revision(""),"expected_recovery_email":"old@example.org","personal_email":"new@example.org","forwarding":{"enabled":true,"address":"new@example.org","keep_copy":true}});
    let mut stale=base.clone();stale["expected_recovery_email"]=json!("someone@example.org");
    assert!(mailbox_settings::save_inner(&i,&app,&s,&smtp,serde_json::from_value(stale).unwrap()).await.is_err());
    assert!(script.lock().unwrap().is_empty());
    let mut invalid=base.clone();invalid["personal_email"]=json!("invalid");
    assert!(mailbox_settings::save_inner(&i,&app,&s,&smtp,serde_json::from_value(invalid).unwrap()).await.is_err());
    assert!(script.lock().unwrap().is_empty());
    let mut invalid_forward=base.clone();invalid_forward["forwarding"]["address"]=json!("member@example.com");
    assert!(mailbox_settings::save_inner(&i,&app,&s,&smtp,serde_json::from_value(invalid_forward).unwrap()).await.is_err());
    assert_eq!(i.storage.recovery("member@example.com").unwrap().as_deref(),Some("old@example.org"));
    let _ = mailbox_settings::save_inner(&i,&app,&s,&smtp,serde_json::from_value(base).unwrap()).await.unwrap();
    assert_eq!(i.storage.recovery("member@example.com").unwrap().as_deref(),Some("new@example.org"));
    assert!(sieve::split(&script.lock().unwrap()).unwrap().1.enabled);
    assert!(i.storage.consume(&token,"reset").is_err());
    assert!(i.storage.issue("member@example.com","new@example.org","reset",Origin::Admin).unwrap().is_some());
    assert!(smtp.take().is_empty());
    let list=mailboxes(Extension(i),Extension(app),Extension(s)).await.unwrap().0;
    assert_eq!(list["mailboxes"][0]["forwarding_enabled"],true);
    server.abort();
}

#[tokio::test]
async fn mailbox_list_distinguishes_disabled_forwarding_from_unknown_rules_or_provider_failure() {
    let response = Arc::new(StdMutex::new((axum::http::StatusCode::OK, json!({"script":"", "managedRulesPresent":false}))));
    let read = response.clone();
    let router = Router::new()
        .route("/mailboxes", get(|| async { Json(json!({"mailboxes":[{"id":"00000000-0000-0000-0000-000000000001","address":"member@example.com"}]})) }))
        .route("/mailboxes/{id}/sieve", get(move || {
            let read = read.clone();
            async move {
                let (status, body) = read.lock().unwrap().clone();
                (status, Json(body))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap(); });
    let temp = tempfile::tempdir().unwrap();
    let i = integration(base, &temp, recovery_config("admin@example.com"));
    let app = shared_app(&temp);
    let s = session(&SessionStore::new(Duration::from_secs(3600)), "admin@example.com");
    for (script, managed, status, expected) in [
        ("", false, axum::http::StatusCode::OK, json!(false)),
        ("redirect \"elsewhere@example.org\";", false, axum::http::StatusCode::OK, Value::Null),
        ("", true, axum::http::StatusCode::OK, Value::Null),
        ("", false, axum::http::StatusCode::BAD_GATEWAY, Value::Null),
    ] {
        *response.lock().unwrap() = (status, json!({"script":script,"managedRulesPresent":managed}));
        let list = mailboxes(Extension(i.clone()), Extension(app.clone()), Extension(s.clone())).await.unwrap().0;
        assert_eq!(list["mailboxes"][0]["forwarding_enabled"], expected);
    }
    server.abort();
}

#[tokio::test]
async fn backup_v2_round_trips_forwarding_and_protects_stale_or_unreadable_rules() {
    use axum::{http::StatusCode, response::IntoResponse};
    use http_body_util::BodyExt;
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
    let enabled = sieve::Forwarding { enabled: true, address: "destination@example.org".into(), keep_copy: false };
    let initial = sieve::replace("", &enabled, "member@example.com").unwrap();
    let script = Arc::new(StdMutex::new(initial.clone()));
    let mode = Arc::new(AtomicU8::new(0));
    let writes = Arc::new(AtomicUsize::new(0));
    let read = script.clone(); let write = script.clone();
    let read_mode = mode.clone(); let write_mode = mode.clone(); let count = writes.clone();
    let router = Router::new()
        .route("/mailboxes", get(|| async { Json(json!({"mailboxes":[{"id":"00000000-0000-0000-0000-000000000001","address":"member@example.com"}]})) }))
        .route("/mailboxes/{id}/sieve", get(move || {
            let read=read.clone(); let mode=read_mode.clone(); async move {
                if mode.load(Ordering::SeqCst)==1 { return (StatusCode::BAD_GATEWAY, Json(json!({}))); }
                (StatusCode::OK, Json(json!({"script":read.lock().unwrap().clone(), "managedRulesPresent":mode.load(Ordering::SeqCst)==2})))
            }
        }).put(move |Json(body):Json<Value>| {
            let write=write.clone(); let mode=write_mode.clone(); let count=count.clone(); async move {
                if mode.load(Ordering::SeqCst)==3 { return (StatusCode::BAD_GATEWAY,Json(json!({}))); }
                count.fetch_add(1,Ordering::SeqCst);
                *write.lock().unwrap()=body["script"].as_str().unwrap().into();
                (StatusCode::OK,Json(json!({"ok":true})))
            }
        }))
        .route("/sieve/validate", post(|| async { Json(json!({"valid":true})) }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move { axum::serve(listener,router).await.unwrap(); });
    let temp=tempfile::tempdir().unwrap();
    let i=integration(base.clone(),&temp,recovery_config("admin@example.com"));
    let app=shared_app(&temp);
    let s=session(&SessionStore::new(Duration::from_secs(3600)),"admin@example.com");
    i.storage.set_recovery("member@example.com","personal@example.org").unwrap();
    let response=backup::export(Extension(i.clone()),Extension(app.clone()),Extension(s.clone())).await.unwrap().into_response();
    let bytes=response.into_body().collect().await.unwrap().to_bytes();
    let mut file:Value=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["version"],2);
    assert_eq!(file["users"][0]["forwarding"],json!(enabled));
    assert!(file["users"][0].get("forwarding_revision").is_none());
    script.lock().unwrap().clear();
    let preview=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),false).await.unwrap().0;
    assert_eq!(preview["rows"][0]["status"],"unchanged");
    assert_eq!(preview["rows"][0]["forwarding_status"],"ready");
    assert_eq!(writes.load(Ordering::SeqCst),0);
    let unreviewed=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
    assert_eq!(unreviewed["rows"][0]["forwarding_status"],"conflict");
    file["users"][0]["forwarding_revision"]=preview["rows"][0]["forwarding_revision"].clone();
    *script.lock().unwrap()=sieve::replace("",&sieve::Forwarding{address:"later@example.org".into(),..enabled.clone()},"member@example.com").unwrap();
    let stale=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
    assert_eq!(stale["rows"][0]["forwarding_status"],"conflict");
    assert_eq!(writes.load(Ordering::SeqCst),0);
    script.lock().unwrap().clear();
    let restored=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
    assert_eq!(restored["rows"][0]["forwarding_status"],"imported");
    assert_eq!(*script.lock().unwrap(),initial);
    let repeated=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
    assert_eq!(repeated["rows"][0]["forwarding_status"],"unchanged");
    assert_eq!(writes.load(Ordering::SeqCst),1);

    // Version 1 and unknown forwarding never disable an existing rule.
    let mut old=file.clone(); old["version"]=json!(1);
    old["users"][0].as_object_mut().unwrap().remove("forwarding");
    let old_result=backup::process(&i,&app,&s,serde_json::from_value(old).unwrap(),true).await.unwrap().0;
    assert_eq!(old_result["rows"][0]["forwarding_status"],"not_included");
    let mut unknown=file.clone(); unknown["users"][0]["forwarding"]=Value::Null;
    let _=backup::process(&i,&app,&s,serde_json::from_value(unknown).unwrap(),true).await.unwrap();
    assert_eq!(*script.lock().unwrap(),initial);
    assert_eq!(writes.load(Ordering::SeqCst),1);

    // Restoring an explicit disabled state removes the app's rule.
    let mut disabled=file.clone(); disabled["users"][0]["forwarding"]=json!({"enabled":false,"address":"","keep_copy":true});
    let preview=backup::process(&i,&app,&s,serde_json::from_value(disabled.clone()).unwrap(),false).await.unwrap().0;
    disabled["users"][0]["forwarding_revision"]=preview["rows"][0]["forwarding_revision"].clone();
    let restored=backup::process(&i,&app,&s,serde_json::from_value(disabled).unwrap(),true).await.unwrap().0;
    assert_eq!(restored["rows"][0]["forwarding_status"],"imported");
    assert!(script.lock().unwrap().is_empty());

    for (failure,expected) in [(1,"unavailable"),(2,"external_rules"),(3,"failed")] {
        mode.store(failure,Ordering::SeqCst);
        let result=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
        assert_eq!(result["rows"][0]["forwarding_status"],expected);
        assert!(script.lock().unwrap().is_empty());
    }
    mode.store(1,Ordering::SeqCst);
    let failed_preview=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),false).await.unwrap().0;
    assert_eq!(failed_preview["rows"][0]["forwarding_status"],"unavailable");
    assert!(failed_preview["rows"][0].get("forwarding_revision").is_none());
    let response=backup::export(Extension(i.clone()),Extension(app.clone()),Extension(s.clone())).await.unwrap().into_response();
    let bytes=response.into_body().collect().await.unwrap().to_bytes();
    let exported:Value=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(exported["users"][0]["forwarding"],Value::Null);
    mode.store(0,Ordering::SeqCst);
    *script.lock().unwrap()="redirect \"external@example.org\";".into();
    let external=backup::process(&i,&app,&s,serde_json::from_value(file.clone()).unwrap(),true).await.unwrap().0;
    assert_eq!(external["rows"][0]["forwarding_status"],"external_rules");
    assert_eq!(*script.lock().unwrap(),"redirect \"external@example.org\";");
    script.lock().unwrap().clear();
    let mut conflict=file.clone(); conflict["users"][0]["personal_email"]=json!("someone@example.org");
    let result=backup::process(&i,&app,&s,serde_json::from_value(conflict).unwrap(),true).await.unwrap().0;
    assert_eq!(result["rows"][0]["status"],"conflict");
    assert_eq!(result["rows"][0]["forwarding_status"],"owner_conflict");
    assert!(script.lock().unwrap().is_empty());

    // A partial import reports the local success separately from a provider failure.
    let other_temp=tempfile::tempdir().unwrap();
    let other=integration(base,&other_temp,recovery_config("admin@example.com"));
    mode.store(3,Ordering::SeqCst);
    let partial=backup::process(&other,&app,&s,serde_json::from_value(file).unwrap(),true).await.unwrap().0;
    assert_eq!(partial["rows"][0]["status"],"imported");
    assert_eq!(partial["rows"][0]["forwarding_status"],"failed");
    assert_eq!(other.storage.recovery("member@example.com").unwrap().as_deref(),Some("personal@example.org"));
    server.abort();
}
