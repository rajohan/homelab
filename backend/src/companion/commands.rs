use super::{
    actions::{Comparison, ComputerTarget, Operation, Unavailable, control},
    consent, device,
};
use crate::{Error, browser::image::Image};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    access_id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Finish {
    access_id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
    command_id: Uuid,
    result: Value,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Element<'a> {
    token: &'a str,
    label: &'a str,
    role: &'a str,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation<'a> {
    observation_id: Uuid,
    #[schemars(range(min = 1, max = 8192))]
    width: Option<usize>,
    #[schemars(range(min = 1, max = 8192))]
    height: Option<usize>,
    #[serde(borrow)]
    content: Option<[Image<&'a str>; 1]>,
    background: Option<bool>,
    #[schemars(length(max = 200))]
    #[serde(borrow)]
    elements: Option<Vec<Element<'a>>>,
    coordinate_input: Option<bool>,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Choice<'a> {
    id: Uuid,
    label: &'a str,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Choices<'a> {
    #[schemars(length(max = 64))]
    #[serde(borrow)]
    windows: Vec<Choice<'a>>,
}

/// Window lists and comparisons never return input authority or pixels.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
enum ReadResult<'a> {
    Frame(#[serde(borrow)] Observation<'a>),
    Choices(#[serde(borrow)] Choices<'a>),
    Comparison(Comparison),
    Unavailable(Unavailable),
}

pub(super) fn observation_schema() -> Value {
    crate::mcp::input_schema::<ReadResult>()
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Delivered {
    Confirmed,
    Partial,
    Unverified,
    Refused,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Effect<'a, T> {
    effect: T,
    /// Fully dispatched steps. Partial may include part of the next step.
    #[serde(rename = "sentSteps")]
    #[schemars(range(max = 6))]
    sent_steps: Option<u8>,
    #[serde(borrow)]
    observation: Option<Observation<'a>>,
}

pub(super) type CompletedEffect<'a> = Effect<'a, Delivered>;

fn result(
    action: &str,
    data: &Value,
    count: Option<i16>,
    automatic: bool,
) -> Result<Option<Uuid>, Error> {
    let invalid = || Error::bad("Invalid companion command result.");
    let o = if action == "observe" {
        match ReadResult::deserialize(data)? {
            ReadResult::Frame(frame) => frame,
            ReadResult::Choices(list) => {
                let mut ids = HashSet::new();
                if list.windows.len() > 64
                    || list.windows.iter().any(|w| {
                        w.id.is_nil()
                            || !ids.insert(w.id)
                            || w.label.trim().is_empty()
                            || w.label.encode_utf16().count() > 128
                            || w.label.chars().any(char::is_control)
                    })
                {
                    return Err(invalid());
                }
                return Ok(None);
            }
            ReadResult::Unavailable(value) => {
                if data != &json!(value) {
                    return Err(invalid());
                }
                return Ok(None);
            }
            ReadResult::Comparison(value) => {
                if data != &json!(value) {
                    return Err(invalid());
                }
                return Ok(None);
            }
        }
    } else {
        let outcome = Effect::<&str>::deserialize(data)?;
        if let Some(count) = count {
            let sent = usize::from(outcome.sent_steps.ok_or_else(invalid)?);
            let valid =
                super::actions::sequence_result(outcome.effect, sent, count as usize);
            if !valid
                || outcome
                    .observation
                    .as_ref()
                    .is_some_and(|o| o.background == Some(true))
            {
                return Err(invalid());
            }
        } else if data.get("sentSteps").is_some() {
            return Err(invalid());
        }
        if outcome.effect != "unknown" {
            Delivered::deserialize(&data["effect"]).map_err(|_| invalid())?;
        }
        let Some(observation) = outcome.observation else {
            return Ok(None);
        };
        let fresh = matches!(outcome.effect, "confirmed" | "unverified")
            || automatic && matches!(outcome.effect, "refused" | "partial");
        if !fresh || matches!(action, "point" | "highlight") {
            return Err(invalid());
        }
        observation
    };
    let has_controls = o.elements.as_ref().is_some_and(|e| !e.is_empty());
    if let Some(elements) = o.elements {
        let mut seen = HashSet::new();
        if elements.len() > 200
            || elements.iter().any(|e| {
                !control(e.token, e.role, o.background == Some(true))
                    || e.role.encode_utf16().count() > 64
                    || e.label.encode_utf16().count() > 128
                    || !seen.insert(e.token)
            })
        {
            return Err(invalid());
        }
    }
    if o.observation_id.is_nil()
        || o.background == Some(true) && o.coordinate_input != Some(false)
    {
        return Err(invalid());
    }
    match (o.content, o.width, o.height) {
        (Some([image]), Some(width), Some(height)) => image.check(width, height)?,
        (None, None, None) if has_controls && o.coordinate_input == Some(false) => (),
        _ => return Err(invalid()),
    }
    Ok(Some(o.observation_id))
}

pub(super) async fn withdraw(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<bool, Error> {
    // The active-command index permits only one receipt per grant. The
    // executor waits on that receipt, while the PC waits on the grant ID.
    let Some(receipt) = sqlx::query_scalar::<_, Uuid>(
        "UPDATE mira_computer_commands
         SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,
             payload=NULL,result=NULL,observation_id=NULL,finished_at=clock_timestamp()
         WHERE owner=$1 AND access_id=$2 AND state IN ('queued','claimed','completed')
         RETURNING id",
    )
    .bind(owner)
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(false);
    };
    super::wake::signal(db, receipt).await?;
    Ok(true)
}

async fn retire(db: &mut PgConnection, owner: &str, id: Uuid) -> Result<(), Error> {
    if withdraw(db, owner, id).await? {
        sqlx::query("UPDATE mira_computer_access SET state='stopped',stopped_at=clock_timestamp() WHERE id=$1 AND owner=$2 AND state<>'stopped'").bind(id).bind(owner).execute(db).await?;
    }
    Ok(())
}
async fn bound(
    db: &mut PgConnection,
    owner: &str,
    dev: Uuid,
    b: &Binding,
) -> Result<Option<PgRow>, Error> {
    let Some(first) = consent::read(db, owner, b.access_id).await? else {
        return Ok(None);
    };
    if first.try_get::<Uuid, _>("computerId")? != dev {
        return Ok(None);
    }
    // The executor can finish a run independently. Fence both the live run and receipts before disclosing a payload.
    sqlx::query("SELECT id FROM mira_runs WHERE id=$1 OR id IN (SELECT run_id FROM mira_computer_commands WHERE access_id=$2 AND state IN ('queued','claimed','completed')) ORDER BY id FOR SHARE").bind(first.try_get::<Uuid,_>("runId")?).bind(b.access_id).fetch_all(&mut *db).await?;
    sqlx::query("SELECT t.id FROM mira_tool_receipts t JOIN mira_computer_commands c ON c.id=t.id WHERE c.access_id=$1 AND c.state IN ('queued','claimed','completed') ORDER BY t.id FOR SHARE OF t").bind(b.access_id).fetch_all(&mut *db).await?;
    Ok(consent::read(db, owner, b.access_id).await?.filter(|r| {
        r.get::<bool, _>("available")
            && r.get::<&str, _>("state") == "active"
            && r.get::<Uuid, _>("computerId") == dev
            && r.get::<Uuid, _>("connectionId") == b.connection_id
            && r.get::<Option<Uuid>, _>("targetId") == Some(b.target_id)
    }))
}
pub(super) async fn reconcile(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    let items:Vec<(Uuid,bool)>=sqlx::query_as("SELECT access_id,expires_at<=clock_timestamp() FROM mira_computer_commands WHERE owner=$1 AND state IN ('queued','claimed','completed') ORDER BY id").bind(owner).fetch_all(&mut *db).await?;
    for (id, expired) in items {
        if expired
            || !consent::read(db, owner, id).await?.is_some_and(|r| {
                r.get::<bool, _>("available") && r.get::<&str, _>("state") == "active"
            })
        {
            retire(db, owner, id).await?;
        }
    }
    Ok(())
}

/// The caller holds a write lock on the run until the new guidance is
/// delivered. Enqueue and pickup both hold a share lock on that same run.
/// Refuse pending sequences before the message stops counting as in flight,
/// even if its transaction began before the command or clocks disagree.
pub(crate) async fn supersede_sequences(
    db: &mut PgConnection,
    run: Uuid,
    owner: &str,
    lease: Uuid,
) -> Result<(), Error> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        "UPDATE mira_computer_commands SET state='completed', payload=NULL,
            result=jsonb_build_object('effect','refused','sentSteps',0), finished_at=clock_timestamp()
         WHERE run_id=$1 AND owner=$2 AND run_lease=$3 AND state='queued' AND action='sequence'
         RETURNING id",
    )
    .bind(run)
    .bind(owner)
    .bind(lease)
    .fetch_all(&mut *db)
    .await?;
    for id in ids {
        super::wake::signal(db, id).await?;
    }
    Ok(())
}

pub(super) async fn claim(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let b: Binding = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(b.connection_id)).await?;
    reconcile(&mut tx, &owner).await?;
    let mut command = Value::Null;
    if let Some(grant)=bound(&mut tx,&owner,dev,&b).await? && let Some(row)=sqlx::query(
        "SELECT c.id,c.payload,((c.action='press' AND r.provider_turn='computer:'||r.id::text
            AND (r.created_at<=clock_timestamp()-interval '3 seconds'
                OR EXISTS(SELECT FROM mira_chat_inputs WHERE run_id=r.id)))
            OR (c.action='sequence' AND (c.created_at<=clock_timestamp()-interval '3 seconds'
                OR EXISTS(SELECT FROM mira_chat_inputs WHERE run_id=r.id AND owner=r.owner AND state IN ('pending','sending'))))) IS TRUE AS stale
         FROM mira_computer_commands c JOIN mira_runs r ON r.id=c.run_id
         WHERE c.owner=$1 AND c.access_id=$2 AND c.connection_id=$3 AND c.target_id=$4
            AND c.state='queued' AND c.expires_at>clock_timestamp() FOR UPDATE OF c")
        .bind(&owner).bind(b.access_id).bind(b.connection_id).bind(b.target_id).fetch_optional(&mut *tx).await?{
        let op:Operation=serde_json::from_value(row.try_get("payload")?)?;
        if op.permitted(grant.try_get("mode")?,grant.try_get("scope")?,grant.try_get("automatic")?){
            let id:Uuid=row.try_get("id")?;
            if row.try_get::<bool,_>("stale")? {
                // A short navigation command or sequence became obsolete before pickup.
                // It never reached Windows. Keep the existing sharing session.
                sqlx::query("UPDATE mira_computer_commands SET state='completed',payload=NULL,
                    result=CASE WHEN action='sequence' THEN jsonb_build_object('effect','refused','sentSteps',0)
                           ELSE jsonb_build_object('effect','refused') END,finished_at=clock_timestamp() WHERE id=$1")
                    .bind(id).execute(&mut *tx).await?;
                super::wake::signal(&mut tx,id).await?;
                tx.commit().await?;
                return Ok(json!({"command": null}));
            }
            // The payload is wiped at claim. A nil marker distinguishes a list
            // from a comparison (always a non-nil ID) and a regular read (NULL).
            // The marker is cleared on completion, before the row can authorize input.
            let compare = match op {
                Operation::Observe(ref options) if matches!(options.target, Some(ComputerTarget::Windows)) => Some(Uuid::nil()),
                Operation::Observe(ref options) => options.changes_since,
                Operation::Input(_) => None,
            };
            let ttl:Option<i32>=sqlx::query_scalar("UPDATE mira_computer_commands SET state='claimed',payload=NULL,observation_id=$2,claimed_at=clock_timestamp(),expires_at=least(expires_at,clock_timestamp()+interval '10 seconds') WHERE id=$1 AND state='queued' AND expires_at>clock_timestamp()
                RETURNING greatest(0,floor(extract(epoch FROM (expires_at-clock_timestamp()))*1000))::int").bind(id).bind(compare).fetch_optional(&mut *tx).await?;
            if let Some(ms)=ttl.filter(|ms|*ms>0){command=json!({"commandId":id,"accessId":b.access_id,"connectionId":b.connection_id,"targetId":b.target_id,"validForMs":ms.min(10_000),"operation":op});}
            else{retire(&mut tx,&owner,b.access_id).await?;}
        }
    }
    tx.commit().await?;
    Ok(json!({"command":command}))
}
pub(super) async fn finish(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let f: Finish = serde_json::from_value(input)?;
    let b = Binding {
        access_id: f.access_id,
        connection_id: f.connection_id,
        target_id: f.target_id,
    };
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(b.connection_id)).await?;
    let mut accepted = false;
    if let Some(grant)=bound(&mut tx,&owner,dev,&b).await? && let Some((action,marker,count))=sqlx::query_as::<_,(String,Option<Uuid>,Option<i16>)>("SELECT action, observation_id, step_count FROM mira_computer_commands WHERE id=$1 AND owner=$2 AND access_id=$3 AND connection_id=$4 AND target_id=$5 AND state='claimed' FOR UPDATE")
       .bind(f.command_id).bind(&owner).bind(b.access_id).bind(b.connection_id).bind(b.target_id).fetch_optional(&mut *tx).await?{
        if marker.is_some_and(|id| !id.is_nil()) != f.result.get("comparison").is_some() ||
           (marker == Some(Uuid::nil())) != f.result.get("windows").is_some() ||
           (f.result.get("unavailable").is_some() && !grant.try_get::<bool,_>("automatic")? && grant.try_get::<&str,_>("scope")? != "window") {
            return Err(Error::bad("The result does not match the computer request."));
        }
        let observed=result(&action,&f.result,count,grant.try_get("automatic")?)?;
        if f.result["effect"]!="unknown"{accepted=sqlx::query("UPDATE mira_computer_commands SET state='completed',result=$1,observation_id=$2,finished_at=clock_timestamp() WHERE id=$3 AND state='claimed' AND expires_at>clock_timestamp()")
            .bind(&f.result).bind(observed).bind(f.command_id).execute(&mut *tx).await?.rows_affected()==1;}
        if !accepted{retire(&mut tx,&owner,b.access_id).await?;}
    }
    if accepted {
        super::wake::signal(&mut tx, f.command_id).await?;
    }
    tx.commit().await?;
    if accepted
        && let Some(image) = f
            .result
            .pointer("/content/0")
            .or_else(|| f.result.pointer("/observation/content/0"))
    {
        crate::browser::preview::remember(
            crate::browser::preview::Binding {
                owner,
                access: b.access_id,
                process: b.connection_id,
                epoch: b.target_id,
                command: f.command_id,
            },
            image,
        );
    }
    Ok(json!({"commandId":f.command_id,"accepted":accepted}))
}
