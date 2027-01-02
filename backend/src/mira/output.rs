use super::*;
use crate::mcp::serialized_schema;
use serde::Serialize;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Page<T, C = Uuid> {
    pub(super) rows: Vec<T>,
    pub(super) next_cursor: Option<C>,
}

impl<T: Serialize> Page<T> {
    pub(super) fn from_rows(
        rows: Vec<sqlx::types::Json<T>>,
        size: usize,
        id: impl Fn(&T) -> Uuid,
    ) -> Value {
        json!(Self::with_cursor(rows, size, id))
    }
    /// Each query reads one extra record to distinguish a full last page.
    pub(super) fn with_cursor(
        mut rows: Vec<sqlx::types::Json<T>>,
        size: usize,
        id: impl Fn(&T) -> Uuid,
    ) -> Self {
        let more = rows.len() > size;
        rows.truncate(size);
        let next_cursor = rows.last().filter(|_| more).map(|row| id(row));
        Self {
            next_cursor,
            rows: rows.into_iter().map(|row| row.0).collect(),
        }
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StartedRun {
    pub id: Uuid,
    pub conversation_id: Uuid,
}

#[derive(Serialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Presets {
    pub created: usize,
    pub flows: usize,
    pub unavailable: Vec<String>,
}

pub(crate) fn schema(name: &str) -> Option<Value> {
    Some(match name {
        operator::ACTIONS => serialized_schema::<operator::Controls>(),
        operator::REQUEST => serialized_schema::<operator::Outcome>(),
        "mira_dashboard_state" => observations::output_schema(),
        "mira_runtime_models" => serialized_schema::<settings::Catalog>(),
        "mira_runs_list" => {
            serialized_schema::<Page<runs::Summary, crate::ops::page::Cursor>>()
        }
        "mira_runs_read" => serialized_schema::<runs::Details>(),
        "mira_runs_usage" => serialized_schema::<runs::usage::History>(),
        "mira_task_work_history" => serialized_schema::<runs::TaskHistory>(),
        "mira_chatgpt_login" | "mira_chatgpt_change" => {
            serialized_schema::<connection::Requested>()
        }
        "mira_chatgpt_status" => serialized_schema::<connection::Subscription>(),
        "mira_runtime_status" => serialized_schema::<settings::RuntimeStatus>(),
        "mira_task_work_start" | "mira_automations_run" => {
            serialized_schema::<StartedRun>()
        }
        "mira_automations_presets" => serialized_schema::<Presets>(),
        "mira_automations_preview" => serialized_schema::<automations::Forecast>(),
        "mira_automations_list" => serialized_schema::<automations::Schedules>(),
        "mira_source_prepare" => crate::tasks::output_schema("tasks.create"),
        "mira_source_offer" => serialized_schema::<Option<source::Offer>>(),
        "mira_source_accept" => serialized_schema::<StartedRun>(),
        "mira_voice_live" => serialized_schema::<voice::CallAnswer>(),
        "mira_voice_connect" | "mira_voice_preview" => {
            serialized_schema::<voice::SessionAnswer>()
        }
        "mira_voice_models" => serialized_schema::<voice::VoiceModels>(),
        "mira_voice_save" => serialized_schema::<voice::Preference>(),
        "mira_voice_progress" => serialized_schema::<voice::Progress>(),
        "mira_proposals_inbox" => serialized_schema::<Vec<questions::InboxEntry>>(),
        "mira_proposals_list" => serialized_schema::<Vec<questions::Pending>>(),
        "mira_proposals_decide" => serialized_schema::<proposals::DecisionResult>(),
        "mira_request_user_input" => serialized_schema::<questions::Asked>(),
        "mira_proposals_answer" => serialized_schema::<questions::Answered>(),
        "mira_controls_list" => serialized_schema::<Vec<automations::controls::Switch>>(),
        "mira_flows_available" => serialized_schema::<Vec<flows::Route>>(),
        "mira_flows_list" => serialized_schema::<Vec<flows::Flow>>(),
        "mira_agents_list" => serialized_schema::<Vec<agents::Agent>>(),
        "mira_agents_access" => {
            serialized_schema::<super::authority::inspection::Access>()
        }
        "mira_agents_dashboard" | "mira_agents_dashboard_save" => {
            serialized_schema::<super::dashboard::profile::DashboardProfile>()
        }
        "mira_agents_read" => serialized_schema::<agents::Profile>(),
        "mira_agents_assignments" => serialized_schema::<agents::AssignmentPage>(),
        "mira_agents_delegate" => serialized_schema::<agents::Delegated>(),
        "mira_collaborate" => serialized_schema::<executor::collaboration::Update>(),
        "mira_wait" => serialized_schema::<agents::Waited>(),
        "mira_agents_pass" => serialized_schema::<agents::Passed>(),
        "mira_message_react" | "mira_conversations_react" => {
            serialized_schema::<reactions::Reacted>()
        }
        "mira_channels_list" => serialized_schema::<Vec<channels::Channel>>(),
        "mira_images_generate" => serialized_schema::<codex::images::Made>(),
        "mira_knowledge_list" | "mira_knowledge_library" => {
            serialized_schema::<Page<knowledge::Entry>>()
        }
        "mira_knowledge_view" | "mira_knowledge_read" => {
            serialized_schema::<knowledge::Article>()
        }
        "mira_knowledge_search" | "mira_knowledge_lookup" => {
            serialized_schema::<memory::Matches>()
        }
        "mira_knowledge_history" => serialized_schema::<knowledge::History>(),
        "mira_knowledge_save"
        | "mira_knowledge_archive"
        | "mira_knowledge_import"
        | "mira_knowledge_propose"
        | "mira_knowledge_restore"
        | knowledge::CONTRIBUTE => serialized_schema::<Record>(),
        "mira_memory_list" => serialized_schema::<Page<memory::Memory>>(),
        "mira_memory_search" => serialized_schema::<memory::Found>(),
        "mira_reports_list" => serialized_schema::<Page<reports::Report>>(),
        "mira_reports_read" => serialized_schema::<reports::Detail>(),
        "mira_automations_create" | "mira_automations_update" => {
            serialized_schema::<automations::SavedAutomation>()
        }
        "mira_flows_save"
        | "mira_agents_save"
        | "mira_channels_save"
        | "mira_memory_create"
        | "mira_memory_update"
        | "mira_memory_restore"
        | "mira_reports_create"
        | "mira_conversations_create"
        | "mira_voice_transcript"
        | "mira_voice_draft"
        | "mira_chat_send" => serialized_schema::<Record>(),
        "mira_improvements_allow" | "mira_improvements_grant" => {
            serialized_schema::<improvements::Permission>()
        }
        _ => {
            return operations::output_schema(name)
                .or_else(|| skills::output_schema(name))
                .or_else(|| improvements::automatic::output_schema(name))
                .or_else(|| source::output_schema(name))
                .or_else(|| files::output_schema(name))
                .or_else(|| git_view::output_schema(name))
                .or_else(|| activity::output_schema(name))
                .or_else(|| integration_records::output_schema(name))
                .or_else(|| conversations::output_schema(name));
        }
    })
}
