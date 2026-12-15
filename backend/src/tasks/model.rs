use crate::mira::Fallbacks;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(super) const MAX_REFERENCE: i64 = 9_999_999_999;
pub(super) const MAX_REFERENCES: usize = 100;
pub(super) const MAX_TITLE: usize = 160;
pub(super) const MAX_DESCRIPTION: usize = 32_000;
pub(super) const MAX_CRITERIA: usize = 4_000;
pub(super) const MAX_PROGRESS: usize = 4_000;
pub(super) const MAX_LABELS: usize = 12;
pub(super) const MAX_LABEL: usize = 40;
pub(super) const MAX_SEARCH: usize = 160;

macro_rules! choices {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Serialize, JsonSchema)]
        pub(super) enum $name {
            $(#[serde(rename = $wire)] $variant),+
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
                let value = String::deserialize(input)?;
                match value.as_str() {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(serde::de::Error::unknown_variant(&value, &[$($wire),+])),
                }
            }
        }
        impl $name {
            pub(super) fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $wire),+ }
            }
        }
    };
}
choices!(Status { Todo => "todo", InProgress => "in_progress", Blocked => "blocked", Done => "done" });
choices!(Assignee { Operator => "operator", Mira => "mira" });
choices!(Priority { Low => "low", Normal => "normal", High => "high", Urgent => "urgent" });

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
pub(super) struct Number(#[schemars(range(min = 1, max = MAX_REFERENCE))] pub(super) i64);

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
pub(super) struct Label(#[schemars(length(min = 1, max = MAX_LABEL))] pub(super) String);

#[derive(Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Lookup {
    Id { id: Uuid },
    Number { number: Number },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct References {
    #[schemars(length(min = 1, max = MAX_REFERENCES))]
    pub numbers: Vec<Number>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Cursor {
    Id(Uuid),
    Board {
        id: Uuid,
        #[schemars(range(min = 0, max = 3))]
        rank: i32,
        at: DateTime<Utc>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    #[serde(default)]
    #[schemars(length(max = MAX_SEARCH))]
    pub search: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Status")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Assignee")]
    pub assignee: Option<Assignee>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Cursor")]
    pub before: Option<Cursor>,
    #[serde(default)]
    pub due: bool,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    pub id: Uuid,
    #[schemars(range(min = 1))]
    pub version: i32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ProgressPage {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Uuid")]
    pub before: Option<Uuid>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NewProgress {
    pub task_id: Uuid,
    #[schemars(length(min = 1, max = MAX_PROGRESS))]
    pub text: String,
    /// A working Mira run records its board column and note together using the current task version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<WorkProgress>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WorkProgress {
    #[schemars(range(min = 1))]
    pub version: i32,
    pub status: WorkStatus,
}

choices!(WorkStatus { InProgress => "in_progress", Blocked => "blocked", Done => "done" });

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ChangeProgress {
    pub task_id: Uuid,
    pub id: Uuid,
    /// The current revision from tasks_progress.
    pub revision: Uuid,
    pub change: Correction,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Correction {
    Edit {
        #[schemars(length(min = 1, max = MAX_PROGRESS))]
        text: String,
    },
    Delete,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Edit {
    #[schemars(length(min = 1, max = MAX_TITLE))]
    pub title: String,
    #[schemars(length(max = MAX_DESCRIPTION))]
    pub description: String,
    pub status: Status,
    pub assignee: Assignee,
    pub priority: Priority,
    #[schemars(length(max = MAX_LABELS))]
    pub labels: Vec<Label>,
    pub due_at: Option<DateTime<Utc>>,
    #[schemars(length(max = MAX_CRITERIA))]
    pub completion_criteria: String,
    pub conversation_id: Option<Uuid>,
    /// Operator-selected settings for a new task chat. Existing chats keep their settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_settings: Option<crate::mira::WorkSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub auto_start: Option<bool>,
    /// The model the task's turns move to when their model cannot run them, as a list of
    /// one. Empty uses the conversation's, else the agent's, else Mira's. Leave out to keep
    /// the current choice. Only the operator changes it, from the dashboard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Fallbacks")]
    pub fallback_models: Option<Fallbacks>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    #[serde(flatten)]
    pub revision: Revision,
    #[serde(flatten)]
    pub edit: Edit,
}

// PostgreSQL encodes its JSON timestamps with the session's offset and microsecond precision.
// Preserve that spelling in the row. Board cursors use chrono's UTC serialization.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
struct Timestamp(#[schemars(with = "DateTime<Utc>")] String);

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Task {
    pub id: Uuid,
    number: Number,
    title: String,
    description: String,
    status: Status,
    assignee: Assignee,
    /// The linked conversation's current specialist. Absent for Mira or an operator.
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
    priority: Priority,
    labels: Vec<Label>,
    auto_start: bool,
    /// The model the task's turns move to when their model cannot run them, as a list of
    /// one. Empty uses the conversation's, else the agent's, else Mira's.
    fallback_models: Fallbacks,
    due_at: Option<Timestamp>,
    completion_criteria: String,
    completed_at: Option<Timestamp>,
    conversation_id: Option<Uuid>,
    #[schemars(range(min = 1))]
    version: i32,
    created_at: Timestamp,
    updated_at: Timestamp,
    /// Whether only the operator has created or changed the task. Present when one
    /// task is read; lists leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    operator_authored: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Progress {
    /// Non-null only for comments the current caller may change.
    revision: Option<Uuid>,
    edited_at: Option<Timestamp>,
    pub id: Uuid,
    actor: String,
    /// The agent on the writing run, independent of later task reassignment.
    agent: Option<String>,
    operator_authored: bool,
    content: String,
    created_at: Timestamp,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Page<T, C> {
    #[schemars(length(max = 30))]
    pub rows: Vec<T>,
    pub next_cursor: Option<C>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Saved {
    pub id: Uuid,
    #[schemars(range(min = 1))]
    pub number: i32,
    pub created: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Added {
    pub id: Uuid,
}
