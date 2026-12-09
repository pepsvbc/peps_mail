use super::*;

/// Caller holds the mailbox lock and has validated the target.
pub(super) async fn save_forwarding(
    i: &Integration,
    id: uuid::Uuid,
    email: &str,
    revision: &str,
    forwarding: &sieve::Forwarding,
) -> Result<(sieve::Forwarding, sieve::Forwarding), AppError> {
    let current = i.client.script(id).await?;
    if current.managed_rules_present {
        return Err(AppError::BadRequest("This mailbox has rules managed by FranklyMail Agentic Inbox. Manage them in FranklyMail to avoid replacing them.".into()));
    }
    if sieve::revision(&current.script) != revision {
        return Err(AppError::BadRequest(
            "Server rules changed. Refresh settings before saving.".into(),
        ));
    }
    let (_, previous) = sieve::split(&current.script)?;
    let next = sieve::replace(&current.script, forwarding, email)?;
    if next != current.script {
        i.client.save_script(id, &next).await?;
    }
    let saved = i.client.script(id).await?;
    if saved.script != next {
        return Err(AppError::ServiceUnavailable(
            "The server did not confirm the saved rule. Refresh settings before retrying.".into(),
        ));
    }
    Ok((previous, sieve::split(&next)?.1))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SaveSettings {
    email: String,
    revision: String,
    expected_recovery_email: Option<String>,
    personal_email: Option<String>,
    forwarding: Option<sieve::Forwarding>,
    #[serde(default)]
    language: Language,
}

pub(super) async fn save(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
    Extension(smtp): Extension<Arc<dyn SmtpClient>>,
    Json(body): Json<SaveSettings>,
) -> Result<Json<Value>, AppError> {
    let requested = body.email.clone();
    let result = save_inner(&i, &app, &s, smtp.as_ref(), body).await;
    audit(&s.email, "mailbox.settings.save", &requested, &result);
    result
}

pub(super) async fn save_inner(
    i: &Integration,
    app: &AppConfig,
    s: &SessionState,
    smtp: &dyn SmtpClient,
    body: SaveSettings,
) -> Result<Json<Value>, AppError> {
    let email = target(i, app, &body.email)?;
    not_other_admin(i, &s.email, &email)?;
    let personal = body
        .personal_email
        .as_deref()
        .map(|value| personal_email(value, &email))
        .transpose()?;
    let (changed_from, forwarding) = {
        let _lock = i.lock(&email).await;
        let current = i.storage.recovery(&email)?;
        if personal.is_some() && current != body.expected_recovery_email {
            return Err(AppError::BadRequest(
                "Personal address changed. Refresh settings before saving.".into(),
            ));
        }
        let id = i.client.mailbox(&email).await?;
        let forwarding = if let Some(rule) = &body.forwarding {
            Some(save_forwarding(i, id, &email, &body.revision, rule).await?)
        } else {
            None
        };
        let changed_from = if let Some(personal) = &personal {
            if current.as_deref() != Some(personal.as_str()) {
                i.storage.set_recovery(&email, personal)?;
                Some(current)
            } else {
                None
            }
        } else {
            None
        };
        (changed_from, forwarding)
    };
    // Security notices remain separate from invitations/password-reset links.
    if let Some(old) = changed_from {
        let mut recipients = vec![email.clone()];
        recipients.extend(old);
        notify(
            i,
            app,
            smtp,
            &emails::Notice::RecoveryChanged,
            &email,
            &recipients,
            body.language,
        )
        .await;
    }
    if let Some((previous, saved)) = forwarding {
        notify_forwarding_change(i, app, smtp, &email, &previous, &saved, body.language).await;
    }
    Ok(Json(json!({"ok":true})))
}
