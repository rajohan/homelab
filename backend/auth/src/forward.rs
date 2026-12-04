use crate::{
    challenges,
    config::Configuration,
    crypto,
    http::{Auth, Failure},
    sessions::{self, Principal},
};
use axum::{
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use percent_encoding::percent_decode_str;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

const NONCE: &str = "__Host-homelab_sso_nonce";
const SESSION: &str = "__Host-homelab_sso";
const CALLBACK: &str = "/.homelab/sso/callback";
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Bypass,
    TwoFactor,
    Deny,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    routes: Vec<RouteConfig>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RouteConfig {
    origin: String,
    #[serde(default)]
    public_paths: Vec<String>,
    #[serde(default)]
    public_prefixes: Vec<String>,
    #[serde(default)]
    resource_rules: Vec<RuleConfig>,
    #[serde(default = "admins")]
    groups: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleConfig {
    policy: Mode,
    resources: Vec<String>,
    groups: Option<Vec<String>>,
}
fn admins() -> Vec<String> {
    vec!["admins".into()]
}
pub struct Policy(HashMap<String, Route>);
struct Route {
    groups: Vec<String>,
    rules: Vec<Rule>,
    public: Vec<String>,
    prefixes: Vec<String>,
}
struct Rule {
    mode: Mode,
    patterns: Vec<Regex>,
    groups: Vec<String>,
}
impl Policy {
    pub fn load(path: Option<PathBuf>) -> Result<Self, Box<dyn std::error::Error>> {
        let mut routes = HashMap::new();
        if let Some(path) = path {
            if std::fs::metadata(&path)?.len() > 262144 {
                return Err("Identity access policy exceeds 256 KiB".into());
            }
            let text = std::fs::read_to_string(path)?;
            let policy: Source = serde_saphyr::from_str(&text)
                .map_err(|_| "Invalid identity access policy")?;
            for source in policy.routes {
                let origin = Url::parse(&source.origin)?;
                if origin.scheme() != "https"
                    || origin.path() != "/"
                    || origin.fragment().is_some()
                    || origin.query().is_some()
                    || !origin.username().is_empty()
                    || origin.password().is_some()
                    || source.resource_rules.len() > 64
                    || source
                        .public_paths
                        .iter()
                        .chain(&source.public_prefixes)
                        .any(|p| !p.starts_with('/') || p.starts_with("//"))
                    || source
                        .public_prefixes
                        .iter()
                        .any(|p| p.len() < 2 || !p.ends_with('/'))
                {
                    return Err("Invalid identity access route".into());
                }
                let mut rules = Vec::new();
                for r in source.resource_rules {
                    if r.resources.is_empty() || r.resources.len() > 32 {
                        return Err("Invalid identity resource expressions".into());
                    }
                    let mut patterns = Vec::new();
                    for pattern in r.resources {
                        if pattern.len() > 1024
                            || !(pattern.starts_with("^/")
                                || pattern.starts_with("(?i)^/"))
                            || pattern.contains(['\r', '\n'])
                        {
                            return Err("Invalid identity resource expression".into());
                        }
                        let regex = Regex::new(&pattern)
                            .map_err(|_| "Invalid identity resource expression")?;
                        if r.policy == Mode::Bypass && regex.is_match("/") {
                            return Err("Ambiguous root bypass in access policy".into());
                        }
                        patterns.push(regex);
                    }
                    rules.push(Rule {
                        mode: r.policy,
                        patterns,
                        groups: r.groups.unwrap_or_else(|| source.groups.clone()),
                    });
                }
                let key = origin.origin().ascii_serialization();
                if routes
                    .insert(
                        key,
                        Route {
                            groups: source.groups,
                            rules,
                            public: source.public_paths,
                            prefixes: source.public_prefixes,
                        },
                    )
                    .is_some()
                {
                    return Err("Duplicate identity route origin".into());
                }
            }
        }
        Ok(Self(routes))
    }
    fn target(&self, raw: &str) -> Result<(Url, &Route), Failure> {
        if raw.len() > 12288 {
            return Err(denied());
        }
        let url = Url::parse(raw).map_err(|_| denied())?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(denied());
        }
        let route = self
            .0
            .get(&url.origin().ascii_serialization())
            .ok_or_else(denied)?;
        Ok((url, route))
    }
}
impl Route {
    fn access(&self, raw: &str) -> (Mode, &[String]) {
        if raw.len() > 8192 {
            return (Mode::Deny, &[]);
        }
        for (i, b) in raw.as_bytes().iter().enumerate() {
            if *b == b'%' {
                let Some(hex) = raw.as_bytes().get(i + 1..i + 3) else {
                    return (Mode::Deny, &[]);
                };
                if !hex.iter().all(u8::is_ascii_hexdigit)
                    || [b"00", b"25", b"2f", b"5c"]
                        .iter()
                        .any(|bad| hex.eq_ignore_ascii_case(*bad))
                {
                    return (Mode::Deny, &[]);
                }
            }
        }
        let Ok(path) = percent_decode_str(raw).decode_utf8() else {
            return (Mode::Deny, &[]);
        };
        if path.chars().any(|c| c.is_ascii_control() || c == '\\') {
            return (Mode::Deny, &[]);
        }
        for rule in &self.rules {
            if rule.patterns.iter().any(|r| r.is_match(&path)) {
                return (rule.mode, &rule.groups);
            }
        }
        if self.public.iter().any(|p| p == path.as_ref())
            || self.prefixes.iter().any(|p| path.starts_with(p))
        {
            return (Mode::Bypass, &[]);
        }
        (Mode::TwoFactor, &self.groups)
    }
}

fn denied() -> Failure {
    Failure(403, "INVALID_TARGET", "SSO target is not allowed.")
}
#[derive(Serialize, Deserialize)]
struct Ticket {
    target: String,
    nonce: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resource {
    session_id: Uuid,
    expires_at: i64,
}
fn opaque(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub async fn ticket(
    db: &mut PgConnection,
    cfg: &Configuration,
    p: &Principal,
    raw: &str,
    nonce: String,
) -> Result<String, Failure> {
    let (target, _) = cfg.routes.target(raw)?;
    if !opaque(&nonce) {
        return Err(Failure::invalid());
    }
    p.require_authenticated()?;
    if p.mfa_at.is_none() {
        return Err(Failure(
            403,
            "MFA_ENROLLMENT_REQUIRED",
            "Register and verify a security method first.",
        ));
    }
    let origin = target.origin().ascii_serialization();
    let token = challenges::issue(
        db,
        &cfg.encryption_key,
        p.user,
        Some(p.session),
        "forward-auth",
        60,
        &Ticket {
            target: target.to_string(),
            nonce,
        },
    )
    .await?;
    Ok(format!("{origin}{CALLBACK}?ticket={token}"))
}
fn cookie<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == name)
        .map(|(_, v)| v);
    let v = values.next()?;
    (values.next().is_none() && v.len() < 4096).then_some(v)
}
fn set_cookie(
    r: &mut Response,
    name: &str,
    value: &str,
    age: i64,
) -> Result<(), Failure> {
    let v =
        format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age}");
    r.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&v).map_err(|_| Failure::unavailable())?,
    );
    Ok(())
}
fn redirect(status: StatusCode, url: &str) -> Response {
    (status, [(header::LOCATION, url)]).into_response()
}
async fn redeem(
    a: &Auth,
    target: &Url,
    token: &str,
    nonce: &str,
) -> Result<Response, Failure> {
    if !opaque(token) || !opaque(nonce) {
        return Err(Failure::proof());
    }
    let mut tx = a.db.begin().await?;
    let owner:Option<(Uuid,Uuid)>=sqlx::query_as("SELECT c.user_id,c.session_id FROM auth_challenges c JOIN auth_users u ON u.id=c.user_id
        WHERE digest=$1 AND purpose='forward-auth' AND expires_at>now() AND c.session_id IS NOT NULL FOR UPDATE OF u")
        .bind(crypto::digest(token)).fetch_optional(&mut *tx).await?;
    let (user, id) = owner.ok_or_else(Failure::proof)?;
    let data: Ticket = challenges::take(
        &mut tx,
        &a.config.encryption_key,
        user,
        Some(id),
        "forward-auth",
        token,
    )
    .await?;
    let (destination, _) = a.config.routes.target(&data.target)?;
    let p = sessions::by_id(&mut tx, id, &a.config).await?;
    if destination.origin() != target.origin()
        || !bool::from(data.nonce.as_bytes().ct_eq(nonce.as_bytes()))
        || p.user != user
        || p.mfa_at.is_none()
    {
        return Err(denied());
    }
    let value = crypto::seal(
        &a.config.encryption_key,
        &format!("resource:{}", target.origin().ascii_serialization()),
        &Resource {
            session_id: id,
            expires_at: p.expires_at.timestamp_millis(),
        },
    )?;
    let mut response = redirect(StatusCode::SEE_OTHER, destination.as_str());
    set_cookie(
        &mut response,
        SESSION,
        &value,
        (p.expires_at - Utc::now()).num_seconds().max(0),
    )?;
    set_cookie(&mut response, NONCE, "", 0)?;
    tx.commit().await?;
    Ok(response)
}
pub async fn authorize(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
) -> Result<Response, Failure> {
    let value = |k: &str| h.get(k).and_then(|s| s.to_str().ok());
    if !value("x-homelab-proxy-key")
        .is_some_and(|v| bool::from(v.as_bytes().ct_eq(a.config.proxy_key.as_bytes())))
    {
        return Err(Failure(403, "FORBIDDEN", "Untrusted proxy"));
    }
    let host = value("x-forwarded-host").ok_or_else(denied)?;
    let raw = value("x-forwarded-uri").ok_or_else(denied)?;
    if value("x-forwarded-proto") != Some("https")
        || host.is_empty()
        || host
            .chars()
            .any(|c| c.is_whitespace() || "\\/?#@".contains(c))
        || !raw.starts_with('/')
        || raw.starts_with("//")
        || raw.contains(['\\', '\r', '\n'])
    {
        return Err(denied());
    }
    let (target, route) = a.config.routes.target(&format!("https://{host}{raw}"))?;
    let origin = target.origin().ascii_serialization();
    if target.path() == CALLBACK {
        if let (Some((_, ticket)), Some(nonce)) = (
            target.query_pairs().find(|(k, _)| k == "ticket"),
            cookie(&h, NONCE),
        ) {
            match redeem(&a, &target, &ticket, nonce).await {
                Ok(r) => return Ok(r),
                Err(e) if matches!(e.0, 400 | 401 | 403) => (),
                Err(e) => return Err(e),
            }
        }
        let mut r = redirect(StatusCode::SEE_OTHER, &format!("{origin}/"));
        set_cookie(&mut r, NONCE, "", 0)?;
        return Ok(r);
    }
    let (mode, groups) = route.access(target.path());
    match mode {
        Mode::Deny => return Err(denied()),
        Mode::Bypass => return Ok(StatusCode::OK.into_response()),
        Mode::TwoFactor => (),
    }
    let purpose = format!("resource:{origin}");
    if let Some(value) = cookie(&h, SESSION)
        && let Ok(resource) =
            crypto::open::<Resource>(&a.config.encryption_key, &purpose, value)
        && resource.expires_at > Utc::now().timestamp_millis()
    {
        let mut db = a.db.acquire().await?;
        match sessions::by_id(&mut db, resource.session_id, &a.config).await {
            Ok(p) => {
                p.require_authenticated()?;
                if p.mfa_at.is_none() || !groups.iter().any(|g| p.groups.contains(g)) {
                    return Err(denied());
                }
                if value_matches_origin(&h, &origin) {
                    sqlx::query("UPDATE auth_sessions SET last_seen_at=now() WHERE id=$1 AND last_seen_at<=now()-interval '1 minute'")
                        .bind(p.session).execute(&mut *db).await?;
                }
                let mut r = StatusCode::OK.into_response();
                for (k, v) in [
                    ("remote-user", p.username.clone()),
                    ("remote-name", p.username),
                    ("remote-email", p.email),
                    ("remote-groups", p.groups.join(",")),
                ] {
                    r.headers_mut().insert(
                        k,
                        HeaderValue::from_str(&v).map_err(|_| Failure::unavailable())?,
                    );
                }
                return Ok(r);
            }
            Err(e) if e.0 == 401 => (),
            Err(e) => return Err(e),
        }
    }
    let nonce = crypto::token()?;
    let mut url = Url::parse(&format!("{}/sso", a.config.issuer))
        .map_err(|_| Failure::unavailable())?;
    url.query_pairs_mut()
        .append_pair("target", target.as_str())
        .append_pair("nonce", &nonce);
    let mut r = redirect(StatusCode::FOUND, url.as_str());
    set_cookie(&mut r, NONCE, &nonce, 600)?;
    Ok(r)
}
fn value_matches_origin(h: &HeaderMap, origin: &str) -> bool {
    let o = h.get("origin");
    let s = h.get("sec-fetch-site");
    (o.is_some() || s.is_some())
        && o.is_none_or(|v| v == origin)
        && s.is_none_or(|v| v == "same-origin")
}
