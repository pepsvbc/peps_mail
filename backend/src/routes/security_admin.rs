use super::{ClientIpKeyExtractor, parse_trusted_proxies};
use crate::{
    auth::session::SessionState, config::AppConfig, db::login_security as db, error::AppError,
};
use axum::{
    Extension, Json,
    extract::{FromRequestParts, Query},
    http::request::Parts,
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::IpAddr, sync::Arc};

/// Reuse exactly the login IP extraction, including the trusted-proxy boundary.
pub(crate) struct ClientAddress(pub IpAddr);
impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, AppError> {
        let config = parts
            .extensions
            .get::<Arc<AppConfig>>()
            .ok_or_else(|| AppError::InternalError("Missing server configuration".into()))?;
        let extractor = ClientIpKeyExtractor {
            trusted_proxies: Arc::new(parse_trusted_proxies(config.trusted_proxies.as_deref())),
        };
        let mut req = axum::http::Request::new(());
        *req.headers_mut() = parts.headers.clone();
        if let Some(peer) = parts
            .extensions
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        {
            req.extensions_mut().insert(*peer);
        }
        Ok(Self(extractor.client_ip(&req)))
    }
}
#[derive(Default, Deserialize)]
pub(crate) struct Filters {
    #[serde(default)]
    search: String,
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    offset: u32,
}
pub(crate) async fn list(
    Extension(config): Extension<Arc<AppConfig>>,
    ClientAddress(own): ClientAddress,
    Query(filters): Query<Filters>,
) -> Result<impl IntoResponse, AppError> {
    if filters.search.len() > 64 || filters.offset > 100_000 {
        return Err(AppError::BadRequest("Invalid search".into()));
    }
    let overview = db::run(config.data_dir.clone(), move |conn| {
        let now = db::now_ms();
        db::prune(conn, now)?;
        db::overview(
            conn,
            filters.search.trim(),
            filters.blocked,
            filters.offset,
            now,
        )
    })
    .await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"activity":overview,"current_ip":own.to_string(),"current_key":db::key(own)})),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ban {
    ip: String,
    minutes: Option<u32>,
    #[serde(default)]
    reason: String,
}
fn address(value: &str) -> Result<IpAddr, AppError> {
    value
        .trim()
        .parse::<IpAddr>()
        .map(|ip| ip.to_canonical())
        .map_err(|_| AppError::BadRequest("Enter a valid IPv4 or IPv6 address".into()))
}
pub(crate) async fn ban(
    Extension(config): Extension<Arc<AppConfig>>,
    Extension(session): Extension<SessionState>,
    ClientAddress(own): ClientAddress,
    Json(body): Json<Ban>,
) -> Result<Json<Value>, AppError> {
    let ip = address(&body.ip)?;
    if db::key(ip) == db::key(own) {
        return Err(AppError::BadRequest(
            "You cannot block your current IP address".into(),
        ));
    }
    if body.minutes.is_some_and(|v| v == 0 || v > 43_200)
        || body.reason.len() > 200
        || body.reason.chars().any(char::is_control)
    {
        return Err(AppError::BadRequest(
            "Invalid block duration or reason".into(),
        ));
    }
    let actor = session.email.clone();
    db::run(config.data_dir.clone(), move |conn| {
        let now = db::now_ms();
        let until = body.minutes.map_or(0, |v| now + i64::from(v) * 60_000);
        db::ban(conn, ip, until, body.reason.trim(), &actor, now)
    })
    .await?;
    tracing::info!(target:"auth_audit",event="ip_ban", actor=?session.email, ip=%ip,"Administrator blocked sign-ins");
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unban {
    ip: String,
}
pub(crate) async fn unblock(
    Extension(config): Extension<Arc<AppConfig>>,
    Extension(session): Extension<SessionState>,
    Json(body): Json<Unban>,
) -> Result<Json<Value>, AppError> {
    let ip = address(&body.ip)?;
    db::run(config.data_dir.clone(), move |conn| db::unblock(conn, ip)).await?;
    tracing::info!(target:"auth_audit",event="ip_unblock",actor=?session.email,ip=%ip,"Administrator unblocked sign-ins");
    Ok(Json(json!({"ok":true})))
}
