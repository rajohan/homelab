use super::interaction::{
    Choice, Completion, CompletionBody, Consent, INTERACTION_ID_LIMIT, Reply,
};
use super::{client, error, found, permitted, records};
use crate::{
    config::Client,
    crypto,
    http::{Auth, Failure, length},
    sessions,
};
use axum::{
    Json,
    extract::{Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeSet, sync::Arc};
use url::Url;
use uuid::Uuid;

const MODEL: &str = "AuthorizationInteraction";
fn expired() -> Failure {
    Failure(
        410,
        "INTERACTION_EXPIRED",
        "This sign-in request has expired. Start a new sign-in to continue.",
    )
}
fn denied() -> Failure {
    Failure(
        403,
        "SIGN_IN_FAILED",
        "Sign-in could not be completed. Try again or use another account.",
    )
}

#[derive(Deserialize, Serialize)]
pub struct Request {
    client_id: String,
    redirect_uri: String,
    response_type: String,
    scope: String,
    state: Option<String>,
    nonce: Option<String>,
    code_challenge: String,
    code_challenge_method: String,
    prompt: Option<String>,
    max_age: Option<u32>,
    response_mode: Option<String>,
    request: Option<String>,
    request_uri: Option<String>,
}
#[derive(Deserialize, Serialize)]
struct Interaction {
    id: String,
    request: Request,
    require_new_session: Option<Uuid>,
    shown_to: Option<Uuid>,
    result: Option<ResultState>,
}
#[derive(Deserialize, Serialize)]
struct ResultState {
    account: Uuid,
    approved: bool,
    redirect: Url,
}
#[derive(Deserialize, Serialize, Clone)]
pub(super) struct Grant {
    #[serde(rename = "accountId")]
    pub account: Uuid,
    #[serde(rename = "clientId")]
    pub client: String,
    pub scope: String,
    #[serde(rename = "redirectUri", default)]
    pub redirect: String,
    pub nonce: Option<String>,
    #[serde(rename = "codeChallenge", default)]
    pub challenge: String,
    #[serde(rename = "codeChallengeMethod")]
    pub challenge_method: Option<String>,
    pub sid: Option<String>,
    #[serde(rename = "grantId")]
    pub grant: String,
    #[serde(flatten)]
    pub session_binding: crate::tokens::SessionBinding,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}

#[derive(Deserialize)]
pub struct Resume {
    id: String,
}

fn parameter(s: &Option<String>, max: usize) -> bool {
    s.as_deref().is_none_or(|v| {
        !v.is_empty() && v.len() <= max && !v.chars().any(char::is_control)
    })
}
fn callback(r: &Request, key: &str, value: &str) -> Result<Url, Failure> {
    let mut url = Url::parse(&r.redirect_uri).map_err(|_| Failure::invalid())?;
    url.query_pairs_mut().append_pair(key, value);
    if let Some(state) = &r.state {
        url.query_pairs_mut().append_pair("state", state);
    }
    Ok(url)
}
fn prompts(r: &Request) -> impl Iterator<Item = &str> {
    r.prompt.as_deref().unwrap_or("").split_ascii_whitespace()
}
fn valid(r: &Request, dashboard: bool) -> Option<&'static str> {
    if r.response_type != "code" {
        return Some("unsupported_response_type");
    }
    if r.code_challenge_method != "S256"
        || r.code_challenge.len() != 43
        || !r
            .code_challenge
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        || !parameter(&r.nonce, 512)
        || !parameter(&r.state, 2048)
        || r.request.is_some()
        || r.request_uri.is_some()
        || r.response_mode.as_deref().is_some_and(|m| m != "query")
    {
        return Some("invalid_request");
    }
    if r.scope.len() > 1024
        || !r.scope.split(' ').any(|s| s == "openid")
        || r.scope.split(' ').any(|s| {
            !(matches!(
                s,
                "openid" | "profile" | "email" | "groups" | "offline_access"
            ) || s == "account" && dashboard)
        })
    {
        return Some("invalid_scope");
    }
    if prompts(r).any(|v| !matches!(v, "login" | "none" | "consent" | "select_account"))
        || (prompts(r).any(|v| v == "none") && prompts(r).count() != 1)
    {
        return Some("invalid_request");
    }
    None
}
pub async fn begin(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
    Query(mut r): Query<Request>,
) -> Result<Response, Failure> {
    a.config.signing.as_ref().ok_or(Failure::unavailable())?;
    let Some(c) = client(&a.config, &r.client_id)
        .filter(|c| c.redirect_uris.contains(&r.redirect_uri))
    else {
        return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
    };
    if let Some(reason) = valid(&r, c.client_id == a.config.dashboard_client) {
        return Ok(found(&callback(&r, "error", reason)?));
    }
    if r.scope.split(' ').any(|s| s == "offline_access")
        && !prompts(&r).any(|x| x == "consent")
    {
        // OpenID Connect Core §11: omit offline access without explicit consent.
        r.scope = r
            .scope
            .split(' ')
            .filter(|scope| *scope != "offline_access")
            .collect::<Vec<_>>()
            .join(" ");
    }
    let mut tx = a.db.begin().await?;
    let current = match sessions::credential(&headers, &a.config) {
        Ok(credential @ sessions::Credential::Cookie(_)) => {
            match sessions::principal(&mut tx, &credential, &a.config, true).await {
                Ok(p) => Some(p),
                Err(e) if e.0 == 401 => None,
                Err(e) => return Err(e),
            }
        }
        _ => None,
    };
    let renew = current
        .as_ref()
        .filter(|p| {
            prompts(&r).any(|v| v == "login" || v == "select_account")
                || r.max_age.is_some_and(|age| {
                    age == 0
                        || (chrono::Utc::now() - p.password_at).num_seconds()
                            > i64::from(age)
                })
        })
        .map(|p| p.session);
    let silent = prompts(&r).any(|v| v == "none");
    let mut i = Interaction {
        id: crypto::token()?,
        request: r,
        require_new_session: renew,
        shown_to: None,
        result: None,
    };
    if let Some(p) = current
        .as_ref()
        .filter(|p| permitted(&a.config, p, c) && renew.is_none())
    {
        if !prompts(&i.request).any(|v| v == "consent")
            && remembered(&mut tx, p.user, c, &i.request.scope).await?
        {
            let target = authorize(&mut tx, &a, &i, p, c, false).await?;
            tx.commit().await?;
            return Ok(found(&target));
        }
        if silent {
            return Ok(found(&callback(&i.request, "error", "consent_required")?));
        }
        i.shown_to = Some(p.user);
    } else if silent {
        return Ok(found(&callback(&i.request, "error", "login_required")?));
    }
    let binding = crypto::token()?;
    records::insert(
        &mut tx,
        &a.config.encryption_key,
        MODEL,
        &binding,
        None,
        600,
        &i,
    )
    .await?;
    tx.commit().await?;
    let mut url = Url::parse(&format!("{}/sign-in", a.config.issuer))
        .map_err(|_| Failure::unavailable())?;
    url.query_pairs_mut()
        .append_pair("interaction", &i.id)
        .append_pair("client", &c.client_id);
    let mut response = found(&url);
    response.headers_mut().append(
        header::SET_COOKIE,
        a.config
            .cookie(true, &binding, 600)
            .parse()
            .map_err(|_| Failure::unavailable())?,
    );
    // A requested new sign-in keeps the current session until the new one is complete,
    // so leaving the sign-in page does not sign this browser out. `complete` refuses the
    // old session and revokes it once the new one is verified.
    Ok(response)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recipient<'a> {
    id: &'a str,
    name: &'a str,
    redirects: Vec<&'a String>,
    logout_redirects: Vec<&'a String>,
    backchannel: &'a Option<String>,
}
fn fingerprint(c: &Client) -> Result<String, Failure> {
    let mut redirects: Vec<_> = c.redirect_uris.iter().collect();
    redirects.sort_unstable();
    let mut logout_redirects: Vec<_> = c.post_logout_redirect_uris.iter().collect();
    logout_redirects.sort_unstable();
    Ok(crypto::digest(
        &serde_json::to_string(&Recipient {
            id: &c.client_id,
            name: &c.client_name,
            redirects,
            logout_redirects,
            backchannel: &c.backchannel_logout_uri,
        })
        .map_err(|_| Failure::unavailable())?,
    ))
}
async fn remembered(
    db: &mut PgConnection,
    u: Uuid,
    c: &Client,
    scope: &str,
) -> Result<bool, Failure> {
    let approved:Option<sqlx::types::Json<Vec<String>>>=sqlx::query_scalar("SELECT scopes FROM auth_oidc_approvals WHERE user_id=$1 AND client_id=$2 AND fingerprint=$3")
        .bind(u).bind(&c.client_id).bind(fingerprint(c)?).fetch_optional(db).await?;
    Ok(
        approved
            .is_some_and(|list| scope.split(' ').all(|s| list.iter().any(|v| v == s))),
    )
}

async fn authorize(
    db: &mut PgConnection,
    a: &Auth,
    i: &Interaction,
    p: &sessions::Principal,
    c: &Client,
    remember: bool,
) -> Result<Url, Failure> {
    let r = &i.request;
    if remember {
        let f = fingerprint(c)?;
        sqlx::query("INSERT INTO auth_oidc_approvals(user_id,client_id,client_name,fingerprint,scopes,approved_at)
            VALUES($1,$2,$3,$4,$5,now()) ON CONFLICT(user_id,client_id) DO UPDATE SET
            client_name=excluded.client_name,fingerprint=excluded.fingerprint,approved_at=now(),
            scopes=CASE WHEN auth_oidc_approvals.fingerprint=excluded.fingerprint THEN
                (SELECT jsonb_agg(DISTINCT s ORDER BY s) FROM jsonb_array_elements_text(auth_oidc_approvals.scopes || excluded.scopes) AS item(s))
                ELSE excluded.scopes END")
            .bind(p.user).bind(&c.client_id).bind(&c.client_name).bind(f)
            .bind(sqlx::types::Json(r.scope.split(' ').collect::<BTreeSet<_>>())).execute(&mut *db).await?;
        sessions::audit(db, p.user, "application_access_approved").await?;
    }
    let grant = Grant {
        account: p.user,
        client: c.client_id.clone(),
        scope: r.scope.clone(),
        redirect: r.redirect_uri.clone(),
        nonce: r.nonce.clone(),
        challenge: r.code_challenge.clone(),
        challenge_method: Some("S256".into()),
        sid: Some(crypto::token()?),
        grant: crypto::token()?,
        extra: Default::default(),
        session_binding: Default::default(),
    };
    let digest = crypto::digest(&grant.grant);
    let logout=c.backchannel_logout_uri.as_ref().map(|uri|crypto::seal(&a.config.encryption_key,&format!("logout:{digest}"),
        &json!({"clientId":c.client_id,"accountId":p.user,"sid":grant.sid,"uri":uri}))).transpose()?;
    sqlx::query("INSERT INTO auth_grant_sessions(grant_id,user_id,session_id,client_id,encrypted_logout) VALUES ($1,$2,$3,$4,$5)")
        .bind(digest).bind(p.user).bind(p.session).bind(&c.client_id).bind(logout).execute(&mut *db).await?;
    let code = crypto::token()?;
    records::insert(
        db,
        &a.config.encryption_key,
        "AuthorizationCode",
        &code,
        Some(&grant.grant),
        60,
        &grant,
    )
    .await?;
    callback(r, "code", &code)
}

pub(super) async fn complete(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
    input: Result<Json<CompletionBody>, JsonRejection>,
) -> Result<Response, Failure> {
    if headers.get("origin").and_then(|h| h.to_str().ok()) != Some(&a.config.issuer)
        || headers.contains_key(header::AUTHORIZATION)
    {
        return Err(denied());
    }
    sessions::require_same_site_fetch(&headers)?;
    sessions::require_csrf(&headers, &a.config)?;
    let body = match input {
        Ok(Json(body)) => body,
        Err(JsonRejection::JsonDataError(_)) => return Err(Failure::invalid()),
        Err(rejection) => return Ok(rejection.into_response()),
    };
    let decision = match body.action {
        Completion::Inspect(_) => None,
        Completion::Decide(decision) => {
            length(&decision.interaction_id, 1, INTERACTION_ID_LIMIT)?;
            Some(decision)
        }
    };
    let binding =
        super::cookie(&headers, a.config.cookie_name(true)).ok_or_else(expired)?;
    let mut tx = a.db.begin().await?;
    let p = sessions::principal(
        &mut tx,
        &sessions::credential(&headers, &a.config)?,
        &a.config,
        true,
    )
    .await?;
    let (mut i, used) = records::get::<Interaction>(
        &mut tx,
        &a.config.encryption_key,
        MODEL,
        binding,
        true,
    )
    .await?
    .ok_or_else(expired)?;
    if used {
        return Err(expired());
    }
    let c = client(&a.config, &i.request.client_id)
        .filter(|c| {
            permitted(&a.config, &p, c)
                && c.redirect_uris.contains(&i.request.redirect_uri)
        })
        .ok_or_else(denied)?;
    if let Some(previous) = i.require_new_session {
        if previous == p.session {
            // The application asked for a new sign-in. The sign-in page asks for the
            // password again; the current session stays valid until that succeeds.
            return Err(Failure(403, "LOGIN_REQUIRED", "Sign in again to continue."));
        }
        // The session this browser held before, and whatever that one was itself still
        // waiting to replace: a second change of account before a first method exists
        // must not lose the first.
        let key = &a.config.encryption_key;
        let mut replaced: Vec<Uuid> =
            crate::challenges::held(&mut tx, key, previous, crate::factor::REPLACES)
                .await?;
        replaced.push(previous);
        for previous in replaced {
            if p.enrolling() {
                // An account without a security method only gets to register one. The
                // earlier session stays until that is done, so an abandoned registration
                // costs nothing. The record lasts exactly as long as the new session.
                crate::challenges::hold(
                    &mut tx,
                    key,
                    p.user,
                    p.session,
                    crate::factor::REPLACES,
                    &previous,
                )
                .await?;
            } else {
                // `permitted` has confirmed the new session's second factor. Replace
                // the earlier session; other devices keep theirs.
                sessions::replace(&mut tx, p.user, previous).await?;
            }
        }
    }
    if let Some(d) = &decision
        && (d.interaction_id != i.id
            || d.account_id != p.user
            || i.shown_to != Some(p.user))
    {
        return Err(denied());
    }
    if let Some(result) = &i.result {
        if result.account != p.user {
            return Err(denied());
        }
        if decision.is_some_and(|d| (d.decision == Choice::Approve) != result.approved) {
            return Err(Failure(
                409,
                "CONSENT_CONFLICT",
                "This request already has a different decision.",
            ));
        }
    } else {
        let remembered = !prompts(&i.request).any(|v| v == "consent")
            && remembered(&mut tx, p.user, c, &i.request.scope).await?;
        if !remembered && decision.is_none() {
            i.shown_to = Some(p.user);
            records::replace(&mut tx, &a.config.encryption_key, MODEL, binding, &i)
                .await?;
            tx.commit().await?;
            let redirect =
                Url::parse(&i.request.redirect_uri).map_err(|_| Failure::invalid())?;
            let consent = Consent {
                interaction_id: &i.id,
                account_id: p.user,
                client_id: &c.client_id,
                client_name: &c.client_name,
                username: &p.username,
                redirect_origin: redirect.origin().ascii_serialization(),
                scopes: i.request.scope.split(' ').collect(),
            };
            return Ok(Json(Reply::Consent { consent }).into_response());
        }
        let approved = decision
            .as_ref()
            .is_none_or(|d| d.decision == Choice::Approve);
        let redirect = if approved {
            authorize(&mut tx, &a, &i, &p, c, decision.is_some()).await?
        } else {
            callback(&i.request, "error", "access_denied")?
        };
        i.result = Some(ResultState {
            account: p.user,
            approved,
            redirect,
        });
        records::replace(&mut tx, &a.config.encryption_key, MODEL, binding, &i).await?;
    }
    tx.commit().await?;
    Ok(Json(Reply::Redirect {
        redirect: format!("{}/authorize/resume?id={}", a.config.issuer, i.id),
    })
    .into_response())
}
pub async fn resume(
    State(a): State<Arc<Auth>>,
    headers: HeaderMap,
    Query(input): Query<Resume>,
) -> Result<Response, Failure> {
    let binding =
        super::cookie(&headers, a.config.cookie_name(true)).ok_or_else(expired)?;
    let mut tx = a.db.begin().await?;
    let p = sessions::principal(
        &mut tx,
        &sessions::credential(&headers, &a.config)?,
        &a.config,
        true,
    )
    .await?;
    let (i, used) = records::get::<Interaction>(
        &mut tx,
        &a.config.encryption_key,
        MODEL,
        binding,
        true,
    )
    .await?
    .ok_or_else(expired)?;
    let c = client(&a.config, &i.request.client_id).ok_or_else(denied)?;
    let result = i
        .result
        .filter(|r| {
            r.account == p.user
                && i.id == input.id
                && !used
                && permitted(&a.config, &p, c)
                && c.redirect_uris.contains(&i.request.redirect_uri)
        })
        .ok_or_else(expired)?;
    records::consume(&mut tx, MODEL, binding).await?;
    tx.commit().await?;
    let mut response = found(&result.redirect);
    response.headers_mut().append(
        header::SET_COOKIE,
        a.config
            .cookie(true, "", 0)
            .parse()
            .map_err(|_| Failure::unavailable())?,
    );
    Ok(response)
}
