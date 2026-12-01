//! Mailbox-owner controls. The target always comes from the authenticated session.
use super::*;

pub(super) async fn account_settings(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
) -> Result<Json<Value>, AppError> {
    let email = own_mailbox(&i, &app, &s)?;
    settings(
        Extension(i),
        Extension(app),
        Extension(s),
        Query(Target {
            email,
            language: Language::default(),
        }),
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnForwarding {
    pub(super) revision: String,
    pub(super) forwarding: sieve::Forwarding,
    #[serde(default)]
    pub(super) language: Language,
}

pub(super) async fn account_forwarding(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
    Extension(smtp): Extension<Arc<dyn SmtpClient>>,
    Json(body): Json<OwnForwarding>,
) -> Result<Json<Value>, AppError> {
    let email = own_mailbox(&i, &app, &s)?;
    let result = forwarding_inner(
        &i,
        &app,
        &s,
        smtp.as_ref(),
        ForwardRequest {
            email: email.clone(),
            revision: body.revision,
            forwarding: body.forwarding,
            language: body.language,
        },
    )
    .await;
    audit(&s.email, "forwarding.update_own", &email, &result);
    result
}

pub(super) async fn finish_onboarding(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
) -> Result<Json<Value>, AppError> {
    let email = own_mailbox(&i, &app, &s)?;
    i.storage.finish_onboarding(&email)?;
    Ok(Json(json!({"ok":true})))
}

/// Called under the mailbox lock after creation. Keep existing server rules and a local copy.
pub(super) async fn enable_initial_forwarding(
    i: &Integration,
    email: &str,
    personal: &str,
) -> Result<(), AppError> {
    let id = i.client.mailbox(email).await?;
    let current = i.client.script(id).await?;
    if current.managed_rules_present {
        return Err(AppError::BadRequest(
            "This mailbox has externally managed forwarding rules".into(),
        ));
    }
    let script = sieve::replace(
        &current.script,
        &sieve::Forwarding {
            enabled: true,
            address: personal.to_string(),
            keep_copy: true,
        },
        email,
    )?;
    i.client.save_script(id, &script).await?;
    if i.client.script(id).await?.script != script {
        return Err(AppError::ServiceUnavailable(
            "Forwarding could not be confirmed".into(),
        ));
    }
    Ok(())
}
