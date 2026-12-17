mod output;
pub(super) use output::output_schema;
use sqlx::types::Json;
pub(in crate::mira) mod evidence;
pub(in crate::mira) mod record;
use super::*;

/// Append an operator-visible transition to the same journal as public work
/// notes. The caller has already locked and verified the run in this transaction.
/// Never store a prompt, a private brief, a reviewer response or a tool result here.
pub(in crate::mira) async fn milestone(
    tx: &mut turns::Tx<'_>,
    run: Uuid,
    event: &'static str,
    detail: &str,
) -> Result<(), Error> {
    let detail = record::clean(detail);
    let detail = if record::private(&detail) {
        "Sensitive detail withheld."
    } else {
        &detail
    };
    sqlx::query(
        "INSERT INTO mira_work_notes(id,run_id,event,content,created_at)
        SELECT $1,r.id,$3,left($4,512),clock_timestamp() FROM mira_runs r
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$2 AND r.manual AND r.automation_id IS NULL AND c.deleted_at IS NULL",
    )
    .bind(Uuid::now_v7())
    .bind(run)
    .bind(event)
    .bind(detail)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

const READ: &str = "mira:activity:read";
pub(super) const OPS: &[Operation] = &[
    Operation::new::<Timeline>(
        "mira_activity_list",
        "Read tool receipts and public work notes. Conversation readers also see run milestones and the work of assigned specialists.",
        READ,
    ),
    Operation::new::<Command>(
        "mira_activity_output",
        "Read stored command output for a specific manual run receipt.",
        READ,
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Timeline {
    /// The conversation whose runs to read, every agent's included.
    conversation_id: Uuid,
    /// The previous page's `nextCursor`, to read the entries before it.
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Command {
    id: Uuid,
    receipt_id: Uuid,
}
pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_activity_list" => {
            let q: Timeline = serde_json::from_value(input)?;
            sqlx::query_scalar::<_, Json<output::Timeline>>(concat!(
                include_str!("receipts.sql"),
                    ", actors AS NOT MATERIALIZED (SELECT r.id,r.conversation_id,",
                    super::runs::agent_name!(),
                    " FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
                       WHERE $5 AND r.owner=$1 AND c.deleted_at IS NULL)",
                include_str!("activity.sql")
            ))
            .bind(owner)
            .bind(q.conversation_id)
            .bind(q.before)
            .bind(
                crate::has_grant("mira:code:read")
                    && crate::has_grant("mira:reviews:read"),
            )
            .bind(crate::has_grant("mira:conversations:read"))
            .fetch_optional(pool)
            .await?
            .map(|r| json!(r.0))
            .ok_or_else(|| Error::missing("Conversation not found."))
        }
        "mira_activity_output" => {
            let q: Command = serde_json::from_value(input)?;
            sqlx::query_scalar::<_,Json<output::Streams>>("SELECT jsonb_build_object('stdout',t.command_record->>'stdout','stderr',t.command_record->>'stderr','log',t.command_record->>'log','sources',t.command_record->'sources')
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
                WHERE r.owner=$1 AND r.id=$2 AND t.id=$3 AND r.manual AND r.automation_id IS NULL AND c.deleted_at IS NULL AND t.command_record IS NOT NULL")
                .bind(owner).bind(q.id).bind(q.receipt_id).fetch_optional(pool).await?.map(|r|json!(r.0)).ok_or_else(||Error::missing("Command output is unavailable."))
        }
        _ => Err(Error::missing("Unknown activity operation.")),
    }
}
