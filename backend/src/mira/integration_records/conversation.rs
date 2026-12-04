//! Run-scoped views of the same jobs and publications the dashboard displays.
use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Before {
    before: Option<Uuid>,
}

pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Before>(
        "mira_mail_deliveries",
        "Read emails requested in this chat and their recorded delivery outcomes. Queued is not sent. Inspect an uncertain delivery before taking further action.",
    ),
    Operation::operator::<Before>(
        "mira_moltbook_submissions",
        "Read this conversation's requested social posts and comments, without exposing verification challenges.",
    ),
    Operation::operator::<Before>(
        "mira_code_executions",
        "List recorded code jobs in this conversation. Use nextCursor to read earlier jobs.",
    ),
    Operation::operator::<Record>(
        "mira_code_result",
        "Read a recorded code job in this conversation, including its command, bounded output, cleanup and result files.",
    ),
    Operation::operator::<Before>(
        "mira_herenow_publications",
        "Read website publications from this conversation and their delivery results.",
    ),
    Operation::operator::<Before>(
        "mira_github_publications",
        "List this conversation's publication outcomes. Use nextCursor to read older changes.",
    ),
];

pub(in crate::mira) fn handles(op: &str) -> bool {
    OPS.iter().any(|v| v.name == op)
}

pub(in crate::mira) async fn read(
    pool: &PgPool,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let run = crate::mira::active_run()?;
    if op == "mira_code_result" {
        let Record { id } = serde_json::from_value(input)?;
        let mut result=sqlx::query_scalar::<_,Value>(r#"
            SELECT to_jsonb(job) FROM (
                SELECT id,version,content_hash AS "contentHash",content,
                    state,cleanup,exit_code AS "exitCode",files,message,
                    left(stdout,16001) AS stdout,left(stderr,16001) AS stderr,left(output,16001) AS output
                FROM mira_code_jobs WHERE owner=$1 AND conversation_id=$2 AND id=$3
            ) job"#).bind(run.owner()).bind(run.chat()).bind(id).fetch_optional(pool).await?
            .ok_or_else(||Error::missing("Code job not found in this conversation."))?;
        let mut truncated = false;
        for key in ["stdout", "stderr", "output"] {
            let text = result[key].as_str().unwrap_or_default();
            let page =
                crate::mira::text_page::Page::read(text, 0, 16_000).expect("offset zero");
            truncated |= page.next.is_some();
            result[key] = json!(page.text);
        }
        result["truncated"] = json!(truncated);
        result["trust"] = json!("untrusted_sandbox_output");
        return Ok(result);
    }
    let Before { before } = serde_json::from_value(input)?;
    let query = match op {
        "mira_mail_deliveries" => {
            Collection::for_tool("mira_mail_drafts_list").expect("mail collection")
        }
        "mira_moltbook_submissions" => collection!(
            "mira_social_drafts",
            r#"id, agent_name AS "agentName", version, state, content, content_hash AS "contentHash", conversation_id AS "conversationId", provider_id AS "providerId", expires_at::text AS "expiresAt", message, created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
        ),
        "mira_herenow_publications" => {
            Collection::for_tool("mira_publications_list").expect("website publications")
        }
        "mira_github_publications" => {
            Collection::for_tool("mira_code_list").expect("code collection")
        }
        "mira_code_executions" => collection!(
            "mira_code_jobs",
            r#"id, version,content_hash AS "contentHash",
            content->>'title' AS title,state,phase,cleanup,exit_code AS "exitCode",files,message"#
        ),
        _ => return Err(Error::missing("Unknown code history operation.")),
    };
    query
        .page(
            pool,
            run.owner(),
            Filter {
                conversation_id: Some(run.chat()),
                before,
            },
        )
        .await
}
