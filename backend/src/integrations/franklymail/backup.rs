//! Portable recovery mappings; mailboxes and server forwarding already live at the provider.
use super::*;
use axum::response::IntoResponse;
use serde::Serialize;
use std::collections::HashSet;
use storage::RecoveryRecord;

const FORMAT: &str = "peps-mail-users";
const MAX_USERS: usize = 1000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backup {
    format: String,
    version: u32,
    exported_at: i64,
    users: Vec<RecoveryRecord>,
}

impl Backup {
    fn validate(&mut self) -> Result<(), AppError> {
        if self.format != FORMAT || self.version != 1 || self.users.len() > MAX_USERS {
            return Err(AppError::BadRequest(
                "Invalid or unsupported user backup".into(),
            ));
        }
        let mut seen = HashSet::new();
        for row in &mut self.users {
            row.email = sieve::email(&row.email)?;
            row.personal_email = personal_email(&row.personal_email, &row.email)?;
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
    let mailboxes: HashSet<_> = i
        .client
        .mailboxes()
        .await?
        .into_iter()
        .map(|m| m.address.to_lowercase())
        .collect();
    let users: Vec<_> = i
        .storage
        .export_recovery()?
        .into_iter()
        .filter(|r| {
            mailboxes.contains(&r.email)
                && target(&i, &app, &r.email).is_ok()
                && !is_other_admin(&i, &s.email, &r.email)
        })
        .collect();
    if users.len() > MAX_USERS {
        return Err(AppError::BadRequest(
            "User backup supports at most 1000 users".into(),
        ));
    }
    audit_event(&s.email, "users.export", "", "success");
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        Json(Backup {
            format: FORMAT.into(),
            version: 1,
            exported_at: storage::now(),
            users,
        }),
    ))
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    user: RecoveryRecord,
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
    let mailboxes: HashSet<_> = i
        .client
        .mailboxes()
        .await?
        .into_iter()
        .map(|m| m.address.to_lowercase())
        .collect();
    // Stable ordering avoids deadlocks with another bulk import.
    backup.users.sort_by(|a, b| a.email.cmp(&b.email));
    let mut rows: Vec<_> = backup
        .users
        .into_iter()
        .map(|user| {
            let status = if target(i, app, &user.email).is_err() || !mailboxes.contains(&user.email)
            {
                "unknown_mailbox"
            } else if is_other_admin(i, &s.email, &user.email) {
                "protected"
            } else {
                "ready"
            };
            Row { user, status }
        })
        .collect();
    let records: Vec<_> = rows
        .iter()
        .filter(|r| r.status == "ready")
        .map(|r| r.user.clone())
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
    if apply {
        for row in &rows {
            audit_event(&s.email, "users.import", &row.user.email, row.status);
        }
    }
    Ok(Json(json!({"rows":rows})))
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
