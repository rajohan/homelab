use crate::{config::Configuration, crypto, http::Failure};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    kind: String,
    jti: String,
    pub exp: i64,
    pub iat: i64,
    nbf: Option<i64>,
    pub grant_id: String,
    pub account_id: Uuid,
    pub client_id: String,
    pub scope: String,
    #[serde(flatten)]
    pub(crate) session: SessionBinding,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionBinding {
    #[serde(default)]
    expires_with_session: bool,
    session_uid: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderSession {
    kind: String,
    uid: String,
    account_id: Uuid,
    exp: i64,
    authorizations: std::collections::HashMap<String, Authorization>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Authorization {
    grant_id: Option<String>,
}

/// Resolve the dashboard's scoped opaque token through the provider grant and its central session.
pub async fn account_session(
    db: &mut PgConnection,
    cfg: &Configuration,
    token: &str,
) -> Result<String, Failure> {
    let (data, digest) = access(db, cfg, token).await?;
    if data.client_id != cfg.dashboard_client
        || !data.scope.split_ascii_whitespace().any(|s| s == "account")
    {
        return Err(Failure::unauthorized());
    }
    Ok(digest)
}

pub async fn access(
    db: &mut PgConnection,
    cfg: &Configuration,
    token: &str,
) -> Result<(Access, String), Failure> {
    let digest = crypto::digest(&format!("AccessToken:{token}"));
    let row=sqlx::query("SELECT r.encrypted_data,r.grant_id,g.user_id,g.client_id,s.token_hash,u.groups
        FROM auth_oidc_records r JOIN auth_grant_sessions g ON g.grant_id=r.grant_id
        JOIN auth_sessions s ON s.id=g.session_id AND s.user_id=g.user_id JOIN auth_users u ON u.id=s.user_id
        WHERE r.model='AccessToken' AND r.digest=$1 AND r.expires_at>now() AND r.consumed_at IS NULL")
        .bind(&digest).fetch_optional(&mut *db).await?.ok_or(Failure::unauthorized())?;
    let data: Access = crypto::open(
        &cfg.encryption_key,
        &format!("oidc:{digest}"),
        row.try_get("encrypted_data")?,
    )?;
    let groups: sqlx::types::Json<Vec<String>> = row.try_get("groups")?;
    let now = Utc::now().timestamp();
    if data.kind != "AccessToken"
        || data.jti != token
        || data.exp <= now
        || data.iat > now
        || data.nbf.is_some_and(|v| v > now)
        || data.client_id != row.try_get::<&str, _>("client_id")?
        || data.account_id != row.try_get::<Uuid, _>("user_id")?
        || crypto::digest(&data.grant_id) != row.try_get::<&str, _>("grant_id")?
        || !cfg
            .clients
            .iter()
            .find(|c| c.client_id == data.client_id)
            .is_some_and(|c| c.groups.iter().any(|g| groups.contains(g)))
    {
        return Err(Failure::unauthorized());
    }
    if !data
        .session
        .valid(db, cfg, data.account_id, &data.client_id, &data.grant_id)
        .await?
    {
        return Err(Failure::unauthorized());
    }
    Ok((data, row.try_get("token_hash")?))
}

impl SessionBinding {
    pub async fn valid(
        &self,
        db: &mut PgConnection,
        cfg: &Configuration,
        account: Uuid,
        client: &str,
        grant: &str,
    ) -> Result<bool, Failure> {
        if !self.expires_with_session {
            return Ok(true);
        }
        let Some(uid) = self.session_uid.as_deref() else {
            return Ok(false);
        };
        let data: Option<(String, String)> = sqlx::query_as(
            "SELECT digest, encrypted_data FROM auth_oidc_records WHERE model='Session' AND uid=$1
             AND expires_at>now() AND consumed_at IS NULL",
        )
        .bind(crypto::digest(uid))
        .fetch_optional(db)
        .await?;
        let Some((id, encrypted)) = data else {
            return Ok(false);
        };
        let browser: ProviderSession =
            crypto::open(&cfg.encryption_key, &format!("oidc:{id}"), &encrypted)?;
        let bound = browser
            .authorizations
            .get(client)
            .and_then(|a| a.grant_id.as_deref());
        Ok(browser.kind == "Session"
            && browser.exp > Utc::now().timestamp()
            && browser.uid == uid
            && browser.account_id == account
            && bound == Some(grant))
    }
}
