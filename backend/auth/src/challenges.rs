use crate::{crypto, http::Failure};
use serde::{Serialize, de::DeserializeOwned};
use sqlx::PgConnection;
use uuid::Uuid;

/// Every proof is hashed at rest, purpose-bound and consumed in the caller's transaction.
pub async fn issue<T: Serialize>(
    db: &mut PgConnection,
    key: &[u8; 32],
    user: Uuid,
    session: Option<Uuid>,
    purpose: &str,
    seconds: i32,
    payload: &T,
) -> Result<String, Failure> {
    let token = crypto::token()?;
    let digest = crypto::digest(&token);
    let envelope = crypto::seal(key, &format!("challenge:{digest}"), payload)?;
    sqlx::query("INSERT INTO auth_challenges(digest,user_id,session_id,purpose,encrypted_data,expires_at)
        VALUES($1,$2,$3,$4,$5,now()+make_interval(secs => $6::int))")
        .bind(digest).bind(user).bind(session).bind(purpose).bind(envelope).bind(seconds).execute(db).await?;
    Ok(token)
}

/// Consume every unexpired challenge of one purpose that a session holds.
pub async fn take_all<T: DeserializeOwned>(
    db: &mut PgConnection,
    key: &[u8; 32],
    user: Uuid,
    session: Uuid,
    purpose: &str,
) -> Result<Vec<T>, Failure> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "DELETE FROM auth_challenges
        WHERE user_id=$1 AND session_id=$2 AND purpose=$3 AND expires_at>now()
        RETURNING digest, encrypted_data",
    )
    .bind(user)
    .bind(session)
    .bind(purpose)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|(digest, value)| crypto::open(key, &format!("challenge:{digest}"), value))
        .collect()
}

pub async fn take<T: DeserializeOwned>(
    db: &mut PgConnection,
    key: &[u8; 32],
    user: Uuid,
    session: Option<Uuid>,
    purpose: &str,
    token: &str,
) -> Result<T, Failure> {
    let digest = crypto::digest(token);
    let value: Option<String> = sqlx::query_scalar(
        "DELETE FROM auth_challenges
        WHERE digest=$1 AND user_id=$2 AND session_id IS NOT DISTINCT FROM $3::uuid
          AND purpose=$4 AND expires_at>now() RETURNING encrypted_data",
    )
    .bind(&digest)
    .bind(user)
    .bind(session)
    .bind(purpose)
    .fetch_optional(db)
    .await?;
    crypto::open(
        key,
        &format!("challenge:{digest}"),
        &value.ok_or(Failure::proof())?,
    )
}
