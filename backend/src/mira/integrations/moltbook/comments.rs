use super::{
    views::{Named, check, summary},
    *,
};
use std::collections::HashSet;
#[derive(Deserialize)]
struct Thread {
    post_id: String,
    sort: String,
    comments: Vec<Value>,
    has_more: bool,
    next_cursor: Option<String>,
}
#[derive(Deserialize)]
struct Comment {
    id: String,
    post_id: String,
    parent_id: Option<String>,
    content: Option<String>,
    author: Option<Named>,
    created_at: Option<String>,
    is_deleted: Option<bool>,
    is_spam: Option<bool>,
    verification_status: Option<String>,
    #[serde(default)]
    replies: Vec<Value>,
}
impl Provider {
    pub(super) async fn comments(&self, input: Comments) -> Result<Value, Error> {
        let sort = match input.sort.unwrap_or(CommentOrder::New) {
            CommentOrder::Best => "best",
            CommentOrder::New => "new",
            CommentOrder::Old => "old",
        };
        let result: Thread = self
            .get(
                &format!("posts/{}/comments", selected(&input.id)?),
                &parameters(sort, input.cursor.as_deref())?,
            )
            .await?;
        let roots = result.comments.len();
        if result.post_id != input.id || result.sort != sort || roots > 25 {
            return Err(invalid());
        }
        let cursor =
            next_cursor(result.has_more, result.next_cursor, input.cursor.as_deref())?;
        let mut stack = vec![(result.comments.into_iter(), None::<String>)];
        let mut seen = HashSet::new();
        let mut comments = Vec::new();
        let mut truncated = false;
        while !stack.is_empty() {
            let depth = stack.len() - 1;
            let (nodes, parent) = &mut stack[depth];
            let Some(value) = nodes.next() else {
                stack.pop();
                continue;
            };
            if comments.len() == 100 {
                truncated = true;
                break;
            }
            let c: Comment = serde_json::from_value(value).map_err(|_| invalid())?;
            if !identifier(&c.id)
                || c.post_id != input.id
                || &c.parent_id != parent
                || !seen.insert(c.id.clone())
            {
                return Err(invalid());
            }
            check(c.created_at.as_deref(), 100)?;
            check(c.verification_status.as_deref(), 64)?;
            let (excerpt, cut) = summary(c.content.as_deref(), c.is_deleted)?;
            comments.push(json!({"id":c.id,"parentId":parent,"depth":depth,"excerpt":excerpt,"truncated":cut,"author":Named::of(&c.author)?,"createdAt":c.created_at,"deleted":c.is_deleted,"spam":c.is_spam,"verificationStatus":c.verification_status}));
            if !c.replies.is_empty() {
                if depth == 32 {
                    truncated = true;
                } else {
                    stack.push((c.replies.into_iter(), Some(c.id)));
                }
            }
        }
        Ok(
            json!({"postId":input.id,"sort":sort,"comments":comments,"rootsInPage":roots,"nextCursor":cursor,"truncated":truncated}),
        )
    }
}
