//! The dashboard clipboard exchanges a user's selection with the focused website renderer.
use super::page::{Page, Result, devtools};
use serde_json::{Value, json};

pub fn command(
    page: &Page,
    command: &Value,
    still_current: impl Fn() -> bool,
) -> Result<Value> {
    let core = &page.view.core;
    let tree = devtools(core, "Page.getFrameTree", json!({}))?;
    let frame = tree
        .pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .ok_or("No focused document")?;
    let world = devtools(
        core,
        "Page.createIsolatedWorld",
        json!({"frameId":frame,"worldName":"homelab-browser-operator-clipboard"}),
    )?;
    let context = world["executionContextId"]
        .as_i64()
        .ok_or("No isolated document")?;
    let selected = match command["kind"].as_str() {
        Some("copy" | "read") if command.as_object().is_some_and(|v| v.len() == 1) => {
            true
        }
        Some("paste") if command.as_object().is_some_and(|v| v.len() == 2) => false,
        _ => return Err("Invalid clipboard action".into()),
    };
    // The desktop clipboard and password fields never enter the browser protocol.
    const CHECK: &str = r#"function(copy) {
        if(!document.hasFocus() || !navigator.userActivation.isActive) return null;
        let el=document.activeElement;
        while(el?.shadowRoot?.activeElement) el=el.shadowRoot.activeElement;
        if(el?.matches('input[type=password],input[autocomplete=one-time-code]')) return null;
        if(copy)return String(window.getSelection()||'').slice(0,8192);
        if(el?.isContentEditable || el instanceof HTMLTextAreaElement && !el.readOnly && !el.disabled ||
            el instanceof HTMLInputElement && !el.readOnly && !el.disabled && ['text','search','url','email','tel'].includes(el.type))return '';
        return null;
    }"#;
    let value = devtools(
        core,
        "Runtime.callFunctionOn",
        json!({"executionContextId":context,"functionDeclaration":CHECK,"arguments":[{"value":selected}],"returnByValue":true}),
    )?;
    let text = value
        .pointer("/result/value")
        .and_then(Value::as_str)
        .filter(|v| v.encode_utf16().count() <= 8192);
    let Some(text) = text else {
        return Ok(json!({"ok":false}));
    };
    if !still_current() {
        return Err("Browser control changed".into());
    }
    if selected {
        return Ok(json!({"ok":true,"text":text}));
    }
    let incoming = command["text"]
        .as_str()
        .filter(|s| !s.contains('\0') && s.encode_utf16().count() <= 8192)
        .ok_or("Invalid pasted text")?;
    devtools(core, "Input.insertText", json!({"text":incoming}))?;
    Ok(json!({"ok":true,"text":""}))
}
