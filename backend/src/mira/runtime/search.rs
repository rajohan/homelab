//! A web search a provider ran itself, as the run's activity shows it.
use crate::mira::activity::record;
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

fn public_url(value: &Value) -> Option<String> {
    let raw = value.as_str().filter(|s| s.len() <= 4096)?;
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

/// The activity record of one search: `query`, an optional Codex `action`, and `results`
/// as groups of entries with a `title` and a `url`. Results without a public link are
/// counted, not shown.
pub(in crate::mira) fn record(item: &Value) -> Option<Value> {
    let action = &item["action"];
    let fallback = item["query"].as_str()?;
    let queries = action["queries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut title = queries
        .first()
        .and_then(Value::as_str)
        .or_else(|| action["query"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(if fallback.is_empty() {
            "Web search"
        } else {
            fallback
        })
        .to_owned();
    let mut details = Vec::new();
    let mut truncated = queries.len() > 12;
    match action["type"].as_str() {
        Some("openPage" | "findInPage") => {
            title = if action["type"] == "openPage" {
                "Open web page".into()
            } else {
                format!("Find: {}", action["pattern"].as_str().unwrap_or(fallback))
            };
            details.extend(public_url(&action["url"]));
        }
        _ if queries.len() > 1 => {
            let lines: Vec<_> = queries
                .iter()
                .take(12)
                .filter_map(Value::as_str)
                .map(|q| {
                    let (s, long) = record::prefix(q, 512);
                    truncated |= long;
                    s
                })
                .collect();
            details.push(lines.join("\n"));
        }
        _ => {}
    }
    let results = item["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    truncated |= results.len() > 20;
    let mut seen = HashSet::new();
    for group in results.iter().take(20) {
        let entries = group["entries"]
            .as_array()
            .or_else(|| group["results"].as_array())
            .or_else(|| group["content"].as_array())
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(group));
        truncated |= entries.len() > 20;
        for entry in entries.iter().take(20) {
            let Some(url) = public_url(&entry["url"]) else {
                continue;
            };
            if seen.contains(&url) {
                continue;
            }
            if seen.len() == 12 {
                truncated = true;
                continue;
            }
            seen.insert(url.clone());
            let (source, long) =
                record::prefix(entry["title"].as_str().unwrap_or(""), 300);
            truncated |= long;
            details.push(if source.is_empty() {
                url
            } else {
                format!("{source}\n{url}")
            });
        }
    }
    if seen.is_empty() && !results.is_empty() {
        details.push(format!(
            "{} result records returned without displayable source links.",
            results.len()
        ));
    }
    Some(record::tool(
        "search",
        &title,
        "Web search",
        &details.join("\n\n"),
        truncated,
    ))
}
