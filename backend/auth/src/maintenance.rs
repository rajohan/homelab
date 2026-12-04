use crate::{config::SessionPolicy, http::Failure, sessions};
use sqlx::{PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

fn expired(policy: &SessionPolicy) -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(
        "SELECT s.id,s.user_id FROM auth_sessions s WHERE (s.expires_at<=now()
        OR s.created_at<=now()-make_interval(secs=>CASE WHEN s.remember THEN ",
    );
    q.push_bind(policy.remembered_maximum).push(" ELSE ").push_bind(policy.maximum)
        .push(" END) OR s.last_seen_at<=now()-make_interval(secs=>CASE WHEN s.remember THEN ")
        .push_bind(policy.remembered_idle).push(" ELSE ").push_bind(policy.idle).push(" END))");
    q
}
pub async fn expire(db: &PgPool, policy: &SessionPolicy) -> Result<(), Failure> {
    let candidates = expired(policy)
        .push(" LIMIT 100")
        .build_query_as::<(Uuid, Uuid)>()
        .fetch_all(db)
        .await?;
    for (session, user) in candidates {
        let mut tx = db.begin().await?;
        sqlx::query("SELECT id FROM auth_users WHERE id=$1 FOR UPDATE")
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;
        let stale = expired(policy)
            .push(" AND s.id=")
            .push_bind(session)
            .push(" FOR UPDATE")
            .build_query_as::<(Uuid, Uuid)>()
            .fetch_optional(&mut *tx)
            .await?;
        if stale.is_some() {
            sessions::revoke(&mut tx, &[session]).await?;
        }
        tx.commit().await?;
    }
    for statement in [
        "DELETE FROM auth_audit_events WHERE created_at < now()-interval '90 days'",
        "DELETE FROM auth_challenges WHERE expires_at<=now()",
        "DELETE FROM auth_oidc_records WHERE expires_at<=now()",
        "DELETE FROM auth_rate_buckets WHERE expires_at<=now()",
        "DELETE FROM auth_mail_outbox WHERE expires_at<=now()",
        "DELETE FROM auth_logout_outbox WHERE expires_at<=now()",
    ] {
        sqlx::query(statement).execute(db).await?;
    }
    Ok(())
}
