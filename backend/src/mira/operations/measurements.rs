//! Data for a question answered after the original provider thread has ended.
//! Keep labels local. Never carry a device, database name, arbitrary path or log.
use super::{Error, HashSet, Uuid, Value, ssh_review};
use crate::mira::turns::Tx;
use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DatabaseSizes {
    non_template_databases: u64,
    total_bytes: u64,
}

fn size(value: &str) -> Option<&str> {
    let number = value
        .strip_suffix(['K', 'M', 'G', 'T', 'P', 'E'])
        .unwrap_or(value);
    let whole = if let Some((whole, fraction)) = number.split_once('.') {
        if fraction.len() != 1 || !fraction.as_bytes()[0].is_ascii_digit() {
            return None;
        }
        whole
    } else {
        number
    };
    (!whole.is_empty() && whole.len() <= 6 && whole.bytes().all(|b| b.is_ascii_digit()))
        .then_some(value)
}

fn filesystem(path: &str, log: &str) -> Option<String> {
    if !matches!(path, "/" | "/srv" | "/var" | "/home" | "/tmp" | "/boot") {
        return None;
    }
    let (header, row) = log.split_once('\n')?;
    if !header
        .split_ascii_whitespace()
        .eq("Filesystem Size Used Avail Use% Mounted on".split(' '))
        || row.contains('\n')
    {
        return None;
    }
    let fields = row.split_ascii_whitespace().collect::<Vec<_>>();
    let [_, total, used, avail, percent, _] = fields.as_slice() else {
        return None;
    };
    let percent = percent
        .strip_suffix('%')?
        .parse::<u8>()
        .ok()
        .filter(|p| *p <= 100)?;
    Some(format!(
        "{path} filesystem: {} total, {} used ({percent}%), {} available",
        size(total)?,
        size(used)?,
        size(avail)?
    ))
}

fn reading(host: &str, command: &str, record: &Value) -> Option<String> {
    if !ssh_review::supported(host)
        || record["exitCode"].as_i64() != Some(0)
        || record["withheld"] != false
        || record["truncated"] != false
        || record["hasOutput"] != true
    {
        return None;
    }
    let log = record["log"].as_str()?.trim();
    if let Some(path) = command.strip_prefix("df -h ") {
        return filesystem(path, log);
    }
    if host == "db"
        && command == "/usr/bin/sudo -n -- /usr/local/libexec/homelab-host database-sizes"
    {
        let sizes: DatabaseSizes = serde_json::from_str(log).ok()?;
        return Some(format!(
            "{} non-template databases, {} bytes total",
            sizes.non_template_databases, sizes.total_bytes
        ));
    }
    None
}

/// Use the locked question's own run and cut off at the time it was asked.
/// New work while the operator decides cannot change what the question meant.
pub(in crate::mira) async fn for_answer(
    tx: &mut Tx<'_>,
    run: Uuid,
    question: Uuid,
) -> Result<String, Error> {
    let records = sqlx::query_as::<_, (Value, DateTime<Utc>)>(
        "SELECT t.command_record,t.finished_at FROM mira_tool_receipts t
         JOIN mira_tool_receipts q ON q.run_id=t.run_id
         JOIN mira_runs r ON r.id=q.run_id
         JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
         WHERE t.run_id=$1 AND q.id=$2 AND q.tool='mira_request_user_input'
           AND q.state='awaiting_approval' AND t.finished_at<=q.created_at
           AND r.manual AND r.automation_id IS NULL AND r.task_id IS NULL
           AND c.parent_run_id IS NULL AND c.channel_id IS NULL AND r.ceiling_conversation_id IS NULL
           AND NOT r.task_resumed AND NOT r.task_auto_started
           AND NOT EXISTS(SELECT FROM mira_calendar_events e WHERE e.mira_reminder_run_id=r.id AND e.owner=r.owner)
           AND t.tool IN ('mira_homelab_ssh','mira_homelab_diagnose','mira_homelab_inspect')
           AND t.state='succeeded' AND t.command_record IS NOT NULL
         ORDER BY t.finished_at DESC,t.id DESC LIMIT 12",
    ).bind(run).bind(question).fetch_all(&mut **tx).await?;
    let mut seen = HashSet::new();
    let mut notes = Vec::new();
    for (record, at) in &records {
        let (Some(host), Some(command)) =
            (record["target"].as_str(), record["text"].as_str())
        else {
            continue;
        };
        if seen.insert((host, command))
            && let Some(result) = reading(host, command, record)
        {
            notes.push(format!("- {host} ({} UTC) — {result}", at.format("%F %T")));
            if notes.len() == 4 {
                break;
            }
        }
    }
    Ok(notes.join("\n"))
}
