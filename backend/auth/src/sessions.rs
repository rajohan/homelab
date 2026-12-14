use crate::http::contracts::{AccountInfo, Session};
use crate::{config::SessionPolicy, crypto, http::Failure};
use axum::http::HeaderMap;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool, Row};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub struct Principal {
    pub user: Uuid,
    pub session: Uuid,
    pub username: String,
    pub email: String,
    pub email_verified: bool,
    pub groups: Vec<String>,
    pub methods: Vec<String>,
    pub recovery: bool,
    pub password_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub mfa_at: Option<DateTime<Utc>>,
}

impl Principal {
    /// Every account needs a registered factor and a proof with it. A password alone
    /// never signs an account in.
    pub fn authenticated(&self) -> bool {
        !self.methods.is_empty() && self.mfa_at.is_some()
    }
    /// The account has no factor yet. Its session may only register the first one.
    pub fn enrolling(&self) -> bool {
        self.methods.is_empty()
    }
    pub fn require_authenticated(&self) -> Result<(), Failure> {
        if self.authenticated() {
            return Ok(());
        }
        self.require_enrolled()?;
        Err(Failure::mfa())
    }
    /// Refuse an account without a security method. Its session reads its own state and
    /// account, proves its password, registers the first method and signs out, nothing
    /// else.
    pub fn require_enrolled(&self) -> Result<(), Failure> {
        if self.enrolling() {
            Err(Failure(
                403,
                "MFA_ENROLLMENT_REQUIRED",
                "Register a security method to continue.",
            ))
        } else {
            Ok(())
        }
    }
    fn recent(at: Option<DateTime<Utc>>, policy: &SessionPolicy) -> Result<(), Failure> {
        if at.is_some_and(|at| at > Utc::now() - Duration::seconds(policy.step_up.into()))
        {
            Ok(())
        } else {
            Err(Failure(
                403,
                "STEP_UP_REQUIRED",
                "Confirm your identity to continue.",
            ))
        }
    }
    pub fn fresh(&self, policy: &SessionPolicy) -> Result<(), Failure> {
        self.require_authenticated()?;
        Self::recent(self.mfa_at, policy)
    }
    /// Registering a factor. An account without one proves a recent password instead,
    /// which is the only thing such a session is allowed to do.
    pub fn fresh_for_enrollment(&self, policy: &SessionPolicy) -> Result<(), Failure> {
        if self.enrolling() {
            Self::recent(Some(self.password_at), policy)
        } else {
            self.fresh(policy)
        }
    }
    pub fn summary(self) -> Session {
        let enrolling = self.enrolling();
        Session {
            authenticated: self.authenticated(),
            mfa_required: !enrolling && !self.authenticated(),
            setup_required: enrolling,
            csrf_token: None,
            recovery_available: Some(!self.methods.is_empty() && self.recovery),
            username: Some(self.username),
            user_id: Some(self.user),
            session_id: Some(self.session),
            methods: self.methods,
        }
    }
}

pub enum Credential {
    Cookie(String),
    Bearer(String),
}

pub fn credential(
    headers: &HeaderMap,
    cfg: &crate::config::Configuration,
) -> Result<Credential, Failure> {
    if let Some(authorization) = headers.get("authorization") {
        if headers.get_all("authorization").iter().count() != 1 {
            return Err(Failure::unauthorized());
        }
        let token = authorization
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("Bearer "))
            .filter(|s| !s.is_empty() && s.len() <= 4096)
            .ok_or(Failure::unauthorized())?;
        return Ok(Credential::Bearer(token.to_owned()));
    }
    session_cookie(headers, cfg)?
        .map(|value| Credential::Cookie(crypto::digest(value)))
        .ok_or(Failure::unauthorized())
}

fn session_cookie<'a>(
    headers: &'a HeaderMap,
    cfg: &crate::config::Configuration,
) -> Result<Option<&'a str>, Failure> {
    let mut found = None;
    for header in headers.get_all("cookie") {
        for item in header
            .to_str()
            .map_err(|_| Failure::unauthorized())?
            .split(';')
        {
            if let Some((name, value)) = item.trim().split_once('=') {
                if name != cfg.cookie_name(false) {
                    continue;
                }
                if found.is_some() || !crypto::valid_token(value) {
                    return Err(Failure::unauthorized());
                }
                found = Some(value);
            }
        }
    }
    Ok(found)
}

/// Header that carries [`csrf`] on state-changing requests.
pub const CSRF_HEADER: &str = "x-homelab-csrf";

/// The request-forgery token of a cookie session. It is derived one way from the
/// session cookie, so it is bound to that session and cannot be used to sign in. Only
/// the session's own origin can read it from the session response. Bearer callers
/// carry no ambient credential and have none.
pub fn csrf(headers: &HeaderMap, cfg: &crate::config::Configuration) -> Option<String> {
    if headers.contains_key("authorization") {
        return None;
    }
    session_cookie(headers, cfg)
        .ok()
        .flatten()
        .map(|value| crypto::digest(&format!("csrf:{value}")))
}

/// Refuse a cookie-authenticated change that does not carry the session's token.
pub fn require_csrf(
    headers: &HeaderMap,
    cfg: &crate::config::Configuration,
) -> Result<(), Failure> {
    let Some(expected) = csrf(headers, cfg) else {
        return Ok(());
    };
    let sent = headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok());
    if sent.is_some_and(|sent| bool::from(sent.as_bytes().ct_eq(expected.as_bytes()))) {
        Ok(())
    } else {
        Err(Failure(
            403,
            "CSRF_REQUIRED",
            "Refresh the page and try again.",
        ))
    }
}

/// Refuse a browser request that another site started. Browsers set `Sec-Fetch-Site`
/// themselves; server-side callers such as the dashboard do not send it.
pub fn require_same_site_fetch(headers: &HeaderMap) -> Result<(), Failure> {
    match headers.get("sec-fetch-site").map(|v| v.as_bytes()) {
        None | Some(b"same-origin") => Ok(()),
        Some(_) => Err(Failure(
            403,
            "INVALID_ORIGIN",
            "Request origin is not allowed.",
        )),
    }
}

pub async fn principal(
    db: &mut PgConnection,
    credential: &Credential,
    config: &crate::config::Configuration,
    locked: bool,
) -> Result<Principal, Failure> {
    let policy = &config.policy;
    let digest = match credential {
        Credential::Cookie(digest) => digest.clone(),
        Credential::Bearer(token) => {
            crate::tokens::account_session(db, config, token).await?
        }
    };
    if locked {
        let locked:Option<Uuid>=sqlx::query_scalar("SELECT u.id FROM auth_users u JOIN auth_sessions s ON s.user_id=u.id WHERE s.token_hash=$1 FOR UPDATE OF u")
        .bind(&digest).fetch_optional(&mut *db).await?;
        if locked.is_none() {
            return Err(Failure::unauthorized());
        }
        if let Credential::Bearer(token) = credential
            && crate::tokens::account_session(db, config, token).await? != digest
        {
            return Err(Failure::unauthorized());
        }
    }
    let row=sqlx::query("SELECT u.id,u.username,u.email,u.email_verified,u.groups,s.id AS session,s.password_at,s.mfa_at,s.expires_at,
        ARRAY(SELECT DISTINCT f.kind FROM auth_factors f WHERE f.user_id=u.id ORDER BY f.kind) AS methods,
        EXISTS(SELECT 1 FROM auth_recovery_codes r WHERE r.user_id=u.id) AS recovery
        FROM auth_users u JOIN auth_sessions s ON s.user_id=u.id WHERE s.token_hash=$1 AND s.expires_at>now()
        AND s.created_at>now()-make_interval(secs=>CASE WHEN s.remember THEN $2::int ELSE $3::int END)
        AND s.last_seen_at>now()-make_interval(secs=>CASE WHEN s.remember THEN $4::int ELSE $5::int END)")
        .bind(digest).bind(policy.remembered_maximum).bind(policy.maximum).bind(policy.remembered_idle).bind(policy.idle)
        .fetch_optional(&mut *db).await?.ok_or(Failure::unauthorized())?;
    Ok(Principal {
        user: row.try_get("id")?,
        session: row.try_get("session")?,
        username: row.try_get("username")?,
        email: row.try_get("email")?,
        email_verified: row.try_get("email_verified")?,
        groups: row
            .try_get::<sqlx::types::Json<Vec<String>>, _>("groups")?
            .0,
        methods: row.try_get("methods")?,
        recovery: row.try_get("recovery")?,
        password_at: row.try_get("password_at")?,
        expires_at: row.try_get("expires_at")?,
        mfa_at: row.try_get("mfa_at")?,
    })
}

pub async fn rate(
    db: &PgPool,
    bucket: &str,
    limit: i32,
    period: i32,
) -> Result<(), Failure> {
    rate_in(&mut *db.acquire().await?, bucket, limit, period).await
}

/// Refuse a bucket that has already reached its limit, without counting this request.
pub async fn exhausted(db: &PgPool, bucket: &str, limit: i32) -> Result<(), Failure> {
    let attempts: Option<i32> = sqlx::query_scalar(
        "SELECT attempts FROM auth_rate_buckets WHERE digest=$1 AND expires_at>now()",
    )
    .bind(crypto::digest(bucket))
    .fetch_optional(db)
    .await?;
    if attempts.is_some_and(|attempts| attempts >= limit) {
        Err(Failure(
            429,
            "RATE_LIMITED",
            "Too many attempts. Try again later.",
        ))
    } else {
        Ok(())
    }
}

pub async fn by_id(
    db: &mut PgConnection,
    id: Uuid,
    config: &crate::config::Configuration,
) -> Result<Principal, Failure> {
    let digest: String =
        sqlx::query_scalar("SELECT token_hash FROM auth_sessions WHERE id=$1")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Failure::unauthorized())?;
    principal(db, &Credential::Cookie(digest), config, false).await
}

pub async fn rate_in(
    db: &mut PgConnection,
    bucket: &str,
    limit: i32,
    period: i32,
) -> Result<(), Failure> {
    let count:i32=sqlx::query_scalar("INSERT INTO auth_rate_buckets (digest,attempts,expires_at) VALUES ($1,1,now()+make_interval(secs=>$2::int))
     ON CONFLICT(digest) DO UPDATE SET attempts=CASE WHEN auth_rate_buckets.expires_at<=now() THEN 1 ELSE auth_rate_buckets.attempts+1 END,
     expires_at=CASE WHEN auth_rate_buckets.expires_at<=now() THEN excluded.expires_at ELSE auth_rate_buckets.expires_at END RETURNING attempts")
    .bind(crypto::digest(bucket)).bind(period).fetch_one(db).await?;
    if count > limit {
        Err(Failure(
            429,
            "RATE_LIMITED",
            "Too many attempts. Try again later.",
        ))
    } else {
        Ok(())
    }
}

pub async fn audit(
    db: &mut PgConnection,
    user: Uuid,
    event: &str,
) -> Result<(), Failure> {
    sqlx::query("INSERT INTO auth_audit_events (id,user_id,event,created_at) VALUES ($1,$2,$3,now())")
    .bind(Uuid::now_v7()).bind(user).bind(event).execute(db).await?;
    Ok(())
}

/// Only call for interactive requests. Limit database writes on active sessions.
pub async fn record_activity(
    db: &mut PgConnection,
    session: Uuid,
) -> Result<(), Failure> {
    sqlx::query(
        "UPDATE auth_sessions SET last_seen_at=now()
         WHERE id=$1 AND last_seen_at<=now()-interval '1 minute'",
    )
    .bind(session)
    .execute(db)
    .await?;
    Ok(())
}

/// Under the account lock, end all of a user's sessions except the one
/// explicitly kept. Passing None signs the user out everywhere.
pub async fn revoke_for_user(
    db: &mut PgConnection,
    user: Uuid,
    keep: Option<Uuid>,
) -> Result<usize, Failure> {
    let ids = sqlx::query_scalar(
        "SELECT id FROM auth_sessions WHERE user_id=$1 AND id IS DISTINCT FROM $2",
    )
    .bind(user)
    .bind(keep)
    .fetch_all(&mut *db)
    .await?;
    revoke(db, &ids).await?;
    Ok(ids.len())
}

/// Revoke grants and enqueue their existing encrypted logout notifications under the caller's user lock.
pub async fn revoke(db: &mut PgConnection, sessions: &[Uuid]) -> Result<(), Failure> {
    if sessions.is_empty() {
        return Ok(());
    }
    let grants: Vec<String> = sqlx::query_scalar(
        "SELECT grant_id FROM auth_grant_sessions WHERE session_id=ANY($1)",
    )
    .bind(sessions)
    .fetch_all(&mut *db)
    .await?;
    revoke_grants(db, &grants).await?;
    sqlx::query("DELETE FROM auth_sessions WHERE id=ANY($1)")
        .bind(sessions)
        .execute(db)
        .await?;
    Ok(())
}

/// Replace the session a browser held before a requested new sign-in; other devices keep
/// theirs. Revoking needs the lock of the account that owns that session, which is
/// another account's when the operator signed in as someone else. The caller already
/// holds the new account's lock. If two browsers swap the same two accounts at the same
/// moment, PostgreSQL ends one request, and signing in again succeeds.
pub async fn replace(
    db: &mut PgConnection,
    user: Uuid,
    previous: Uuid,
) -> Result<(), Failure> {
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM auth_users u JOIN auth_sessions s ON s.user_id=u.id WHERE s.id=$1 FOR UPDATE OF u",
    )
    .bind(previous)
    .fetch_optional(&mut *db)
    .await?;
    if owner.is_some() {
        revoke(db, &[previous]).await?;
        audit(db, user, "session_renewed").await?;
    }
    Ok(())
}

pub async fn revoke_grants(db: &mut PgConnection, ids: &[String]) -> Result<(), Failure> {
    sqlx::query(
        "WITH revoked AS (
           DELETE FROM auth_grant_sessions WHERE grant_id = ANY($1)
           RETURNING grant_id, encrypted_logout
         ), queued AS (
           INSERT INTO auth_logout_outbox(id, encrypted_data, created_at, expires_at, next_attempt_at)
           SELECT grant_id, encrypted_logout, now(), now() + interval '1 day', now()
           FROM revoked WHERE encrypted_logout IS NOT NULL ON CONFLICT DO NOTHING
         )
         DELETE FROM auth_oidc_records WHERE grant_id IN (SELECT grant_id FROM revoked)"
    ).bind(ids).execute(db).await?;
    Ok(())
}

pub async fn complete_mfa(db: &mut PgConnection, p: &Principal) -> Result<(), Failure> {
    sqlx::query("UPDATE auth_sessions SET mfa_at=now(),last_seen_at=now() WHERE id=$1")
        .bind(p.session)
        .execute(&mut *db)
        .await?;
    let old:Vec<Uuid>=sqlx::query_scalar("SELECT id FROM auth_sessions WHERE user_id=$1 AND id<>$2 AND mfa_at IS NOT NULL ORDER BY last_seen_at DESC,id DESC OFFSET 15").bind(p.user).bind(p.session).fetch_all(&mut *db).await?;
    revoke(db, &old).await
}

pub async fn snapshot(
    db: &mut PgConnection,
    p: &Principal,
    policy: &SessionPolicy,
) -> Result<AccountInfo, Failure> {
    // An account without a security method reads its own account to register one.
    if !p.enrolling() {
        p.require_authenticated()?;
    }
    let data:sqlx::types::Json<AccountInfo>=sqlx::query_scalar("SELECT jsonb_build_object(
       'user',jsonb_build_object('id',$1::uuid,'username',$7::text,'email',$8::text,'emailVerified',$9::bool),
       'applications', coalesce((SELECT jsonb_agg(jsonb_build_object('id',client_id,'name',client_name,'scopes',scopes,'approvedAt',approved_at) ORDER BY client_name) FROM auth_oidc_approvals WHERE user_id=$1),'[]'),
       'factors',coalesce((SELECT jsonb_agg(jsonb_build_object('id',id,'kind',kind,'label',label,'createdAt',created_at,'lastUsedAt',last_used_at) ORDER BY created_at) FROM auth_factors WHERE user_id=$1),'[]'),
       'recoveryCodesRemaining',(SELECT count(*) FROM auth_recovery_codes WHERE user_id=$1),
       'sessions',coalesce((SELECT jsonb_agg(jsonb_build_object('id',id,'userAgent',user_agent,'createdAt',created_at,'lastSeenAt', last_seen_at,'expiresAt',expires_at,'current',id=$2) ORDER BY last_seen_at DESC)
       FROM auth_sessions WHERE user_id=$1 AND expires_at>now() AND created_at>now()-make_interval(secs=>CASE WHEN remember THEN $3::int ELSE $4::int END)
       AND last_seen_at>now()-make_interval(secs=>CASE WHEN remember THEN $5::int ELSE $6::int END)),'[]'))")
        .bind(p.user).bind(p.session).bind(policy.remembered_maximum).bind(policy.maximum).bind(policy.remembered_idle).bind(policy.idle).bind(&p.username).bind(&p.email).bind(p.email_verified).fetch_one(db).await?;
    Ok(data.0)
}
