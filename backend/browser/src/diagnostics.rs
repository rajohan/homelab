//! What a page reports to its console, kept until the model's next observation.
//!
//! Both browsers read the same three DevTools events, so both name a problem the same way.
use serde_json::Value;
use std::collections::VecDeque;

/// The newest problems kept for one tab.
const KEPT: usize = 20;
/// The DevTools events that carry a problem.
pub const EVENTS: [&str; 3] = [
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
    "Log.entryAdded",
];

fn bounded(text: &str, max: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &text[..at];
        }
    }
    text
}

#[derive(Default)]
pub struct Problems {
    lines: VecDeque<String>,
    dropped: usize,
}
impl Problems {
    /// Reads one DevTools event. Anything that is not an error or a warning is left out.
    pub fn event(&mut self, method: &str, p: &Value) {
        match method {
            "Runtime.consoleAPICalled" => {
                let kind = p["type"].as_str().unwrap_or("");
                if !matches!(kind, "error" | "warning" | "assert") {
                    return;
                }
                let text = p["args"]
                    .as_array()
                    .map(|args| {
                        args.iter()
                            .map(|a| match &a["value"] {
                                Value::String(s) => s.clone(),
                                Value::Null => a["description"]
                                    .as_str()
                                    .or(a["type"].as_str())
                                    .unwrap_or("")
                                    .to_owned(),
                                other => other.to_string(),
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let at = &p["stackTrace"]["callFrames"][0];
                self.add(
                    &format!("console {kind}"),
                    &text,
                    at["url"].as_str(),
                    at["lineNumber"].as_u64(),
                );
            }
            "Runtime.exceptionThrown" => {
                let details = &p["exceptionDetails"];
                let text = details["exception"]["description"]
                    .as_str()
                    .or(details["text"].as_str())
                    .unwrap_or("");
                // The first line names the error. The rest is its stack.
                self.add(
                    "uncaught exception",
                    text.lines().next().unwrap_or(""),
                    details["url"].as_str(),
                    details["lineNumber"].as_u64(),
                );
            }
            "Log.entryAdded" => {
                let entry = &p["entry"];
                // The browser asks for a site icon on its own. A site without one has no fault.
                let icon = entry["url"]
                    .as_str()
                    .is_some_and(|u| u.ends_with("/favicon.ico"));
                if entry["level"] == "error" && !icon {
                    self.add(
                        &format!("{} error", entry["source"].as_str().unwrap_or("page")),
                        entry["text"].as_str().unwrap_or(""),
                        entry["url"].as_str(),
                        None,
                    );
                }
            }
            _ => (),
        }
    }
    fn add(&mut self, kind: &str, text: &str, url: Option<&str>, line: Option<u64>) {
        let mut entry = format!("{}: {}", bounded(kind, 32), bounded(text.trim(), 300));
        // An address is named without its query, which can carry what the page keeps private.
        if let Some(url) = url
            .map(|u| u.split(['?', '#']).next().unwrap_or(""))
            .filter(|u| !u.is_empty())
        {
            entry.push_str(&format!(" ({}", bounded(url, 150)));
            if let Some(line) = line {
                entry.push_str(&format!(":{}", line + 1));
            }
            entry.push(')');
        }
        if self.lines.back() == Some(&entry) {
            return;
        }
        if self.lines.len() >= KEPT {
            self.lines.pop_front();
            self.dropped += 1;
        }
        self.lines.push_back(entry);
    }
    /// The problems since this was last asked, oldest first.
    pub fn take(&mut self) -> Vec<String> {
        let kept = std::mem::take(self);
        let mut lines = Vec::from(kept.lines);
        if kept.dropped > 0 {
            lines.insert(
                0,
                format!("{} earlier entries are not shown.", kept.dropped),
            );
        }
        lines
    }
}
