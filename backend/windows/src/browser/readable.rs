//! Read only the accessibility labels of the selected top-level document.
use super::{
    page::{Page, Result},
    pump,
};
use crate::view::wide;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

pub(super) fn bounded(text: &str, max: usize) -> &str {
    let mut n = 0;
    for (at, c) in text.char_indices() {
        n += c.len_utf16();
        if n > max {
            return &text[..at];
        }
    }
    text
}

fn field<'a>(node: &'a Value, field: &str) -> &'a str {
    node[field]["value"].as_str().unwrap_or("")
}
fn suppressed(node: &Value, role: &str) -> bool {
    matches!(role, "Iframe" | "IframePresentational")
        || (role == "RootWebArea" && node["parentId"].is_string())
        || matches!(
            role,
            "textbox"
                | "searchbox"
                | "combobox"
                | "listbox"
                | "option"
                | "spinbutton"
                | "slider"
                | "switch"
                | "checkbox"
                | "radio"
                | "Date"
                | "DateTime"
                | "InputTime"
                | "ColorWell"
                | "FileUpload"
                | "InlineTextBox"
        )
        || node["properties"].as_array().is_some_and(|props| {
            props.iter().any(|p| {
                matches!(
                    p["name"].as_str(),
                    Some("editable" | "richlyEditable" | "protected" | "hidden")
                ) && (p["value"]["value"] == true
                    || p["value"]["value"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s != "false"))
            })
        })
        || node["ignoredReasons"].as_array().is_some_and(|reasons| {
            reasons.iter().any(|r| {
                matches!(
                    r["name"].as_str(),
                    Some(
                        "ariaHiddenElement"
                            | "ariaHiddenSubtree"
                            | "notRendered"
                            | "notVisible"
                            | "inertElement"
                            | "inertSubtree"
                    )
                )
            })
        })
}
#[derive(Default)]
struct Outline {
    text: String,
    units: usize,
}
impl Outline {
    fn line(&mut self, role: &str, label: &str) -> bool {
        let extra = role.len()
            + 1
            + label.encode_utf16().count()
            + usize::from(!self.text.is_empty());
        if extra > 12_000 - self.units {
            self.units = 12_000;
            return false;
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(role);
        self.text.push(' ');
        self.text
            .extend(label.chars().map(|c| if c.is_control() { ' ' } else { c }));
        self.units += extra;
        true
    }
}

/// Visible slices indexed by the Chromium backend node identity of each text node.
pub(super) type Passages = HashMap<i64, String>;
/// Walk from the root so editable controls, foreign frames and their descendants can be excluded together.
fn outline(tree: &Value, frame: &str, passages: Option<&Passages>) -> Result<String> {
    let rows = tree["nodes"]
        .as_array()
        .ok_or("Invalid accessibility tree")?;
    let nodes: HashMap<_, _> = rows
        .iter()
        .filter_map(|n| Some((n["nodeId"].as_str()?, n)))
        .collect();
    let root = rows
        .iter()
        .find(|n| {
            field(n, "role") == "RootWebArea" && n["frameId"].as_str() == Some(frame)
        })
        .ok_or("Document changed")?;
    let mut full = Outline::default();
    let mut reading = Outline::default();
    let mut controls = Outline::default();
    let mut seen = HashSet::new();
    let mut stack = vec![(root, "text", None)];
    let mut last_control = None;
    while let Some((node, parent_role, parent_control)) = stack.pop() {
        let role = field(node, "role");
        let Some(id) = node["nodeId"].as_str() else {
            continue;
        };
        if !seen.insert(id)
            || node["frameId"].as_str().is_some_and(|f| f != frame)
            || suppressed(node, role)
        {
            continue;
        }
        let readable_role = match role {
            "heading" | "paragraph" | "listitem" | "link" | "button" | "tab"
            | "menuitem" | "treeitem" | "cell" | "columnheader" | "rowheader"
            | "caption" | "blockquote" | "code" => role,
            _ => parent_role,
        };
        let control = match role {
            "link" | "button" | "tab" | "menuitem" | "treeitem" => Some(id),
            _ => parent_control,
        };
        let child_ids = node["childIds"].as_array();
        let named_control =
            matches!(role, "link" | "button" | "tab" | "menuitem" | "treeitem")
                && node["name"]["sources"].as_array().is_some_and(|s| {
                    s.iter().any(|r| {
                        r["attribute"] == "aria-label" && r["superseded"] != true
                    })
                });
        if node["ignored"] != true && (role == "StaticText" || named_control) {
            let name = field(node, "name").trim();
            let label = bounded(name, 256);
            if !label.is_empty() {
                if !full.line(readable_role, label) && passages.is_none() {
                    break;
                }
                if let Some(passages) = passages {
                    let excerpt = node["backendDOMNodeId"]
                        .as_i64()
                        .and_then(|id| passages.get(&id));
                    if role == "StaticText"
                        && let Some(excerpt) = excerpt
                        && name
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .contains(excerpt)
                    {
                        reading.line(
                            readable_role,
                            bounded(excerpt, 12_000 - readable_role.len() - 1),
                        );
                    } else if let Some(id) = control
                        && last_control != Some((id, label))
                    {
                        controls.line(readable_role, label);
                        last_control = Some((id, label));
                    }
                }
            }
        }
        if let Some(children) = child_ids {
            for child in children
                .iter()
                .rev()
                .filter_map(Value::as_str)
                .filter_map(|id| nodes.get(id))
            {
                stack.push((*child, readable_role, control))
            }
        }
    }
    if reading.text.is_empty() {
        return Ok(full.text);
    }
    if !controls.text.is_empty() {
        let budget = 12_000 - 1 - controls.units.min(3_000);
        let len = bounded(&reading.text, budget).len();
        reading.text.truncate(len);
        reading.units = reading.text.encode_utf16().count();
    }
    for line in controls.text.lines() {
        if let Some((role, label)) = line.split_once(' ')
            && !reading.line(role, label)
        {
            break;
        }
    }
    Ok(reading.text)
}
pub(super) fn call(
    page: &Page,
    method: &'static str,
    args: Value,
    deadline: Instant,
    current: &impl Fn() -> bool,
) -> Result<Value> {
    if Instant::now() >= deadline || !current() {
        return Err("Browser observation expired".into());
    }
    let (tx, rx) = mpsc::channel();
    unsafe {
        page.view.core.CallDevToolsProtocolMethod(
            &wide(method),
            &wide(&args.to_string()),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, data| {
                    let _ = tx.send(status.map(|()| data));
                    Ok(())
                },
            )),
        )
    }?;
    while Instant::now() < deadline && current() && pump() {
        match rx.try_recv() {
            Ok(result) => {
                let text = result?;
                if text.len() > 4 * 1024 * 1024 {
                    return Err("Accessibility tree is too large".into());
                }
                return Ok(serde_json::from_str(&text)?);
            }
            Err(mpsc::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(4))
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err("Browser observation expired".into())
}
/// Create a named isolated world in the observed top-level document.
pub(super) fn world(
    page: &Page,
    source: &str,
    name: &'static str,
    until: Instant,
    current: &impl Fn() -> bool,
) -> Result<i64> {
    let tree = call(page, "Page.getFrameTree", json!({}), until, current)?;
    let root = &tree["frameTree"]["frame"];
    if root["url"].as_str().and_then(|u| u.split('#').next()) != source.split('#').next()
    {
        return Err("Document changed".into());
    }
    let frame = root["id"].as_str().ok_or("No active document")?;
    let result = call(
        page,
        "Page.createIsolatedWorld",
        json!({"frameId":frame,"worldName":name}),
        until,
        current,
    )?;
    result["executionContextId"]
        .as_i64()
        .ok_or_else(|| "No active document".into())
}

pub fn read(
    page: &Page,
    source: &str,
    passages: Option<&Passages>,
    deadline: Instant,
    current: &impl Fn() -> bool,
) -> Result<String> {
    let top = call(page, "Page.getFrameTree", json!({}), deadline, current)?;
    let root = &top["frameTree"]["frame"];
    // Chromium can report the fragment separately. The selected WebView and the
    // accessibility frame must agree on the complete address up to the fragment.
    let url = root["url"].as_str().ok_or("No active address")?;
    if url.split('#').next() != source.split('#').next() {
        return Err("Document changed".into());
    }
    let id = root["id"].as_str().ok_or("No active frame")?;
    let loader = root["loaderId"].as_str().ok_or("No active document")?;
    let tree = call(
        page,
        "Accessibility.getFullAXTree",
        json!({"frameId":id,"depth":12}),
        deadline,
        current,
    )?;
    let text = outline(&tree, id, passages)?;
    let end = call(page, "Page.getFrameTree", json!({}), deadline, current)?;
    let frame = &end["frameTree"]["frame"];
    if frame["id"] != id
        || frame["loaderId"] != loader
        || frame["url"] != root["url"]
        || frame["urlFragment"] != root["urlFragment"]
        || !current()
    {
        return Err("Document changed".into());
    }
    Ok(text)
}
pub(super) fn response(mut tabs: Value, outline: String) -> Result<Value> {
    let items = tabs["items"].as_array_mut().ok_or("Invalid tab list")?;
    for tab in items.iter_mut() {
        if let Some(raw) = tab["url"].as_str() {
            let mut url = url::Url::parse(raw)?;
            url.set_query(None);
            url.set_fragment(None);
            tab["url"] = json!(url.as_str());
        }
    }
    let mut result = metadata(tabs, outline)?;
    result["representation"] = json!("text");
    Ok(result)
}
pub(super) fn metadata(tabs: Value, outline: String) -> Result<Value> {
    let selected = tabs["items"]
        .as_array()
        .ok_or("Invalid tab list")?
        .iter()
        .find(|t| t["id"] == tabs["selectedId"])
        .ok_or("Selected tab changed")?;
    Ok(
        json!({"observationId":Uuid::new_v4(),"title":selected["title"],"url":selected["url"],"outline":outline,"complete":false,"refs":[],"tabs":tabs}),
    )
}
