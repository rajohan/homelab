use super::*;
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultData<T> {
    data: T,
    #[schemars(extend("const"="untrusted_repository_content"))]
    trust: String,
    observed_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Base {
    commit: String,
    branch: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Head {
    #[serde(flatten)]
    branch: Base,
    repository: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pull {
    number: u64,
    url: String,
    title: String,
    state: PullState,
    draft: bool,
    author: Option<String>,
    head: Head,
    base: Base,
    updated_at: chrono::DateTime<chrono::FixedOffset>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Work {
    #[schemars(extend("const"=crate::mira::git::REPOSITORY))]
    repository: String,
    commit: String,
    page: u32,
    rows: Vec<Pull>,
    next_page: Option<u32>,
    truncated: bool,
    complete: bool,
    #[schemars(extend("const"="best_effort"))]
    consistency: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangedFile {
    path: String,
    previous_path: Option<String>,
    status: Change,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PullDetail {
    #[serde(flatten)]
    pull: Pull,
    body: String,
    body_truncated: bool,
    total_files: usize,
    page: u32,
    next_page: Option<u32>,
    truncated: bool,
    files: Vec<ChangedFile>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Tree {
    commit: String,
    rows: Vec<crate::mira::git::Entry>,
    next_after: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    commit: String,
    path: String,
    guidance: Vec<String>,
    #[serde(flatten)]
    state: FileState,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Blob {
    mode: String,
    bytes: usize,
    git_sha: String,
    sha256: String,
    content: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Change {
    Added,
    Removed,
    Modified,
    Renamed,
    Copied,
    Changed,
    Unchanged,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum FileState {
    Missing,
    Unsupported,
    TooLarge {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "usize")]
        bytes: Option<usize>,
        next_offset: Option<usize>,
    },
    Ready {
        #[serde(flatten)]
        blob: Blob,
    },
    Slice {
        #[serde(flatten)]
        blob: Blob,
        offset: usize,
        next_offset: Option<usize>,
        length: usize,
    },
}
pub(super) fn schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_github_work" => serialized_schema::<ResultData<Work>>(),
        "mira_github_pull_request" => serialized_schema::<ResultData<PullDetail>>(),
        "mira_github_tree" => serialized_schema::<ResultData<Tree>>(),
        "mira_github_file" => serialized_schema::<ResultData<File>>(),
        _ => return None,
    })
}
