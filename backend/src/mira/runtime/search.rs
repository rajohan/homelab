//! Operator-visible metadata about native web tools. No fetched page content,
//! credentials, URL parameters, or provider commentary enters the activity.
use crate::mira::{TextPage, activity::record};
use serde_json::{Value, json};
use url::Url;

fn public_url(value: &Value) -> Option<String> {
    let raw = value.as_str().filter(|s| s.len() <= 4096)?;
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.has_host()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

pub(in crate::mira) fn operation(item: &Value) -> &'static str {
    match item["action"]["type"].as_str() {
        Some("openPage") => "web_open",
        Some("findInPage") => "web_find",
        _ => "web_search",
    }
}

/// Read Codex actions and Claude Code result groups. A returned source is a hit,
/// not evidence of a page visit. Only an explicit open/find action is a visit.
pub(in crate::mira) fn record(item: &Value) -> Value {
    let action = &item["action"];
    let queries = action["queries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut log = String::new();
    let mut truncated = queries.len() > 12;
    let mut hidden = false;
    let mut sources = Vec::<Value>::new();
    let mut budget = 4096;
    let mut add = |value: &Value, title: &Value| {
        let Some(url) = public_url(value) else { return };
        if sources.iter().any(|source| source["url"] == url) {
            return;
        }
        let title = title.as_str().unwrap_or_default();
        let title = record::clean(title);
        hidden |= record::private(&url) || record::private(&title);
        let (title, long) = TextPage::prefix(&title, 300);
        let size = url.chars().count() + title.chars().count() + 2;
        if sources.len() >= 12 || size > budget {
            truncated = true;
            return;
        }
        budget -= size;
        truncated |= long;
        sources.push(json!({"title":title,"url":url}));
    };
    let tool = operation(item);
    if tool != "web_search" {
        add(&action["url"], &Value::Null);
    }
    let groups = item["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut omitted = groups.len() > 20;
    for group in groups.iter().take(20) {
        let entries = ["entries", "results", "content"]
            .iter()
            .find_map(|k| group[*k].as_array())
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(group));
        omitted |= entries.len() > 20;
        for entry in entries.iter().take(20) {
            add(&entry["url"], &entry["title"]);
        }
    }
    truncated |= omitted;
    let title = match tool {
        "web_open" => sources
            .first()
            .and_then(|s| s["url"].as_str())
            .unwrap_or("Web page"),
        "web_find" => action["pattern"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Text on page"),
        _ => {
            for query in queries.iter().take(12).skip(1).filter_map(Value::as_str) {
                hidden |= record::private(&record::clean(query));
                let (line, long) = TextPage::prefix(query, 512);
                if !log.is_empty() {
                    log.push('\n');
                }
                log.push_str(line);
                truncated |= long;
            }
            queries
                .first()
                .and_then(Value::as_str)
                .or_else(|| action["query"].as_str())
                .or_else(|| item["query"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Web search")
        }
    };
    if sources.is_empty() && !groups.is_empty() {
        if !log.is_empty() {
            log.push('\n');
        }
        log.push_str("No displayable source links were returned.");
    }
    let mut saved = record::tool("search", title, "", &log, truncated);
    // Apply the same redaction to structured fields as to text. Reject the
    // whole display if the credential was in a result title or URL path.
    if hidden {
        return record::withheld("search");
    }
    if saved["withheld"] == false && !sources.is_empty() {
        let detail = if tool == "web_search" {
            format!(
                "{} {}",
                sources.len(),
                if sources.len() == 1 {
                    "source"
                } else {
                    "sources"
                }
            )
        } else {
            sources[0]["url"]
                .as_str()
                .and_then(|raw| Url::parse(raw).ok())
                .and_then(|url| url.host_str().map(str::to_owned))
                .unwrap_or_default()
        };
        saved["target"] = json!(detail);
        saved["sources"] = Value::Array(sources);
        saved["hasOutput"] = json!(true);
    }
    saved
}
