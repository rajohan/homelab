// Use the same names on the wire and in database filters.
macro_rules! stored_enum {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
        enum $name {
            $(#[serde(rename = $value)] $variant),+
        }
        impl $name {
            fn value(&self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }
        }
    };
}

// The same database stamps and checks these times. A clock rollback must
// not extend an approval or make a future heartbeat look current.
macro_rules! recent_db_time {
    ($column:literal, $age:literal) => {
        concat!(
            "((",
            $column,
            " > clock_timestamp() - interval '",
            $age,
            "' AND ",
            $column,
            " <= clock_timestamp()) IS TRUE)"
        )
    };
}

macro_rules! fresh_approval {
    ($column:literal) => {
        recent_db_time!($column, "15 minutes")
    };
}

macro_rules! fresh_heartbeat {
    ($column:literal) => {
        recent_db_time!($column, "45 seconds")
    };
}

// The action row is d. Direct approvals have no run. Delegated approvals
// belong to one live conversation and must survive cancellation and revocation checks.
macro_rules! approval_origin {
    () => {
        "(d.approval_run_id IS NULL OR EXISTS(
            SELECT FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE r.id=d.approval_run_id AND r.owner=d.owner AND r.conversation_id=d.conversation_id
            AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested
            AND (r.approval_revoked_at IS NULL OR d.approved_at>r.approval_revoked_at)
            AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp()))
            AND c.archived_at IS NULL AND c.deleted_at IS NULL
            AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner
                AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at))))"
    };
}

// Admission must consider the same models as the executor. The contract is
// ordered by scope. A nonempty list replaces the next scope, even offline.
macro_rules! fallback_models {
    ($task:literal, $conversation:literal) => {
        concat!(
            "COALESCE(NULLIF(a.fallback_models,'[]'), NULLIF(",
            $task,
            ",'[]'),
             NULLIF(",
            $conversation,
            ",'[]'), NULLIF(g.fallback_models,'[]'), s.fallback_models)"
        )
    };
}

// The operator's normal fallback keeps priority. A selected partner may
// take over alone if neither the lead nor that fallback can run. Use the
// same candidate set before queueing, at admission and at claim time.
macro_rules! with_partner {
    ($fallbacks:expr, $settings:literal) => {
        concat!(
            "(",
            $fallbacks,
            " || CASE WHEN ",
            $settings,
            "->>'collaborationModel' IS NULL
             THEN '[]'::jsonb ELSE jsonb_build_array(",
            $settings,
            "->>'collaborationModel') END)"
        )
    };
}

// An executor heartbeat can be newer than an individual account check.
// Apply the same bounds in the queue, fallback selection and dashboard.
macro_rules! account_max_age {
    () => {
        90
    };
}
macro_rules! account_clock_skew {
    () => {
        5
    };
}
macro_rules! connected_account {
    () => {
        concat!(
            "p->>'state'='connected' AND CASE
             WHEN p->>'checkedAt' LIKE '____-__-__T__:__:__%'
                 AND pg_input_is_valid(p->>'checkedAt','timestamptz') THEN
                (p->>'checkedAt')::timestamptz > statement_timestamp() - interval '", account_max_age!(), " seconds'
                AND (p->>'checkedAt')::timestamptz <= statement_timestamp() + interval '", account_clock_skew!(), " seconds'
             ELSE false END"
        )
    };
}

// Match a saved provider preference against the same catalog snapshot as
// the queue, claim and reviewer. Leave an unavailable reference unmatched
// instead of silently substituting Mira's model or a different provider.
macro_rules! resolved_model {
    ($choice:literal) => {
        concat!(
            "(CASE WHEN starts_with(",
            $choice,
            ",'@') THEN COALESCE((
                SELECT d->>'model' FROM jsonb_array_elements(s.models) d
                WHERE d->>'isDefault'='true' AND '@'||(d->>'provider')=",
            $choice,
            " LIMIT 1),",
            $choice,
            ") ELSE ",
            $choice,
            " END)"
        )
    };
}

macro_rules! connected_model {
    ($primary:literal, $fallbacks:expr) => {
        concat!(
            "EXISTS(SELECT FROM jsonb_array_elements(s.models) m
             JOIN jsonb_array_elements(s.providers) p ON p->>'provider'=m->>'provider' AND ", connected_account!(), "
             WHERE m->>'model'=", resolved_model!($primary), " OR ", $fallbacks, " ? (m->>'model'))"
        )
    };
}

// The heartbeat and the claim must resolve overrides for the same run.
// Requires the run r, its conversation c and the runtime s.
macro_rules! run_model_sources {
    () => {
        concat!("
      LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL AND a.kind=r.automation_kind
      LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
      LEFT JOIN mira_agents g ON g.owner=r.owner AND g.id::text=r.settings->>'agent'
      CROSS JOIN LATERAL (SELECT ", with_partner!(fallback_models!("t.fallback_models", "c.settings->'fallbackModels'"), "r.settings"), " AS fallbacks) f
      ")
    };
}

// The parent run is p. A task stop also ends subassignments without a task_id.
// Its timestamp survives a rapid reopen, so only new work can delegate again.
macro_rules! live_parent {
    () => {
        "(NOT p.cancel_requested AND p.approval_revoked_at IS NULL
         AND (p.automation_id IS NULL OR (p.state='running'
             AND p.lease_expires_at>clock_timestamp()
             AND p.started_at+make_interval(secs=>p.budget_seconds)>clock_timestamp()) IS TRUE)
         AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=p.task_id AND task.owner=p.owner
             AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=p.created_at)))"
    };
}

// c is a delegated conversation. A profile can lose edit rights at any
// time. Enabling them cannot turn an already dispatched non-code flow
// into a way to edit without having prepared the corresponding reviews.
// Use the same predicate for the prompt, run principal and workspace.
macro_rules! assigned_editor {
    () => {
        "EXISTS (SELECT FROM mira_agents g
             WHERE g.owner=c.owner AND g.id::text=c.settings->>'agent' AND g.may_edit_code
             AND (c.flow_run_id IS NULL OR EXISTS (
                 SELECT FROM mira_flow_runs f WHERE f.id=c.flow_run_id AND f.owner=c.owner
                 AND f.parent_run_id=c.parent_run_id AND f.state='working'
                 AND f.details->>'workId'=c.id::text AND (f.details->'editors') ? g.id::text)))"
    };
}

// Scheduled steps refer to the original request. Never persist copies of
// incoming messages or a private conversation excerpt in assignment chats.
// Shared between the executor and the tool-free review request.
macro_rules! assignment_prompt {
    () => {
        "CASE WHEN r.automation_id IS NOT NULL AND c.parent_run_id IS NOT NULL THEN
          (SELECT message.content FROM mira_runs lead
           JOIN mira_messages message ON message.id=lead.user_message_id AND message.conversation_id=lead.conversation_id
           WHERE lead.id=c.parent_run_id AND lead.owner=r.owner AND lead.automation_id=r.automation_id
               AND lead.automation_kind=r.automation_kind AND lead.state='running' AND NOT lead.cancel_requested)
         ELSE m.content END"
    };
}

// Both executor admission and tool access must reach a live root within three hops.
macro_rules! delegation_chain {
    () => {
        concat!(
            "WITH RECURSIVE chain AS (
                SELECT c.id,c.owner,c.parent_run_id,c.flow_run_id,c.settings,0 AS level,true AS standing FROM mira_runs r
                JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner WHERE r.id=$1
                UNION ALL
                SELECT pc.id,pc.owner,pc.parent_run_id,pc.flow_run_id,pc.settings,chain.level+1,",
            live_parent!(),
            " AND pc.deleted_at IS NULL AND pc.archived_at IS NULL
                    AND (p.state='running' OR (pc.depth=0 AND p.state IN ('completed','failed','needs_attention')))
                FROM chain
                JOIN mira_runs p ON p.id=chain.parent_run_id AND p.owner=chain.owner
                JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
                WHERE chain.level<3) "
        )
    };
}

mod activity;
mod agents;
pub(crate) mod dashboard;
mod flows;
pub(crate) use activity::record::tool as tool_evidence;
pub(crate) mod authority;
mod automations;
pub(crate) use automations::events::cloudflare_event;
#[cfg(unix)]
pub(crate) mod browser_host;
pub(crate) mod changes;
mod channels;
mod claude;
#[cfg(unix)]
pub(crate) mod code_host;
mod code_job;
pub(crate) mod codex;
mod connection;
mod conversations;
pub(crate) mod executor;
mod files;
mod follow;
mod git;
mod git_view;
mod github;
mod health;
mod history;
#[cfg(unix)]
pub(crate) mod host;
#[cfg(unix)]
mod host_lock;
mod improvements;
mod integration_records;
mod knowledge;
pub(crate) use integration_records::mail::inbox::attachment::read as mail_attachment;
pub(crate) mod integrations;
mod lifecycle;
pub(crate) use lifecycle::reopen as reopen_task_chat;
pub(crate) mod memory;
mod observations;
mod operations;
mod operator;
pub(crate) mod output;
pub(crate) mod product;
mod proposals;
pub(crate) use proposals::lock_owner as lock_proposals;
mod questions;
mod reactions;
pub(crate) use questions::proposal_questions_transport;
mod record_delete;
pub(crate) mod reminders;
mod reports;
mod runs;
pub(crate) use runs::agent_name as run_agent_name;
mod review;
mod runtime;
mod settings;
pub(crate) use settings::{Fallbacks, Settings as WorkSettings};
mod skill_source;
pub(crate) mod skills;
#[cfg(unix)]
pub(crate) mod socket;
mod source;
pub(crate) mod steering;
mod task_work;
mod text_page;
pub(crate) use text_page::Page as TextPage;
mod turns;
mod voice;

/// Serialize changes to one owner's controls, grants and active work.
/// Call inside the transaction that reads or changes the protected rows.
pub(crate) async fn lock_controls(
    db: &mut sqlx::PgConnection,
    owner: &str,
) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:controls:'||$1,0))")
        .bind(owner)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) async fn resume_owner(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), Error> {
    automations::controls::resume_owner(tx, owner, now).await
}

use crate::{Empty, Error};
use rmcp::model::Tool;
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

tokio::task_local! { static RECEIPT: Uuid; }

fn active_run() -> Result<authority::RunPrincipal, Error> {
    crate::CALLER
        .try_with(|caller| match caller {
            crate::Caller::MiraRun(run) => Some(run.clone()),
            _ => None,
        })
        .ok()
        .flatten()
        .ok_or_else(|| Error::forbidden("An active Mira run is required."))
}

fn active_receipt() -> Result<Uuid, Error> {
    RECEIPT
        .try_with(|id| *id)
        .map_err(|_| Error::forbidden("An executor tool receipt is required."))
}

struct Operation {
    name: &'static str,
    description: &'static str,
    grant: Option<&'static str>,
    schema: fn() -> Value,
}
impl Operation {
    const fn new<T: JsonSchema>(
        name: &'static str,
        description: &'static str,
        grant: &'static str,
    ) -> Self {
        Self {
            name,
            description,
            grant: Some(grant),
            schema: || schema_for!(T).to_value(),
        }
    }
    const fn operator<T: JsonSchema>(
        name: &'static str,
        description: &'static str,
    ) -> Self {
        Self {
            name,
            description,
            grant: None,
            schema: || schema_for!(T).to_value(),
        }
    }
}

fn operations() -> impl Iterator<Item = &'static Operation> {
    memory::OPS
        .iter()
        .chain(knowledge::OPS)
        .chain(agents::OPS)
        .chain(flows::OPS)
        .chain(git_view::OPS)
        .chain(reactions::OPS)
        .chain(codex::images::OPS)
        .chain(reports::OPS)
        .chain(record_delete::OPS)
        .chain(operator::OPS)
        .chain(operations::OPS)
        .chain(files::OPS)
        .chain(runtime::workspace::OPS)
        .chain(github::OPS)
        .chain(history::OPS)
        .chain(integration_records::conversation::OPS)
        .chain(integration_records::actions::OPS)
        .chain(integration_records::OPS)
        .chain(integration_records::management::OPS)
        .chain(integration_records::code::OPS)
        .chain(integration_records::execution::OPS)
        .chain(integration_records::mail::OPS)
        .chain(integration_records::mail::inbox::OPS)
        .chain(integration_records::mail::inbox::client::OPS)
        .chain(integration_records::mail::inbox::organize::OPS)
        .chain(integration_records::mail::chat::OPS)
        .chain(integration_records::reviews::OPS)
        .chain(integrations::OPS)
        .chain(improvements::OPS)
        .chain(questions::OPS)
        .chain(proposals::OPS)
        .chain(conversations::OPS)
        .chain(channels::OPS)
        .chain(skills::OPS)
        .chain(activity::OPS)
        .chain(automations::OPS)
        .chain(automations::controls::OPS)
        .chain(runs::OPS)
        .chain(task_work::OPS)
        .chain(settings::OPS)
        .chain(source::OPS)
        .chain(steering::OPS)
        .chain(observations::OPS)
        .chain(connection::OPS)
        .chain(voice::OPS)
}

pub fn catalog() -> Vec<Tool> {
    operations()
        .map(|op| {
            let mut shape = crate::mcp::parameters((op.schema)());
            shape.entry("type").or_insert(json!("object"));
            Tool::new(op.name, op.description, shape)
        })
        .collect()
}
pub fn grant(op: &str) -> Option<&'static str> {
    operations()
        .find(|definition| definition.name == op)
        .and_then(|d| d.grant)
}

/// Dashboard operations use the same human step-up boundary as their UI routes.
/// An unclassified future command requires fresh verification.
pub(crate) fn requires_fresh(op: &str, input: &Value) -> bool {
    if op == "mira_conversations_change" {
        return !matches!(input["action"].as_str(), Some("archive" | "restore"));
    }
    if op == "mira_proposals_decide" {
        return input.get("approve").and_then(Value::as_bool) != Some(false);
    }
    if op == "mira_improvements_allow" {
        // Only a standalone revocation can proceed without fresh verification.
        return input["enabled"] != false || input.get("resume").is_some();
    }
    !matches!(
        op,
        "mira_automations_list"
            | "mira_automations_preview"
            | "mira_integrations"
            | "mira_improvements_grant"
            | "mira_improvements_resolve"
            | "mira_code_history"
            | "mira_code_jobs_list"
            | "mira_code_list"
            | "mira_mail_drafts_list"
            | "mira_code_jobs_input"
            | "mira_code_jobs_read"
            | "mira_code_read"
            | "mira_proposals_inbox"
            | "mira_proposals_list"
            | "mira_proposals_actions"
            | "mira_proposals_action"
            | "mira_code_jobs_save"
            | "mira_code_jobs_cancel"
            | "mira_code_cancel"
            | "mira_code_save"
            | "mira_code_source"
            | "mira_code_inspect"
            | "mira_mail_cancel"
            | "mira_mail_save"
            | "mira_voice_models"
            | "mira_voice_preview"
            | "mira_voice_draft"
            | "mira_voice_connect"
            | "mira_voice_progress"
            | "mira_voice_save"
            | "mira_activity_list"
            | "mira_controls_list"
            | "mira_activity_output"
            | "mira_chatgpt_status"
            | "mira_chatgpt_login"
            | "mira_chatgpt_cancel"
            | "mira_conversations_list"
            | "mira_conversations_resume"
            | "mira_conversations_count"
            | "mira_conversations_unread"
            | "mira_conversations_mark_read"
            | "mira_conversations_mark_unread"
            | "mira_conversations_read"
            | "mira_conversations_create"
            | "mira_conversations_rename"
            | "mira_conversations_file"
            | "mira_conversations_react"
            | "mira_channels_list"
            | "mira_channels_save"
            | "mira_channels_delete"
            | "mira_files_list"
            | "mira_git_history"
            | "mira_git_source"
            | "mira_git_link"
            | "mira_git_unlink"
            | "mira_git_inspect"
            | "mira_git_result"
            | "mira_files_changes"
            | "mira_files_metadata"
            | "mira_flows_list"
            | "mira_flows_save"
            | "mira_flows_delete"
            | "mira_agents_list"
            | "mira_agents_access"
            | "mira_agents_dashboard"
            | "mira_agents_read"
            | "mira_agents_assignments"
            | "mira_agents_save"
            | "mira_agents_delete"
            | "mira_knowledge_library"
            | "mira_knowledge_list"
            | "mira_knowledge_read"
            | "mira_knowledge_view"
            | "mira_knowledge_history"
            | "mira_knowledge_search"
            | "mira_knowledge_lookup"
            | "mira_knowledge_archive"
            | "mira_knowledge_save"
            | "mira_knowledge_import"
            | "mira_knowledge_restore"
            | knowledge::CONTRIBUTE
            | "mira_memory_list"
            | "mira_memory_search"
            | "mira_memory_restore"
            | "mira_memory_update"
            | "mira_memory_create"
            | "mira_memory_delete"
            | "mira_reports_list"
            | "mira_reports_read"
            | "mira_reports_create"
            | "mira_reports_change"
            | "mira_runs_list"
            | "mira_runs_read"
            | "mira_runs_usage"
            | "mira_runs_cancel"
            | "mira_runtime_models"
            | "mira_runtime_status"
            | "mira_runtime_settings"
            | "mira_runtime_default"
            | "mira_skills_list"
            | "mira_dashboard_state"
            | "mira_source_offer"
            | "mira_skills_read"
            | "mira_task_work_history"
    )
}
pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if integration_records::conversation::handles(op) {
        return integration_records::conversation::read(pool, op, input).await;
    }
    if op == integration_records::mail::inbox::organize::PROPOSE {
        return integration_records::mail::inbox::organize::propose(pool, input).await;
    }
    if op == integration_records::mail::inbox::organize::MANAGE {
        return integration_records::mail::inbox::organize::manage(pool, input).await;
    }
    if op == integration_records::mail::inbox::organize::NAME {
        return integration_records::mail::inbox::organize::apply(pool, owner, input)
            .await;
    }
    if integration_records::mail::inbox::handles(op) {
        return integration_records::mail::inbox::read(pool, op, input).await;
    }
    if integration_records::mail::inbox::client::handles(op) {
        return integration_records::mail::inbox::client::read(pool, owner, op, input)
            .await;
    }
    if github::handles(op) {
        return github::read(pool, op, input).await;
    }
    if operations::handles(op) {
        let who = active_run()?;
        let receipt = active_receipt()?;
        return operations::call(pool, &who, receipt, op, input).await;
    }
    if operator::handles(op) {
        return operator::call(pool, &active_run()?, op, input).await;
    }
    if crate::browser::model::handles(op) || crate::companion::model::handles(op) {
        let who = active_run()?;
        let id = active_receipt()?;
        if crate::companion::model::handles(op) {
            return crate::companion::model::call(pool, &who, id, op, input).await;
        }
        return crate::browser::model::call(pool, &who, id, op, input).await;
    }
    if op == "mira_request_user_input" {
        return questions::ask(pool, input).await;
    }
    if op == "mira_collaborate" {
        return executor::collaboration::call(&active_run()?, input).await;
    }
    if op == "mira_wait" {
        return agents::wait(pool, &active_run()?, input).await;
    }
    if op == reactions::TOOL {
        return reactions::react(pool, &active_run()?, input).await;
    }
    if op == codex::images::TOOL {
        return codex::images::generate(pool, &active_run()?, input).await;
    }
    if op == "mira_code_workspace_open" {
        let principal = active_run()?;
        return runtime::workspace::open(&principal, input).await;
    }
    if runtime::workspace::is_tool(op) {
        let principal = active_run()?;
        return runtime::workspace::call(&principal, op, input).await;
    }
    if op == "mira_dependency_package" {
        return source::package(input).await;
    }
    if op == "mira_attachment_read" {
        return files::read_attached(pool, input).await;
    }
    if op == "mira_improvement_status" {
        return improvements::automatic::status(pool, &active_run()?, input).await;
    }
    if run_only(op) {
        return history::call(pool, op, input).await;
    }
    if crate::is_external()
        && grant(op).is_none()
        && !(operator::read_grant(op).is_some()
            && active_run().is_ok_and(|run| run.allows(op)))
    {
        return Err(Error::forbidden(
            "Only the dashboard operator can perform this action.",
        ));
    }
    match op {
        name if name.starts_with("mira_improvements_") => {
            improvements::call(pool, owner, name, input).await
        }
        "mira_integrations_check" => integrations::check(pool, owner, input).await,
        "mira_integrations" => integrations::list(pool, owner, input).await,
        "mira_proposals_decide" => proposals::decide(pool, owner, input).await,
        "mira_code_jobs_save" | "mira_code_jobs_approve" => {
            integration_records::execution::call(pool, owner, op, input).await
        }
        "mira_code_save" | "mira_code_approve" | "mira_code_source" => {
            integration_records::code::call(pool, owner, op, input).await
        }
        "mira_mail_prepare" | "mira_mail_save" | "mira_mail_approve" => {
            integration_records::mail::call(pool, owner, op, input).await
        }
        "mira_proposals_inbox" => questions::inbox(pool, owner, input).await,
        "mira_proposals_list" => questions::list(pool, owner, input).await,
        "mira_proposals_answer" => questions::answer(pool, owner, input).await,
        "mira_proposals_actions" | "mira_proposals_action" => {
            integration_records::reviews::call(pool, owner, op, input).await
        }
        name if integration_records::management::OPS
            .iter()
            .any(|entry| entry.name == name) =>
        {
            integration_records::management::call(pool, owner, name, input).await
        }
        name if integration_records::OPS
            .iter()
            .any(|entry| entry.name == name) =>
        {
            integration_records::call(pool, owner, name, input).await
        }
        name if name.starts_with("mira_voice_") => {
            voice::call(pool, owner, op, input).await
        }
        "mira_controls_list" | "mira_controls_set" => {
            automations::controls::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_automations_") => {
            automations::call(pool, owner, op, input).await
        }
        "mira_dashboard_state" => observations::read(pool, input).await,
        name if name.starts_with("mira_source_") => {
            source::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_chatgpt_") => {
            connection::call(pool, owner, op, input).await
        }
        "mira_chat_send" => steering::call(pool, owner, input).await,
        name if name.starts_with("mira_runtime_") => {
            settings::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_task_work_") => {
            task_work::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_runs_") => {
            runs::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_activity_") => {
            activity::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_skills_") => {
            skills::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_flows_") => {
            flows::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_agents_") => {
            agents::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_knowledge_") => {
            knowledge::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_memory_") => {
            memory::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_reports_") => {
            reports::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_git_") => {
            git_view::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_files_") => {
            files::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_channels_") => {
            channels::call(pool, owner, op, input).await
        }
        reactions::OPERATOR => reactions::mark(pool, owner, input).await,
        name if name.starts_with("mira_conversations_") => {
            conversations::call(pool, owner, op, input).await
        }
        _ => Err(Error::missing("Unknown Mira operation.")),
    }
}

pub(crate) fn run_only(operation: &str) -> bool {
    if runtime::workspace::is_tool(operation)
        || record_delete::OPS.iter().any(|tool| tool.name == operation)
        || operator::handles(operation)
        || crate::browser::model::handles(operation)
        || operations::handles(operation)
        || crate::companion::model::handles(operation)
        || integration_records::mail::chat::handles(operation)
        || operation == integration_records::mail::inbox::organize::PROPOSE
        || operation == integration_records::mail::inbox::organize::MANAGE
        || integration_records::mail::inbox::handles(operation)
        || github::handles(operation)
        || integration_records::conversation::handles(operation)
        || integration_records::actions::handles(operation)
    {
        return true;
    }
    matches!(
        operation,
        "mira_code_workspace_open"
            | "mira_workspace_show"
            | "mira_improvement_status"
            | "mira_improvement_submit"
            | "mira_dependency_package"
            | "mira_code_workspace_snapshot"
            | "mira_file_create"
            | "mira_attachment_read"
            | "mira_conversation_history"
            | "mira_work_results"
            | "mira_history_titles"
            | "mira_history_search"
            | "mira_history_read"
            | "mira_request_user_input"
            | "mira_flows_available"
            | "mira_agents_delegate"
            | "mira_collaborate"
            | "mira_wait"
            | "mira_agents_pass"
            | "mira_message_react"
            | "mira_images_generate"
    )
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Record {
    id: Uuid,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Versioned {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
}

fn bounded(value: &str, min: usize, max: usize) -> Result<&str, Error> {
    let value = value.trim();
    if !(min..=max).contains(&value.encode_utf16().count()) || value.contains('\0') {
        return Err(Error::bad(
            "Text is empty, too long or contains an invalid character.",
        ));
    }
    Ok(value)
}

fn require_changed(count: u64) -> Result<(), Error> {
    match count {
        1 => Ok(()),
        _ => Err(Error::conflict(
            "The record changed or is unavailable. Refresh before continuing.",
        )),
    }
}

pub(crate) async fn validated_chat_settings(
    db: &mut sqlx::PgConnection,
    owner: &str,
    raw: Value,
) -> Result<Value, Error> {
    let settings: settings::Settings = serde_json::from_value(raw)?;
    settings.validate_flow(db, owner).await?;
    settings.fallbacks().validate(db, None).await?;
    settings::validate(db, &settings, false).await
}

/// Settings for a new conversation that is a thread of a channel, led by its leader.
pub(crate) async fn channel_thread_settings(
    db: &mut sqlx::PgConnection,
    owner: &str,
    channel: Uuid,
    raw: Value,
) -> Result<Value, Error> {
    let mut settings = validated_chat_settings(db, owner, raw).await?;
    channels::lead(db, owner, channel, &mut settings).await?;
    Ok(settings)
}

/// The operator can start an unsent chat with a browser or a call. Both keep the
/// same composer settings and draft ID. A retry must never change an existing chat.
pub(crate) async fn create_chat_draft(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    id: Uuid,
    channel_id: Option<Uuid>,
    raw: Value,
) -> Result<bool, Error> {
    let settings = match channel_id {
        Some(channel) => channel_thread_settings(tx, owner, channel, raw).await?,
        None => validated_chat_settings(tx, owner, raw).await?,
    };
    let created = sqlx::query(
        "INSERT INTO mira_conversations(id,owner,title,settings,channel_id)
        VALUES($1,$2,'New conversation',$3,$4) ON CONFLICT(id) DO NOTHING",
    )
    .bind(id)
    .bind(owner)
    .bind(settings)
    .bind(channel_id)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        == 1;
    if created {
        crate::event(tx, owner, "conversation.created", &id.to_string()).await?;
    }
    Ok(created)
}
