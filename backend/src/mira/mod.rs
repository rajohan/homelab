mod activity;
mod agents;
pub(crate) mod dashboard;
pub(crate) use activity::record::tool as tool_evidence;
pub(crate) mod authority;
mod automations;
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
mod git;
mod github;
mod health;
mod history;
#[cfg(unix)]
pub(crate) mod host;
mod improvements;
mod integration_records;
pub(crate) mod integrations;
mod lifecycle;
pub(crate) use lifecycle::reopen as reopen_task_chat;
pub(crate) mod memory;
mod observations;
mod operations;
pub(crate) mod output;
pub(crate) mod product;
mod proposals;
mod questions;
mod reactions;
pub(crate) use questions::proposal_questions_transport;
pub(crate) mod reminders;
mod reports;
mod runs;
mod runtime;
mod settings;
pub(crate) use settings::Fallbacks;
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

pub(crate) async fn resume_owner(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), Error> {
    automations::controls::resume_owner(tx, owner, now).await
}

use crate::Error;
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
            schema: || json!(schema_for!(T)),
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
            schema: || json!(schema_for!(T)),
        }
    }
}

fn operations() -> impl Iterator<Item = &'static Operation> {
    memory::OPS
        .iter()
        .chain(agents::OPS)
        .chain(reactions::OPS)
        .chain(codex::images::OPS)
        .chain(reports::OPS)
        .chain(operations::OPS)
        .chain(files::OPS)
        .chain(runtime::workspace::OPS)
        .chain(github::OPS)
        .chain(integrations::herenow::OPS)
        .chain(integrations::moltbook::OPS)
        .chain(history::OPS)
        .chain(integration_records::conversation::OPS)
        .chain(integration_records::actions::OPS)
        .chain(integration_records::OPS)
        .chain(integration_records::management::OPS)
        .chain(integration_records::code::OPS)
        .chain(integration_records::execution::OPS)
        .chain(integration_records::mail::OPS)
        .chain(integration_records::mail::inbox::OPS)
        .chain(integration_records::mail::chat::OPS)
        .chain(integration_records::social::OPS)
        .chain(integration_records::publication::OPS)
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
            let mut shape = (op.schema)()
                .as_object()
                .expect("tool input is an object")
                .clone();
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
    if op == "mira_proposals_decide" {
        return input.get("approve").and_then(Value::as_bool) != Some(false);
    }
    !matches!(
        op,
        "mira_automations_list"
            | "mira_integrations"
            | "mira_improvements_grant"
            | "mira_improvements_resolve"
            | "mira_improvements_allow"
            | "mira_code_jobs_list"
            | "mira_code_list"
            | "mira_mail_drafts_list"
            | "mira_social_list"
            | "mira_publications_list"
            | "mira_code_jobs_input"
            | "mira_code_jobs_read"
            | "mira_code_read"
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
            | "mira_publications_save"
            | "mira_social_save"
            | "mira_social_verify"
            | "mira_social_cancel"
            | "mira_publications_cancel"
            | "mira_voice_models"
            | "mira_voice_preview"
            | "mira_voice_connect"
            | "mira_activity_list"
            | "mira_controls_list"
            | "mira_activity_output"
            | "mira_chatgpt_status"
            | "mira_chatgpt_login"
            | "mira_chatgpt_cancel"
            | "mira_conversations_list"
            | "mira_conversations_count"
            | "mira_conversations_unread"
            | "mira_conversations_mark_read"
            | "mira_conversations_mark_unread"
            | "mira_conversations_read"
            | "mira_conversations_create"
            | "mira_conversations_change"
            | "mira_conversations_rename"
            | "mira_conversations_file"
            | "mira_conversations_react"
            | "mira_channels_list"
            | "mira_channels_save"
            | "mira_channels_delete"
            | "mira_files_list"
            | "mira_files_changes"
            | "mira_files_metadata"
            | "mira_agents_list"
            | "mira_agents_read"
            | "mira_agents_assignments"
            | "mira_agents_save"
            | "mira_agents_delete"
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
    if integration_records::mail::inbox::handles(op) {
        return integration_records::mail::inbox::read(pool, op, input).await;
    }
    if integrations::moltbook::handles(op) {
        return integrations::moltbook::read(pool, op, input).await;
    }
    if integrations::herenow::handles(op) {
        return integrations::herenow::read(pool, op, input).await;
    }
    if github::handles(op) {
        return github::read(pool, op, input).await;
    }
    if operations::handles(op) {
        let who = active_run()?;
        let receipt = RECEIPT
            .try_with(|id| *id)
            .map_err(|_| Error::forbidden("An executor tool receipt is required."))?;
        return operations::call(pool, &who, receipt, op, input).await;
    }
    if crate::browser::model::handles(op) || crate::companion::model::handles(op) {
        let who = active_run()?;
        let id = RECEIPT
            .try_with(|id| *id)
            .map_err(|_| Error::forbidden("An executor tool receipt is required."))?;
        if crate::companion::model::handles(op) {
            return crate::companion::model::call(pool, &who, id, op, input).await;
        }
        return crate::browser::model::call(pool, &who, id, op, input).await;
    }
    if op == "mira_request_user_input" {
        return questions::ask(pool, input).await;
    }
    if op == "mira_agents_delegate" {
        return agents::delegate(pool, &active_run()?, input).await;
    }
    if op == "mira_wait" {
        return agents::wait(pool, &active_run()?, input).await;
    }
    if op == "mira_agents_pass" {
        return agents::pass(pool, &active_run()?, input).await;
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
    if crate::is_external() && grant(op).is_none() {
        return Err(Error::forbidden(
            "Only the dashboard operator can perform this action.",
        ));
    }
    match op {
        name if name.starts_with("mira_improvements_") => {
            improvements::call(pool, owner, name, input).await
        }
        "mira_integrations" => integrations::list(pool, owner, input).await,
        "mira_proposals_decide" => proposals::decide(pool, owner, input).await,
        "mira_code_jobs_save" | "mira_code_jobs_approve" => {
            integration_records::execution::call(pool, owner, op, input).await
        }
        "mira_code_save" | "mira_code_approve" | "mira_code_source" => {
            integration_records::code::call(pool, owner, op, input).await
        }
        "mira_publications_save" | "mira_publications_approve" => {
            integration_records::publication::call(pool, owner, op, input).await
        }
        "mira_social_save" | "mira_social_verify" | "mira_social_approve" => {
            integration_records::social::call(pool, owner, op, input).await
        }
        "mira_mail_save" | "mira_mail_approve" => {
            integration_records::mail::call(pool, owner, op, input).await
        }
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
        name if name.starts_with("mira_agents_") => {
            agents::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_memory_") => {
            memory::call(pool, owner, op, input).await
        }
        name if name.starts_with("mira_reports_") => {
            reports::call(pool, owner, op, input).await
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
    if crate::browser::model::handles(operation)
        || operations::handles(operation)
        || crate::companion::model::handles(operation)
        || integration_records::mail::chat::handles(operation)
        || integration_records::mail::inbox::handles(operation)
        || integrations::moltbook::handles(operation)
        || integrations::herenow::handles(operation)
        || github::handles(operation)
        || integration_records::conversation::handles(operation)
        || integration_records::actions::handles(operation)
    {
        return true;
    }
    matches!(
        operation,
        "mira_code_workspace_open"
            | "mira_checkout_exec"
            | "mira_checkout_read"
            | "mira_checkout_write"
            | "mira_checkout_edit"
            | "mira_checkout_search"
            | "mira_workspace_show"
            | "mira_improvement_status"
            | "mira_improvement_submit"
            | "mira_skill_update_plan"
            | "mira_dependency_package"
            | "mira_code_workspace_snapshot"
            | "mira_file_create"
            | "mira_attachment_read"
            | "mira_conversation_history"
            | "mira_history_search"
            | "mira_history_read"
            | "mira_request_user_input"
            | "mira_agents_delegate"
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

#[derive(Deserialize, JsonSchema)]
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

fn page(rows: Vec<Value>, size: usize) -> Value {
    let cursor = (rows.len() == size).then(|| &rows[size - 1]["id"]);
    json!({ "rows":rows, "nextCursor":cursor })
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
    raw: Value,
) -> Result<Value, Error> {
    let settings: settings::Settings = serde_json::from_value(raw)?;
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
    let mut settings = validated_chat_settings(db, raw).await?;
    channels::lead(db, owner, channel, &mut settings).await?;
    Ok(settings)
}
