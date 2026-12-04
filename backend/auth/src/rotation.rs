use crate::{crypto, http::Failure};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeMap;

// SQL identifiers are encoded as literals, while all row data remains bound.
macro_rules! store {
    ($table:literal, $key:literal, $ty:literal, $col:literal, $purpose:literal, $extra:literal) => {
        (
            $table,
            $purpose,
            concat!(
                "SELECT ",
                $key,
                "::text, ",
                $col,
                " FROM ",
                $table,
                " WHERE ",
                $col,
                " IS NOT NULL ",
                $extra,
                " AND ($1::text IS NULL OR ",
                $key,
                " > $1::text::",
                $ty,
                ") ORDER BY ",
                $key,
                " LIMIT 100"
            ),
            concat!(
                "UPDATE ",
                $table,
                " SET ",
                $col,
                "=$1 WHERE ",
                $key,
                "=$2::text::",
                $ty
            ),
        )
    };
}
const STORES: [(&str, &str, &str, &str); 6] = [
    store!("auth_factors", "id", "uuid", "encrypted_data", "factor", ""),
    store!(
        "auth_challenges",
        "digest",
        "text",
        "encrypted_data",
        "challenge",
        ""
    ),
    store!(
        "auth_oidc_records",
        "digest",
        "text",
        "encrypted_data",
        "oidc",
        ""
    ),
    store!(
        "auth_mail_outbox",
        "id",
        "uuid",
        "encrypted_data",
        "mail",
        "AND NOT (sent_at IS NOT NULL AND encrypted_data='')"
    ),
    store!(
        "auth_grant_sessions",
        "grant_id",
        "text",
        "encrypted_logout",
        "logout",
        ""
    ),
    store!(
        "auth_logout_outbox",
        "id",
        "text",
        "encrypted_data",
        "logout",
        ""
    ),
];

pub const READER_LOCK: &str =
    "SELECT pg_advisory_lock_shared(hashtextextended('homelab auth data key',0))";

pub async fn rotate(
    db: &mut PgConnection,
    old: &[u8; 32],
    new: &[u8; 32],
    apply: bool,
) -> Result<BTreeMap<&'static str, usize>, Failure> {
    if old == new {
        return Err(Failure::invalid());
    }
    if apply {
        let offline: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('homelab auth data key',0))")
            .fetch_one(&mut *db).await?;
        if !offline {
            return Err(Failure(
                409,
                "AUTH_STILL_RUNNING",
                "Stop identity services before applying a new key.",
            ));
        }
        sqlx::query("SET LOCAL lock_timeout = '5s'")
            .execute(&mut *db)
            .await?;
        sqlx::query("LOCK TABLE auth_factors, auth_challenges, auth_oidc_records, auth_mail_outbox,
            auth_grant_sessions, auth_logout_outbox IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *db)
            .await?;
    } else {
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *db)
            .await?;
    }
    let mut counts = BTreeMap::new();
    for (table, purpose, page, update) in STORES {
        let mut after: Option<String> = None;
        let mut count = 0;
        loop {
            let rows: Vec<(String, String)> = sqlx::query_as(page)
                .bind(&after)
                .fetch_all(&mut *db)
                .await?;
            if rows.is_empty() {
                break;
            }
            for (id, envelope) in rows {
                let binding = format!("{purpose}:{id}");
                let value: Value = crypto::open(old, &binding, &envelope)?;
                let replacement = crypto::seal(new, &binding, &value)?;
                if crypto::open::<Value>(new, &binding, &replacement)? != value {
                    return Err(Failure::unavailable());
                }
                if apply {
                    sqlx::query(update)
                        .bind(replacement)
                        .bind(&id)
                        .execute(&mut *db)
                        .await?;
                }
                after = Some(id);
                count += 1;
            }
        }
        counts.insert(table, count);
    }
    Ok(counts)
}
