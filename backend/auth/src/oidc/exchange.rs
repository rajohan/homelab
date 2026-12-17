use super::{authorization::Grant, client, error, permitted, records};
use crate::{
    config::{Client, ClientAuth, Configuration},
    crypto,
    http::{Auth, Failure},
    sessions::{self, Credential, Principal},
    tokens,
};
use axum::{
    Form, Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use openidconnect::{PkceCodeChallenge, PkceCodeVerifier};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;
use subtle::ConstantTimeEq;

#[derive(Deserialize)]
pub struct FormData {
    grant_type: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    scope: Option<String>,
    token: Option<String>,
}
fn decode_component(raw: &str) -> Option<String> {
    // Percent decoding for the two form-encoded components of an HTTP Basic client credential.
    let encoded = format!("v={}", raw.replace('&', "%26"));
    url::form_urlencoded::parse(encoded.as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
}
fn registered<'a>(
    cfg: &'a Configuration,
    headers: &HeaderMap,
    form: &FormData,
) -> Option<&'a Client> {
    let supplied = headers.get_all(header::AUTHORIZATION);
    if supplied.iter().count() > 1 {
        return None;
    }
    let (id, secret, method) = if let Some(header) = supplied.iter().next() {
        if form.client_secret.is_some() {
            return None;
        }
        let (scheme, value) = header.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("Basic") {
            return None;
        }
        let raw = String::from_utf8(STANDARD.decode(value).ok()?).ok()?;
        let (id, secret) = raw.split_once(':')?;
        let id = decode_component(id)?;
        if form.client_id.as_deref().is_some_and(|v| v != id) {
            return None;
        }
        (id, decode_component(secret)?, ClientAuth::ClientSecretBasic)
    } else {
        (
            form.client_id.clone()?,
            form.client_secret.clone()?,
            ClientAuth::ClientSecretPost,
        )
    };
    client(cfg, &id).filter(|c| {
        c.token_endpoint_auth_method == method
            && bool::from(
                crypto::digest(&c.client_secret)
                    .as_bytes()
                    .ct_eq(crypto::digest(&secret).as_bytes()),
            )
    })
}
fn bad_client() -> Response {
    let mut res = error(StatusCode::UNAUTHORIZED, "invalid_client");
    res.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        header::HeaderValue::from_static("Basic realm=\"Homelab Auth\""),
    );
    res
}
fn invalid_grant() -> Response {
    error(StatusCode::BAD_REQUEST, "invalid_grant")
}
async fn grant_principal(
    db: &mut PgConnection,
    cfg: &Configuration,
    c: &Client,
    grant: &Grant,
) -> Result<Option<Principal>, Failure> {
    if c.client_id != grant.client
        || [
            "jkt",
            "dpopJkt",
            "x5t#S256",
            "attestationJkt",
            "resource",
            "rar",
        ]
        .iter()
        .any(|name| grant.extra.get(*name).is_some_and(|v| !v.is_null()))
    {
        return Ok(None);
    }
    let session:Option<uuid::Uuid>=sqlx::query_scalar("SELECT session_id FROM auth_grant_sessions WHERE grant_id=$1 AND user_id=$2 AND client_id=$3")
        .bind(crypto::digest(&grant.grant)).bind(grant.account).bind(&c.client_id).fetch_optional(&mut *db).await?;
    let Some(session) = session else {
        return Ok(None);
    };
    if !grant
        .session_binding
        .valid(db, cfg, grant.account, &grant.client, &grant.grant)
        .await?
    {
        return Ok(None);
    }
    match sessions::by_id(db, session, cfg).await {
        Ok(p) if p.user == grant.account && permitted(cfg, &p, c) => Ok(Some(p)),
        Ok(_) => Ok(None),
        Err(e) if e.0 == 401 => Ok(None),
        Err(e) => Err(e),
    }
}
async fn issue(
    db: &mut PgConnection,
    cfg: &Configuration,
    p: &Principal,
    g: &mut Grant,
) -> Result<Value, Failure> {
    let sid = match &g.sid {
        Some(sid) => sid.clone(),
        None => {
            let sid = crypto::token()?;
            g.sid = Some(sid.clone());
            sid
        }
    };
    match records::get::<super::logout::Binding>(
        db,
        &cfg.encryption_key,
        "LogoutBinding",
        &sid,
        false,
    )
    .await?
    {
        Some((b, false))
            if b.account == p.user && b.session == p.session && b.client == g.client => {}
        Some(_) => return Err(Failure::proof()),
        None => {
            records::insert(
                db,
                &cfg.encryption_key,
                "LogoutBinding",
                &sid,
                Some(&g.grant),
                cfg.policy.remembered_maximum,
                &super::logout::Binding {
                    account: p.user,
                    session: p.session,
                    client: g.client.clone(),
                },
            )
            .await?;
        }
    }
    let access = crypto::token()?;
    let ttl = if g.client == cfg.dashboard_client {
        cfg.policy.remembered_maximum
    } else {
        600
    };
    let now = Utc::now().timestamp();
    let mut record = json!({"kind":"AccessToken","jti":access,"iat":now,"exp":now+i64::from(ttl),"scope":g.scope,
        "accountId":g.account,"clientId":g.client,"grantId":g.grant});
    if let (Some(record), Value::Object(fields)) =
        (record.as_object_mut(), json!(g.session_binding))
    {
        record.extend(fields);
    }
    records::insert(
        db,
        &cfg.encryption_key,
        "AccessToken",
        &access,
        Some(&g.grant),
        ttl,
        &record,
    )
    .await?;
    let id = cfg.signing.as_ref().ok_or(Failure::unavailable())?.sign(
        cfg,
        p,
        &g.client,
        &sid,
        g.nonce.clone(),
        &access,
    )?;
    let mut response = json!({"access_token":access,"expires_in":ttl,"scope":g.scope,"token_type":"Bearer","id_token":id});
    if g.scope.split(' ').any(|v| v == "offline_access") {
        let refresh = crypto::token()?;
        records::insert(
            db,
            &cfg.encryption_key,
            "RefreshToken",
            &refresh,
            Some(&g.grant),
            cfg.policy.remembered_maximum,
            g,
        )
        .await?;
        response["refresh_token"] = json!(refresh);
    }
    Ok(response)
}
pub async fn token(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Form(form): Form<FormData>,
) -> Result<Response, Failure> {
    let Some(c) = registered(&a.config, &h, &form) else {
        return Ok(bad_client());
    };
    let (model, id) = match form.grant_type.as_deref() {
        Some("authorization_code") => ("AuthorizationCode", form.code.as_deref()),
        Some("refresh_token") => ("RefreshToken", form.refresh_token.as_deref()),
        _ => return Ok(error(StatusCode::BAD_REQUEST, "unsupported_grant_type")),
    };
    let Some(id) = id.filter(|id| !id.is_empty() && id.len() <= 512) else {
        return Ok(invalid_grant());
    };
    let mut tx = a.db.begin().await?;
    let Some((hint, _)) =
        records::get::<Grant>(&mut tx, &a.config.encryption_key, model, id, false)
            .await?
    else {
        return Ok(invalid_grant());
    };
    if hint.client != c.client_id {
        return Ok(invalid_grant());
    }
    // Match revocation's owner-first lock order before atomically consuming or rotating credentials.
    sqlx::query("SELECT id FROM auth_users WHERE id=$1 FOR UPDATE")
        .bind(hint.account)
        .fetch_optional(&mut *tx)
        .await?;
    let Some((mut grant, used)) =
        records::get::<Grant>(&mut tx, &a.config.encryption_key, model, id, true).await?
    else {
        return Ok(invalid_grant());
    };
    let Some(p) = grant_principal(&mut tx, &a.config, c, &grant).await? else {
        return Ok(invalid_grant());
    };
    if model == "AuthorizationCode" {
        let Some(verifier) = form.code_verifier.as_deref().filter(|v| {
            (43..=128).contains(&v.len())
                && v.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
                })
        }) else {
            return Ok(invalid_grant());
        };
        let challenge = PkceCodeChallenge::from_code_verifier_sha256(
            &PkceCodeVerifier::new(verifier.into()),
        );
        if grant.challenge_method.as_deref() != Some("S256")
            || form.redirect_uri.as_deref() != Some(&grant.redirect)
            || !c.redirect_uris.contains(&grant.redirect)
            || !bool::from(
                challenge
                    .as_str()
                    .as_bytes()
                    .ct_eq(grant.challenge.as_bytes()),
            )
        {
            return Ok(invalid_grant());
        }
    } else if let Some(scope) = &form.scope {
        if !scope.split(' ').any(|v| v == "openid")
            || !scope
                .split(' ')
                .all(|s| grant.scope.split(' ').any(|v| v == s))
        {
            return Ok(error(StatusCode::BAD_REQUEST, "invalid_scope"));
        }
        grant.scope = scope.clone();
    }
    if used {
        sessions::revoke_grants(&mut tx, &[crypto::digest(&grant.grant)]).await?;
        tx.commit().await?;
        return Ok(invalid_grant());
    }
    records::consume(&mut tx, model, id).await?;
    let response = issue(&mut tx, &a.config, &p, &mut grant).await?;
    tx.commit().await?;
    Ok(Json(response).into_response())
}

async fn access(
    db: &mut PgConnection,
    cfg: &Configuration,
    token: &str,
) -> Result<Option<(tokens::Access, Principal)>, Failure> {
    let res = async {
        let (token, digest) = tokens::access(db, cfg, token).await?;
        let p = sessions::principal(db, &Credential::Cookie(digest), cfg, false).await?;
        let c = client(cfg, &token.client_id).ok_or_else(Failure::unauthorized)?;
        if !permitted(cfg, &p, c) {
            return Err(Failure::unauthorized());
        }
        Ok((token, p))
    }
    .await;
    match res {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.0 == 401 || e.0 == 403 => Ok(None),
        Err(e) => Err(e),
    }
}
pub async fn userinfo(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
) -> Result<Response, Failure> {
    userinfo_response(&a, h, None).await
}

pub async fn post_userinfo(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    raw: axum::body::Bytes,
) -> Result<Response, Failure> {
    let submitted = if raw.is_empty() {
        None
    } else {
        if h.get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            != Some("application/x-www-form-urlencoded")
        {
            return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
        }
        let mut tokens =
            url::form_urlencoded::parse(&raw).filter(|(name, _)| name == "access_token");
        let token = tokens.next().map(|(_, value)| value.into_owned());
        if tokens.next().is_some() {
            return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
        }
        token
    };
    userinfo_response(&a, h, submitted).await
}

async fn userinfo_response(
    a: &Auth,
    h: HeaderMap,
    submitted: Option<String>,
) -> Result<Response, Failure> {
    if submitted.is_some() && h.contains_key(header::AUTHORIZATION) {
        return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
    }
    let bearer = submitted.or_else(|| match sessions::credential(&h, &a.config) {
        Ok(Credential::Bearer(value)) => Some(value),
        _ => None,
    });
    let mut db = a.db.acquire().await?;
    if let Some(value) = bearer.filter(|s| !s.is_empty() && s.len() <= 4096)
        && let Some((token, p)) = access(&mut db, &a.config, &value).await?
    {
        let mut claims = json!({"sub":p.user});
        for scope in token.scope.split(' ') {
            match scope {
                "profile" => {
                    claims["preferred_username"] = json!(p.username);
                    claims["name"] = json!(p.username);
                }
                "email" => {
                    claims["email"] = json!(p.email);
                    claims["email_verified"] = json!(p.email_verified);
                }
                "groups" => {
                    claims["groups"] = json!(p.groups);
                }
                _ => (),
            }
        }
        return Ok(Json(claims).into_response());
    }
    let mut res = error(StatusCode::UNAUTHORIZED, "invalid_token");
    res.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        header::HeaderValue::from_static("Bearer error=\"invalid_token\""),
    );
    Ok(res)
}
pub async fn introspect(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Form(form): Form<FormData>,
) -> Result<Response, Failure> {
    let Some(c) = registered(&a.config, &h, &form) else {
        return Ok(bad_client());
    };
    let Some(token) = form.token.as_deref() else {
        return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
    };
    let mut db = a.db.acquire().await?;
    if let Some((at, p)) = access(&mut db, &a.config, token).await?
        && at.client_id == c.client_id
    {
        return Ok(Json(json!({"active":true,"client_id":at.client_id,"sub":p.user,"scope":at.scope,"iat":at.iat,"exp":at.exp,"token_type":"Bearer","iss":a.config.issuer})).into_response());
    }
    if let Some((g, false)) = records::get::<Grant>(
        &mut db,
        &a.config.encryption_key,
        "RefreshToken",
        token,
        false,
    )
    .await?
        && grant_principal(&mut db, &a.config, c, &g).await?.is_some()
    {
        return Ok(Json(json!({"active":true,"client_id":g.client,"sub":g.account,"scope":g.scope,"token_type":"refresh_token","iss":a.config.issuer})).into_response());
    }
    Ok(Json(json!({"active":false})).into_response())
}
pub async fn revoke(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Form(form): Form<FormData>,
) -> Result<Response, Failure> {
    let Some(c) = registered(&a.config, &h, &form) else {
        return Ok(bad_client());
    };
    let Some(token) = form.token.as_deref() else {
        return Ok(error(StatusCode::BAD_REQUEST, "invalid_request"));
    };
    let mut tx = a.db.begin().await?;
    let owner:Option<(uuid::Uuid,String)>=sqlx::query_as("SELECT g.user_id,g.grant_id FROM auth_grant_sessions g
        JOIN auth_oidc_records r ON r.grant_id=g.grant_id JOIN auth_users u ON u.id=g.user_id
        WHERE g.client_id=$1 AND r.digest=ANY($2) AND r.expires_at>now() FOR UPDATE OF u")
        .bind(&c.client_id).bind([crypto::digest(&format!("AccessToken:{token}")),crypto::digest(&format!("RefreshToken:{token}"))])
        .fetch_optional(&mut *tx).await?;
    if let Some((_, id)) = owner {
        sessions::revoke_grants(&mut tx, &[id]).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::OK.into_response())
}
