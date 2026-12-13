//! The dashboard clipboard exchanges a user's selection with the focused website renderer.
use super::page::{Page, Result, devtools};
use homelab_browser::wire::viewer::{CLIPBOARD_UNITS, Clipboard};
use serde_json::{Value, json};

pub fn command(
    page: &Page,
    command: Clipboard,
    still_current: impl Fn() -> bool,
) -> Result<Value> {
    let incoming = match command {
        Clipboard::Copy {} => None,
        Clipboard::Paste { text } if !text.contains('\0') => Some(text),
        _ => return Err("Invalid clipboard action".into()),
    };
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
    // The desktop clipboard and password fields never enter the browser protocol.
    const CHECK: &str = r#"function(copy, limit) {
        if(!document.hasFocus() || !navigator.userActivation.isActive) return null;
        let el=document.activeElement;
        while(el?.shadowRoot?.activeElement) el=el.shadowRoot.activeElement;
        if(el?.matches('input[type=password],input[autocomplete=one-time-code]')) return null;
        if(copy) {
            const text = String(window.getSelection() || '');
            return text.length <= limit ? text : null;
        }
        if(el?.isContentEditable || el instanceof HTMLTextAreaElement && !el.readOnly && !el.disabled ||
            el instanceof HTMLInputElement && !el.readOnly && !el.disabled && ['text','search','url','email','tel'].includes(el.type))return '';
        return null;
    }"#;
    let value = devtools(
        core,
        "Runtime.callFunctionOn",
        json!({"executionContextId":context,"functionDeclaration":CHECK,"arguments":[{"value":incoming.is_none()},{"value":CLIPBOARD_UNITS}],"returnByValue":true}),
    )?;
    let text = value
        .pointer("/result/value")
        .and_then(Value::as_str)
        .filter(|v| v.encode_utf16().count() <= CLIPBOARD_UNITS);
    let Some(text) = text else {
        return Ok(json!({"ok":false}));
    };
    if !still_current() {
        return Err("Browser control changed".into());
    }
    let Some(incoming) = incoming else {
        return Ok(json!({"ok":true,"text":text}));
    };
    devtools(core, "Input.insertText", json!({"text":incoming}))?;
    Ok(json!({"ok":true,"text":""}))
}
