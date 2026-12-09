//! Portable recovery mappings and app-owned forwarding settings.
use super::*;
use axum::response::IntoResponse;
use futures::StreamExt;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use storage::RecoveryRecord;

const FORMAT: &str = "peps-mail-users";
const MAX_USERS: usize = 1000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backup {
    format: String,
    version: u32,
    exported_at: i64,
    users: Vec<BackupUser>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupUser {
    email: String,
    personal_email: String,
    onboarding_pending: bool,
    #[serde(default)]
    forwarding: Option<sieve::Forwarding>,
    // Supplied by preview, never exported. Prevents overwriting later edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forwarding_revision: Option<String>,
}

impl BackupUser {
    fn recovery(&self) -> RecoveryRecord {
        RecoveryRecord {
            email: self.email.clone(),
            personal_email: self.personal_email.clone(),
            onboarding_pending: self.onboarding_pending,
        }
    }
}

fn readable_forwarding(script: &client::Script) -> Option<sieve::Forwarding> {
    if script.managed_rules_present {
        return None;
    }
    let (original, rule) = sieve::split(&script.script).ok()?;
    // An external script may contain forwarding we cannot represent safely.
    (rule.enabled || original.trim().is_empty()).then_some(rule)
}

impl Backup {
    fn validate(&mut self) -> Result<(), AppError> {
        if self.format != FORMAT || !matches!(self.version, 1 | 2) || self.users.len() > MAX_USERS {
            return Err(AppError::BadRequest(
                "Invalid or unsupported user backup".into(),
            ));
        }
        let mut seen = HashSet::new();
        for row in &mut self.users {
            row.email = sieve::email(&row.email)?;
            row.personal_email = personal_email(&row.personal_email, &row.email)?;
            if self.version == 1 && row.forwarding.is_some() {
                return Err(AppError::BadRequest(
                    "Invalid or unsupported user backup".into(),
                ));
            }
            if let Some(rule) = &mut row.forwarding {
                if !rule.address.is_empty() {
                    rule.address = sieve::email(&rule.address)?;
                }
                sieve::replace("", rule, &row.email)?;
            }
            if !seen.insert(row.email.clone()) {
                return Err(AppError::BadRequest(
                    "Duplicate mailbox in user backup".into(),
                ));
            }
        }
        Ok(())
    }
}

pub(super) async fn export(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
) -> Result<impl IntoResponse, AppError> {
    let mailboxes: HashMap<_, _> = i
        .client
        .mailboxes()
        .await?
        .into_iter()
        .map(|m| (m.address.to_lowercase(), m.id))
        .collect();
    let users: Vec<_> = i
        .storage
        .export_recovery()?
        .into_iter()
        .filter(|r| {
            mailboxes.contains_key(&r.email)
                && target(&i, &app, &r.email).is_ok()
                && !is_other_admin(&i, &s.email, &r.email)
        })
        .collect();
    if users.len() > MAX_USERS {
        return Err(AppError::BadRequest(
            "User backup supports at most 1000 users".into(),
        ));
    }
    let users = futures::stream::iter(users)
        .map(|r| {
            let id = mailboxes[&r.email];
            let i = i.clone();
            async move {
                let forwarding =
                    match tokio::time::timeout(Duration::from_secs(5), i.client.script(id)).await {
                        Ok(Ok(script)) => readable_forwarding(&script),
                        _ => None,
                    };
                BackupUser {
                    email: r.email,
                    personal_email: r.personal_email,
                    onboarding_pending: r.onboarding_pending,
                    forwarding,
                    forwarding_revision: None,
                }
            }
        })
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
    audit_event(&s.email, "users.export", "", "success");
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        Json(Backup {
            format: FORMAT.into(),
            version: 2,
            exported_at: storage::now(),
            users,
        }),
    ))
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    user: BackupUser,
    forwarding_status: &'static str,
    status: &'static str,
}

pub(super) async fn process(
    i: &Integration,
    app: &AppConfig,
    s: &SessionState,
    mut backup: Backup,
    apply: bool,
) -> Result<Json<Value>, AppError> {
    backup.validate()?;
    let mailboxes: HashMap<_, _> = i
        .client
        .mailboxes()
        .await?
        .into_iter()
        .map(|m| (m.address.to_lowercase(), m.id))
        .collect();
    // Stable ordering avoids deadlocks with another bulk import.
    backup.users.sort_by(|a, b| a.email.cmp(&b.email));
    let mut rows: Vec<_> = backup
        .users
        .into_iter()
        .map(|user| {
            let status =
                if target(i, app, &user.email).is_err() || !mailboxes.contains_key(&user.email) {
                    "unknown_mailbox"
                } else if is_other_admin(i, &s.email, &user.email) {
                    "protected"
                } else {
                    "ready"
                };
            Row {
                user,
                status,
                forwarding_status: "not_included",
            }
        })
        .collect();
    let records: Vec<_> = rows
        .iter()
        .filter(|r| r.status == "ready")
        .map(|r| r.user.recovery())
        .collect();
    let mut locks = Vec::new();
    for r in &records {
        locks.push(i.lock(&r.email).await);
    }
    let statuses = i.storage.import_recovery(&records, apply)?;
    for (row, status) in rows
        .iter_mut()
        .filter(|r| r.status == "ready")
        .zip(statuses)
    {
        row.status = status;
    }
    for row in &mut rows {
        if !apply {
            row.user.forwarding_revision = None;
        }
        if row.user.forwarding.is_none() {
            continue;
        }
        row.forwarding_status = match row.status {
            "ready" | "imported" | "unchanged" => {
                restore_forwarding(i, mailboxes[&row.user.email], &mut row.user, apply).await
            }
            "conflict" => "owner_conflict",
            other => other,
        };
    }
    if apply {
        for row in &rows {
            audit_event(&s.email, "users.import", &row.user.email, row.status);
            audit_event(
                &s.email,
                "users.import.forwarding",
                &row.user.email,
                row.forwarding_status,
            );
        }
    }
    Ok(Json(json!({"rows":rows})))
}

async fn restore_forwarding(
    i: &Integration,
    id: uuid::Uuid,
    user: &mut BackupUser,
    apply: bool,
) -> &'static str {
    let current = match i.client.script(id).await {
        Ok(script) => script,
        Err(_) => return "unavailable",
    };
    if readable_forwarding(&current).is_none() {
        return "external_rules";
    }
    let rule = user
        .forwarding
        .as_ref()
        .expect("forwarding checked by caller");
    let next = match sieve::replace(&current.script, rule, &user.email) {
        Ok(script) => script,
        Err(_) => return "external_rules",
    };
    let revision = sieve::revision(&current.script);
    if !apply {
        user.forwarding_revision = Some(revision);
        return if next == current.script {
            "unchanged"
        } else {
            "ready"
        };
    }
    if next == current.script {
        return "unchanged";
    }
    if user.forwarding_revision.as_deref() != Some(revision.as_str()) {
        return "conflict";
    }
    match mailbox_settings::save_forwarding(i, id, &user.email, &revision, rule).await {
        Ok(_) => "imported",
        Err(AppError::BadRequest(_)) => "conflict",
        Err(_) => "failed",
    }
}

pub(super) async fn preview(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
    payload: Result<Json<Backup>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(backup) =
        payload.map_err(|_| AppError::BadRequest("Invalid or unsupported user backup".into()))?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        process(&i, &app, &s, backup, false).await?,
    ))
}
pub(super) async fn import(
    Extension(i): Extension<Arc<Integration>>,
    Extension(app): Extension<Arc<AppConfig>>,
    Extension(s): Extension<SessionState>,
    payload: Result<Json<Backup>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(backup) =
        payload.map_err(|_| AppError::BadRequest("Invalid or unsupported user backup".into()))?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        process(&i, &app, &s, backup, true).await?,
    ))
}
