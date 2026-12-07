use crate::{
    config::Configuration,
    http::Failure,
    sessions::{self, Principal},
};
use sqlx::PgConnection;
use uuid::Uuid;

pub fn restart(config: &Configuration, p: &Principal, id: Option<&str>) -> String {
    let fallback = || format!("{}/account", config.issuer);
    let Some(client) = config.clients.iter().find(|c| {
        Some(c.client_id.as_str()) == id && c.groups.iter().any(|g| p.groups.contains(g))
    }) else {
        return fallback();
    };
    let mut origins = client
        .redirect_uris
        .iter()
        .filter_map(|u| url::Url::parse(u).ok())
        .map(|u| u.origin());
    let Some(first) = origins.next() else {
        return fallback();
    };
    let origin = first.ascii_serialization();
    if origin == config.issuer || origins.any(|o| o != first) {
        return fallback();
    }
    format!("{origin}/")
}

pub async fn remove_factor(
    db: &mut PgConnection,
    p: &Principal,
    id: Uuid,
) -> Result<(), Failure> {
    // The caller holds the user lock, so no other request can remove a factor between
    // this count and the delete.
    let (found, others): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM auth_factors WHERE id=$1 AND user_id=$2),
                EXISTS(SELECT 1 FROM auth_factors WHERE id<>$1 AND user_id=$2)",
    )
    .bind(id)
    .bind(p.user)
    .fetch_one(&mut *db)
    .await?;
    if !found {
        return Err(Failure(404, "NOT_FOUND", "Security method not found."));
    }
    // Every account keeps at least one factor. Replacing the last one means registering
    // the new one first.
    if !others {
        return Err(Failure(
            409,
            "LAST_FACTOR",
            "Add another security method before removing this one.",
        ));
    }
    sqlx::query("DELETE FROM auth_factors WHERE id=$1 AND user_id=$2")
        .bind(id)
        .bind(p.user)
        .execute(&mut *db)
        .await?;
    sessions::audit(db, p.user, "factor_removed").await
}

pub async fn revoke_application(
    db: &mut PgConnection,
    p: &Principal,
    id: &str,
) -> Result<(), Failure> {
    sqlx::query("DELETE FROM auth_oidc_approvals WHERE user_id=$1 AND client_id=$2")
        .bind(p.user)
        .bind(id)
        .execute(&mut *db)
        .await?;
    let grants: Vec<String> = sqlx::query_scalar(
        "SELECT grant_id FROM auth_grant_sessions WHERE user_id=$1 AND client_id=$2",
    )
    .bind(p.user)
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    sessions::revoke_grants(db, &grants).await?;
    sessions::audit(db, p.user, "application_access_revoked").await
}
