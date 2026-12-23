//! Public progress and private routing for one invocation. The plan is frozen
//! at dispatch. Never keep the code, prompts or a second copy of the answer here.
use super::{Flow, Kind};
use crate::{
    Error,
    mira::{authority::RunPrincipal, executor::leases, turns::Tx},
};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use sqlx::{PgPool, types::Json};
use uuid::Uuid;

#[derive(Serialize, Deserialize, JsonSchema, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Visit {
    pub agent_id: Uuid,
    pub agent: String,
    pub kind: Kind,
    pub state: State,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub same_provider: bool,
    pub prefer_other: bool,
    pub conversation_id: Option<Uuid>,
    pub note: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(in crate::mira) enum State {
    Pending,
    Working,
    Reviewing,
    Completed,
    Changes,
    Blocked,
    Interrupted,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Trace {
    pub id: Uuid,
    pub name: String,
    pub current: usize,
    pub round: u32,
    pub state: State,
    pub steps: Vec<Visit>,
    pub message: Option<String>,
    pub temporary: bool,
    /// Last set of findings, retained during a correction.
    pub findings: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    pub recipe: Flow,
    pub trace: Trace,
    pub work_id: Uuid,
    /// Work specialists eligible to edit when the flow started.
    pub editors: Vec<Uuid>,
}

impl Visit {
    fn reset(&mut self) {
        self.state = State::Pending;
        self.model = None;
        self.provider = None;
        self.same_provider = false;
        self.conversation_id = None;
        self.note = None;
        self.started_at = None;
        self.finished_at = None;
    }
}

impl Trace {
    /// A correction or a new version of the checkout invalidates all
    /// subsequent checks, including their verdicts and provider names.
    pub fn next_round(&mut self, work: usize) {
        self.round = self.round.saturating_add(1);
        for visit in &mut self.steps[work + 1..] {
            visit.reset();
        }
    }

    pub fn start(&mut self, pos: usize) {
        self.current = pos;
        let step = &mut self.steps[pos];
        self.state = match step.kind {
            Kind::Work => State::Working,
            Kind::Review => State::Reviewing,
        };
        step.reset();
        step.state = self.state;
        step.started_at = Some(Utc::now().to_rfc3339());
        self.message = None;
    }

    pub fn end(&mut self, state: State, note: Option<String>) {
        let step = &mut self.steps[self.current];
        step.state = state;
        step.note = note;
        step.finished_at = Some(Utc::now().to_rfc3339());
    }

    pub fn blocked(&mut self, reason: &str) {
        self.state = State::Blocked;
        self.message = Some(reason.to_owned());
        self.end(State::Blocked, Some(reason.to_owned()));
    }
}

pub(in crate::mira) async fn register(
    tx: &mut Tx<'_>,
    who: &RunPrincipal,
    chat: Uuid,
    flow: Flow,
    direct: bool,
) -> Result<(), Error> {
    let ids: Vec<_> = flow.steps.iter().map(|step| step.agent_id).collect();
    let profiles=sqlx::query_as::<_,(Uuid,String,bool)>("SELECT id,name,may_edit_code FROM mira_agents WHERE owner=$1 AND id=ANY($2) FOR SHARE")
        .bind(who.owner()).bind(&ids).fetch_all(&mut **tx).await?;
    let mut editors = Vec::new();
    let mut steps = Vec::new();
    for stage in &flow.steps {
        let (_, name, may_edit) = profiles
            .iter()
            .find(|(id, _, _)| *id == stage.agent_id)
            .ok_or_else(|| {
                Error::conflict("A flow specialist is no longer available.")
            })?;
        if who.scheduled_flow().is_none()
            && stage.kind == Kind::Work
            && *may_edit
            && !editors.contains(&stage.agent_id)
        {
            editors.push(stage.agent_id);
        }
        steps.push(Visit {
            agent_id: stage.agent_id,
            agent: name.clone(),
            kind: stage.kind,
            state: State::Pending,
            model: None,
            provider: None,
            same_provider: false,
            prefer_other: stage.prefer_other,
            conversation_id: None,
            note: None,
            started_at: None,
            finished_at: None,
        });
    }
    // An improvement lead submits the actual edits after the flow has assessed
    // the proposal. That assessment cannot authorize publication of those bytes.
    let required = (!editors.is_empty()
        || who
            .scheduled_flow()
            .is_some_and(|a| a.kind == "improvement"))
        && flow.steps.iter().any(|step| step.kind == Kind::Review);
    let mut trace = Trace {
        id: chat,
        name: flow.name.clone(),
        current: 0,
        round: 1,
        state: State::Working,
        steps,
        message: None,
        temporary: flow.version == 0,
        findings: Vec::new(),
    };
    trace.start(0);
    trace.steps[0].conversation_id = Some(chat);
    let (id, version) = (flow.id, flow.version);
    let row = Record {
        recipe: flow,
        trace,
        work_id: chat,
        editors,
    };
    sqlx::query("INSERT INTO mira_flow_runs(id,owner,parent_run_id,flow_id,version,direct,state,details,requires_review)
        VALUES($1,$2,$3,$4,$5,$6,'working',$7,$8)")
        .bind(chat).bind(who.owner()).bind(who.id()).bind(id).bind(version).bind(direct).bind(Json(row)).bind(required)
        .execute(&mut **tx).await?;
    ensure_live(tx, who).await
}

/// Lock the same lead as the tool transaction before changing any assignments.
/// Recheck the deadline after waiting, including for a lock on the flow itself.
pub(super) async fn lock_lead(tx: &mut Tx<'_>, who: &RunPrincipal) -> Result<(), Error> {
    sqlx::query("SELECT id FROM mira_runs WHERE owner=$1 AND id=$2 AND lease_token=$3
        AND ((manual AND automation_id IS NULL) OR (automation_id=$4 AND automation_kind=$5))
        AND ceiling_conversation_id IS NULL
        AND state='running' AND NOT cancel_requested AND approval_revoked_at IS NULL FOR UPDATE")
        .bind(who.owner()).bind(who.id()).bind(who.lease())
        .bind(who.scheduled_flow().map(|a|a.id)).bind(who.scheduled_flow().map(|a|a.kind.as_str()))
        .fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("The flow lost its parent run."))?;
    ensure_live(tx, who).await
}

async fn ensure_live(tx: &mut Tx<'_>, who: &RunPrincipal) -> Result<(), Error> {
    if !leases::dispatch_allowed(tx,who.id()).await? ||
        !sqlx::query_scalar::<_,bool>("SELECT EXISTS (SELECT FROM mira_runs
            WHERE id=$1 AND lease_token=$2 AND state='running' AND approval_revoked_at IS NULL
            AND (automation_id IS NULL OR started_at+make_interval(secs=>budget_seconds)>clock_timestamp())
            AND lease_expires_at>clock_timestamp())")
          .bind(who.id()).bind(who.lease()).fetch_one(&mut **tx).await? {
        return Err(Error::conflict("The flow is no longer active."));
    }
    Ok(())
}

pub(super) async fn load(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
) -> Result<Record, Error> {
    Ok(sqlx::query_scalar::<_,Json<Record>>("SELECT details FROM mira_flow_runs WHERE id=$1 AND parent_run_id=$2 AND owner=$3")
        .bind(id).bind(who.id()).bind(who.owner()).fetch_one(pool).await?.0)
}

/// Compare the committed transition with the immediately preceding visit.
/// A correction resets the affected review steps in the public snapshot, so
/// the previous visit is the source for who requested those changes.
async fn journal(
    tx: &mut Tx<'_>,
    run: Uuid,
    before: &Trace,
    next: &Trace,
) -> Result<(), Error> {
    use crate::mira::activity::milestone;
    let prior = &before.steps[before.current];
    let current = &next.steps[next.current];
    if before.state == State::Reviewing && prior.provider.is_some() {
        let detail =
            format!("{} · {} · Round {}", prior.agent, before.name, before.round);
        if next.round > before.round {
            milestone(tx, run, "review_changes", &detail).await?;
        } else if next.steps[before.current].state == State::Completed {
            milestone(tx, run, "review_approved", &detail).await?;
        }
    }
    if next.state == State::Reviewing
        && let Some(model) = current.model.as_deref()
        && (before.state != State::Reviewing
            || before.current != next.current
            || prior.provider != current.provider
            || prior.model != current.model)
    {
        let fallback = if current.prefer_other && current.same_provider {
            " · Same provider"
        } else {
            ""
        };
        let detail = format!(
            "{} · {model} · Round {}{fallback}",
            current.agent, next.round
        );
        milestone(tx, run, "review_started", &detail).await?;
    }
    if next.state == State::Blocked {
        milestone(
            tx,
            run,
            "flow_blocked",
            &format!("{} · {}", next.name, current.agent),
        )
        .await?;
    } else if next.state == State::Completed {
        milestone(tx, run, "flow_completed", &next.name).await?;
    }
    Ok(())
}

/// Only the original live coordinator can advance or approve an invocation.
pub(super) async fn save(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
    record: &Record,
    edits: Option<&str>,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    lock_lead(&mut tx, who).await?;
    save_locked(&mut tx, who, id, record, edits).await?;
    tx.commit().await?;
    Ok(())
}

/// Persist the new work id in the same transaction that queues its conversation.
/// The workspace checks this id before allowing a specialist to edit.
pub(super) async fn save_locked(
    tx: &mut Tx<'_>,
    who: &RunPrincipal,
    id: Uuid,
    record: &Record,
    edits: Option<&str>,
) -> Result<(), Error> {
    let state = match record.trace.state {
        State::Working => "working",
        State::Reviewing => "reviewing",
        State::Completed => "completed",
        State::Blocked => "blocked",
        State::Interrupted => "interrupted",
        State::Changes | State::Pending => {
            return Err(Error::bad("Invalid flow transition."));
        }
    };
    let before=sqlx::query_scalar::<_,Json<Trace>>("UPDATE mira_flow_runs
        SET details=$4,state=$5,edits_sha256=$6,updated_at=clock_timestamp()
        WHERE id=$1 AND owner=$2 AND parent_run_id=$3 AND state NOT IN ('interrupted','blocked')
        RETURNING old.details->'trace'")
        .bind(id).bind(who.owner()).bind(who.id()).bind(Json(record)).bind(state).bind(edits)
        .fetch_optional(&mut **tx).await?.ok_or_else(||Error::conflict("The flow is no longer active."))?;
    journal(tx, who.id(), &before.0, &record.trace).await?;
    crate::event_as(
        tx,
        who.owner(),
        &format!("mira:{}", who.id()),
        "flow.progress",
        &id.to_string(),
    )
    .await?;
    ensure_live(tx, who).await
}

/// The attachment's own producing run and the check's requesting run are both
/// relevant. An old or different attachment must not borrow a passing check.
pub(in crate::mira) async fn publication(
    tx: &mut Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
    check: Uuid,
    attachment: Uuid,
    sha: &str,
) -> Result<(), Error> {
    let statuses=sqlx::query_as::<_,(String,Option<String>)>("SELECT f.state,f.edits_sha256 FROM mira_flow_runs f
        JOIN mira_runs r ON r.id=f.parent_run_id AND r.owner=f.owner
        JOIN mira_messages m ON m.id=r.assistant_message_id AND m.conversation_id=r.conversation_id
        WHERE f.owner=$1 AND f.requires_review AND (
        r.id=(SELECT t.run_id FROM mira_code_jobs j JOIN mira_tool_receipts t ON t.id=j.source_receipt_id WHERE j.id=$3 AND j.owner=$1)
        OR m.attachment_ids @> jsonb_build_array($4::uuid::text)
        OR (r.conversation_id=$2 AND r.state='running')) FOR SHARE OF f")
        .bind(owner).bind(chat).bind(check).bind(attachment).fetch_all(&mut **tx).await?;
    if statuses
        .iter()
        .any(|(state, digest)| state != "completed" || digest.as_deref() != Some(sha))
    {
        return Err(Error::conflict(
            "The exact edits must pass every required review. Capture the current workspace and run the check again.",
        ));
    }
    Ok(())
}
