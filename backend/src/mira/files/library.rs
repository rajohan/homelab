//! The file library: one owner's files by type, source and name.
//!
//! A file's type comes from its stored media type and the extension of its name. Its
//! source comes from what refers to it now: the earliest live chat message that carries
//! it, otherwise the code job or run whose work file it still is. Both are derived when
//! the library is read, so every writer's files are grouped the same way and the
//! dashboard and MCP clients share one definition.
use super::*;
use serde::Serialize;
use sqlx::types::Json;

const PAGE: usize = 30;
/// Extensions of audio and video files, beyond `audio/*` and `video/*` media types.
const AUDIO_VIDEO: &[&str] = &[
    "aac", "aif", "aiff", "avi", "flac", "m4a", "m4v", "mkv", "mov", "mp3", "mp4",
    "mpeg", "mpg", "oga", "ogg", "ogv", "opus", "wav", "weba", "webm", "wma", "wmv",
];
/// Extensions of documents, beyond PDF files.
const DOCUMENTS: &[&str] = &[
    "adoc", "doc", "docx", "epub", "key", "log", "markdown", "md", "mdown", "odp", "odt",
    "pages", "ppt", "pptx", "rst", "rtf", "tex", "text", "txt",
];
const SPREADSHEETS: &[&str] = &["csv", "numbers", "ods", "tsv", "xls", "xlsm", "xlsx"];
const CODE: &[&str] = &[
    "bash",
    "bat",
    "c",
    "cc",
    "cfg",
    "cjs",
    "cmd",
    "conf",
    "cpp",
    "cs",
    "css",
    "dart",
    "diff",
    "env",
    "fish",
    "go",
    "gql",
    "gradle",
    "graphql",
    "h",
    "hcl",
    "hpp",
    "htm",
    "html",
    "ini",
    "java",
    "js",
    "json",
    "jsonc",
    "jsonl",
    "jsx",
    "kt",
    "kts",
    "less",
    "lock",
    "lua",
    "mjs",
    "ndjson",
    "nix",
    "patch",
    "php",
    "pl",
    "properties",
    "proto",
    "ps1",
    "psm1",
    "py",
    "r",
    "rb",
    "rs",
    "sass",
    "scala",
    "scss",
    "sh",
    "sql",
    "svelte",
    "svg",
    "swift",
    "tf",
    "toml",
    "ts",
    "tsx",
    "vue",
    "xml",
    "yaml",
    "yml",
    "zsh",
];
/// Whole names of code files without an extension of their own.
const CODE_NAMES: &[&str] = &["dockerfile", "justfile", "makefile", ".env"];
/// Name patterns of code files whose extension names a variant, such as `Dockerfile.dev`.
const CODE_PATTERNS: &[&str] = &["dockerfile.%", ".env.%"];

/// The kind of content a file holds, as the library groups it.
#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) enum Category {
    Image,
    Document,
    Code,
    Spreadsheet,
    AudioVideo,
    Other,
}
impl Category {
    fn value(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
            Self::Code => "code",
            Self::Spreadsheet => "spreadsheet",
            Self::AudioVideo => "audioVideo",
            Self::Other => "other",
        }
    }
}

/// A part of the library, by where its files came from.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Source {
    /// Added in the last seven days.
    Recent,
    /// Attached to at least one message in a live conversation.
    Shared,
    /// Work files marked by a run or job and not attached to a live message.
    Work,
    /// Sent by the operator in a chat.
    Uploads,
    /// Made by Mira herself.
    Mira,
    /// Made by the specialist agent named by `agent`.
    Agent,
    /// Made by an automation's run.
    Automations,
    /// Made by a run that worked on a task.
    Tasks,
    /// Not in a chat: an upload never sent, or a file whose chat was deleted.
    NotInChat,
}
impl Source {
    fn value(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Shared => "shared",
            Self::Work => "work",
            Self::Uploads => "uploads",
            Self::Mira => "mira",
            Self::Agent => "agent",
            Self::Automations => "automations",
            Self::Tasks => "tasks",
            Self::NotInChat => "notInChat",
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    /// Continue after this file: the previous page's nextCursor. The first page also
    /// carries the counts.
    before: Option<Uuid>,
    /// Only files whose name contains this text, in any case.
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    /// Only files of this type.
    category: Option<Category>,
    /// Only files from this source.
    source: Option<Source>,
    /// The specialist agent whose files to list, with source `agent` only.
    agent: Option<Uuid>,
}

/// How a file came into the library.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Origin {
    /// The operator sent it in a chat.
    Upload,
    /// Agent work without a linked run or permission to identify its author.
    Agent,
    /// A run by Mira herself.
    Mira,
    /// A delegated run without a specialist.
    Helper,
    /// A specialist's run, even if its profile was since removed.
    Specialist,
    /// No chat message, run or job records where it came from, as for an upload that was
    /// never sent.
    Unknown,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Named {
    id: Uuid,
    name: String,
}

/// The conversation that has a file.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Place {
    id: Uuid,
    title: String,
    /// The message that shows the file, when a message carries it.
    message_id: Option<Uuid>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LibraryFile {
    id: Uuid,
    name: String,
    media_type: String,
    bytes: i32,
    created_at: String,
    category: Category,
    origin: Origin,
    /// The specialist's profile when it still exists and is visible to the caller.
    agent: Option<Named>,
    /// The automation whose run made it, for a caller that may read automations.
    automation: Option<Named>,
    /// The live conversation that has it, for a caller that may read conversations.
    conversation: Option<Place>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AgentCount {
    id: Uuid,
    name: String,
    count: i64,
}

/// Files per source. Only the search narrows them. A source the caller may not read, its
/// agents, automations, tasks or conversations, is left out.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceCounts {
    all: i64,
    recent: i64,
    uploads: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    mira: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    automations: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tasks: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    not_in_chat: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shared: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<i64>,
    /// The specialist agents that made files, by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    agents: Option<Vec<AgentCount>>,
}

/// Files per type, within the search and the chosen source.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TypeCounts {
    all: i64,
    image: i64,
    document: i64,
    code: i64,
    spreadsheet: i64,
    audio_video: i64,
    other: i64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Counts {
    sources: SourceCounts,
    types: TypeCounts,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Library {
    rows: Vec<LibraryFile>,
    next_cursor: Option<Uuid>,
    /// The counts of the library's sources and types, on the first page only.
    #[serde(skip_serializing_if = "Option::is_none")]
    counts: Option<Counts>,
}

/// Read one page of the owner's library in a single statement.
pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Filter = serde_json::from_value(input)?;
    if (q.source == Some(Source::Agent)) != q.agent.is_some() {
        return Err(Error::bad(
            "Name an agent together with source agent, and only then.",
        ));
    }
    // What a file's source names is read under that thing's own grant, not the files'.
    let chats = crate::has_grant("mira:conversations:read");
    let agents = crate::has_grant("mira:agents:read");
    let automations = crate::has_grant("mira:automations:read");
    let tasks = crate::has_grant("tasks:read");
    let readable = match q.source {
        Some(Source::Mira | Source::Agent) => agents,
        Some(Source::Automations) => automations,
        Some(Source::Tasks) => tasks,
        Some(Source::NotInChat | Source::Shared | Source::Work) => chats,
        Some(Source::Recent | Source::Uploads) | None => true,
    };
    if !readable {
        return Err(Error::forbidden(
            "This source needs the grant to read what it names: agents, automations, tasks or conversations.",
        ));
    }
    let (rows, counts): (Json<Vec<LibraryFile>>, Option<Json<Counts>>) =
        sqlx::query_as(include_str!("library.sql"))
            .bind(owner)
            .bind(bounded(&q.search, 0, 160)?)
            .bind(q.before)
            .bind(q.category.map(Category::value))
            .bind(q.source.map(Source::value))
            .bind(q.agent)
            .bind(q.before.is_none())
            .bind(AUDIO_VIDEO)
            .bind(DOCUMENTS)
            .bind(SPREADSHEETS)
            .bind(CODE)
            .bind(CODE_NAMES)
            .bind(CODE_PATTERNS)
            .bind(chats)
            .bind(agents)
            .bind(automations)
            .bind(tasks)
            .fetch_one(pool)
            .await?;
    let mut rows = rows.0;
    let next_cursor = (rows.len() > PAGE).then(|| {
        rows.truncate(PAGE);
        rows[PAGE - 1].id
    });
    Ok(json!(Library {
        rows,
        next_cursor,
        counts: counts.map(|counts| counts.0),
    }))
}
