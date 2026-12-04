use crate::{crypto, http::Failure};
use serde::{Serialize, de::DeserializeOwned};
use sqlx::PgConnection;

pub async fn insert<T: Serialize>(
    db: &mut PgConnection,
    key: &[u8; 32],
    model: &str,
    id: &str,
    grant: Option<&str>,
    seconds: i32,
    data: &T,
) -> Result<(), Failure> {
    let digest = crypto::digest(&format!("{model}:{id}"));
    let encrypted = crypto::seal(key, &format!("oidc:{digest}"), data)?;
    sqlx::query(
        "INSERT INTO auth_oidc_records(digest,model,grant_id,encrypted_data,expires_at)
        VALUES($1,$2,$3,$4,now()+make_interval(secs=>$5::int))",
    )
    .bind(digest)
    .bind(model)
    .bind(grant.map(crypto::digest))
    .bind(encrypted)
    .bind(seconds)
    .execute(db)
    .await?;
    Ok(())
}
pub async fn get<T: DeserializeOwned>(
    db: &mut PgConnection,
    key: &[u8; 32],
    model: &str,
    id: &str,
    lock: bool,
) -> Result<Option<(T, bool)>, Failure> {
    let digest = crypto::digest(&format!("{model}:{id}"));
    let mut statement = sqlx::QueryBuilder::<sqlx::Postgres>::new(
        "SELECT encrypted_data,consumed_at IS NOT NULL FROM auth_oidc_records WHERE model=",
    );
    statement
        .push_bind(model)
        .push(" AND digest=")
        .push_bind(&digest)
        .push(" AND expires_at>now()");
    if lock {
        statement.push(" FOR UPDATE");
    }
    let row: Option<(String, bool)> =
        statement.build_query_as().fetch_optional(db).await?;
    row.map(|(value, used)| {
        Ok((crypto::open(key, &format!("oidc:{digest}"), &value)?, used))
    })
    .transpose()
}
pub async fn replace<T: Serialize>(
    db: &mut PgConnection,
    key: &[u8; 32],
    model: &str,
    id: &str,
    data: &T,
) -> Result<(), Failure> {
    let digest = crypto::digest(&format!("{model}:{id}"));
    let encrypted = crypto::seal(key, &format!("oidc:{digest}"), data)?;
    sqlx::query(
        "UPDATE auth_oidc_records SET encrypted_data=$1 WHERE model=$2 AND digest=$3",
    )
    .bind(encrypted)
    .bind(model)
    .bind(digest)
    .execute(db)
    .await?;
    Ok(())
}
pub async fn consume(
    db: &mut PgConnection,
    model: &str,
    id: &str,
) -> Result<(), Failure> {
    sqlx::query("UPDATE auth_oidc_records SET consumed_at=extract(epoch from now())::int WHERE model=$1 AND digest=$2")
        .bind(model).bind(crypto::digest(&format!("{model}:{id}"))).execute(db).await?;
    Ok(())
}
