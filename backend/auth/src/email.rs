use crate::{
    challenges,
    config::Configuration,
    crypto,
    http::Failure,
    sessions::{self, Principal},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use std::sync::LazyLock;
use uuid::Uuid;

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"^[A-Za-z0-9_+-]+(?:\.[A-Za-z0-9_+-]+)*@[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*\.[A-Za-z]{2,}$"
).expect("static mailbox expression")
});

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mail {
    to: String,
    subject: String,
    text: String,
}
#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Queued {
    Lookup {
        #[serde(rename = "resetUsername")]
        reset_username: String,
    },
    Message(Mail),
}
#[derive(Serialize, Deserialize)]
struct Address {
    email: String,
}

pub fn address(value: String) -> Result<String, Failure> {
    if value.len() > 254 || !ADDRESS.is_match(&value) {
        return Err(Failure::invalid());
    }
    Ok(value.to_ascii_lowercase())
}
async fn enqueue(
    db: &mut PgConnection,
    key: &[u8; 32],
    payload: Queued,
    token: Option<&str>,
) -> Result<(), Failure> {
    let id = Uuid::now_v7();
    let envelope = crypto::seal(key, &format!("mail:{id}"), &payload)?;
    sqlx::query("INSERT INTO auth_mail_outbox(id,proof_digest,encrypted_data,created_at,next_attempt_at,expires_at)
        VALUES($1,$2,$3,now(),now(),now()+interval '30 minutes')")
        .bind(id).bind(token.map(crypto::digest)).bind(envelope).execute(db).await?;
    Ok(())
}

pub async fn request_change(
    db: &mut PgConnection,
    cfg: &Configuration,
    p: &Principal,
    email: String,
) -> Result<(), Failure> {
    if p.email_verified && p.email.eq_ignore_ascii_case(&email) {
        return Err(Failure(
            409,
            "EMAIL_ALREADY_VERIFIED",
            "This email address is already verified. Enter a different address to change it.",
        ));
    }
    sqlx::query("DELETE FROM auth_challenges WHERE user_id=$1 AND purpose='email'")
        .bind(p.user)
        .execute(&mut *db)
        .await?;
    queue_verification(db, cfg, p.user, Some(p.session), email).await
}

pub async fn queue_verification(
    db: &mut PgConnection,
    cfg: &Configuration,
    user: Uuid,
    session: Option<Uuid>,
    email: String,
) -> Result<(), Failure> {
    let token = challenges::issue(
        db,
        &cfg.encryption_key,
        user,
        session,
        if session.is_some() {
            "email"
        } else {
            "initial-email"
        },
        1800,
        &Address {
            email: email.clone(),
        },
    )
    .await?;
    let message = Mail {
        to: email,
        subject: "Verify your Homelab email".into(),
        text: format!(
            "Confirm your email within 30 minutes: {}/verify-email#token={token}\nIf you did not request this, ignore this message.",
            cfg.issuer
        ),
    };
    enqueue(
        db,
        &cfg.encryption_key,
        Queued::Message(message),
        Some(&token),
    )
    .await?;
    sessions::audit(db, user, "email_verification_requested").await
}

/// Lock the account before consuming its proof, matching account and session mutation lock order.
async fn proof_owner(
    db: &mut PgConnection,
    token: &str,
    permitted: &[&str],
) -> Result<(Uuid, Option<Uuid>, String), Failure> {
    sqlx::query_as("SELECT u.id,c.session_id,c.purpose FROM auth_challenges c JOIN auth_users u ON u.id=c.user_id
        WHERE c.digest=$1 AND c.purpose=ANY($2) AND c.expires_at>now() FOR UPDATE OF u")
        .bind(crypto::digest(token)).bind(permitted).fetch_optional(db).await?.ok_or(Failure::proof())
}

pub async fn verify(
    pool: &PgPool,
    cfg: &Configuration,
    token: &str,
) -> Result<(), Failure> {
    let mut tx = pool.begin().await?;
    let (user, session, purpose) =
        proof_owner(&mut tx, token, &["email", "initial-email"]).await?;
    let (previous, verified): (String, bool) =
        sqlx::query_as("SELECT email,email_verified FROM auth_users WHERE id=$1")
            .bind(user)
            .fetch_one(&mut *tx)
            .await?;
    let proposed: Address =
        challenges::take(&mut tx, &cfg.encryption_key, user, session, &purpose, token)
            .await?;
    let email = address(proposed.email)?;
    match (purpose.as_str(), session) {
        ("initial-email", None) if !verified && previous == email => (),
        ("email", Some(id)) => {
            let p = sessions::by_id(&mut tx, id, cfg).await?;
            if p.user != user {
                return Err(Failure::proof());
            }
        }
        _ => return Err(Failure::proof()),
    }
    let changed =
        sqlx::query("UPDATE auth_users SET email=$1, email_verified=true WHERE id=$2")
            .bind(&email)
            .bind(user)
            .execute(&mut *tx)
            .await;
    if changed.as_ref().is_err_and(|e| {
        e.as_database_error()
            .is_some_and(|e| e.is_unique_violation())
    }) {
        return Err(Failure(
            409,
            "EMAIL_UNAVAILABLE",
            "This email address cannot be used.",
        ));
    }
    changed?;
    if email != previous {
        sqlx::query(
            "DELETE FROM auth_challenges WHERE purpose='password-reset' AND user_id=$1",
        )
        .bind(user)
        .execute(&mut *tx)
        .await?;
        if verified {
            let warning = Mail{ to:previous, subject:"Your Homelab email changed".into(),
                text:"Your account email was changed. If this was not you, contact your homelab administrator using a trusted recovery channel.".into()};
            enqueue(&mut tx, &cfg.encryption_key, Queued::Message(warning), None).await?;
        }
    }
    sessions::audit(&mut tx, user, "email_verified").await?;
    tx.commit().await?;
    Ok(())
}

pub async fn request_reset(
    pool: &PgPool,
    cfg: &Configuration,
    username: String,
    remote: &str,
) -> Result<(), Failure> {
    let username = username.to_lowercase();
    let mut tx = pool.begin().await?;
    sessions::rate_in(&mut tx, &format!("reset-ip:{remote}"), 10, 3600).await?;
    sessions::rate_in(&mut tx, &format!("reset-user:{username}"), 3, 3600).await?;
    sessions::rate_in(&mut tx, "reset-global", 4, 60).await?;
    enqueue(
        &mut tx,
        &cfg.encryption_key,
        Queued::Lookup {
            reset_username: username,
        },
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn prepare_reset(
    db: &mut PgConnection,
    cfg: &Configuration,
    username: &str,
) -> Result<(), Failure> {
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id,email FROM auth_users WHERE username=$1 AND email_verified FOR UPDATE",
    )
    .bind(username)
    .fetch_optional(&mut *db)
    .await?;
    let Some((id, to)) = user else { return Ok(()) };
    sqlx::query(
        "DELETE FROM auth_challenges WHERE user_id=$1 AND purpose='password-reset'",
    )
    .bind(id)
    .execute(&mut *db)
    .await?;
    let token = challenges::issue(
        db,
        &cfg.encryption_key,
        id,
        None,
        "password-reset",
        1800,
        &json!({}),
    )
    .await?;
    let message = Mail {
        to,
        subject: "Reset your Homelab password".into(),
        text: format!(
            "Reset your password within 30 minutes: {}/reset-password#token={token}\nYour existing two-factor methods remain required. If you did not request this, ignore this message.",
            cfg.issuer
        ),
    };
    enqueue(
        db,
        &cfg.encryption_key,
        Queued::Message(message),
        Some(&token),
    )
    .await?;
    sessions::audit(db, id, "password_reset_requested").await
}

pub async fn reset(
    pool: &PgPool,
    cfg: &Configuration,
    token: &str,
    password_hash: String,
) -> Result<(), Failure> {
    let mut tx = pool.begin().await?;
    let (user, session, _) = proof_owner(&mut tx, token, &["password-reset"]).await?;
    if session.is_some() {
        return Err(Failure::proof());
    }
    let _: serde_json::Value = challenges::take(
        &mut tx,
        &cfg.encryption_key,
        user,
        None,
        "password-reset",
        token,
    )
    .await?;
    sqlx::query("UPDATE auth_users SET password_hash=$1 WHERE id=$2")
        .bind(password_hash)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    let active: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM auth_sessions WHERE user_id=$1")
            .bind(user)
            .fetch_all(&mut *tx)
            .await?;
    sessions::revoke(&mut tx, &active).await?;
    sqlx::query("DELETE FROM auth_challenges WHERE user_id=$1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sessions::audit(&mut tx, user, "password_reset_completed").await?;
    tx.commit().await?;
    Ok(())
}

async fn send(
    client: &reqwest::Client,
    cfg: &Configuration,
    id: Uuid,
    mail: &Mail,
) -> bool {
    let request = match &cfg.mail {
        crate::config::MailDelivery::Disabled => return false,
        crate::config::MailDelivery::Local(origin) => client.post(origin).json(mail),
        crate::config::MailDelivery::Resend { key, from } => client
            .post("https://api.resend.com/emails")
            .bearer_auth(key)
            .json(&json!({"from":from, "to":[mail.to], "subject":mail.subject, "text":mail.text})),
    };
    request
        .header("Idempotency-Key", id.to_string())
        .send()
        .await
        .is_ok_and(|response| response.status().is_success())
}

/// Process each encrypted queue entry independently; failed delivery remains retryable.
pub async fn deliver(
    pool: &PgPool,
    cfg: &Configuration,
    client: &reqwest::Client,
) -> Result<(), Failure> {
    for _ in 0..5 {
        let mut tx = pool.begin().await?;
        let pending: Option<(Uuid, String, i32)> = sqlx::query_as(
            "SELECT id,encrypted_data,attempts FROM auth_mail_outbox
            WHERE sent_at IS NULL AND expires_at>now() AND next_attempt_at<=now()
            ORDER BY created_at,id LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, encrypted, attempts)) = pending else {
            break;
        };
        let payload =
            crypto::open(&cfg.encryption_key, &format!("mail:{id}"), &encrypted);
        let mut first_failure = false;
        match payload {
            Ok(Queued::Lookup { reset_username }) => {
                prepare_reset(&mut tx, cfg, &reset_username).await?;
                sqlx::query("DELETE FROM auth_mail_outbox WHERE id=$1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            other => {
                let sent = match other {
                    Ok(Queued::Message(message)) => send(client, cfg, id, &message).await,
                    _ => false,
                };
                if sent {
                    sqlx::query("UPDATE auth_mail_outbox SET sent_at=now(),encrypted_data='',attempts=attempts+1 WHERE id=$1")
                        .bind(id).execute(&mut *tx).await?;
                } else {
                    sqlx::query(
                        "UPDATE auth_mail_outbox SET attempts=attempts+1,
                         next_attempt_at=now()+make_interval(secs=>$2) WHERE id=$1",
                    )
                    .bind(id)
                    .bind(crate::maintenance::retry_seconds(attempts))
                    .execute(&mut *tx)
                    .await?;
                    first_failure = attempts == 0;
                }
            }
        }
        tx.commit().await?;
        if first_failure {
            tracing::warn!("email_delivery_failed");
        }
    }
    Ok(())
}
