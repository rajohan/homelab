use super::{client, records};
use crate::{
    challenges, crypto,
    http::{Auth, Failure},
    sessions,
};
use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use url::Url;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presentation {
    confirm: String,
    finishing: String,
    complete: String,
    style_hash: String,
    script_hash: String,
}
impl Presentation {
    pub fn load(dir: &Path) -> Result<Self, Failure> {
        let data =
            std::fs::read(dir.join("logout.json")).map_err(|_| Failure::unavailable())?;
        serde_json::from_slice(&data).map_err(|_| Failure::unavailable())
    }
    fn render(
        &self,
        page: &str,
        proof: Option<&str>,
        destination: Option<&Url>,
    ) -> Result<Response, Failure> {
        let form=proof.map(|proof|format!("<form id=\"op.logoutForm\" method=\"post\" action=\"/session/end/confirm\"><input type=\"hidden\" name=\"xsrf\" value=\"{proof}\"></form>")).unwrap_or_default();
        let (doc, script) = match page {
            "finishing" => (&self.finishing, format!("'sha256-{}'", self.script_hash)),
            "confirm" => (&self.confirm, "'none'".into()),
            _ => (&self.complete, "'none'".into()),
        };
        let target = destination
            .map(|u| format!(" {}", u.origin().ascii_serialization()))
            .unwrap_or_default();
        let policy = format!(
            "default-src 'none'; script-src {script}; style-src 'sha256-{}'; img-src data:; form-action 'self'{target}; frame-ancestors 'none'; base-uri 'none'",
            self.style_hash
        );
        let mut response = Html(doc.replace("<!--FORM-->", &form)).into_response();
        // A no-referrer HTML form can send Origin: null. Submit the proof with
        // the issuer's origin while keeping the hint and state out of Referer.
        response.headers_mut().insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin"),
        );
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&policy).map_err(|_| Failure::unavailable())?,
        );
        Ok(response)
    }
}
#[derive(Serialize, Deserialize)]
pub(super) struct Binding {
    pub account: Uuid,
    pub session: Uuid,
    pub client: String,
}
#[derive(Default, Deserialize)]
pub struct Initiation {
    id_token_hint: Option<String>,
    client_id: Option<String>,
    post_logout_redirect_uri: Option<String>,
    state: Option<String>,
}
#[derive(Deserialize)]
pub struct Confirm {
    xsrf: String,
    logout: String,
}
#[derive(Serialize, Deserialize)]
struct Choice {
    destination: Option<String>,
    client: Option<String>,
    state: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Delivery {
    client_id: String,
    account_id: Uuid,
    sid: String,
    uri: String,
}
impl Choice {
    fn destination(&self, a: &Auth) -> Result<Option<Url>, Failure> {
        let Some(raw) = self.destination.as_ref() else {
            return Ok(None);
        };
        let id = self.client.as_deref().ok_or(Failure::invalid())?;
        if !client(&a.config, id)
            .is_some_and(|c| c.post_logout_redirect_uris.contains(raw))
        {
            return Err(Failure::invalid());
        }
        let mut destination = Url::parse(raw).map_err(|_| Failure::invalid())?;
        if let Some(state) = &self.state {
            destination.query_pairs_mut().append_pair("state", state);
        }
        Ok(Some(destination))
    }
}
pub async fn get(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Query(q): Query<Initiation>,
) -> Result<Response, Failure> {
    begin(&a, h, q).await
}
pub async fn post(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Form(q): Form<Initiation>,
) -> Result<Response, Failure> {
    begin(&a, h, q).await
}
async fn begin(a: &Auth, h: HeaderMap, q: Initiation) -> Result<Response, Failure> {
    let view = a.logout.as_ref().ok_or(Failure::unavailable())?;
    if q.state.as_deref().is_some_and(|s| s.len() > 2048) {
        return Err(Failure::invalid());
    }
    let mut choice = Choice {
        destination: q.post_logout_redirect_uri,
        client: q.client_id,
        state: q.state,
    };
    let mut hint = None;
    if let Some(raw) = q.id_token_hint.as_deref() {
        if raw.len() > 8192 {
            return Err(Failure::invalid());
        }
        let data = a
            .config
            .signing
            .as_ref()
            .ok_or(Failure::unavailable())?
            .verify_hint(raw)?;
        let aud = match &data["aud"] {
            Value::String(id) => Some(id.as_str()),
            Value::Array(v) if v.len() == 1 => v[0].as_str(),
            _ => None,
        }
        .ok_or(Failure::invalid())?;
        if data["iss"] != a.config.issuer
            || data["iat"]
                .as_i64()
                .is_none_or(|t| t > Utc::now().timestamp() + 60)
            || choice.client.as_deref().is_some_and(|c| c != aud)
            || client(&a.config, aud).is_none()
        {
            return Err(Failure::invalid());
        }
        choice.client = Some(aud.to_owned());
        hint = Some(data);
    }
    let destination = choice.destination(a)?;
    let mut tx = a.db.begin().await?;
    let p = match sessions::credential(&h, &a.config) {
        Ok(cookie @ sessions::Credential::Cookie(_)) => {
            match sessions::principal(&mut tx, &cookie, &a.config, true).await {
                Ok(p) if p.authenticated() => Some(p),
                Ok(_) => None,
                Err(e) if e.0 == 401 => None,
                Err(e) => return Err(e),
            }
        }
        _ => None,
    };
    let Some(p) = p else {
        return view.render("complete", None, None);
    };
    let automatic = if let Some(sid) = hint
        .as_ref()
        .and_then(|v| v.get("sid"))
        .and_then(|v| v.as_str())
    {
        records::get::<Binding>(
            &mut tx,
            &a.config.encryption_key,
            "LogoutBinding",
            sid,
            false,
        )
        .await?
        .is_some_and(|(g, used)| {
            !used
                && g.session == p.session
                && g.account == p.user
                && hint
                    .as_ref()
                    .is_some_and(|h| h["sub"] == p.user.to_string())
                && choice.client.as_deref() == Some(&g.client)
        })
    } else {
        false
    };
    sessions::rate_in(&mut tx, &format!("oidc-logout:{}", p.user), 30, 60).await?;
    let proof = challenges::issue(
        &mut tx,
        &a.config.encryption_key,
        p.user,
        Some(p.session),
        "oidc-logout",
        300,
        &choice,
    )
    .await?;
    tx.commit().await?;
    view.render(
        if automatic { "finishing" } else { "confirm" },
        Some(&proof),
        destination.as_ref(),
    )
}
pub async fn confirm(
    State(a): State<Arc<Auth>>,
    h: HeaderMap,
    Form(form): Form<Confirm>,
) -> Result<Response, Failure> {
    if h.get("origin").and_then(|v| v.to_str().ok()) != Some(&a.config.issuer)
        || form.logout != "yes"
        || form.xsrf.len() != 43
    {
        return Err(Failure::proof());
    }
    let cookie = sessions::credential(&h, &a.config)?;
    if !matches!(cookie, sessions::Credential::Cookie(_)) {
        return Err(Failure::proof());
    }
    let mut tx = a.db.begin().await?;
    let p = sessions::principal(&mut tx, &cookie, &a.config, true).await?;
    p.require_authenticated()?;
    let choice: Choice = challenges::take(
        &mut tx,
        &a.config.encryption_key,
        p.user,
        Some(p.session),
        "oidc-logout",
        &form.xsrf,
    )
    .await?;
    let redirect = choice
        .destination(&a)?
        .map(|u| u.to_string())
        .unwrap_or_else(|| format!("{}/session/end/success", a.config.issuer));
    sessions::revoke(&mut tx, &[p.session]).await?;
    tx.commit().await?;
    a.maintenance_wake.notify_one();
    Ok((
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, redirect),
            (header::SET_COOKIE, a.config.cookie(false, "", 0)),
        ],
    )
        .into_response())
}
pub async fn success(State(a): State<Arc<Auth>>) -> Result<Response, Failure> {
    a.logout
        .as_ref()
        .ok_or(Failure::unavailable())?
        .render("complete", None, None)
}

/// Send a session-bound logout token only to the client's current, registered backchannel.
async fn send(
    a: &Auth,
    http: &reqwest::Client,
    signing: &super::SigningKeys,
    id: &str,
    envelope: &str,
) -> Result<(), Failure> {
    let delivery: Delivery =
        crypto::open(&a.config.encryption_key, &format!("logout:{id}"), envelope)?;
    let registered =
        client(&a.config, &delivery.client_id).ok_or(Failure::unavailable())?;
    if registered.backchannel_logout_uri.as_deref() != Some(delivery.uri.as_str())
        || !registered.backchannel_logout_session_required
        || delivery.sid.is_empty()
    {
        return Err(Failure::unavailable());
    }
    let uri = Url::parse(&delivery.uri).map_err(|_| Failure::unavailable())?;
    if a.config.development
        && !matches!(uri.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    {
        return Err(Failure::unavailable());
    }
    let now = Utc::now().timestamp();
    let token = signing.logout_token(&json!({
        "iss": a.config.issuer,
        "aud": delivery.client_id,
        "sub": delivery.account_id,
        "sid": delivery.sid,
        "iat": now,
        "exp": now + 120,
        "jti": crypto::token()?,
        "events": {"http://schemas.openid.net/event/backchannel-logout": {}}
    }))?;
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("logout_token", &token)
        .finish();
    let response = http
        .post(uri)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|_| Failure::unavailable())?;
    if !response.status().is_success() {
        return Err(Failure::unavailable());
    }
    Ok(())
}

/// Retry pending deliveries without logging session, account or client data.
pub async fn deliver(a: &Auth, http: &reqwest::Client) -> Result<(), Failure> {
    let Some(signing) = &a.config.signing else {
        return Ok(());
    };
    for _ in 0..5 {
        let mut tx = a.db.begin().await?;
        let pending: Option<(String, String, i32)> = sqlx::query_as(
            "SELECT id,encrypted_data,attempts FROM auth_logout_outbox
             WHERE expires_at>now() AND next_attempt_at<=now()
             ORDER BY created_at,id LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, envelope, attempts)) = pending else {
            break;
        };
        let sent = send(a, http, signing, &id, &envelope).await.is_ok();
        if sent {
            sqlx::query("DELETE FROM auth_logout_outbox WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "UPDATE auth_logout_outbox SET attempts=attempts+1,
                 next_attempt_at=now()+make_interval(secs=>$2) WHERE id=$1",
            )
            .bind(id)
            .bind(crate::maintenance::retry_seconds(attempts))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        if !sent && attempts == 0 {
            tracing::warn!("oidc_logout_delivery_failed");
        }
    }
    Ok(())
}
