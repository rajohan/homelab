mod agentmail;
mod files;
pub(crate) use files::transports as attachment_transports;
#[path = "../../auth/src/http/shared.rs"]
mod auth_response;
mod identity;

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{OriginalUri, Query, RawQuery, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use identity::Identity;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{env, error::Error as StdError, path::PathBuf, sync::Arc};
use tower_http::{
    compression::CompressionLayer,
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};
use uuid::Uuid;

#[derive(Debug)]
struct Failure {
    status: StatusCode,
    code: &'static str,
    message: &'static str,
}
impl Failure {
    fn configuration() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "UNCONFIGURED",
            message: "Identity configuration is invalid.",
        }
    }
    fn login() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "UNAUTHORIZED",
            message: "Sign in to continue.",
        }
    }
    fn unavailable() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "IDENTITY_UNAVAILABLE",
            message: "Identity could not be verified. Try again.",
        }
    }
    fn forbidden() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "FORBIDDEN",
            message: "Request origin or credentials are not allowed.",
        }
    }
    fn missing() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "NOT_FOUND",
            message: "Not found.",
        }
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(auth_response::ErrorBody {
                code: self.code,
                message: self.message,
            }),
        )
            .into_response()
    }
}

#[derive(Clone)]
pub(super) struct Browser {
    pub owner: String,
    token: String,
    login: [u8; 32],
    expires_at: i64,
    identity: Arc<Identity>,
}
impl Browser {
    pub(crate) fn expired(&self) -> bool {
        self.expires_at <= chrono::Utc::now().timestamp()
    }
    /// Revalidate the operator at the action boundary, using the actual tool arguments.
    pub async fn authorize(&self, op: &str, input: &Value) -> Result<(), crate::Error> {
        let fresh = match op {
            "system_status"
            | "system_weather"
            | "automation_list"
            | "computers_list"
            | "computers_editor"
            | "computers_download"
            | "computers_access_list"
            | "computers_access_stop" => false,
            "computers_pair"
            | "computers_editor_sync"
            | "computers_revoke"
            | "computers_access_request" => true,
            _ if op.starts_with("browser_") => crate::browser::requires_fresh(op),
            "tasks.create" | "tasks.update" => {
                input["assignee"] == "mira"
                    && !matches!(input["status"].as_str(), Some("done" | "blocked"))
            }
            "tasks.addProgress" | "tasks.changeProgress" => true,
            // A saved maintenance scope silences alerts for the installation.
            // Removing the scope or deleting the window releases the hold.
            "calendar.create" | "calendar.update" => !input["maintenance"].is_null(),
            "tasks.list" | "tasks.read" | "tasks.delete" | "tasks.references"
            | "tasks.progress" | "calendar.list" | "calendar.get" | "calendar.delete" => {
                false
            }
            _ if op.starts_with("ops_") => crate::ops::requires_fresh(op),
            _ if op.starts_with("mira_") => crate::mira::requires_fresh(op, input),
            _ => true,
        };
        if fresh {
            self.revalidate(true).await?;
        }
        Ok(())
    }

    /// Recheck the original session without extending it for a passive browser stream.
    pub(crate) async fn revalidate(&self, fresh: bool) -> Result<(), crate::Error> {
        if self.expired() {
            return Err(crate::Error(
                StatusCode::UNAUTHORIZED,
                "Sign in to continue.".into(),
            ));
        }
        let owner = principal(self.identity.endpoint(), &self.token, fresh, false)
            .await
            .map_err(|e| crate::Error(e.status, e.message.into()))?;
        if owner != self.owner {
            return Err(crate::Error::forbidden("Session changed."));
        }
        Ok(())
    }

    /// The opaque Auth access token for services that verify the operator independently.
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// Identify this dashboard sign-in without revealing its cookie.
    pub(crate) fn login_id(&self) -> String {
        hex::encode(self.login)
    }

    /// Match the dashboard login that opened a paired window, including its original session boundary.
    pub(crate) fn same_login(&self, other: &Self) -> bool {
        self.owner == other.owner && self.login == other.login
    }
}

fn cookie(response: &mut Response, line: String) -> Result<(), Failure> {
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&line).map_err(|_| Failure::configuration())?,
    );
    Ok(())
}
fn redirect(location: String, cookies: Vec<String>) -> Result<Response, Failure> {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(&location).map_err(|_| Failure::configuration())?,
    );
    for line in cookies {
        cookie(&mut response, line)?;
    }
    Ok(response)
}
#[derive(Deserialize)]
struct LoginQuery {
    #[serde(rename = "returnTo")]
    return_to: Option<String>,
}
async fn login(
    State(identity): State<Arc<Identity>>,
    Query(query): Query<LoginQuery>,
) -> Result<Response, Failure> {
    let (location, line) = identity.begin(query.return_to.as_deref()).await?;
    redirect(location, vec![line])
}
async fn callback(
    State(identity): State<Arc<Identity>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response, Failure> {
    let (location, cookies) = identity
        .callback(&headers, query.as_deref().unwrap_or(""))
        .await?;
    redirect(location, cookies)
}

fn account_path(path: &str) -> bool {
    matches!(path, "/api/session" | "/api/account" | "/api/logout")
        || path.strip_prefix("/api/account/").is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || matches!(b, b'-' | b'/'))
        })
}

/// The Auth account API reached with a dashboard access token.
#[derive(Clone, Copy)]
struct Endpoint<'a> {
    http: &'a openidconnect::reqwest::Client,
    issuer: &'a url::Url,
    origin: &'a url::Url,
}
impl Identity {
    fn endpoint(&self) -> Endpoint<'_> {
        Endpoint {
            http: &self.http,
            issuer: &self.issuer,
            origin: &self.origin,
        }
    }
}

async fn upstream(
    identity: Endpoint<'_>,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Vec<u8>>,
    activity: bool,
) -> Result<openidconnect::reqwest::Response, Failure> {
    let url = identity
        .issuer
        .join(path)
        .map_err(|_| Failure::configuration())?;
    if url.origin() != identity.issuer.origin() || !account_path(url.path()) {
        return Err(Failure::forbidden());
    }
    let mut request = identity
        .http
        .request(method, url)
        .bearer_auth(token)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::ORIGIN,
            identity.origin.origin().ascii_serialization(),
        );
    if activity {
        request = request.header("x-homelab-session-activity", "1");
    }
    if let Some(body) = body {
        request = request.body(body);
    }
    let response = request.send().await.map_err(|_| Failure::unavailable())?;
    if response.status().is_redirection() {
        return Err(Failure::unavailable());
    }
    Ok(response)
}

fn signed_out() -> Response {
    Json(auth_response::Session::default()).into_response()
}
fn same_origin(headers: &HeaderMap, identity: &Identity) -> bool {
    headers.get(header::ORIGIN).and_then(|h| h.to_str().ok())
        == Some(identity.origin.origin().ascii_serialization().as_str())
}
async fn account(
    State(identity): State<Arc<Identity>>,
    OriginalUri(uri): OriginalUri,
    request: Request,
) -> Result<Response, Failure> {
    let path = uri.path();
    if !account_path(path) {
        return Err(Failure::missing());
    }
    let method = request.method().clone();
    if method != Method::GET && method != Method::POST {
        return Err(Failure::missing());
    }
    let headers = request.headers();
    if method == Method::POST
        && (!same_origin(headers, &identity)
            || headers
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.split(';').next())
                .map(str::trim)
                != Some("application/json"))
    {
        return Err(Failure::forbidden());
    }
    let token = match identity.session(headers) {
        Ok(session) => session.token,
        Err(_) if path == "/api/session" => return Ok(signed_out()),
        Err(error) => return Err(error),
    };
    let body = if method == Method::POST {
        Some(
            to_bytes(request.into_body(), 256 * 1024)
                .await
                .map_err(|_| Failure {
                    status: StatusCode::PAYLOAD_TOO_LARGE,
                    code: "BAD_REQUEST",
                    message: "Request body is too large.",
                })?
                .to_vec(),
        )
    } else {
        None
    };
    let source = upstream(
        identity.endpoint(),
        &token,
        method,
        uri.path_and_query().map_or(path, |p| p.as_str()),
        body,
        false,
    )
    .await?;
    let status = source.status();
    let mut response = if path == "/api/session" && status == StatusCode::UNAUTHORIZED {
        signed_out()
    } else {
        let bytes = source.bytes().await.map_err(|_| Failure::unavailable())?;
        (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
    };
    if status == StatusCode::UNAUTHORIZED
        || (status.is_success() && path == "/api/logout")
    {
        cookie(&mut response, identity.set_cookie("session", "", 0))?;
    }
    Ok(response)
}

async fn principal(
    endpoint: Endpoint<'_>,
    token: &str,
    fresh: bool,
    activity: bool,
) -> Result<String, Failure> {
    let (method, path, body) = if fresh {
        (Method::POST, "/api/account/authorize", Some(b"{}".to_vec()))
    } else {
        (Method::GET, "/api/session", None)
    };
    let result = upstream(endpoint, token, method, path, body, activity).await?;
    let status = result.status();
    let bytes = result.bytes().await.map_err(|_| Failure::unavailable())?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| Failure::unavailable())?;
    if !status.is_success() {
        if value["code"] == "STEP_UP_REQUIRED" {
            return Err(Failure {
                status: StatusCode::PRECONDITION_FAILED,
                code: "PRECONDITION_FAILED",
                message: "STEP_UP_REQUIRED",
            });
        }
        return Err(if status == StatusCode::UNAUTHORIZED {
            Failure::login()
        } else if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            // A rate limit says nothing about the session. Callers must not treat it as revocation.
            Failure::unavailable()
        } else {
            Failure::forbidden()
        });
    }
    if !fresh && value["authenticated"] != true {
        return Err(Failure::login());
    }
    value["userId"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(|id| id.to_string())
        .ok_or_else(Failure::login)
}

async fn browser_identity(
    State(identity): State<Arc<Identity>>,
    mut request: Request,
    next: Next,
) -> Result<Response, Failure> {
    if request.headers().contains_key(header::AUTHORIZATION)
        || !same_origin(request.headers(), &identity)
    {
        return Err(Failure::forbidden());
    }
    let session = identity.session(request.headers())?;
    // The chat's change connection is opened by the page, not by the operator, and a
    // browser cannot mark a WebSocket request as passive itself.
    let active = request.uri().path() != crate::mira::changes::PATH
        && request
            .headers()
            .get("x-homelab-passive")
            .is_none_or(|h| h != "1");
    let owner = principal(identity.endpoint(), &session.token, false, active).await?;
    request
        .extensions_mut()
        .insert(crate::Caller::Browser(Browser {
            owner,
            identity,
            token: session.token,
            login: session.login,
            expires_at: session.expires_at,
        }));
    Ok(next.run(request).await)
}

async fn machine_identity(
    State(app): State<Arc<crate::App>>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.headers().contains_key(header::COOKIE)
        || request.headers().contains_key(header::ORIGIN)
    {
        return Failure::forbidden().into_response();
    }
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if let Some(token) = authorization.strip_prefix("Bearer ")
        && token.starts_with("hlr_")
    {
        return match crate::mira::dashboard::Ticket::authenticate(&app.pool, token).await
        {
            Ok(ticket) => {
                request.headers_mut().remove(header::AUTHORIZATION);
                request.extensions_mut().insert(ticket);
                next.run(request).await
            }
            Err(status) => status.into_response(),
        };
    }
    match crate::access::authenticate(&app.pool, authorization).await {
        Ok(machine) => {
            request
                .extensions_mut()
                .insert(crate::Caller::Automation(machine));
            next.run(request).await
        }
        Err(status) => status.into_response(),
    }
}

async fn secure(
    State(csp): State<HeaderValue>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(csp);
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

/// Every build file under `/assets` is named by its content hash, so a browser can keep it.
/// Errors keep the default `no-store`, so a file requested before a deploy finishes is fetched again.
fn hashed_asset_cache(response: &Response) -> Option<HeaderValue> {
    (response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED)
        .then(|| HeaderValue::from_static("public, max-age=31536000, immutable"))
}

fn development() -> bool {
    env::var("NODE_ENV").as_deref() != Ok("production")
        && env::var("HOMELAB_DASHBOARD_AUTH_DEVELOPMENT").as_deref() == Ok("true")
}

/// Verifies dashboard operator tokens for a separate service without the dashboard's
/// OIDC client secret or session key.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct OperatorCheck {
    http: openidconnect::reqwest::Client,
    issuer: url::Url,
    origin: url::Url,
}
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl OperatorCheck {
    /// Use the dashboard's configured Auth issuer and origin.
    pub(crate) fn load() -> Result<Self, String> {
        let dev = development();
        let url = |name: &str| {
            env::var(name)
                .map_err(|_| Failure::configuration())
                .and_then(|value| identity::origin(value, dev))
                .map_err(|_| format!("Set {name} to the canonical HTTPS origin."))
        };
        Ok(Self {
            http: crate::ops::http::client()
                .map_err(|_| "The HTTP client could not be created.".to_owned())?
                .clone(),
            issuer: url("HOMELAB_DASHBOARD_AUTH_ISSUER")?,
            origin: url("HOMELAB_DASHBOARD_ORIGIN")?,
        })
    }

    /// Return the operator ID, requiring recent MFA when `fresh` is set.
    pub(crate) async fn verify(
        &self,
        token: &str,
        fresh: bool,
    ) -> Result<String, crate::Error> {
        let endpoint = Endpoint {
            http: &self.http,
            issuer: &self.issuer,
            origin: &self.origin,
        };
        principal(endpoint, token, fresh, false)
            .await
            .map_err(|e| crate::Error(e.status, e.message.into()))
    }
}

pub(super) async fn serve(pool: PgPool) -> Result<(), Box<dyn StdError>> {
    let development = development();
    let host: std::net::IpAddr = env::var("HOMELAB_DASHBOARD_HOST")
        .unwrap_or_else(|_| "127.0.0.1".into())
        .parse()?;
    let csp = HeaderValue::from_static(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' https: data:; connect-src 'self'; media-src 'self' blob:; frame-ancestors 'none'; form-action 'self'; base-uri 'none'; object-src 'none'",
    );
    let identity = Arc::new(Identity::load(development).map_err(|e| e.message)?);
    let assets = PathBuf::from(
        env::var("HOMELAB_DASHBOARD_WEB_DIST")
            .unwrap_or_else(|_| "apps/dashboard/dist/web".into()),
    )
    .canonicalize()?;
    if !assets.join(".homelab-browser-build").is_file() || !assets.join("assets").is_dir()
    {
        return Err("A dashboard browser-only build is required.".into());
    }
    let index = assets.join("index.html");
    std::fs::File::open(&index)?;
    let state = Arc::new(crate::App { pool: pool.clone() });
    let _private_receiver = crate::companion::serve_if_configured(pool.clone()).await?;
    let mut background = tokio::task::JoinSet::new();
    let unifi = crate::ops::unifi_hooks(pool.clone());
    let mail = agentmail::router(pool.clone())?;
    crate::mira::integrations::start_receivers(pool.clone(), &mut background)?;
    let files = files::router(state.clone(), identity.clone());
    let machines =
        crate::mcp::route("/mcp", state.clone(), Some(&identity.origin)).route_layer(
            middleware::from_fn_with_state(state.clone(), machine_identity),
        );
    let browsers = Router::new()
        .merge(crate::browser::router(pool.clone()))
        .merge(crate::terminal::router(pool.clone()))
        .merge(crate::mira::changes::router(pool.clone()))
        // Pages poll large JSON results every few seconds; gzip makes them about a tenth of the size.
        .merge(
            crate::mcp::route("/api/mcp", state, Some(&identity.origin))
                .layer(CompressionLayer::new()),
        )
        .route_layer(middleware::from_fn_with_state(
            identity.clone(),
            browser_identity,
        ));
    let app = Router::new()
        .route("/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/api", get(|| async { Failure::missing() }))
        .route("/api/{*path}", get(account).post(account))
        .route(
            "/health/live",
            get(|| async {
                Json(json!({"service":"dashboard","phase":"operations","status":"ok"}))
            }),
        )
        .route(
            "/health/ready",
            get(move || {
                let pool = pool.clone();
                async move {
                    sqlx::query("SELECT 1 FROM mira_tasks LIMIT 0")
                        .execute(&pool)
                        .await
                        .map_err(|_| Failure::unavailable())?;
                    Ok::<_, Failure>(Json(
                        json!({"service":"dashboard","phase":"operations","status":"ok"}),
                    ))
                }
            }),
        )
        .with_state(identity)
        .merge(machines)
        .merge(browsers)
        .merge(files)
        .merge(mail)
        .merge(unifi)
        .nest_service(
            "/assets",
            Router::new()
                .fallback_service(ServeDir::new(assets.join("assets")))
                .layer(SetResponseHeaderLayer::if_not_present(
                    header::CACHE_CONTROL,
                    hashed_asset_cache,
                ))
                .layer(CompressionLayer::new()),
        )
        .route_service("/app-icon.svg", ServeFile::new(assets.join("app-icon.svg")))
        .fallback(get(move |uri: Uri| {
            let index = index.clone();
            async move {
                if uri
                    .path()
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.contains('.'))
                {
                    Failure::missing().into_response()
                } else {
                    match tokio::fs::read(index).await {
                        Ok(html) => Html(html).into_response(),
                        Err(_) => Failure::unavailable().into_response(),
                    }
                }
            }
        }))
        .layer(middleware::from_fn_with_state(csp, secure))
        .layer(middleware::from_fn(crate::logging::request));
    let port: u16 = env::var("HOMELAB_RUST_PORT")
        .or_else(|_| env::var("HOMELAB_DASHBOARD_PORT"))
        .unwrap_or_else(|_| "3100".into())
        .parse()?;
    if port == 0 {
        return Err("Choose a dashboard port between 1 and 65535.".into());
    }
    let listener = tokio::net::TcpListener::bind((host, port)).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(crate::worker::shutdown())
        .await?;
    Ok(())
}
