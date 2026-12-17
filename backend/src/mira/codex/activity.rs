use crate::{
    Error,
    mira::{
        activity::record,
        executor::leases::Claim,
        runtime::{search, tools},
    },
};
use serde_json::Value;
use sqlx::PgPool;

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

/// Use the provider's structured classification. Guessing from shell text
/// could label a compound or modifying command as a file read.
fn command_tool(item: &Value) -> &'static str {
    let Some([action]) = item["commandActions"].as_array().map(Vec::as_slice) else {
        return "command_execution";
    };
    match action["type"].as_str() {
        Some("read") => "read_file",
        Some("listFiles") => "list_files",
        Some("search") => "search_files",
        _ => "command_execution",
    }
}

fn operation(item: &Value, done: bool) -> Option<(&'static str, &'static str, Value)> {
    match item["type"].as_str()? {
        "webSearch" => Some((
            search::operation(item),
            if done { "succeeded" } else { "running" },
            search::record(item),
        )),
        "imageView" => {
            let path = item["path"]
                .as_str()
                .and_then(|v| v.rsplit(['/', '\\']).next())
                .filter(|v| !v.is_empty())
                .unwrap_or("Image");
            Some((
                "image_view",
                if done { "succeeded" } else { "running" },
                record::tool("tool", path, "", "", false),
            ))
        }
        _ if !done => None,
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
                command_tool(item),
                state,
                record::command("Codex", command, output, exit),
            ))
        }
        _ => None,
    }
}

pub(super) async fn save(
    pool: &PgPool,
    claim: &Claim,
    turn: &str,
    item: &Value,
    done: bool,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), Error> {
    let Some(id) = item["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
    else {
        return Ok(());
    };
    if seen.len() >= 16_384 && !seen.contains(id) {
        return Ok(());
    }
    let Some((tool, state, record)) = operation(item, done) else {
        return Ok(());
    };
    seen.insert(id.to_owned());
    tools::receipt(
        pool,
        claim,
        turn,
        tools::Native {
            id,
            tool,
            state,
            record,
        },
    )
    .await
}
