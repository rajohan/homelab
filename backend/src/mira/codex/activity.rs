use crate::{
    Error,
    mira::{activity::record, executor::leases::Claim},
};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

fn status(item: &Value) -> Option<&'static str> {
    match item["status"].as_str()? {
        "completed" => Some("succeeded"),
        "failed" => Some("failed"),
        "declined" => Some("rejected"),
        _ => None,
    }
}
fn display_path(path: &str) -> &str {
    path.strip_prefix("/workspace/repo/").unwrap_or(path)
}

fn file_changes(item: &Value) -> Option<Value> {
    let changes = item["changes"].as_array()?;
    let mut title = format!("{} file changes", changes.len());
    let mut log = Vec::new();
    let mut truncated = changes.len() > 16;
    for change in changes.iter().take(16) {
        let mut path = display_path(change["path"].as_str()?).to_owned();
        let kind = change["kind"]["type"].as_str()?;
        if !matches!(kind, "add" | "update" | "delete") {
            return None;
        }
        if let Some(dest) = change["kind"]["movePath"].as_str() {
            path.push_str(" → ");
            path.push_str(display_path(dest));
        }
        let saved = record::command(
            "Main workspace",
            &format!("{kind} {path}"),
            change["diff"].as_str()?,
            None,
        );
        if saved["withheld"] == true {
            if changes.len() == 1 {
                title = "Sensitive file".into();
            }
            log.push("Sensitive file content withheld.".into());
        } else {
            if changes.len() == 1 {
                title = path;
            }
            log.push(format!(
                "{}\n{}",
                saved["text"].as_str()?,
                saved["log"].as_str()?
            ));
        }
        truncated |= saved["truncated"] == true;
    }
    Some(record::tool(
        "tool",
        &title,
        "Main workspace",
        &log.join("\n\n"),
        truncated,
    ))
}

fn completed(item: &Value) -> Option<(&'static str, &'static str, Value)> {
    match item["type"].as_str()? {
        "webSearch" => Some((
            "web_search",
            "succeeded",
            super::web_search::search_record(item)?,
        )),
        "fileChange" => Some(("apply_patch", status(item)?, file_changes(item)?)),
        "commandExecution" => {
            let command = item["command"].as_str()?;
            let exit = match item.get("exitCode")? {
                Value::Null => None,
                code => Some(code.as_i64()?),
            };
            let output = match item.get("aggregatedOutput")? {
                Value::Null => "",
                v => v.as_str()?,
            };
            let mut state = status(item)?;
            if state == "succeeded" && exit.is_some_and(|code| code != 0) {
                state = "failed";
            }
            Some((
                "command_execution",
                state,
                record::command("Codex", command, output, exit),
            ))
        }
        _ => None,
    }
}

pub(super) fn identity(
    turn: &str,
    id: &str,
    child: Option<(Uuid, &str)>,
) -> Result<String, Error> {
    if let Some((child, child_turn)) = child {
        crate::mira::turns::fingerprint(&[turn, &child.to_string(), child_turn, id])
    } else {
        crate::mira::turns::fingerprint(&[turn, id])
    }
}

pub(super) async fn save(
    pool: &PgPool,
    claim: &Claim,
    turn: &str,
    item: &Value,
    child: Option<(Uuid, &str)>,
) -> Result<bool, Error> {
    let Some(id) = item["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
    else {
        return Ok(false);
    };
    let Some((tool, state, mut record)) = completed(item) else {
        return Ok(false);
    };
    let hash = identity(turn, id, child)?;
    if child.is_some() {
        record["target"] = Value::String(format!(
            "{} · subagent",
            record["target"].as_str().unwrap_or("Codex")
        ));
    }
    sqlx::query("INSERT INTO mira_tool_receipts(id,run_id,call_id,tool,read_only,input_hash,state,command_record,finished_at,agent_thread_id)
        SELECT $1,r.id,'provider:'||$2,$8,$8='web_search',$2,$9,$3,clock_timestamp(),$10
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=$4 AND r.owner=$5 AND r.manual AND r.automation_id IS NULL AND r.state='running'
            AND NOT r.cancel_requested AND r.provider_turn=$6 AND r.lease_token=$7 AND r.lease_expires_at>clock_timestamp()
            AND ($10::uuid IS NULL OR EXISTS(SELECT 1 FROM mira_subagents a WHERE a.run_id=r.id AND a.thread_id=$10))
            AND c.deleted_at IS NULL AND c.archived_at IS NULL FOR SHARE OF c,r
        ON CONFLICT(run_id,call_id) DO NOTHING")
        .bind(Uuid::now_v7()).bind(hash).bind(record).bind(claim.id).bind(&claim.owner).bind(turn)
        .bind(claim.token).bind(tool).bind(state).bind(child.map(|(id,_)|id)).execute(pool).await?;
    Ok(true)
}
