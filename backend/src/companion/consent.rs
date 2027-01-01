use super::{device, operator::Mode};
use crate::Error;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Connection {
    connection_id: Uuid,
    #[serde(default)]
    chat_control: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    connection_id: Uuid,
    id: Uuid,
    target_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Permit {
    connection_id: Uuid,
    id: Uuid,
    target_id: Uuid,
    mode: Mode,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Id {
    pub(super) id: Uuid,
}

pub(super) async fn read(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<Option<PgRow>, Error> {
    Ok(
        sqlx::query(concat!(include_str!("access.sql"), " AND g.id=$2"))
            .bind(owner)
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}
// The Windows consent window reads UTC milliseconds. Truncate sub-millisecond
// precision so a displayed deadline never extends the database grant.
fn deadline(row: &PgRow, field: &str) -> Result<String, Error> {
    Ok(row
        .try_get::<DateTime<Utc>, _>(field)?
        .to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub(super) fn summary(row: &PgRow) -> Result<Value, Error> {
    let effective = match row.try_get::<&str, _>("state")? {
        "stopped" => "stopped",
        _ if row.try_get::<bool, _>("expired")? => "expired",
        _ if !row.try_get::<bool, _>("available")? => "unavailable",
        state => state,
    };
    Ok(json!(super::output::Access {
        id: row.try_get("id")?,
        computer_id: row.try_get("computerId")?,
        run_id: row.try_get("runId")?,
        state: serde_json::from_value(json!(effective))?,
        mode: serde_json::from_value(json!(row.try_get::<&str, _>("mode")?))?,
        expires_at: deadline(row, "expiresAt")?,
        keep_open: row.try_get("keepOpen")?,
        automatic: row.try_get("automatic")?,
        scope: super::output::SharedScope::from_row(row.try_get("scope")?)?,
    }))
}
async fn current(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
    dev: Uuid,
    conn: Uuid,
    state: &str,
) -> Result<PgRow, Error> {
    let row = read(db, owner, id).await?.ok_or_else(device::refused)?;
    if !row.try_get::<bool, _>("available")?
        || row.try_get::<&str, _>("state")? != state
        || row.try_get::<Uuid, _>("computerId")? != dev
        || row.try_get::<Uuid, _>("connectionId")? != conn
    {
        return Err(device::refused());
    }
    Ok(row)
}
pub(super) async fn call(
    pool: &PgPool,
    token: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    let result = match op {
        "access/pending" => {
            let Connection {
                connection_id,
                chat_control,
            } = serde_json::from_value(input)?;
            let (dev, owner) =
                device::require(&mut tx, token, Some(connection_id)).await?;
            sqlx::query("UPDATE mira_computers SET chat_control=$3 WHERE id=$1 AND connection_id=$2 AND chat_control<>$3")
                .bind(dev).bind(connection_id).bind(chat_control).execute(&mut *tx).await?;
            let id:Option<Uuid>=sqlx::query_scalar("SELECT id FROM mira_computer_access WHERE computer_id=$1 AND owner=$2 AND connection_id=$3 AND state='pending' LIMIT 1")
                .bind(dev).bind(&owner).bind(connection_id).fetch_optional(&mut *tx).await?;
            let mut request = Value::Null;
            if let Some(id) = id
                && let Some(row) = read(&mut tx, &owner, id).await?
                && row.try_get::<bool, _>("available")?
            {
                request = summary(&row)?;
                request["consentExpiresAt"] = json!(deadline(&row, "consentExpiresAt")?);
            }
            json!({"request":request})
        }
        "access/accept" => {
            let Target {
                id,
                connection_id,
                target_id,
            } = serde_json::from_value(input)?;
            let (dev, owner) =
                device::require(&mut tx, token, Some(connection_id)).await?;
            current(&mut tx, &owner, id, dev, connection_id, "pending").await?;
            sqlx::query("UPDATE mira_computer_access SET state='active',target_id=$1,accepted_at=clock_timestamp() WHERE id=$2")
                .bind(target_id).bind(id).execute(&mut *tx).await?;
            super::wake::signal(&mut tx, id).await?;
            crate::event_as(
                &mut tx,
                &owner,
                &format!("computer:{dev}"),
                "computer.access_accepted",
                &id.to_string(),
            )
            .await?;
            summary(
                &read(&mut tx, &owner, id)
                    .await?
                    .ok_or_else(device::refused)?,
            )?
        }
        "access/permit" => {
            let Permit {
                id,
                connection_id,
                target_id,
                mode,
            } = serde_json::from_value(input)?;
            let (dev, owner) =
                device::require(&mut tx, token, Some(connection_id)).await?;
            let row = current(&mut tx, &owner, id, dev, connection_id, "active").await?;
            let actual: &str = row.try_get("mode")?;
            let valid: i32 = row.try_get("validForMs")?;
            if valid <= 0
                || row.try_get::<Option<Uuid>, _>("targetId")? != Some(target_id)
                || (mode == Mode::Control && actual != "control")
            {
                return Err(device::refused());
            }
            json!({"id":id,"connectionId":connection_id,"targetId":target_id,"mode":actual,"validForMs":valid})
        }
        "access/stop" => {
            let Id { id } = serde_json::from_value(input)?;
            let (dev, owner) = device::require(&mut tx, token, None).await?;
            stop(&mut tx, &owner, id, Some(dev), &format!("computer:{dev}")).await?;
            json!({"stopped":true})
        }
        _ => return Err(Error::missing("Unknown local consent operation.")),
    };
    tx.commit().await?;
    Ok(result)
}
pub(super) async fn stop(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    id: Uuid,
    dev: Option<Uuid>,
    actor: &str,
) -> Result<(), Error> {
    let exists:Option<String>=sqlx::query_scalar("SELECT state FROM mira_computer_access WHERE id=$1 AND owner=$2 AND ($3::uuid IS NULL OR computer_id=$3) FOR UPDATE")
        .bind(id).bind(owner).bind(dev).fetch_optional(&mut **tx).await?;
    if exists.is_none() {
        return Ok(());
    }
    super::commands::withdraw(tx, owner, id).await?;
    if exists.as_deref() != Some("stopped") {
        sqlx::query("UPDATE mira_computer_access SET state='stopped',stopped_at=clock_timestamp() WHERE id=$1 AND owner=$2").bind(id).bind(owner).execute(&mut **tx).await?;
        super::wake::signal(tx, id).await?;
        crate::event_as(tx, owner, actor, "computer.access_stopped", &id.to_string())
            .await?;
    }
    Ok(())
}
