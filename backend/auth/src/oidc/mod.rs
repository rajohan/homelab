mod authorization;
mod exchange;
pub(crate) mod interaction;
mod keys;
pub(crate) mod logout;
mod records;
pub use keys::SigningKeys;

use crate::{
    config::{Client, Configuration},
    http::{Auth, Failure},
    sessions::Principal,
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;
use url::Url;

pub fn router() -> Router<Arc<Auth>> {
    Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/.well-known/oauth-authorization-server", get(discovery))
        .route("/jwks", get(jwks))
        .route("/authorize", get(authorization::begin))
        .route("/authorize/resume", get(authorization::resume))
        .route(interaction::PATH, post(authorization::complete))
        .route("/token", post(exchange::token))
        .route(
            "/userinfo",
            get(exchange::userinfo).post(exchange::post_userinfo),
        )
        .route("/revoke", post(exchange::revoke))
        .route("/introspect", post(exchange::introspect))
        .route("/session/end", get(logout::get).post(logout::post))
        .route("/session/end/confirm", post(logout::confirm))
        .route("/session/end/success", get(logout::success))
}

async fn discovery(State(a): State<Arc<Auth>>) -> Result<Json<Value>, Failure> {
    a.config.signing.as_ref().ok_or(Failure::unavailable())?;
    let i = &a.config.issuer;
    Ok(Json(
        json!({"issuer":i,"authorization_endpoint":format!("{i}/authorize"),"token_endpoint":format!("{i}/token"),
        "userinfo_endpoint":format!("{i}/userinfo"),"jwks_uri":format!("{i}/jwks"),"end_session_endpoint":format!("{i}/session/end"),
        "backchannel_logout_supported":true,"backchannel_logout_session_supported":true,
            "revocation_endpoint":format!("{i}/revoke"),"introspection_endpoint":format!("{i}/introspect"),
            "response_types_supported":["code"],"response_modes_supported":["query"],
            "grant_types_supported":["authorization_code","refresh_token"],"scopes_supported":["openid","profile","email","groups","offline_access","account"],
            "token_endpoint_auth_methods_supported":["client_secret_post","client_secret_basic"],
            "revocation_endpoint_auth_methods_supported":["client_secret_post","client_secret_basic"],
            "introspection_endpoint_auth_methods_supported":["client_secret_post","client_secret_basic"],
            "code_challenge_methods_supported":["S256"],"subject_types_supported":["public"],"id_token_signing_alg_values_supported":["RS256"],
            "claims_supported":["sub","preferred_username","name","email","email_verified","groups","sid","auth_time","acr","amr"],
            "request_parameter_supported":false,"request_uri_parameter_supported":false
        }),
    ))
}
async fn jwks(State(a): State<Arc<Auth>>) -> Result<Json<Value>, Failure> {
    Ok(Json(
        a.config
            .signing
            .as_ref()
            .ok_or(Failure::unavailable())?
            .public()
            .clone(),
    ))
}

fn client<'a>(cfg: &'a Configuration, id: &str) -> Option<&'a Client> {
    cfg.clients.iter().find(|c| c.client_id == id)
}
/// Whether this session may use the application. An account without a security method
/// reaches only the dashboard, where its Settings register the first one; the dashboard
/// refuses everything else until the account has signed in with that method.
fn permitted(cfg: &Configuration, p: &Principal, c: &Client) -> bool {
    (p.authenticated() || (p.enrolling() && c.client_id == cfg.dashboard_client))
        && p.groups.iter().any(|g| c.groups.contains(g))
}
fn found(url: &Url) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, url.as_str())]).into_response()
}
fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"error":code}))).into_response()
}
fn cookie<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == name)
        .map(|(_, v)| v);
    let value = values.next()?;
    (values.next().is_none()
        && value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(value)
}
