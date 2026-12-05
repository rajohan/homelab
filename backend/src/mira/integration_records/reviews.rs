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
    pending: bool,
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
    let allowed: Vec<_> = [
        Kind::Code,
        Kind::Job,
        Kind::Mail,
        Kind::Publication,
        Kind::Social,
    ]
    .into_iter()
    .filter(|k| k.allowed())
    .map(Kind::key)
    .collect();
    let mut rows:Vec<Value>=sqlx::query_scalar(r#"WITH actions AS (
        SELECT id,'code' AS kind,created_at,state,owner,conversation_id,version,content_hash FROM mira_code_publications
        UNION ALL SELECT id,'job',created_at,CASE WHEN cleanup='pending' THEN 'needs_attention' ELSE state END,owner,conversation_id,version,content_hash FROM mira_code_jobs
        UNION ALL SELECT id,'mail',created_at,state,owner,conversation_id,version,content_hash FROM mira_mail_drafts
        UNION ALL SELECT id,'publication',created_at,state,owner,conversation_id,version,content_hash FROM mira_publications
        UNION ALL SELECT id,'social',created_at,state,owner,conversation_id,version,content_hash FROM mira_social_drafts
    ), owned AS (
        SELECT id,kind,state,created_at,true AS pending FROM actions WHERE state='draft' AND owner=$1 AND kind=ANY($7)
        AND NOT EXISTS(SELECT 1 FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE r.owner=actions.owner AND r.conversation_id=actions.conversation_id
          AND t.state='running' AND t.message='Preparing requested action.' AND t.proposal->>'id'=actions.id::text AND t.proposal->>'kind'=actions.kind
          AND t.proposal->>'version'=actions.version::text AND t.proposal->>'contentHash'=actions.content_hash
          AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp())
        AND (conversation_id=$2 OR ($2::uuid IS NULL AND NOT EXISTS(SELECT 1 FROM mira_conversations c WHERE c.id=actions.conversation_id AND c.owner=$1 AND c.deleted_at IS NULL
          AND (NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual) OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual)))))
    )
    SELECT to_jsonb(page) FROM (
        SELECT id,kind,state,pending,to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "createdAt" FROM owned
        WHERE $3::uuid IS NULL OR (pending,created_at,id,kind)<($4::boolean,$5::timestamptz,$3::uuid,$6::text)
        ORDER BY pending DESC,created_at DESC,id DESC,kind DESC LIMIT 51) page"#)
        .bind(owner).bind(q.id).bind(before.map(|c|c.id)).bind(before.map(|c|c.pending)).bind(before.map(|c|c.created_at)).bind(before.map(|c|c.kind.key())).bind(allowed).fetch_all(pool).await?;
    let next = if rows.len() > 50 {
        rows.truncate(50);
        let last = &rows[49];
        Some(
            json!({"id":last["id"],"kind":last["kind"],"pending":last["pending"],"createdAt":last["createdAt"]}),
        )
    } else {
        None
    };
    Ok(json!({"rows":rows,"nextCursor":next}))
}
