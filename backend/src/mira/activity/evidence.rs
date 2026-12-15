//! Retain passive request and result metadata, never arbitrary tool response bodies.
use super::record;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Display {
    labels: HashMap<String, String>,
    request_fields: Vec<String>,
    result_fields: Vec<String>,
    collections: Vec<String>,
    page_markers: Vec<String>,
    counted_inputs: Vec<String>,
}
static DISPLAY: LazyLock<Display> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../packages/contracts/src/miraActivityDisplay.json"
    ))
    .expect("activity display contract")
});

fn label(s: &str) -> String {
    let mut out = String::new();
    let mut lower = false;
    for c in s.chars() {
        if out.is_empty() {
            out.extend(c.to_uppercase());
        } else if c == '_' {
            out.push(' ');
        } else {
            if lower && c.is_ascii_uppercase() {
                out.push(' ');
            }
            out.push(c);
        }
        lower = c.is_ascii_lowercase();
    }
    out
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::Bool(b) => Some(if *b { "Yes" } else { "No" }.into()),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.trim().is_empty() => {
            let size = s.encode_utf16().count();
            if size > 512 {
                return Some(format!("[{size} characters omitted]"));
            }
            if s.get(..5).is_some_and(|v| v.eq_ignore_ascii_case("data:"))
                || (s.len() >= 96
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"+/=_-".contains(&b)))
            {
                return None;
            }
            Some(s.split_whitespace().collect::<Vec<_>>().join(" "))
        }
        _ => None,
    }
}
fn origin(v: &Value) -> Option<String> {
    let url = url::Url::parse(v.as_str().filter(|s| s.len() <= 4096)?).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}
fn fields(lines: &mut Vec<String>, value: &Value, keys: &[impl AsRef<str>]) {
    lines.extend(
        keys.iter()
            .map(AsRef::as_ref)
            .filter_map(|k| scalar(&value[k]).map(|s| format!("{}: {s}", label(k)))),
    );
}

fn caption(row: &Value, tool: &str) -> String {
    let mut parts = Vec::new();
    if let Some(n) = row["number"].as_i64() {
        parts.push(format!("#{n}"));
    }
    let name = [
        "title",
        "subject",
        "name",
        "path",
        "label",
        "slug",
        "automationTitle",
        "host",
        "unit",
        "messageId",
        "id",
    ]
    .into_iter()
    .find_map(|k| scalar(&row[k]));
    if let Some(v) = name.or_else(|| {
        (tool == "mira_controls_list")
            .then(|| scalar(&row["key"]))
            .flatten()
    }) {
        parts.push(v);
    }
    if let Some(s) = scalar(&row["state"])
        .or_else(|| scalar(&row["status"]))
        .or_else(|| {
            row["enabled"].as_bool().map(|on| {
                if on {
                    "enabled".into()
                } else {
                    "paused".into()
                }
            })
        })
    {
        parts.push(s);
    }
    parts.join(" · ")
}

#[derive(Default)]
struct ResultLines {
    lines: Vec<String>,
    truncated: bool,
}
impl ResultLines {
    fn list(&mut self, tool: &str, key: &str, rows: &[Value]) {
        self.lines.push(format!("{}: {}", label(key), rows.len()));
        for row in rows.iter().take(8) {
            let name =
                if row.is_string() && matches!(key, "paths" | "files" | "operatorOnly") {
                    scalar(row).unwrap_or_default()
                } else {
                    caption(row, tool)
                };
            if !name.is_empty() {
                self.lines.push(format!("  {name}"));
            }
        }
        self.truncated |= rows.len() > 8;
    }
    fn metadata(&mut self, tool: &str, value: &Value) {
        fields(&mut self.lines, value, &DISPLAY.result_fields);
        if let Some(site) = origin(&value["url"]) {
            self.lines.push(format!("Website: {site}"));
        }
        for key in &DISPLAY.collections {
            if let Some(rows) = value[key].as_array() {
                self.list(tool, key, rows);
            }
        }
        self.truncated |= DISPLAY.page_markers.iter().any(|key| match &value[key] {
            Value::Null | Value::Bool(false) => false,
            Value::Number(n) => n.as_i64() != Some(0),
            Value::String(s) => !s.is_empty(),
            _ => true,
        });
    }
}

/// Keep the target of an in-flight read visible without storing the input
/// or the returned text. The settled receipt replaces this temporary label.
pub(in crate::mira) fn reading(tool: &str, input: &Value) -> Option<String> {
    let target = match tool {
        "mira_checkout_read" | "mira_github_file" => scalar(&input["path"])?,
        "mira_checkout_search" => scalar(&input["pattern"])?,
        "mira_skills_read" | "mira_skill_read" => {
            scalar(&input["file"]).or_else(|| scalar(&input["id"]))?
        }
        "mira_browser_observe" => origin(&input["url"])?,
        _ => return None,
    };
    let saved = record::command("", &target, "", None);
    if saved["withheld"] == true {
        return Some("Sensitive operation".into());
    }
    saved["text"].as_str().map(str::to_owned)
}

pub(in crate::mira) fn summarize(tool: &str, input: &Value, result: &Value) -> Value {
    let mut lines = Vec::new();
    fields(&mut lines, input, &DISPLAY.request_fields);
    if tool == "mira_checkout_search" {
        fields(&mut lines, input, &["glob", "ignoreCase"]);
    }
    if let Some(s) = origin(&input["url"]) {
        lines.push(format!("Website: {s}"));
    }
    if let Some(s) = input["text"].as_str() {
        lines.push(format!("Text: {} characters", s.encode_utf16().count()));
    }
    for key in &DISPLAY.counted_inputs {
        if let Some(a) = input[key].as_array() {
            lines.push(format!("{}: {}", label(key), a.len()));
        }
    }
    if !lines.is_empty() {
        lines.insert(0, "Request".into());
        lines.push(String::new());
    }
    lines.push("Result".into());
    let mut detail = ResultLines::default();
    match result {
        Value::Array(rows) => detail.list(tool, "results", rows),
        Value::Null => detail.lines.push("No matching result.".into()),
        Value::Number(_) | Value::Bool(_) => detail.lines.extend(scalar(result)),
        Value::String(s) => detail.lines.push(format!(
            "Text returned: {} characters",
            s.encode_utf16().count()
        )),
        Value::Object(_) => {
            detail.metadata(tool, result);
            if tool == "mira_checkout_search"
                && let Some(matches) = result["matches"].as_str()
            {
                detail.lines.push(format!(
                    "Matching lines returned: {}",
                    matches.lines().count()
                ));
                detail.truncated |= result["truncated"] == true;
            }
            if tool == "mira_skill_update_plan"
                && let Some(releases) = result["releases"].as_array()
            {
                for release in releases {
                    fields(
                        &mut detail.lines,
                        release,
                        &["skill", "tag", "revision", "contentHash", "files"],
                    );
                }
            }
            for key in [
                "file",
                "change",
                "grant",
                "attempt",
                "hosts",
                "backups",
                "hostRestartChecks",
                "installedHomelabContainers",
                "incidents",
                "jobs",
                "snapshots",
            ] {
                if let Some(v) = result.get(key).filter(|value| !value.is_array()) {
                    detail.lines.push(format!(
                        "{}:{}",
                        label(key),
                        if v.is_null() { " None" } else { "" }
                    ));
                    detail.metadata(tool, v);
                }
            }
            if let Some(s) = result["content"].as_str() {
                detail.lines.push(format!(
                    "Text returned: {} characters",
                    s.encode_utf16().count()
                ));
            }
            if detail.lines.is_empty() {
                detail
                    .lines
                    .push("The tool returned no displayable metadata.".into());
            }
        }
    }
    let action = DISPLAY
        .labels
        .get(tool)
        .cloned()
        .unwrap_or_else(|| label(tool.strip_prefix("mira_").unwrap_or(tool)));
    let resource = reading(tool, input)
        .or_else(|| match tool {
            "mira_attachment_read" => scalar(&result["name"]),
            "mira_agents_delegate" => scalar(&result["agent"]),
            "mira_checkout_exec" => scalar(&input["cwd"]),
            _ => None,
        })
        .or_else(|| {
            [
                "title", "subject", "action", "path", "search", "query", "name", "view",
                "target", "start",
            ]
            .into_iter()
            .find_map(|key| scalar(&input[key]))
        })
        .or_else(|| origin(&input["url"]));
    let title = resource.map_or_else(|| action.clone(), |s| format!("{action} · {s}"));
    lines.extend(detail.lines);
    record::tool("tool", &title, "", &lines.join("\n"), detail.truncated)
}
