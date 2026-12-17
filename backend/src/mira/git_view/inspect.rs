//! Queue only explicit reads. The dashboard never opens a GitHub connection.
//! A result is usable only under the same operator, account, permission
//! version as the request. Reading changed files also needs a current link.
use super::*;
use crate::mira::github::PullPage;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    target: Target,
    #[schemars(range(min = 1))]
    number: i32,
    #[schemars(range(min = 1, max = 100))]
    page: i32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Poll {
    target: Target,
    id: Uuid,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Observation {
    pending: bool,
    observed_at: Option<DateTime<Utc>>,
    data: Option<PullPage>,
}

pub(super) async fn permission(
    db: &mut PgConnection,
    owner: &str,
) -> Result<Option<(&'static str, i32)>, Error> {
    let Some(hash) = integrations::owner_hash(owner, "github")? else {
        return Ok(None);
    };
    Ok(integrations::send_permission(db, owner, "github", hash)
        .await?
        .map(|version| (hash, version)))
}

fn unavailable() -> Error {
    Error::precondition("GitHub is unavailable. Check the integration and try again.")
}

pub(super) async fn request(
    pool: &PgPool,
    owner: &str,
    q: Request,
) -> Result<Value, Error> {
    let id = enqueue(pool, owner, Some(q)).await?;
    Ok(json!(Record { id }))
}

async fn enqueue(
    pool: &PgPool,
    owner: &str,
    request: Option<Request>,
) -> Result<Uuid, Error> {
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let (number, page) = if let Some(q) = request {
        if q.number <= 0 || !(1..=100).contains(&q.page) {
            return Err(Error::bad("Choose a valid page of changed files."));
        }
        let context = q.target.context(&mut tx, owner, false).await?;
        context.linked(&mut tx, owner, q.number).await?;
        (Some(q.number), Some(q.page))
    } else {
        (None, None)
    };
    let (hash, version) = permission(&mut tx, owner).await?.ok_or_else(unavailable)?;
    // Two clients following the same read share it. A new request cannot
    // replace an in-flight page, even on double-click or reconnect.
    let cached=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_git_reads WHERE owner=$1 AND binding_hash=$2 AND control_version=$3
        AND number IS NOT DISTINCT FROM $4 AND page IS NOT DISTINCT FROM $5 AND ((finished_at IS NULL AND created_at>now()-interval '75 seconds') OR finished_at>now()-interval '5 seconds')")
        .bind(owner).bind(hash).bind(version).bind(number).bind(page).fetch_optional(&mut *tx).await?;
    if let Some(id) = cached {
        return Ok(id);
    }
    let busy=sqlx::query_scalar::<_,bool>("SELECT count(*)>=40 OR count(*) FILTER (WHERE finished_at IS NULL AND created_at>now()-interval '75 seconds')>=4
        FROM mira_git_reads WHERE owner=$1 AND created_at>now()-interval '10 minutes'")
        .bind(owner).fetch_one(&mut *tx).await?;
    if busy {
        return Err(Error::precondition(
            "Several GitHub reads were requested recently. Try again shortly.",
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_git_reads (id,owner,number,page,binding_hash,control_version)
        VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (owner,number,page) DO UPDATE
        SET id=excluded.id,binding_hash=excluded.binding_hash,control_version=excluded.control_version,
            created_at=excluded.created_at,started_at=NULL,finished_at=NULL,result=NULL")
        .bind(id).bind(owner).bind(number).bind(page).bind(hash).bind(version).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(id)
}

/// A check can never be polled for a PR and never returns provider content.
pub(in crate::mira) async fn repository_check(
    pool: &PgPool,
    owner: &str,
    request: Option<Uuid>,
) -> Result<(Uuid, Option<(DateTime<Utc>, bool)>), Error> {
    let id = match request {
        Some(id) => id,
        None => enqueue(pool, owner, None).await?,
    };
    let mut db = pool.acquire().await?;
    let (hash, version) = permission(&mut db, owner).await?.ok_or_else(unavailable)?;
    let (at, passed) = sqlx::query_as::<_, (Option<DateTime<Utc>>, bool)>(
        "SELECT finished_at,result IS NOT NULL FROM mira_git_reads
         WHERE id=$1 AND owner=$2 AND binding_hash=$3 AND control_version=$4
           AND number IS NULL AND created_at BETWEEN now()-interval '75 seconds' AND now()",
    )
    .bind(id)
    .bind(owner)
    .bind(hash)
    .bind(version)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| Error::conflict("Start a new GitHub check."))?;
    Ok((id, at.map(|at| (at, passed))))
}

pub(super) async fn poll(pool: &PgPool, owner: &str, q: Poll) -> Result<Value, Error> {
    let mut db = pool.acquire().await?;
    let (hash, version) = permission(&mut db, owner).await?.ok_or_else(unavailable)?;
    let (number,observed_at,data)=sqlx::query_as::<_,(i32,Option<DateTime<Utc>>,Option<Json<PullPage>>)>(
        "SELECT number,finished_at,result FROM mira_git_reads
        WHERE id=$1 AND owner=$2 AND binding_hash=$3 AND control_version=$4 AND number IS NOT NULL AND
            (finished_at>now()-interval '10 minutes' OR (finished_at IS NULL AND created_at>now()-interval '75 seconds'))")
        .bind(q.id).bind(owner).bind(hash).bind(version).fetch_optional(&mut *db).await?
        .ok_or_else(||Error::conflict("This inspection expired. Refresh the pull request."))?;
    q.target
        .context(&mut db, owner, false)
        .await?
        .linked(&mut db, owner, number)
        .await?;
    if observed_at.is_some() && data.is_none() {
        return Err(Error::precondition(
            "GitHub could not verify this pull request. Check the number or refresh to try again.",
        ));
    }
    Ok(json!(Observation {
        pending: observed_at.is_none(),
        observed_at,
        data: data.map(|data| data.0)
    }))
}

pub(in crate::mira) async fn expire(pool: &PgPool) -> Result<(), Error> {
    sqlx::query(
        "DELETE FROM mira_git_reads WHERE created_at<now()-interval '12 minutes'",
    )
    .execute(pool)
    .await?;
    Ok(())
}
