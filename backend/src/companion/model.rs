//! A direct chat addresses one pinned PC. Only that PC can start its local supervisor.
use super::{
    Empty,
    actions::{Input, Operation},
    commands, consent, device,
    operator::{self, Request},
};
use crate::{Error, mira::authority::RunPrincipal};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction, postgres::PgRow};
use tokio::time::{Duration, Instant, sleep_until};
use uuid::Uuid;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Wait {
    #[schemars(range(max = 60))]
    wait_seconds: Option<u8>,
}

pub(crate) fn handles(op: &str) -> bool {
    matches!(
        op,
        "mira_computer_observe"
            | "mira_computer_input"
            | "mira_computer_wait"
            | "mira_live_assistance_finish"
    )
}
fn inactive() -> Error {
    Error::precondition("The computer grant or its active run is no longer available.")
}

enum Access {
    Active(PgRow),
    Pending(Uuid),
    Stopped,
    Offline,
    Waiting,
    Choose,
}
impl Access {
    fn summary(&self) -> Result<super::output::Status, Error> {
        use super::output::{SharedScope, Status};
        Ok(match self {
            Self::Active(row) => Status::Ready {
                mode: serde_json::from_value(json!(row.try_get::<&str, _>("mode")?))?,
                scope: SharedScope::from_row(row.try_get("scope")?)?,
            },
            Self::Pending(_) => Status::Pending,
            Self::Stopped => Status::Stopped,
            Self::Offline => Status::Offline,
            Self::Waiting => Status::Waiting,
            Self::Choose => Status::ChooseComputer,
        })
    }
}

async fn current_run(
    db: &mut PgConnection,
    who: &RunPrincipal,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar("SELECT r.settings->>'computer' FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$1 AND r.lease_token=$2 AND r.owner=$3 AND c.id=$4 AND r.manual AND r.automation_id IS NULL AND r.task_id IS NULL
        AND r.ceiling_conversation_id IS NULL AND c.parent_run_id IS NULL
        AND r.settings->>'computer' IS NOT DISTINCT FROM c.settings->>'computer'
        AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp() AND c.deleted_at IS NULL AND c.archived_at IS NULL
        AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())
        AND NOT EXISTS(SELECT FROM mira_switches s WHERE s.owner=r.owner AND s.key='autonomy' AND NOT s.enabled) FOR SHARE OF r")
        .bind(who.id()).bind(who.lease()).bind(who.owner()).bind(who.chat()).fetch_optional(db).await?.ok_or_else(inactive)
}
async fn access(db: &mut PgConnection, who: &RunPrincipal) -> Result<Access, Error> {
    let last=sqlx::query("SELECT g.id,g.run_id=$1 OR g.stopped_at>=active.started_at AS final_decision,
        (active.settings->>'computer' IS NULL OR active.settings->>'computer'=g.computer_id::text) AS selected FROM mira_computer_access g
        JOIN mira_runs origin ON origin.id=g.run_id AND origin.owner=g.owner JOIN mira_runs active ON active.id=$1 AND active.owner=g.owner
        WHERE g.owner=$2 AND (g.run_id=active.id OR (g.keep_open AND origin.conversation_id=active.conversation_id))
        ORDER BY g.created_at DESC,g.id DESC LIMIT 1").bind(who.id()).bind(who.owner()).fetch_optional(&mut *db).await?;
    if let Some(last) = last {
        let row = consent::read(db, who.owner(), last.get("id"))
            .await?
            .ok_or_else(inactive)?;
        if row.get::<bool, _>("available")
            && (row.get::<bool, _>("keepOpen")
                || row.get::<Uuid, _>("runLease") == who.lease())
        {
            if !last.get::<bool, _>("selected") {
                return Ok(Access::Stopped);
            }
            return Ok(if row.get::<&str, _>("state") == "active" {
                Access::Active(row)
            } else {
                Access::Pending(row.try_get("id")?)
            });
        }
        if last.get::<Option<bool>, _>("final_decision") == Some(true) {
            return Ok(Access::Stopped);
        }
    }
    Ok(Access::Waiting)
}

async fn status(pool: &PgPool, who: &RunPrincipal) -> Result<Access, Error> {
    let mut tx = pool.begin().await?;
    let target = current_run(&mut tx, who).await?;
    let state = selected(&mut tx, who, target, false).await?;
    tx.commit().await?;
    Ok(state)
}

// The caller holds the owner lock when a reservation is permitted.
async fn selected(
    tx: &mut Transaction<'_, Postgres>,
    who: &RunPrincipal,
    target: Option<String>,
    start: bool,
) -> Result<Access, Error> {
    let mut state = access(tx, who).await?;
    if matches!(state, Access::Waiting) {
        let Some(id) = target.as_deref().and_then(|s| Uuid::try_parse(s).ok()) else {
            return Ok(if target.as_deref() == Some("off") {
                Access::Stopped
            } else {
                Access::Choose
            });
        };
        let pc=sqlx::query("SELECT version,platform,companion_version,chat_control,
            (connection_expires_at>clock_timestamp()) IS TRUE AS connected FROM mira_computers
            WHERE owner=$1 AND id=$2 AND state='paired' AND expires_at>clock_timestamp() AND platform='win32'")
            .bind(who.owner()).bind(id).fetch_optional(&mut **tx).await?;
        let Some(pc) = pc else {
            return Ok(Access::Choose);
        };
        if !pc.get::<bool, _>("connected") {
            return Ok(Access::Offline);
        }
        if start {
            if !super::sharing_compatible(&pc)? {
                return Err(Error::precondition(
                    "Update the selected Windows app to the dashboard version first.",
                ));
            }
            if !pc.get::<bool, _>("chat_control") {
                return Err(Error::precondition(
                    "In the selected Windows app, save the PC in Chat settings once to enable computer use.",
                ));
            }
            let steering:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_chat_inputs WHERE run_id=$1 AND owner=$2 AND state IN ('pending','sending'))")
                .bind(who.id()).bind(who.owner()).fetch_one(&mut **tx).await?;
            if steering {
                return Err(Error::conflict(
                    "Read the latest operator message before starting computer use.",
                ));
            }
            let request = operator::reserve(
                tx,
                who.owner(),
                &format!("mira:{}", who.id()),
                Request::chat(id, pc.get("version"), who.id()),
                true,
            )
            .await?;
            state = Access::Pending(serde_json::from_value(request["id"].clone())?);
        }
    }
    Ok(state)
}

// Only the first fresh observation can start a session. Input, comparisons,
// status polling and resumed watches never reopen a stopped session.
async fn await_selection(
    pool: &PgPool,
    who: &RunPrincipal,
    wake: &mut super::wake::Wake,
    mut state: Access,
) -> Result<(), Error> {
    let until = Instant::now() + Duration::from_secs(12);
    if let Access::Pending(pending) = state {
        while matches!(state, Access::Pending(_)) && Instant::now() < until {
            wake.wait(
                pending,
                until.min(Instant::now() + Duration::from_millis(300)),
            )
            .await;
            state = status(pool, who).await?;
        }
        if matches!(state, Access::Pending(_)) {
            let mut tx = pool.begin().await?;
            device::lock_owner(&mut tx, who.owner()).await?;
            if let Some(row) = consent::read(&mut tx, who.owner(), pending).await?
                && row.get::<bool, _>("automatic")
                && row.get::<Uuid, _>("runId") == who.id()
            {
                consent::stop(
                    &mut tx,
                    who.owner(),
                    pending,
                    None,
                    &format!("mira:{}", who.id()),
                )
                .await?;
            }
            tx.commit().await?;
        }
    }
    match state {
        Access::Active(_) => Ok(()),
        Access::Choose => Err(Error::precondition(
            "Choose a paired Windows PC in Chat settings.",
        )),
        Access::Offline => Err(Error::precondition(
            "The PC selected for this chat is offline. Open Homelab on that PC.",
        )),
        Access::Stopped => Err(Error::precondition(
            "Computer use is off or stopped. Do not try again in this run.",
        )),
        _ => Err(Error::precondition(
            "The selected PC did not start computer use. Check that the Windows session is unlocked.",
        )),
    }
}

async fn wait(pool: &PgPool, who: &RunPrincipal, options: Wait) -> Result<Value, Error> {
    let seconds = options.wait_seconds.unwrap_or(0);
    if seconds > 60 {
        return Err(Error::bad("Wait time exceeds one minute."));
    }
    let until = Instant::now() + Duration::from_secs(seconds.into());
    let mut wake = if seconds > 0 {
        Some(super::wake::Wake::listen(pool).await)
    } else {
        None
    };
    loop {
        let access = status(pool, who).await?;
        if Instant::now() >= until {
            return Ok(json!(access.summary()?));
        }
        match (&access, &mut wake) {
            (Access::Pending(id), Some(wake)) => {
                wake.wait(*id, until.min(Instant::now() + Duration::from_secs(1)))
                    .await
            }
            (Access::Waiting, _) => {
                sleep_until(until.min(Instant::now() + Duration::from_millis(250))).await
            }
            _ => return Ok(json!(access.summary()?)),
        }
    }
}

async fn enqueue(
    pool: &PgPool,
    who: &RunPrincipal,
    rid: Uuid,
    op: &Operation,
    wake: &mut super::wake::Wake,
) -> Result<Uuid, Error> {
    let mut start = matches!(op, Operation::Observe(o) if o.changes_since.is_none());
    let tool = if matches!(op, Operation::Observe(_)) {
        "mira_computer_observe"
    } else {
        "mira_computer_input"
    };
    let (mut tx, grant) = loop {
        let mut tx = pool.begin().await?;
        device::lock_owner(&mut tx, who.owner()).await?;
        let target = current_run(&mut tx, who).await?;
        let receipt=sqlx::query("SELECT id FROM mira_tool_receipts WHERE id=$1 AND run_id=$2 AND state='running' AND tool=$3 FOR SHARE")
            .bind(rid).bind(who.id()).bind(tool).fetch_optional(&mut *tx).await?;
        if receipt.is_none() {
            return Err(inactive());
        }
        commands::reconcile(&mut tx, who.owner()).await?;
        let state = selected(&mut tx, who, target, start).await?;
        if let Access::Active(grant) = state {
            break (tx, grant);
        }
        tx.commit().await?;
        if !start {
            return Err(inactive());
        }
        // Wait without holding any locks. Recheck the run, receipt and
        // access after acceptance. A stopped invitation cannot reopen.
        await_selection(pool, who, wake, state).await?;
        start = false;
    };
    let id = grant.try_get::<Uuid, _>("id")?;
    let connection = grant.try_get::<Uuid, _>("connectionId")?;
    let target = grant
        .try_get::<Option<Uuid>, _>("targetId")?
        .ok_or_else(inactive)?;
    if !op.permitted(
        grant.try_get("mode")?,
        grant.try_get("scope")?,
        grant.try_get("automatic")?,
    ) {
        if let Operation::Input(input) = op {
            input.check_arguments().map_err(Error::bad)?;
        }
        return Err(Error::forbidden(
            "This action is not available for the shared surface.",
        ));
    }
    if let Operation::Observe(options) = op
        && options.changes_since.is_some()
        && sqlx::query_scalar::<_,bool>(
            "SELECT run_id=$2 AND run_lease=$3 FROM mira_computer_commands
             WHERE access_id=$1 AND state='consumed' ORDER BY created_at DESC,id DESC LIMIT 1"
        ).bind(id).bind(who.id()).bind(who.lease()).fetch_optional(&mut *tx).await? != Some(true)
    {
        return Err(Error::precondition("Start with a fresh observation in this run."));
    }
    let step_count = if let Operation::Input(Input::Sequence { steps, .. }) = op {
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM mira_chat_inputs WHERE run_id=$1 AND owner=$2 AND state IN ('pending','sending'))")
            .bind(who.id()).bind(who.owner()).fetch_one(&mut *tx).await?
        {
            return Err(Error::precondition("Read the operator's new instructions before acting."));
        }
        Some(steps.len() as i16)
    } else {
        None
    };
    if let Operation::Input(input) = op {
        let used=sqlx::query("UPDATE mira_computer_commands SET observation_id=NULL WHERE owner=$1 AND run_id=$2 AND run_lease=$3 AND access_id=$4
             AND connection_id=$5 AND target_id=$6 AND state='consumed' AND observation_id=$7 AND created_at>clock_timestamp()-interval '1 minute'")
            .bind(who.owner()).bind(who.id()).bind(who.lease()).bind(id).bind(connection).bind(target).bind(input.observation()).execute(&mut *tx).await?;
        if used.rows_affected() != 1 {
            return Err(Error::precondition(
                "Observe the shared screen again before sending input.",
            ));
        }
    }
    // Direct chat runs one command at a time per grant. The partial unique
    // index serializes that work. Bound outstanding data and replay IDs,
    // independently of how fast a PC completes observations or gestures.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:computer-command-capacity',0))").execute(&mut *tx).await?;
    let added=sqlx::query("WITH timing AS MATERIALIZED (SELECT clock_timestamp() AS at)
        INSERT INTO mira_computer_commands(id,owner,run_id,run_lease,access_id,connection_id,target_id,action,payload,step_count,created_at,expires_at)
        SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,at,at+interval '15 seconds' FROM timing
        WHERE (SELECT count(*) FROM mira_computer_commands WHERE state IN ('queued','claimed','completed'))<32
        AND (SELECT count(*) FROM mira_computer_commands WHERE owner=$2 AND state IN ('queued','claimed','completed'))<8
        AND (SELECT count(*) FROM mira_computer_commands WHERE access_id=$5)<16384 ON CONFLICT DO NOTHING")
        .bind(rid).bind(who.owner()).bind(who.id()).bind(who.lease()).bind(id).bind(connection).bind(target).bind(op.action()).bind(serde_json::to_value(op)?).bind(step_count).execute(&mut *tx).await?;
    if added.rows_affected() != 1 {
        return Err(Error::precondition(
            "The computer is busy or has reached its command limit.",
        ));
    }
    super::wake::signal(&mut tx, id).await?;
    tx.commit().await?;
    Ok(id)
}

/// The receipt and command are completed together. No pixels, typed text or element labels enter Activity.
async fn take(
    pool: &PgPool,
    who: &RunPrincipal,
    rid: Uuid,
    grant: Uuid,
) -> Result<Option<Value>, Error> {
    let mut tx = pool.begin().await?;
    device::lock_owner(&mut tx, who.owner()).await?;
    current_run(&mut tx, who).await?;
    let receipt=sqlx::query("SELECT id FROM mira_tool_receipts WHERE id=$1 AND run_id=$2 AND state='running' FOR UPDATE")
        .bind(rid).bind(who.id()).fetch_optional(&mut *tx).await?;
    if receipt.is_none() {
        return Err(inactive());
    }
    commands::reconcile(&mut tx, who.owner()).await?;
    let row=sqlx::query("SELECT state,result,action,step_count FROM mira_computer_commands WHERE id=$1 AND owner=$2 AND run_id=$3 AND run_lease=$4 AND access_id=$5 FOR UPDATE")
        .bind(rid).bind(who.owner()).bind(who.id()).bind(who.lease()).bind(grant).fetch_one(&mut *tx).await?;
    let result = match row.get::<&str, _>("state") {
        "queued" | "claimed" => None,
        "completed" => {
            let data: Value = row.try_get("result")?;
            let summary = match row.try_get::<&str, _>("action")? {
                "observe" if data.get("windows").is_some() => {
                    "Listed available windows.".to_owned()
                }
                "observe" if data.get("unavailable").is_some() => {
                    "Waiting for the shared window to be visible and steady.".to_owned()
                }
                "observe" if data.get("comparison").is_some() => {
                    format!(
                        "Shared screen comparison: {}.",
                        data["comparison"].as_str().ok_or_else(inactive)?
                    )
                }
                "observe" if data["content"].is_null() => {
                    "Read the shared window's controls.".to_owned()
                }
                "observe" => format!(
                    "Observed the shared screen ({} × {} pixels).",
                    data["width"], data["height"]
                ),
                "point" | "highlight" => format!(
                    "Visual guide: {}.",
                    data["effect"].as_str().ok_or_else(inactive)?
                ),
                "sequence" => format!(
                    "Windows sent {} of {} steps ({}).",
                    data["sentSteps"].as_u64().ok_or_else(inactive)?,
                    row.try_get::<i16, _>("step_count")?,
                    data["effect"].as_str().ok_or_else(inactive)?
                ),
                _ if data["effect"] == "unverified"
                    && data["observation"].is_object() =>
                {
                    "Returned the window state for verification.".to_owned()
                }
                _ => format!(
                    "Computer input: {}.",
                    data["effect"].as_str().ok_or_else(inactive)?
                ),
            };
            // A new observation supersedes every earlier one on the device, even
            // when it came back with a previous action or a different run.
            if row.get::<&str, _>("action") == "observe"
                || !data["observation"]["observationId"].is_null()
            {
                sqlx::query("UPDATE mira_computer_commands SET observation_id=NULL WHERE access_id=$1 AND owner=$2 AND observation_id IS NOT NULL AND state='consumed'")
                    .bind(grant).bind(who.owner()).execute(&mut *tx).await?;
            }
            sqlx::query("UPDATE mira_computer_commands SET state='consumed',result=NULL WHERE id=$1").bind(rid).execute(&mut *tx).await?;
            sqlx::query("UPDATE mira_tool_receipts SET state='succeeded',command_record=$2,finished_at=clock_timestamp() WHERE id=$1").bind(rid)
                .bind(crate::mira::tool_evidence("tool","Computer access","",&summary,false)).execute(&mut *tx).await?;
            Some(data)
        }
        state => {
            let message = if state == "refused" {
                "Computer input was not delivered."
            } else {
                "Computer outcome is unknown. Inspect the screen before continuing."
            };
            let status = if state == "refused" {
                "failed"
            } else {
                "unknown"
            };
            sqlx::query("UPDATE mira_tool_receipts SET state=$2,message=$3,finished_at=clock_timestamp() WHERE id=$1").bind(rid).bind(status).bind(message).execute(&mut *tx).await?;
            tx.commit().await?;
            return Err(Error::precondition(message));
        }
    };
    tx.commit().await?;
    Ok(result)
}
async fn command(
    pool: &PgPool,
    who: &RunPrincipal,
    rid: Uuid,
    action: Operation,
) -> Result<Value, Error> {
    // Subscribe before reserving the PC or enqueueing. An active grant
    // needs no second transaction just to check its status before enqueue.
    let mut wake = super::wake::Wake::listen(pool).await;
    let grant = enqueue(pool, who, rid, &action, &mut wake).await?;
    loop {
        // The result signal is committed with the receipt. Avoid racing
        // the PC for the owner lock by polling an empty result on dispatch.
        // A missed notification still falls back to the durable state.
        wake.wait(rid, Instant::now() + Duration::from_millis(500))
            .await;
        if let Some(result) = take(pool, who, rid, grant).await? {
            return Ok(result);
        }
    }
}
/// None ends a watch. A typed follow-up wakes the model without waiting for a
/// visual change. Attachments still require their own turn.
pub(crate) async fn watching(
    pool: &PgPool,
    who: &RunPrincipal,
) -> Result<Option<bool>, Error> {
    let eligible: Option<bool> = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM mira_chat_inputs i WHERE i.run_id=r.id AND i.owner=r.owner
                AND i.state IN ('pending','sending')) FROM mira_runs r
            WHERE r.id=$1 AND r.owner=$2 AND r.lease_token=$3
            AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
            AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp()+interval '1 second')
            AND NOT EXISTS(SELECT FROM mira_tool_receipts WHERE run_id=r.id AND state IN ('running','unknown'))
            AND NOT EXISTS(SELECT FROM mira_chat_inputs i JOIN mira_messages m ON m.id=i.id WHERE i.owner=r.owner AND i.conversation_id=r.conversation_id
                AND i.state IN ('pending','sending') AND jsonb_array_length(m.attachment_ids)>0)")
        .bind(who.id()).bind(who.owner()).bind(who.lease()).fetch_optional(pool).await?;
    if eligible.is_none() || !matches!(status(pool, who).await?, Access::Active(_)) {
        return Ok(None);
    }
    Ok(eligible)
}

pub(crate) async fn call(
    pool: &PgPool,
    who: &RunPrincipal,
    rid: Uuid,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_computer_wait" => wait(pool, who, serde_json::from_value(input)?).await,
        "mira_computer_observe" => {
            command(
                pool,
                who,
                rid,
                Operation::Observe(serde_json::from_value(input)?),
            )
            .await
        }
        "mira_computer_input" => {
            command(
                pool,
                who,
                rid,
                Operation::Input(serde_json::from_value(input)?),
            )
            .await
        }
        "mira_live_assistance_finish" => {
            let _: Empty = serde_json::from_value(input)?;
            Ok(json!(super::output::Finish::FinishingAfterReply))
        }
        _ => Err(Error::missing("Unknown computer operation.")),
    }
}
