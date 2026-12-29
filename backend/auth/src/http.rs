pub(crate) mod contracts;
use crate::{config::Configuration, crypto, factor, sessions};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use uuid::Uuid;

const AUTH_BODY_LIMIT: usize = 64 * 1024;

#[derive(Debug)]
pub struct Failure(pub u16, pub &'static str, pub &'static str);
impl Failure {
    pub fn invalid() -> Self {
        Self(400, "INVALID_INPUT", "Check the submitted fields.")
    }
    pub fn unauthorized() -> Self {
        Self(401, "UNAUTHORIZED", "Sign in to continue.")
    }
    pub fn unavailable() -> Self {
        Self(
            503,
            "UNAVAILABLE",
            "The request could not be completed. Try again.",
        )
    }
    pub fn proof() -> Self {
        Self(400, "INVALID_PROOF", "The verification failed or expired.")
    }
    pub fn mfa() -> Self {
        Self(403, "MFA_REQUIRED", "Complete two-factor authentication.")
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for Failure {}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if let Some(code) = e.as_database_error().and_then(|e| e.code()) {
            tracing::error!(sqlstate = %code, "Database statement failed");
        }
        Self::unavailable()
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(contracts::ErrorBody {
                code: self.1,
                message: self.2,
            }),
        )
            .into_response()
    }
}

pub struct Auth {
    pub(crate) logout: Option<crate::oidc::logout::Presentation>,
    pub(crate) config: Configuration,
    pub(crate) db: PgPool,
    password_slots: Arc<Semaphore>,
    pub(crate) maintenance_wake: tokio::sync::Notify,
    dummy_hash: String,
}
impl Auth {
    pub fn new(config: Configuration, db: PgPool) -> Result<Self, Failure> {
        let logout = config
            .ui_dir
            .as_ref()
            .map(|dir| crate::oidc::logout::Presentation::load(dir))
            .transpose()?;
        Ok(Self {
            logout,
            config,
            db,
            password_slots: Arc::new(Semaphore::new(4)),
            maintenance_wake: tokio::sync::Notify::new(),
            dummy_hash: crypto::hash(&crypto::token()?)?,
        })
    }

    pub async fn maintenance(&self, client: &reqwest::Client) -> Result<(), Failure> {
        let (mail, logout, cleanup) = tokio::join!(
            crate::email::deliver(&self.db, &self.config, client),
            crate::oidc::logout::deliver(self, client),
            crate::maintenance::expire(&self.db, &self.config.policy)
        );
        mail.and(logout).and(cleanup)
    }
    async fn password_work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let permit = self
            .password_slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                Failure(503, "BUSY", "Authentication is busy. Try again shortly.")
            })?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(|_| Failure::unavailable())?
    }
}

pub fn router(auth: Arc<Auth>) -> Router {
    let mut router = Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .route("/account", get(account_entry))
        .route("/dashboard", get(dashboard_entry))
        .route(contracts::SESSION, get(session))
        .route(contracts::ACCOUNT, get(account))
        .route(contracts::ACTIVITY, get(activity))
        .route(
            "/api/authz/forward-auth",
            axum::routing::any(crate::forward::authorize),
        )
        .route("/api/{*operation}", post(mutation))
        .merge(crate::oidc::router());
    if let Some(dir) = &auth.config.ui_dir {
        let index = tower_http::services::ServeFile::new(dir.join("index.html"));
        for path in [
            "/",
            "/sign-in",
            "/sso",
            "/verify-email",
            "/forgot-password",
            "/reset-password",
        ] {
            router = router.route_service(path, index.clone());
        }
        // Only these public build files are compressed: an API response can carry a secret.
        router = router.nest_service(
            "/assets",
            Router::new()
                .fallback_service(tower_http::services::ServeDir::new(dir.join("assets")))
                .layer(
                    tower_http::set_header::SetResponseHeaderLayer::if_not_present(
                        header::CACHE_CONTROL,
                        hashed_asset_cache,
                    ),
                )
                .layer(tower_http::compression::CompressionLayer::new()),
        );
    }
    router
        .layer(DefaultBodyLimit::max(AUTH_BODY_LIMIT))
        .layer(middleware::from_fn(headers))
        .layer(middleware::from_fn(crate::logging::request))
        .with_state(auth)
}
/// Every build file under `/assets` is named by its content hash, so a browser can keep it.
/// Errors keep the default `no-store`, so a file requested before a deploy finishes is fetched again.
fn hashed_asset_cache(response: &Response) -> Option<axum::http::HeaderValue> {
    (response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED)
        .then(|| {
            axum::http::HeaderValue::from_static("public, max-age=31536000, immutable")
        })
}
async fn headers(req: axum::extract::Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    for (name, value) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; form-action 'self'; base-uri 'none'; object-src 'none'",
        ),
    ] {
        r.headers_mut()
            .entry(name)
            .or_insert(axum::http::HeaderValue::from_static(value));
    }
    r
}
async fn live() -> Json<Value> {
    Json(json!({"service":"auth","status":"ok","authenticationImplemented":true}))
}
async fn ready(State(a): State<Arc<Auth>>) -> Result<Json<Value>, Failure> {
    let tables:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM unnest(ARRAY['auth_users','auth_sessions','auth_factors','auth_challenges','auth_audit_events','auth_rate_buckets','auth_recovery_codes','auth_oidc_records','auth_grant_sessions','auth_logout_outbox','auth_mail_outbox','auth_oidc_approvals']) name WHERE to_regclass('public.'||name) IS NULL)").fetch_one(&a.db).await?;
    if !tables {
        return Err(Failure::unavailable());
    }
    Ok(live().await)
}
async fn account_entry(State(a): State<Arc<Auth>>) -> Response {
    (
        StatusCode::FOUND,
        [(
            header::LOCATION,
            format!("{}/login?returnTo=%2Fsettings", a.config.dashboard),
        )],
    )
        .into_response()
}
async fn dashboard_entry(State(a): State<Arc<Auth>>) -> Response {
    (
        StatusCode::FOUND,
        [(
            header::LOCATION,
            format!("{}/login?returnTo=%2F", a.config.dashboard),
        )],
    )
        .into_response()
}

async fn session(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
) -> Result<Json<contracts::Session>, Failure> {
    let result = async {
        let token = sessions::credential(&headers, &a.config)?;
        let mut db = a.db.acquire().await?;
        let p = sessions::principal(&mut db, &token, &a.config, false).await?;
        if matches!(token, sessions::Credential::Bearer(_))
            && p.authenticated()
            && headers
                .get("x-homelab-session-activity")
                .is_some_and(|v| v == "1")
        {
            sessions::record_activity(&mut db, p.session).await?;
        }
        Ok::<_, Failure>(p)
    }
    .await;
    match result {
        Ok(p) => {
            let mut summary = p.summary();
            summary.csrf_token = sessions::csrf(&headers, &a.config);
            Ok(Json(summary))
        }
        Err(e) if e.0 == 401 => Ok(Json(contracts::Session::default())),
        Err(e) => Err(e),
    }
}
async fn account(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
) -> Result<Json<contracts::AccountInfo>, Failure> {
    let cookie = sessions::credential(&headers, &a.config)?;
    let mut db = a.db.acquire().await?;
    let p = sessions::principal(&mut db, &cookie, &a.config, false).await?;
    Ok(Json(
        sessions::snapshot(&mut db, &p, &a.config.policy).await?,
    ))
}

async fn activity(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
    Query(params): Query<crate::activity::Query>,
) -> Result<Json<contracts::ActivityPage>, Failure> {
    let credential = sessions::credential(&headers, &a.config)?;
    let mut db = a.db.acquire().await?;
    let p = sessions::principal(&mut db, &credential, &a.config, false).await?;
    p.require_enrolled()?;
    Ok(Json(crate::activity::page(&mut db, &p, params).await?))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Login {
    #[schemars(schema_with = "contracts::utf16::<1,100>")]
    username: String,
    #[schemars(schema_with = "contracts::password")]
    password: String,
    #[serde(default)]
    remember: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Password {
    #[schemars(schema_with = "contracts::password")]
    password: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reset {
    #[schemars(schema_with = "contracts::utf16::<43,43>")]
    token: String,
    #[schemars(schema_with = "contracts::password")]
    password: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Username {
    #[schemars(schema_with = "contracts::utf16::<1,100>")]
    username: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Mailbox {
    email: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Token {
    #[schemars(schema_with = "contracts::utf16::<43,43>")]
    token: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Handoff {
    target: String,
    nonce: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ChangePassword {
    #[schemars(schema_with = "contracts::password")]
    current_password: String,
    #[schemars(schema_with = "contracts::password")]
    new_password: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Code {
    #[schemars(schema_with = "contracts::utf16::<1,64>")]
    code: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Label {
    #[schemars(schema_with = "contracts::utf16::<1,64>")]
    label: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Finish {
    #[schemars(schema_with = "contracts::utf16::<43,43>")]
    token: String,
    #[schemars(schema_with = "contracts::utf16::<6,6>")]
    code: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Ident {
    id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Application {
    #[schemars(schema_with = "contracts::utf16::<1,100>")]
    id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Restart {
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(schema_with = "contracts::nullable_client_id", required)]
    client_id: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeyEnrollment {
    #[schemars(schema_with = "contracts::utf16::<43,43>")]
    token: String,
    #[schemars(schema_with = "contracts::utf16::<1,64>")]
    label: String,
    #[schemars(schema_with = "contracts::registration_response")]
    response: webauthn_rs::prelude::RegisterPublicKeyCredential,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeyProof {
    #[schemars(schema_with = "contracts::utf16::<43,43>")]
    token: String,
    #[schemars(schema_with = "contracts::authentication_response")]
    response: webauthn_rs::prelude::PublicKeyCredential,
}

fn body<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> Result<T, Failure> {
    if bytes.len() > AUTH_BODY_LIMIT || !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(Failure::invalid());
    }
    Json::<T>::from_bytes(bytes)
        .map(|Json(input)| input)
        .map_err(|_| Failure::invalid())
}
pub(crate) fn length(s: &str, min: usize, max: usize) -> Result<(), Failure> {
    if (min..=max).contains(&s.encode_utf16().count()) {
        Ok(())
    } else {
        Err(Failure::invalid())
    }
}
fn ok() -> Response {
    Json(contracts::Ack { ok: true }).into_response()
}
fn with_cookie(
    cfg: &Configuration,
    mut res: Response,
    token: &str,
    age: i32,
) -> Result<Response, Failure> {
    res.headers_mut().insert(
        header::SET_COOKIE,
        cfg.cookie(false, token, age)
            .parse()
            .map_err(|_| Failure::unavailable())?,
    );
    Ok(res)
}
/// Record a rejected proof in the account's activity. The caller has already released its
/// transaction: the audit row references the user row that transaction locks.
async fn rejected(a: &Auth, user: Uuid, event: &str, failure: Failure) -> Failure {
    if failure.1 == "INVALID_PROOF" || failure.1 == "INVALID_LOGIN" {
        let audited =
            async { sessions::audit(&mut *a.db.acquire().await?, user, event).await };
        if audited.await.is_err() {
            tracing::error!(event, "Audit event could not be recorded");
        }
        if matches!(
            event,
            "totp_failed" | "recovery_code_failed" | "security_key_failed"
        ) {
            // The count is enforced by `exhausted` before the next proof, not here.
            let _ =
                sessions::rate(&a.db, &format!("proof-failed:{user}"), i32::MAX, 86400)
                    .await;
        }
    }
    failure
}

async fn login(
    a: &Auth,
    input: Login,
    remote: &str,
    agent: &str,
) -> Result<Response, Failure> {
    length(&input.username, 1, 100)?;
    length(
        &input.password,
        contracts::PASSWORD_MIN,
        contracts::PASSWORD_MAX,
    )?;
    let name = input.username.to_lowercase();
    sessions::rate(&a.db, &format!("login-ip:{remote}"), 20, 60).await?;
    sessions::rate(&a.db, &format!("login-user:{name}"), 10, 300).await?;
    let user: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id,password_hash FROM auth_users WHERE username=$1")
            .bind(name)
            .fetch_optional(&a.db)
            .await?;
    let encoded = user
        .as_ref()
        .map(|u| &u.1)
        .unwrap_or(&a.dummy_hash)
        .to_owned();
    let good = a
        .password_work(move || crypto::verify_password(&input.password, &encoded))
        .await?;
    let invalid = Failure(
        401,
        "INVALID_LOGIN",
        "The username or password is incorrect.",
    );
    let (id, hash) = match user {
        Some(user) if good => user,
        Some((id, _)) => {
            return Err(rejected(a, id, "password_login_failed", invalid).await);
        }
        None => return Err(invalid),
    };
    let mut tx = a.db.begin().await?;
    let locked: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM auth_users WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if locked.as_ref() != Some(&hash) {
        return Err(Failure::proof());
    }
    let older:Vec<Uuid>=sqlx::query_scalar("SELECT id FROM auth_sessions WHERE user_id=$1 AND mfa_at IS NULL ORDER BY created_at DESC,id DESC OFFSET 15").bind(id).fetch_all(&mut *tx).await?;
    sessions::revoke(&mut tx, &older).await?;
    let token = crypto::token()?;
    let duration = if input.remember {
        a.config.policy.remembered_maximum
    } else {
        a.config.policy.maximum
    };
    let agent: String = agent.chars().take(256).collect();
    sqlx::query("INSERT INTO auth_sessions (id,user_id,token_hash,remember,created_at,last_seen_at,expires_at,password_at,user_agent) VALUES($1,$2,$3,$4,now(),now(),now()+make_interval(secs=>$5::int),now(),$6)").bind(Uuid::now_v7()).bind(id).bind(crypto::digest(&token)).bind(input.remember).bind(duration).bind(agent).execute(&mut *tx).await?;
    let required: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_factors WHERE user_id=$1)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    sessions::audit(&mut tx, id, "password_login").await?;
    tx.commit().await?;
    with_cookie(
        &a.config,
        Json(contracts::SignedIn {
            mfa_required: required,
        })
        .into_response(),
        &token,
        duration,
    )
}

/// The client of a request Traefik passed on, from its `X-Forwarded-For` list. Traefik
/// appends the peer it accepted the request from. With one entry that peer is the client,
/// because Traefik drops the list of a peer it does not trust. With more, the peer is a
/// trusted proxy and the entry before it is the address that proxy saw. Anything further
/// left is whatever the client itself sent, so a limit keyed by it could be evaded.
fn client(forwarded: &str) -> Option<IpAddr> {
    let mut entries = forwarded.rsplit(',').map(str::trim);
    let last = entries.next()?;
    entries.next().unwrap_or(last).parse().ok()
}

/// What a request limit is counted against: one IPv4 address, or the /64 an IPv6
/// address is in. One household or one server holds a whole /64, so a limit on a single
/// IPv6 address is passed by moving to the next one.
fn limited(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(mapped) => mapped.to_string(),
            None => {
                let network = u128::from(address) & !u128::from(u64::MAX);
                format!("{}/64", std::net::Ipv6Addr::from(network))
            }
        },
    }
}

async fn mutation(
    State(a): State<Arc<Auth>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(op): Path<String>,
    headers: HeaderMap,
    raw: Bytes,
) -> Result<Response, Failure> {
    let header = |key: &str| headers.get(key).and_then(|h| h.to_str().ok());
    if !header("origin").is_some_and(|s| s == a.config.issuer || s == a.config.dashboard)
    {
        return Err(Failure(
            403,
            "INVALID_ORIGIN",
            "Request origin is not allowed.",
        ));
    }
    sessions::require_same_site_fetch(&headers)?;
    if header("content-type")
        .and_then(|s| s.split(';').next())
        .map(str::trim)
        != Some("application/json")
    {
        return Err(Failure(415, "INVALID_CONTENT_TYPE", "JSON is required."));
    }
    let trusted = header("x-homelab-proxy-key")
        .is_some_and(|s| bool::from(s.as_bytes().ct_eq(a.config.proxy_key.as_bytes())));
    // Only Traefik holds the proxy key, and only its list of forwarded addresses names
    // a client. The first entry of that list is the client's own claim and is not used.
    let remote = header("x-forwarded-for")
        .filter(|_| trusted)
        .and_then(client)
        .unwrap_or_else(|| peer.ip());
    let remote = limited(remote);
    let remote = remote.as_str();
    sessions::rate(&a.db, &format!("api:{remote}"), 180, 60).await?;
    if op == contracts::LOGIN {
        return login(
            &a,
            body(&raw)?,
            remote,
            header("user-agent").unwrap_or("Unknown browser"),
        )
        .await;
    }
    match op.as_str() {
        contracts::REQUEST_RESET => {
            let input: Username = body(&raw)?;
            length(&input.username, 1, 100)?;
            crate::email::request_reset(&a.db, &a.config, input.username, remote).await?;
            a.maintenance_wake.notify_one();
            return Ok(Json(contracts::PublicMessage{message:"If the account has a verified email, a reset link will be sent."}).into_response());
        }
        contracts::RESET => {
            let input: Reset = body(&raw)?;
            length(&input.token, 43, 43)?;
            length(
                &input.password,
                contracts::PASSWORD_MIN,
                contracts::PASSWORD_MAX,
            )?;
            sessions::rate(&a.db, &format!("password-reset:{remote}"), 5, 300).await?;
            let pending: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_challenges WHERE digest=$1 AND expires_at>now() AND purpose='password-reset')")
                .bind(crypto::digest(&input.token)).fetch_one(&a.db).await?;
            if !pending {
                return Err(Failure::proof());
            }
            let hash = a
                .password_work(move || crypto::hash(&input.password))
                .await?;
            crate::email::reset(&a.db, &a.config, &input.token, hash).await?;
            return Ok(ok());
        }
        contracts::VERIFY_EMAIL => {
            let input: Token = body(&raw)?;
            length(&input.token, 43, 43)?;
            crate::email::verify(&a.db, &a.config, &input.token).await?;
            a.maintenance_wake.notify_one();
            return Ok(ok());
        }
        _ => (),
    }
    let token = sessions::credential(&headers, &a.config)?;
    sessions::require_csrf(&headers, &a.config)?;
    let policy = &a.config.policy;
    if matches!(op.as_str(), contracts::PROOF_PASSWORD | contracts::PASSWORD) {
        return password_change(&a, &op, &token, &raw).await;
    }
    if matches!(
        op.as_str(),
        contracts::PROOF_TOTP
            | contracts::PROOF_RECOVERY
            | contracts::TOTP_FINISH
            | contracts::PROOF_KEY_FINISH
            | contracts::KEY_FINISH
    ) {
        let user =
            sessions::principal(&mut *a.db.acquire().await?, &token, &a.config, false)
                .await?
                .user;
        sessions::rate(&a.db, &format!("proof:{user}"), 10, 300).await?;
        // The short window alone allows thousands of guesses a day against a six-digit code.
        // This one counts only rejected proofs, so ordinary use never reaches it.
        sessions::exhausted(&a.db, &format!("proof-failed:{user}"), 100).await?;
    }
    let mut tx = a.db.begin().await?;
    let p = sessions::principal(&mut tx, &token, &a.config, true).await?;
    let origin = header("origin").ok_or(Failure::invalid())?;
    // An account without a security method can only register its first one.
    if !matches!(
        op.as_str(),
        contracts::KEY_BEGIN
            | contracts::KEY_FINISH
            | contracts::TOTP_BEGIN
            | contracts::TOTP_FINISH
            | contracts::LOGOUT
    ) {
        p.require_enrolled()?;
    }
    let mut touch = false;
    let result = match op.as_str() {
        contracts::HANDOFF => {
            let input: Handoff = body(&raw)?;
            let redirect = crate::forward::ticket(
                &mut tx,
                &a.config,
                &p,
                &input.target,
                input.nonce,
            )
            .await?;
            Json(contracts::Redirect { redirect }).into_response()
        }
        contracts::EMAIL => {
            let input: Mailbox = body(&raw)?;
            let email = crate::email::address(input.email)?;
            p.fresh(policy)?;
            sessions::rate_in(&mut tx, &format!("email:{}", p.user), 3, 3600).await?;
            crate::email::request_change(&mut tx, &a.config, &p, email).await?;
            touch = true;
            ok()
        }
        contracts::RESTART => {
            if origin != a.config.issuer
                || !matches!(token, sessions::Credential::Cookie(_))
            {
                return Err(Failure(403, "FORBIDDEN", "Access denied."));
            }
            let req: Restart = body(&raw)?;
            let id = req.client_id.as_deref();
            if let Some(id) = id {
                length(id, 1, 100)?;
            }
            p.require_authenticated()?;
            Json(contracts::Redirect {
                redirect: crate::account::restart(&a.config, &p, id),
            })
            .into_response()
        }
        contracts::REMOVE_APPLICATION => {
            let input: Application = body(&raw)?;
            length(&input.id, 1, 100)?;
            p.fresh(policy)?;
            crate::account::revoke_application(&mut tx, &p, &input.id).await?;
            touch = true;
            ok()
        }
        contracts::REMOVE_FACTOR => {
            let input: Ident = body(&raw)?;
            p.fresh(policy)?;
            crate::account::remove_factor(&mut tx, &p, input.id).await?;
            touch = true;
            ok()
        }
        contracts::KEY_BEGIN => {
            let _: Empty = body(&raw)?;
            p.fresh_for_enrollment(policy)?;
            touch = true;
            Json(crate::webauthn::registration(&mut tx, &p, &a.config, origin).await?)
                .into_response()
        }
        contracts::KEY_FINISH => {
            let req: KeyEnrollment = body(&raw)?;
            length(&req.label, 1, 64)?;
            if req.label.chars().any(char::is_control) {
                return Err(Failure::invalid());
            }
            p.fresh_for_enrollment(policy)?;
            Json(
                crate::webauthn::enroll(
                    &mut tx,
                    &p,
                    &a.config,
                    origin,
                    &req.token,
                    &req.label,
                    req.response,
                )
                .await?,
            )
            .into_response()
        }
        contracts::PROOF_KEY_BEGIN => {
            let _: Empty = body(&raw)?;
            Json(crate::webauthn::authentication(&mut tx, &p, &a.config, origin).await?)
                .into_response()
        }
        contracts::PROOF_KEY_FINISH => {
            let req: KeyProof = body(&raw)?;
            let proof = crate::webauthn::verify(
                &mut tx,
                &p,
                &a.config,
                origin,
                &req.token,
                req.response,
            );
            let outcome = proof.await;
            if let Err(failure) = outcome {
                tx.rollback().await?;
                return Err(rejected(&a, p.user, "security_key_failed", failure).await);
            }
            ok()
        }
        contracts::LOGOUT => {
            let _: Empty = body(&raw)?;
            sessions::revoke(&mut tx, &[p.session]).await?;
            with_cookie(&a.config, ok(), "", 0)?
        }
        contracts::ACCESS => {
            let _: Empty = body(&raw)?;
            p.fresh(policy)?;
            Json(contracts::SessionId {
                user_id: p.user,
                session_id: p.session,
            })
            .into_response()
        }
        contracts::PROOF_TOTP | contracts::PROOF_RECOVERY => {
            let c: Code = body(&raw)?;
            length(&c.code, 1, 64)?;
            let recovery = op == contracts::PROOF_RECOVERY;
            let proof =
                factor::proof(&mut tx, &p, &a.config.encryption_key, &c.code, recovery);
            let outcome = proof.await;
            if let Err(failure) = outcome {
                tx.rollback().await?;
                let event = if recovery {
                    "recovery_code_failed"
                } else {
                    "totp_failed"
                };
                return Err(rejected(&a, p.user, event, failure).await);
            }
            ok()
        }
        contracts::TOTP_BEGIN => {
            let l: Label = body(&raw)?;
            length(&l.label, 1, 64)?;
            if l.label.chars().any(char::is_control) {
                return Err(Failure::invalid());
            }
            p.fresh_for_enrollment(policy)?;
            touch = true;
            Json(
                factor::begin_totp(&mut tx, &p, &a.config.encryption_key, l.label)
                    .await?,
            )
            .into_response()
        }
        contracts::TOTP_FINISH => {
            let f: Finish = body(&raw)?;
            length(&f.token, 43, 43)?;
            length(&f.code, 6, 6)?;
            p.fresh_for_enrollment(policy)?;
            Json(
                factor::finish_totp(
                    &mut tx,
                    &p,
                    &a.config.encryption_key,
                    &f.token,
                    &f.code,
                )
                .await?,
            )
            .into_response()
        }
        contracts::ROTATE_CODES => {
            let _: Empty = body(&raw)?;
            p.fresh(policy)?;
            let codes = factor::codes(&mut tx, p.user).await?;
            sessions::audit(&mut tx, p.user, "recovery_codes_rotated").await?;
            touch = true;
            Json(contracts::Recovery {
                recovery_codes: codes,
            })
            .into_response()
        }
        contracts::SESSION_REVOKE => {
            let i: Ident = body(&raw)?;
            if i.id == p.session {
                p.require_authenticated()?;
            } else {
                p.fresh(policy)?;
                touch = true;
            }
            let own: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM auth_sessions WHERE id=$1 AND user_id=$2)",
            )
            .bind(i.id)
            .bind(p.user)
            .fetch_one(&mut *tx)
            .await?;
            if !own {
                return Err(Failure(404, "NOT_FOUND", "Session not found."));
            }
            sessions::revoke(&mut tx, &[i.id]).await?;
            sessions::audit(&mut tx, p.user, "session_revoked").await?;
            ok()
        }
        contracts::REVOKE_OTHERS | contracts::REVOKE_ALL => {
            let _: Empty = body(&raw)?;
            p.fresh(policy)?;
            if op == contracts::REVOKE_ALL {
                sessions::revoke_for_user(&mut tx, p.user, None).await?;
                sessions::audit(&mut tx, p.user, "all_sessions_revoked").await?;
                ok()
            } else {
                let revoked =
                    sessions::revoke_for_user(&mut tx, p.user, Some(p.session)).await?;
                touch = true;
                sessions::audit(&mut tx, p.user, "other_sessions_revoked").await?;
                Json(contracts::Revocations { revoked }).into_response()
            }
        }
        _ => (StatusCode::NOT_FOUND, Json(json!({"error":"Not found"}))).into_response(),
    };
    if touch {
        sqlx::query("UPDATE auth_sessions SET last_seen_at=now() WHERE id=$1")
            .bind(p.session)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if op == contracts::EMAIL {
        a.maintenance_wake.notify_one();
    }
    Ok(result)
}

async fn password_change(
    a: &Auth,
    op: &str,
    token: &sessions::Credential,
    raw: &Bytes,
) -> Result<Response, Failure> {
    let change = op == contracts::PASSWORD;
    let (current, next) = if change {
        let c: ChangePassword = body(raw)?;
        length(
            &c.new_password,
            contracts::PASSWORD_MIN,
            contracts::PASSWORD_MAX,
        )?;
        (c.current_password, Some(c.new_password))
    } else {
        (body::<Password>(raw)?.password, None)
    };
    length(&current, contracts::PASSWORD_MIN, contracts::PASSWORD_MAX)?;
    let mut db = a.db.acquire().await?;
    let p = sessions::principal(&mut db, token, &a.config, false).await?;
    let hash: String =
        sqlx::query_scalar("SELECT password_hash FROM auth_users WHERE id=$1")
            .bind(p.user)
            .fetch_one(&mut *db)
            .await?;
    drop(db);
    sessions::rate(&a.db, &format!("proof:{}", p.user), 10, 300).await?;
    let compare = hash.clone();
    let replacement = a
        .password_work(move || {
            if !crypto::verify_password(&current, &compare)? {
                return Err(Failure::proof());
            }
            next.as_deref().map(crypto::hash).transpose()
        })
        .await;
    let replacement = match replacement {
        Ok(replacement) => replacement,
        Err(failure) => {
            return Err(rejected(a, p.user, "password_proof_failed", failure).await);
        }
    };
    let mut tx = a.db.begin().await?;
    let p = sessions::principal(&mut tx, token, &a.config, true).await?;
    let current: String =
        sqlx::query_scalar("SELECT password_hash FROM auth_users WHERE id=$1")
            .bind(p.user)
            .fetch_one(&mut *tx)
            .await?;
    if current != hash {
        return Err(Failure::proof());
    }
    if let Some(new_hash) = replacement {
        p.fresh(&a.config.policy)?;
        sqlx::query("UPDATE auth_users SET password_hash=$1 WHERE id=$2")
            .bind(new_hash)
            .bind(p.user)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM auth_challenges WHERE user_id=$1")
            .bind(p.user)
            .execute(&mut *tx)
            .await?;
        sessions::revoke_for_user(&mut tx, p.user, Some(p.session)).await?;
    }
    sqlx::query(
        "UPDATE auth_sessions SET password_at=now(),last_seen_at=now() WHERE id=$1",
    )
    .bind(p.session)
    .execute(&mut *tx)
    .await?;
    sessions::audit(
        &mut tx,
        p.user,
        if change {
            "password_changed"
        } else {
            "password_reauthenticated"
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ok())
}
