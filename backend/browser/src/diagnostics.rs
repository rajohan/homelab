//! What a page reports to its console: the problems kept until the model's next
//! observation, and the lines the operator's console panel shows.
//!
//! Both browsers read the same three DevTools events, so both name a problem the same way.
use serde::{Deserialize, Serialize};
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

/// How a console line is drawn for the operator.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Log,
    Info,
    Warning,
    Error,
}

/// One line of a tab's console, as the operator's console panel shows it.
#[derive(Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Its place in the tab's console. A viewer asks for what came after the last it has.
    pub n: u64,
    pub level: Level,
    pub text: String,
    /// Where it came from, without the address's query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// When the page reported it, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<u64>,
}

/// The newest console lines kept for one tab.
const JOURNAL: usize = 200;
/// The most console lines a viewer is given at a time.
pub const BATCH: usize = 100;
/// The longest text of one console line.
const LINE: usize = 1000;

/// One thing a page reported, read from its DevTools event.
struct Report<'a> {
    level: Level,
    kind: String,
    text: String,
    url: Option<&'a str>,
    line: Option<u64>,
    time: Option<u64>,
}

fn report<'a>(method: &str, p: &'a Value) -> Option<Report<'a>> {
    let time = |v: &Value| v.as_f64().filter(|t| *t > 0.).map(|t| t as u64);
    match method {
        "Runtime.consoleAPICalled" => {
            let kind = p["type"].as_str().unwrap_or("");
            let level = match kind {
                "error" | "assert" => Level::Error,
                "warning" => Level::Warning,
                "info" => Level::Info,
                "debug" => Level::Debug,
                _ => Level::Log,
            };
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
            Some(Report {
                level,
                kind: format!("console {kind}"),
                text,
                url: at["url"].as_str(),
                line: at["lineNumber"].as_u64(),
                time: time(&p["timestamp"]),
            })
        }
        "Runtime.exceptionThrown" => {
            let details = &p["exceptionDetails"];
            let text = details["exception"]["description"]
                .as_str()
                .or(details["text"].as_str())
                .unwrap_or("");
            // The first line names the error. The rest is its stack.
            Some(Report {
                level: Level::Error,
                kind: "uncaught exception".into(),
                text: text.lines().next().unwrap_or("").to_owned(),
                url: details["url"].as_str(),
                line: details["lineNumber"].as_u64(),
                time: time(&p["timestamp"]),
            })
        }
        "Log.entryAdded" => {
            let entry = &p["entry"];
            // The browser asks for a site icon on its own. A site without one has no fault.
            if entry["url"]
                .as_str()
                .is_some_and(|u| u.ends_with("/favicon.ico"))
            {
                return None;
            }
            let (level, name) = match entry["level"].as_str() {
                Some("error") => (Level::Error, "error"),
                Some("warning") => (Level::Warning, "warning"),
                Some("verbose") => (Level::Debug, "message"),
                _ => (Level::Info, "message"),
            };
            Some(Report {
                level,
                kind: format!("{} {name}", entry["source"].as_str().unwrap_or("page")),
                text: entry["text"].as_str().unwrap_or("").to_owned(),
                url: entry["url"].as_str(),
                line: entry["lineNumber"].as_u64(),
                time: time(&entry["timestamp"]),
            })
        }
        _ => None,
    }
}

/// An address without its query, which can carry what the page keeps private.
fn place(url: Option<&str>, line: Option<u64>) -> Option<String> {
    let url = url
        .map(|u| u.split(['?', '#']).next().unwrap_or(""))
        .filter(|u| !u.is_empty())?;
    let mut place = bounded(url, 150).to_owned();
    if let Some(line) = line {
        place.push_str(&format!(":{}", line + 1));
    }
    Some(place)
}

#[derive(Default)]
pub struct Problems {
    lines: VecDeque<String>,
    dropped: usize,
    journal: VecDeque<Entry>,
    written: u64,
}
impl Problems {
    /// Reads one DevTools event. Every line goes to the operator's console; only an error
    /// or a warning is kept for the model.
    pub fn event(&mut self, method: &str, p: &Value) {
        let Some(report) = report(method, p) else {
            return;
        };
        let source = place(report.url, report.line);
        self.written += 1;
        if self.journal.len() >= JOURNAL {
            self.journal.pop_front();
        }
        self.journal.push_back(Entry {
            n: self.written,
            level: report.level,
            text: bounded(report.text.trim(), LINE).to_owned(),
            source: source.clone(),
            time: report.time,
        });
        // The model hears of console errors and warnings, uncaught exceptions and failed
        // loads, as before.
        let problem = match method {
            "Log.entryAdded" => report.level == Level::Error,
            _ => matches!(report.level, Level::Error | Level::Warning),
        };
        if problem {
            self.add(&report.kind, &report.text, source.as_deref());
        }
    }
    /// The console lines after the one a viewer last has, oldest first and at most a
    /// batch of them.
    pub fn console(&self, after: u64) -> Vec<Entry> {
        self.journal
            .iter()
            .filter(|e| e.n > after)
            .take(BATCH)
            .cloned()
            .collect()
    }
    fn add(&mut self, kind: &str, text: &str, source: Option<&str>) {
        let mut entry = format!("{}: {}", bounded(kind, 32), bounded(text.trim(), 300));
        if let Some(source) = source {
            entry.push_str(&format!(" ({source})"));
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
        let mut lines = Vec::from(std::mem::take(&mut self.lines));
        let dropped = std::mem::take(&mut self.dropped);
        if dropped > 0 {
            lines.insert(0, format!("{dropped} earlier entries are not shown."));
        }
        lines
    }
}
