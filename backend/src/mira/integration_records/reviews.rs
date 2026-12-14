use super::*;
use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Deserialize, Serialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Code,
    Job,
    Mail,
    Publication,
    Social,
}
impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Job => "job",
            Self::Mail => "mail",
            Self::Publication => "publication",
            Self::Social => "social",
        }
    }
    fn collection(self) -> (&'static str, &'static str) {
        match self {
            Self::Code => ("mira_code_list", "mira:code:read"),
            Self::Job => ("mira_code_jobs_list", "mira:code:read"),
            Self::Mail => ("mira_mail_drafts_list", "mira:mail:read"),
            Self::Publication => ("mira_publications_list", "mira:publications:read"),
            Self::Social => ("mira_social_list", "mira:social:read"),
        }
    }
    fn allowed(self) -> bool {
        crate::has_grant(self.collection().1)
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Cursor {
    id: Uuid,
    kind: Kind,
    created_at: DateTime<Utc>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Page {
    id: Option<Uuid>,
    before: Option<Cursor>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Action {
    id: Uuid,
    kind: Kind,
}
pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::new::<Page>(
        "mira_proposals_actions",
        "List outstanding requests in a conversation or the dashboard review queue.",
        "mira:reviews:read",
    ),
    Operation::new::<Action>(
        "mira_proposals_action",
        "Read the selected action and its current outcome.",
        "mira:reviews:read",
    ),
];
pub(in crate::mira) fn allowed_kinds() -> Vec<&'static str> {
    [
        Kind::Code,
        Kind::Job,
        Kind::Mail,
        Kind::Publication,
        Kind::Social,
    ]
    .into_iter()
    .filter(|k| k.allowed())
    .map(Kind::key)
    .collect()
}

pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_proposals_action" {
        let q: Action = serde_json::from_value(input)?;
        if !q.kind.allowed() {
            return Err(Error::forbidden("Access to this integration is required."));
        }
        let draft = Collection::for_tool(q.kind.collection().0)
            .expect("built-in integration")
            .one(pool, owner, q.id)
            .await?;
        return Ok(json!({"kind":q.kind,"draft":draft}));
    }
    let q: Page = serde_json::from_value(input)?;
    let before = q.before.as_ref();
    let mut rows:Vec<Value>=sqlx::query_scalar(concat!(include_str!("drafts.sql"),r#"
    SELECT to_jsonb(page) FROM (
        SELECT id,kind,to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "createdAt" FROM owned
        WHERE (conversation_id=$3 OR ($3::uuid IS NULL AND chat IS NULL))
          AND ($4::uuid IS NULL OR (created_at,id,kind)<($5::timestamptz,$4::uuid,$6::text))
        ORDER BY created_at DESC,id DESC,kind DESC LIMIT 51) page"#))
        .bind(owner).bind(allowed_kinds()).bind(q.id).bind(before.map(|c|c.id)).bind(before.map(|c|c.created_at)).bind(before.map(|c|c.kind.key())).fetch_all(pool).await?;
    let next = if rows.len() > 50 {
        rows.truncate(50);
        rows.last().cloned()
    } else {
        None
    };
    Ok(json!({"rows":rows,"nextCursor":next}))
}
