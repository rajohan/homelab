use super::*;
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultData<T> {
    data: T,
    #[schemars(extend("const"="untrusted_social_content"))]
    trust: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Profile {
    name: String,
    description: String,
    karma: Option<f64>,
    posts: Option<f64>,
    comments: Option<f64>,
    claimed: Option<bool>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Post {
    id: String,
    title: String,
    author: Option<String>,
    community: Option<String>,
    created_at: Option<String>,
    truncated: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PostDetail {
    #[serde(flatten)]
    post: Post,
    content: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FeedRow {
    #[serde(flatten)]
    post: Post,
    excerpt: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Feed {
    posts: Vec<FeedRow>,
    next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moderation {
    id: String,
    deleted: Option<bool>,
    spam: Option<bool>,
    verification_status: Option<String>,
    created_at: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ActivityPost {
    #[serde(flatten)]
    state: Moderation,
    title: String,
    preview: Option<String>,
    preview_truncated: Option<bool>,
    community: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParentPost {
    id: String,
    title: String,
    community: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ActivityComment {
    #[serde(flatten)]
    state: Moderation,
    excerpt: Option<String>,
    truncated: Option<bool>,
    post: ParentPost,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Activity {
    name: String,
    #[schemars(extend("const"=false))]
    complete_history: bool,
    posts: Vec<ActivityPost>,
    comments: Vec<ActivityComment>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Comment {
    #[serde(flatten)]
    state: Moderation,
    parent_id: Option<String>,
    depth: usize,
    excerpt: Option<String>,
    truncated: Option<bool>,
    author: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Comments {
    post_id: String,
    sort: Ordering,
    comments: Vec<Comment>,
    roots_in_page: usize,
    next_cursor: Option<String>,
    truncated: bool,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Ordering {
    Best,
    New,
    Old,
}
pub(super) fn schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_moltbook_profile" => serialized_schema::<ResultData<Profile>>(),
        "mira_moltbook_feed" => serialized_schema::<ResultData<Feed>>(),
        "mira_moltbook_post" => serialized_schema::<ResultData<PostDetail>>(),
        "mira_moltbook_activity" => serialized_schema::<ResultData<Activity>>(),
        "mira_moltbook_comments" => serialized_schema::<ResultData<Comments>>(),
        _ => return None,
    })
}
