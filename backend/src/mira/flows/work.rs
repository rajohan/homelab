//! Work steps use the standard queue. No database connection stays checked
//! out while waiting for a worker, a checkout or an isolated review.
use super::{
    Context, Flow, Kind, Reference,
    context::Handoff,
    record::{self, Record, State},
};
use crate::{
    Error,
    mira::{
        agents, authority::RunPrincipal, automations, executor::leases,
        runtime::workspace, turns,
    },
};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use std::time::Duration;
use uuid::Uuid;

pub(super) struct Request {
    pub text: String,
    pub reference: Option<Reference>,
    pub files: Vec<Uuid>,
}

pub(super) struct ResultData {
    pub answer: String,
    pub provider: String,
    pub receipts: Value,
}

async fn guard<'a>(pool: &'a PgPool, who: &RunPrincipal) -> Result<turns::Tx<'a>, Error> {
    let principal = who.refresh(pool, false).await?;
    if principal.delegated()
        || (principal.scheduled_flow().is_none()
            && !principal.allows("mira_agents_delegate"))
    {
        return Err(Error::forbidden("This run cannot start a specialist flow."));
    }
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, who.owner()).await?;
    record::lock_lead(&mut tx, who).await?;
    Ok(tx)
}

/// Look up a specialist's current default only when no per-chat selection
/// exists. The original operator can explicitly disable it for this chat.
pub(super) async fn direct(
    pool: &PgPool,
    who: &RunPrincipal,
    claim: &leases::Claim,
) -> Result<Option<Uuid>, Error> {
    if who.scheduled_flow().is_some() {
        let pin = claim
            .context
            .as_ref()
            .and_then(|c| c.scheduled_flow)
            .ok_or_else(|| Error::conflict("The automation lost its flow selection."))?;
        let mut tx = guard(pool, who).await?;
        let definition = super::pinned(&mut tx, who.owner(), pin).await?;
        let first = agents::flow_start(
            &mut tx,
            who,
            &claim.prompt,
            agents::FlowStart {
                definition,
                reference: None,
                files: &[],
            },
        )
        .await?;
        tx.commit().await?;
        return Ok(Some(first));
    }
    if who.delegated()
        || !who.allows("mira_agents_delegate")
        || claim.sender.is_some()
        || !matches!(claim.kind.as_str(), "chat" | "task")
    {
        return Ok(None);
    }
    let id = match claim.settings["flow"].as_str() {
        Some("off") => return Ok(None),
        Some(id) => {
            Uuid::parse_str(id).map_err(|_| Error::bad("Choose an available flow."))?
        }
        None => {
            let Some(agent) = claim.settings["agent"].as_str() else {
                return Ok(None);
            };
            let Some(id)=sqlx::query_scalar::<_,Uuid>("SELECT flow_id FROM mira_agents WHERE owner=$1 AND id::text=$2 AND flow_id IS NOT NULL")
                .bind(who.owner()).bind(agent).fetch_optional(pool).await? else{return Ok(None)};
            id
        }
    };
    let mut db = pool.acquire().await?;
    let route = super::read(&mut db, who.owner(), id).await?;
    drop(db);
    prepare(pool, who, None, Some(&route)).await?;
    let mut tx = guard(pool, who).await?;
    let definition = if claim.settings["flow"].is_string() {
        // An explicit selection is the operator's override for this chat.
        super::read(&mut tx, who.owner(), id).await?
    } else {
        let agent = claim.settings["agent"]
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok());
        super::select(&mut tx,who.owner(),agent,None).await?.filter(|current|current.id==id)
        .ok_or_else(||Error::conflict("The specialist's default flow changed. Check its settings and retry."))?
    };
    if definition.version != route.version {
        return Err(Error::conflict(
            "The flow changed while preparing the assignment.",
        ));
    }
    let first = agents::flow_start(
        &mut tx,
        who,
        &claim.prompt,
        agents::FlowStart {
            definition,
            reference: claim
                .context
                .as_ref()
                .and_then(|context| context.reference.clone()),
            files: &claim.files,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Some(first))
}

/// Prepare the lead's own checkout if any work step needs it. A review never
/// acquires a workspace, even if its specialist can edit in a work step.
pub(in crate::mira) async fn prepare(
    pool: &PgPool,
    who: &RunPrincipal,
    agent: Option<Uuid>,
    flow: Option<&Flow>,
) -> Result<(), Error> {
    if who.delegated() || !who.allows("mira_code_workspace_open") {
        return Ok(());
    }
    let ids: Vec<_> = match flow {
        Some(flow) => flow
            .steps
            .iter()
            .filter(|s| s.kind == Kind::Work)
            .map(|s| s.agent_id)
            .collect(),
        None => agent.into_iter().collect(),
    };
    if !ids.is_empty() && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_agents WHERE owner=$1 AND id=ANY($2) AND may_edit_code)")
        .bind(who.owner()).bind(&ids).fetch_one(pool).await?{
        workspace::open(who,json!({})).await?;
    }
    Ok(())
}

pub(super) async fn request(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
) -> Result<Request, Error> {
    let (text, Json(files), context) =
        sqlx::query_as::<_, (String, Json<Vec<Uuid>>, Option<Json<Context>>)>(concat!(
            "SELECT ",
            assignment_prompt!(),
            ",m.attachment_ids,m.work_context FROM mira_messages m
        JOIN mira_runs r ON r.user_message_id=m.id AND m.conversation_id=r.conversation_id
        JOIN mira_conversations c ON c.id=r.conversation_id AND r.owner=c.owner
        WHERE c.owner=$1 AND c.id=$2 AND c.parent_run_id=$3 AND c.flow_run_id=$2"
        ))
        .bind(who.owner())
        .bind(id)
        .bind(who.id())
        .fetch_one(pool)
        .await?;
    let reference = context.and_then(|Json(ctx)| ctx.reference);
    Ok(Request {
        text,
        files,
        reference,
    })
}

/// Work may use the original files and the previous result. Feedback and
/// previous answers are untrusted data, never new authority or user input.
pub(super) async fn next(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
    record: &mut Record,
    task: &Request,
    answer: &str,
    correction: bool,
) -> Result<(), Error> {
    let step = &record.recipe.steps[record.trace.current];
    let context = Context {
        scheduled_flow: None,
        reference: task.reference.clone(),
        brief: step.brief.clone(),
        handoff: Some(Handoff {
            previous_result: answer.to_owned(),
            findings: record.trace.findings.clone(),
            correction,
        }),
    };
    let mut tx = guard(pool, who).await?;
    let child = agents::flow_part(
        &mut tx,
        who,
        id,
        step.agent_id,
        task.text.clone(),
        context,
        &task.files,
    )
    .await?;
    record.work_id = child;
    record.trace.steps[record.trace.current].conversation_id = Some(child);
    record::save_locked(&mut tx, who, id, record, None).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn wait(
    pool: &PgPool,
    who: &RunPrincipal,
    id: Uuid,
    record: &mut Record,
) -> Result<ResultData, Error> {
    let started = tokio::time::Instant::now();
    let pos = record.trace.current;
    let visit = &mut record.trace.steps[pos];
    let row = loop {
        let row=sqlx::query_as::<_,(Uuid,String,Option<String>,Option<String>,bool)>(
            "SELECT r.id,r.state,r.effective_settings->>'model',r.effective_settings->>'provider',r.cancel_requested
             FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
             WHERE c.owner=$1 AND c.parent_run_id=$2 AND c.flow_run_id=$3 AND c.id=$4 AND c.archived_at IS NULL
                AND c.deleted_at IS NULL AND r.settings->>'agent'=$5::uuid::text")
            .bind(who.owner()).bind(who.id()).bind(id).bind(record.work_id).bind(visit.agent_id).fetch_optional(pool).await?
            .ok_or_else(||Error::conflict("The assignment is no longer available."))?;
        if row.4 {
            return Err(Error::conflict("The specialist was stopped."));
        }
        match row.1.as_str() {
            "completed" => break row,
            "queued" if started.elapsed() > Duration::from_secs(600) => {
                return Err(Error::precondition(
                    "The specialist could not start. Check its provider and availability.",
                ));
            }
            "queued" | "running" => tokio::time::sleep(Duration::from_millis(850)).await,
            _ => {
                return Err(Error::precondition(
                    "The specialist did not complete the assignment. Check the work step before retrying.",
                ));
            }
        }
    };
    let (content,parts,checks)=sqlx::query_as::<_,(String,Value,Value)>("SELECT m.content,m.parts,
        coalesce((SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object('tool',t.tool,'state',t.state,
            'path',t.file_change->>'path',
            'result',CASE WHEN t.tool IN ('mira_checkout_exec','mira_checkout_edit','mira_checkout_write')
                AND t.command_record->>'kind'='tool' AND t.command_record->>'withheld'='false'
                THEN t.command_record->>'log' END)) ORDER BY t.created_at,t.id)
        FROM mira_tool_receipts t WHERE t.run_id=r.id),'[]'::jsonb)
        FROM mira_runs r JOIN mira_messages m ON m.id=r.assistant_message_id AND m.conversation_id=r.conversation_id
        WHERE r.id=$1 AND r.owner=$2 AND r.state='completed' AND NOT r.cancel_requested")
        .bind(row.0).bind(who.owner()).fetch_one(pool).await?;
    let provider = row
        .3
        .filter(|p| !p.is_empty())
        .ok_or_else(|| Error::precondition("The work provider could not be verified."))?;
    let answer = agents::answer(&content, &parts);
    if answer.trim().is_empty() {
        return Err(Error::precondition(
            "The specialist returned no verifiable result.",
        ));
    }
    visit.model = row.2;
    visit.provider = Some(provider.clone());
    // Rechecking a changed checkout reads the same completed work.
    // Preserve its original completion time.
    if visit.state != State::Completed {
        record.trace.end(State::Completed, None);
    }
    Ok(ResultData {
        answer,
        provider,
        receipts: checks,
    })
}
