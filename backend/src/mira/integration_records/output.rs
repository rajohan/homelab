//! Dashboard records and their run-scoped views.
use super::*;
use crate::mcp::serialized_schema;
use crate::mira::{code_job, output::Page};
use chrono::{DateTime, Utc};
mod providers;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum CodeEntry {
    Job {
        id: Uuid,
        title: String,
        state: JobState,
        phase: String,
        cleanup: Cleanup,
        cancel_requested: bool,
        message: Option<String>,
        updated_at: DateTime<Utc>,
    },
    Code {
        id: Uuid,
        title: String,
        state: PublicationState,
        check_id: Option<Uuid>,
        commit: String,
        number: Option<i32>,
        message: Option<String>,
        updated_at: DateTime<Utc>,
    },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fields<C, S> {
    id: Uuid,
    version: i32,
    conversation_id: Option<Uuid>,
    state: S,
    content: C,
    content_hash: String,
    message: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JobFile {
    id: Uuid,
    name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    #[serde(flatten)]
    fields: Fields<code_job::Content, JobState>,
    task_id: Option<Uuid>,
    phase: String,
    cleanup: Cleanup,
    cancel_requested: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    output: String,
    files: Vec<JobFile>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JobSummary {
    id: Uuid,
    version: i32,
    content_hash: String,
    title: Option<String>,
    state: JobState,
    phase: String,
    cleanup: Cleanup,
    exit_code: Option<i32>,
    files: Vec<JobFile>,
    message: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JobResult {
    id: Uuid,
    version: i32,
    content_hash: String,
    content: code_job::Content,
    state: JobState,
    cleanup: Cleanup,
    exit_code: Option<i32>,
    files: Vec<JobFile>,
    message: Option<String>,
    stdout: String,
    stderr: String,
    output: String,
    truncated: bool,
    #[schemars(extend("const"="untrusted_sandbox_output"))]
    trust: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PullObservation {
    number: u64,
    url: String,
    state: PullState,
    draft: bool,
    commit: String,
    base: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    branch_sha: Option<String>,
    pull_request: Option<PullObservation>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Code {
    #[serde(flatten)]
    fields: Fields<code::Reviewed, PublicationState>,
    phase: Option<String>,
    branch: Option<String>,
    commit: Option<String>,
    number: Option<i32>,
    observation: Option<Observation>,
    inspection_requested: bool,
    observed_at: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mail {
    #[serde(flatten)]
    fields: Fields<mail::Content, MailState>,
    inbox_id: String,
    provider_message_id: Option<String>,
    provider_thread_id: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publication {
    #[serde(flatten)]
    fields: Fields<publication::Site<publication::File>, PublicationState>,
    account_id: String,
    phase: Option<String>,
    slug: Option<String>,
    provider_version_id: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Submission {
    #[serde(flatten)]
    fields: Fields<social::Content, SocialState>,
    agent_name: String,
    provider_id: Option<String>,
    expires_at: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Social {
    #[serde(flatten)]
    submission: Submission,
    challenge: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CheckedSource {
    content_hash: String,
    plan: homelab_workspace::Plan,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Workspace {
    commit: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    commit: String,
    paths: Vec<String>,
    edits_id: Uuid,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum JobState {
    Draft,
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
    NeedsAttention,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum PublicationState {
    Draft,
    Queued,
    Publishing,
    Published,
    NeedsAttention,
    Cancelled,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum SocialState {
    Draft,
    Queued,
    Publishing,
    VerificationRequired,
    QueuedVerification,
    Verifying,
    Submitted,
    NeedsAttention,
    Cancelled,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum MailState {
    Draft,
    Queued,
    Sending,
    Sent,
    NeedsAttention,
    Cancelled,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Cleanup {
    NotNeeded,
    Pending,
    Confirmed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PullState {
    Open,
    Closed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "draft",
    rename_all = "lowercase",
    deny_unknown_fields
)]
enum Action {
    Code(Code),
    Job(Job),
    Mail(Mail),
    Publication(Publication),
    Social(Social),
}

/// Automatic review can return the stored draft with a pending decision.
fn requested<T: JsonSchema>() -> Value {
    let normal = serialized_schema::<T>();
    let mut waiting = normal.clone();
    waiting["properties"]["state"] = json!({"const":"awaiting_approval"});
    waiting["properties"]["approvalRequired"] = json!({"const":true});
    waiting["required"]
        .as_array_mut()
        .expect("record fields")
        .push(json!("approvalRequired"));
    json!({"anyOf":[normal,waiting]})
}

pub(super) fn schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_code_history" => serialized_schema::<Page<CodeEntry, history::Cursor>>(),
        "mira_code_jobs_list" => serialized_schema::<Page<Job>>(),
        "mira_code_jobs_read"
        | "mira_code_jobs_save"
        | "mira_code_jobs_approve"
        | "mira_code_jobs_cancel" => serialized_schema::<Job>(),
        "mira_code_jobs_input" => serialized_schema::<code_job::Input>(),
        "mira_code_list" | "mira_github_publications" => {
            serialized_schema::<Page<Code>>()
        }
        "mira_code_read" | "mira_code_save" | "mira_code_approve" => {
            serialized_schema::<Code>()
        }
        "mira_code_source" => serialized_schema::<CheckedSource>(),
        "mira_mail_drafts_list" | "mira_mail_deliveries" => {
            serialized_schema::<Page<Mail>>()
        }
        "mira_mail_prepare" | "mira_mail_save" | "mira_mail_approve" => {
            serialized_schema::<Mail>()
        }
        "mira_publications_list" | "mira_herenow_publications" => {
            serialized_schema::<Page<Publication>>()
        }
        "mira_publications_save" | "mira_publications_approve" => {
            serialized_schema::<Publication>()
        }
        "mira_social_list" => serialized_schema::<Page<Social>>(),
        "mira_social_save" | "mira_social_approve" | "mira_social_verify" => {
            serialized_schema::<Social>()
        }
        "mira_moltbook_submissions" => serialized_schema::<Page<Submission>>(),
        "mira_code_cancel"
        | "mira_code_inspect"
        | "mira_mail_cancel"
        | "mira_publications_cancel"
        | "mira_social_cancel" => serialized_schema::<()>(),
        "mira_code_workspace_open" => serialized_schema::<Workspace>(),
        "mira_code_workspace_snapshot" => serialized_schema::<Snapshot>(),
        "mira_checkout_exec" => serialized_schema::<homelab_workspace::tool::Ran>(),
        "mira_checkout_read" => serialized_schema::<homelab_workspace::tool::Lines>(),
        "mira_checkout_write" => serialized_schema::<homelab_workspace::tool::Written>(),
        "mira_checkout_edit" => serialized_schema::<homelab_workspace::tool::Edited>(),
        "mira_checkout_search" => serialized_schema::<homelab_workspace::tool::Found>(),
        "mira_code_executions" => serialized_schema::<Page<JobSummary>>(),
        "mira_code_result" => serialized_schema::<JobResult>(),
        "mira_proposals_actions" => {
            serialized_schema::<Page<reviews::Cursor, reviews::Cursor>>()
        }
        "mira_proposals_action" => serialized_schema::<Action>(),
        "mira_code_edit" | "mira_code_check" | "mira_code_read_sources" => {
            requested::<Job>()
        }
        "mira_github_create_pr" => requested::<Code>(),
        "mira_herenow_publish" => requested::<Publication>(),
        "mira_moltbook_publish" => requested::<Submission>(),
        "mira_mail_reply" | "mira_mail_send" => requested::<Mail>(),
        _ => return providers::schema(name),
    })
}
