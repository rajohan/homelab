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
/// Walk from the root so editable controls, foreign frames and their descendants can be excluded together.
pub(super) fn outline(tree: &Value, frame: &str) -> Result<String> {
    const LIMIT: usize = 12_000;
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
    let mut text = String::new();
    let mut units = 0;
    let mut seen = HashSet::new();
    let mut stack = vec![(root, "text")];
    while let Some((node, parent_role)) = stack.pop() {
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
        let child_ids = node["childIds"].as_array();
        let named_control =
            matches!(role, "link" | "button" | "tab" | "menuitem" | "treeitem")
                && node["name"]["sources"].as_array().is_some_and(|s| {
                    s.iter().any(|r| {
                        r["attribute"] == "aria-label" && r["superseded"] != true
                    })
                });
        if node["ignored"] != true && (role == "StaticText" || named_control) {
            let label = bounded(field(node, "name").trim(), 256);
            if !label.is_empty() {
                let extra = readable_role.len()
                    + 1
                    + label.encode_utf16().count()
                    + usize::from(!text.is_empty());
                if extra > LIMIT - units {
                    break;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(readable_role);
                text.push(' ');
                text.extend(label.chars().map(|c| if c.is_control() { ' ' } else { c }));
                units += extra;
            }
        }
        if let Some(children) = child_ids {
            for child in children
                .iter()
                .rev()
                .filter_map(Value::as_str)
                .filter_map(|id| nodes.get(id))
            {
                stack.push((*child, readable_role))
            }
        }
    }
    Ok(text)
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
    let text = outline(&tree, id)?;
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
