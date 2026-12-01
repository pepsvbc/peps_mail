use std::sync::Arc;

use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};

use crate::auth::session::SessionState;
use crate::config::AppConfig;
use crate::db;
use crate::db::identities::{CreateIdentity, UpdateIdentity};
use crate::error::AppError;

/// Reject sender addresses the signed-in mailbox does not own.
///
/// Without this, any user could send mail "From" any address and rely on
/// the SMTP server to catch it. `ALLOW_ANY_SENDER=true` lifts the check for
/// servers that enforce sender ownership themselves.
pub(crate) fn ensure_sender_allowed(
    config: &AppConfig,
    session: &SessionState,
    email: &str,
) -> Result<(), AppError> {
    if config.allow_any_sender || email.trim().eq_ignore_ascii_case(session.email.trim()) {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Identities can only use the address you signed in with".to_string(),
        ))
    }
}

/// Longest display name accepted for an identity, in characters.
const MAX_DISPLAY_NAME_CHARS: usize = 100;

/// Build an editable default while respecting the same constraints as user-entered names.
pub(crate) fn default_display_name(config: &AppConfig, email: &str) -> String {
    let local = email
        .trim()
        .rsplit_once('@')
        .map_or(email.trim(), |(local, _)| local);
    let mut chars = local.chars();
    let name = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    let name = match config.affiliation.as_deref().map(str::trim) {
        Some(affiliation) if !affiliation.is_empty() => format!("{name} - {affiliation}"),
        _ => name,
    };
    name.chars()
        .filter(|c| !matches!(c, '<' | '>' | '@') && !c.is_control())
        .take(MAX_DISPLAY_NAME_CHARS)
        .collect()
}

/// Reject display names that could pass for a different sender.
///
/// The name is free text shown by recipients' mail clients, so a name such
/// as `CEO <ceo@example.com>` would display as another address even though
/// lettre quotes it correctly. Angle brackets, `@` and control characters
/// have no place in a person's name.
pub(crate) fn validate_display_name(name: &str) -> Result<(), AppError> {
    if name.chars().count() > MAX_DISPLAY_NAME_CHARS {
        return Err(AppError::BadRequest(format!(
            "Display name must be {MAX_DISPLAY_NAME_CHARS} characters or fewer"
        )));
    }
    if name
        .chars()
        .any(|c| matches!(c, '<' | '>' | '@') || c.is_control())
    {
        return Err(AppError::BadRequest(
            "Display name cannot contain <, >, @ or control characters".to_string(),
        ));
    }
    Ok(())
}

/// `GET /api/identities` — list all sender identities.
pub async fn list_identities_handler(
    Extension(session): Extension<SessionState>,
    Extension(config): Extension<Arc<AppConfig>>,
) -> Result<Response, AppError> {
    let conn = db::pool::open_user_db(&config.data_dir, &session.user_hash)
        .map_err(|e| AppError::InternalError(format!("Failed to open database: {e}")))?;

    let identities = db::identities::list_identities(&conn)
        .map_err(AppError::InternalError)?;

    Ok(Json(serde_json::json!({ "identities": identities })).into_response())
}

/// `GET /api/identities/:id` — get a single identity.
pub async fn get_identity_handler(
    Extension(session): Extension<SessionState>,
    Extension(config): Extension<Arc<AppConfig>>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let conn = db::pool::open_user_db(&config.data_dir, &session.user_hash)
        .map_err(|e| AppError::InternalError(format!("Failed to open database: {e}")))?;

    let identity = db::identities::get_identity(&conn, id)
        .map_err(AppError::InternalError)?;

    match identity {
        Some(i) => Ok(Json(i).into_response()),
        None => Err(AppError::NotFound("Identity not found".to_string())),
    }
}

/// `POST /api/identities` — create a new identity.
pub async fn create_identity_handler(
    Extension(session): Extension<SessionState>,
    Extension(config): Extension<Arc<AppConfig>>,
    Json(mut data): Json<CreateIdentity>,
) -> Result<Response, AppError> {
    if data.email.trim().is_empty() {
        return Err(AppError::BadRequest("Email is required".to_string()));
    }
    if data.display_name.trim().is_empty() {
        data.display_name = default_display_name(&config, &data.email);
    }
    validate_display_name(&data.display_name)?;
    ensure_sender_allowed(&config, &session, &data.email)?;

    let conn = db::pool::open_user_db(&config.data_dir, &session.user_hash)
        .map_err(|e| AppError::InternalError(format!("Failed to open database: {e}")))?;

    let identity = db::identities::create_identity(&conn, &data)
        .map_err(AppError::InternalError)?;

    Ok((axum::http::StatusCode::CREATED, Json(identity)).into_response())
}

/// `PUT /api/identities/:id` — update an identity.
pub async fn update_identity_handler(
    Extension(session): Extension<SessionState>,
    Extension(config): Extension<Arc<AppConfig>>,
    Path(id): Path<i64>,
    Json(data): Json<UpdateIdentity>,
) -> Result<Response, AppError> {
    if let Some(name) = &data.display_name {
        validate_display_name(name)?;
    }
    if let Some(email) = &data.email {
        ensure_sender_allowed(&config, &session, email)?;
    }
    let conn = db::pool::open_user_db(&config.data_dir, &session.user_hash)
        .map_err(|e| AppError::InternalError(format!("Failed to open database: {e}")))?;

    match db::identities::update_identity(&conn, id, &data)
        .map_err(AppError::InternalError)?
    {
        Some(identity) => Ok(Json(identity).into_response()),
        None => Err(AppError::NotFound("Identity not found".to_string())),
    }
}

/// `DELETE /api/identities/:id` — delete an identity.
pub async fn delete_identity_handler(
    Extension(session): Extension<SessionState>,
    Extension(config): Extension<Arc<AppConfig>>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let conn = db::pool::open_user_db(&config.data_dir, &session.user_hash)
        .map_err(|e| AppError::InternalError(format!("Failed to open database: {e}")))?;

    if db::identities::delete_identity(&conn, id)
        .map_err(AppError::InternalError)?
    {
        Ok(Json(serde_json::json!({ "status": "deleted" })).into_response())
    } else {
        Err(AppError::NotFound("Identity not found".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_names_use_email_and_optional_affiliation() {
        let mut config: AppConfig = figment::Figment::new().extract().unwrap();
        assert_eq!(default_display_name(&config, "user@example.com"), "User");
        config.affiliation = Some("  PEPS VBC  ".into());
        assert_eq!(
            default_display_name(&config, "user@example.com"),
            "User - PEPS VBC"
        );
        assert_eq!(
            default_display_name(&config, "élise@example.com"),
            "Élise - PEPS VBC"
        );
        config.affiliation = Some("  ".into());
        assert_eq!(default_display_name(&config, "user@example.com"), "User");
        config.affiliation = Some(format!("<@>\r\n{}", "é".repeat(150)));
        let name = default_display_name(&config, "user@example.com");
        assert!(validate_display_name(&name).is_ok());
    }

    #[test]
    fn ordinary_display_names_are_accepted() {
        for name in ["", "Alice Smith", "Zoë O'Brien-Müller", "Support (Acme)", "\"Al\" Capone"] {
            assert!(validate_display_name(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn spoofing_display_names_are_rejected() {
        for name in [
            "CEO <ceo@example.com>",
            "ceo@example.com",
            "Alice <",
            "Alice >",
            "Alice\r\nBcc: victim@example.com",
            "Alice\u{7}",
        ] {
            assert!(
                matches!(validate_display_name(name), Err(AppError::BadRequest(_))),
                "{name:?} should be rejected"
            );
        }
        assert!(validate_display_name(&"a".repeat(MAX_DISPLAY_NAME_CHARS)).is_ok());
        assert!(validate_display_name(&"a".repeat(MAX_DISPLAY_NAME_CHARS + 1)).is_err());
    }
}
