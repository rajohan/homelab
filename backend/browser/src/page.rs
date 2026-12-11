//! One Chromium page, driven over the DevTools protocol.
//!
//! The server's headless Chromium and the WebView2 of the Windows app speak the same
//! protocol, so what Mira does to a page and what is read out of one is written once, here.
//! Each host supplies the connection and what only it can know: where a pointer is drawn
//! and which page waits in a dialog.
use crate::wire::viewer::Clipboard;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io, thread, time::Duration};

pub const ALT: u8 = 1;
const CTRL: u8 = 2;
const META: u8 = 4;
const SHIFT: u8 = 8;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Invalid browser input.")
}

/// The connection to a browser. A session names one page of it.
pub trait Engine {
    /// Sends a command and waits for its answer.
    fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value>;
    /// Sends a command whose answer nobody waits for.
    fn post(&mut self, session: Option<&str>, method: &str, params: Value);
}

/// What a host knows about its pages beyond the protocol.
pub trait Scene: Engine {
    /// Mira pointed at this place of a page.
    fn pointed(&mut self, session: &str, x: f64, y: f64);
    /// The session whose dialog this page waits in, if it waits in one.
    fn dialog(&mut self, session: &str) -> Option<String>;
}

/// The focus of a page is in a field for a password or a one-time code. A frame of another
/// site cannot be looked into, so focus inside one counts as such a field.
pub const SECRET: &str = "(()=>{let d=document;for(let i=0;i<16;i++){let e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(!e)return false;if(e.tagName==='IFRAME'||e.tagName==='FRAME'){try{if(!e.contentDocument)return true;d=e.contentDocument;continue}catch(_){return true}}const a=String(e.getAttribute('autocomplete')||'').toLowerCase();return e.tagName==='INPUT'&&String(e.type).toLowerCase()==='password'||/(^|\\s)(one-time-code|current-password|new-password)(\\s|$)/.test(a)}return true})()";

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    ClickAt {
        x: u16,
        y: u16,
        button: Button,
        count: u8,
    },
    Move {
        x: u16,
        y: u16,
    },
    Drag {
        x: u16,
        y: u16,
        to_x: u16,
        to_y: u16,
    },
    Scroll {
        x: u16,
        y: u16,
        delta_x: i16,
        delta_y: i16,
    },
    Key {
        key: String,
        modifiers: Vec<String>,
    },
    TypeText {
        text: String,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Button {
    Left,
    Middle,
    Right,
}

/// The closed single `<select>` at a point of the page, as an object of an isolated world.
pub fn closed_select<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
    x: f64,
    y: f64,
) -> Option<String> {
    let mut call =
        |method: &str, params: Value| engine.call(Some(session), method, params).ok();
    let at = call(
        "DOM.getNodeForLocation",
        json!({"x":x as i64,"y":y as i64,"includeUserAgentShadowDOM":false}),
    )?;
    let world = call(
        "Page.createIsolatedWorld",
        json!({"frameId":at["frameId"],"worldName":"mira-input"}),
    )?;
    let node = call(
        "DOM.resolveNode",
        json!({"backendNodeId":at["backendNodeId"],"executionContextId":world["executionContextId"]}),
    )?;
    let node = node["object"]["objectId"].as_str()?;
    let found = call(
        "Runtime.callFunctionOn",
        json!({"objectId":node,
        "functionDeclaration":"function(){const e=this.nodeType===1?this:this.parentElement;const s=e&&e.closest('select');return s&&!s.multiple&&s.size<=1&&!s.disabled?s:null}"}),
    );
    engine.post(
        Some(session),
        "Runtime.releaseObject",
        json!({"objectId":node}),
    );
    found?["result"]["objectId"].as_str().map(str::to_owned)
}

/// The choices of the closed `<select>` that has the keyboard, for the model's outline.
/// Its list would open outside the page, where no picture shows it.
pub fn focused_choices<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
) -> Option<String> {
    let found = engine
        .call(Some(session), "Runtime.evaluate", json!({"returnByValue":true,
            "expression":"(()=>{let e=document.activeElement;for(let i=0;i<8&&e;i++){if(e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;else if((e.tagName==='IFRAME'||e.tagName==='FRAME')){let d=null;try{d=e.contentDocument}catch{}if(!d)break;e=d.activeElement}else break}if(!e||e.tagName!=='SELECT'||e.multiple||e.size>1||e.disabled)return null;return{selected:e.selectedIndex,options:Array.from(e.options).slice(0,100).map(o=>({label:String(o.label||o.text||'').slice(0,120),disabled:o.disabled||!!(o.parentElement&&o.parentElement.tagName==='OPTGROUP'&&o.parentElement.disabled)})),more:e.options.length>100}})()"}))
        .ok()?;
    let list = &found["result"]["value"];
    let options = list["options"].as_array().filter(|o| !o.is_empty())?;
    let mut text = String::from(
        "The focused list is closed, and opening it would show nothing here. Its choices, changed with the Down, Up, Home and End keys or by typing the start of one:",
    );
    for (index, option) in options.iter().enumerate() {
        let mark = if list["selected"].as_u64() == Some(index as u64) {
            " (selected)"
        } else if option["disabled"] == true {
            " (disabled)"
        } else {
            ""
        };
        text.push_str(&format!(
            "\n{}. {}{mark}",
            index + 1,
            option["label"].as_str().unwrap_or("")
        ));
    }
    if list["more"] == true {
        text.push_str("\nMore choices follow.");
    }
    Some(text)
}

/// A key the model may name, as Chromium wants it: key, code, virtual key and its text.
fn key(name: &str, shift: bool) -> Option<(String, String, u16, Option<String>)> {
    if let [c] = name.as_bytes() {
        if c.is_ascii_lowercase() {
            let upper = c.to_ascii_uppercase() as char;
            let typed = if shift { upper } else { *c as char }.to_string();
            return Some((
                typed.clone(),
                format!("Key{upper}"),
                u16::from(upper as u8),
                Some(typed),
            ));
        }
        if c.is_ascii_digit() {
            let digit = *c as char;
            // The character Shift gives the digit on the keyboard the pages expect.
            let typed = if shift {
                b")!@#$%^&*("[usize::from(*c - b'0')] as char
            } else {
                digit
            }
            .to_string();
            return Some((
                typed.clone(),
                format!("Digit{digit}"),
                u16::from(*c),
                Some(typed),
            ));
        }
        return None;
    }
    let (key, code, number, text) = match name {
        "BackSpace" => ("Backspace", "Backspace", 8, None),
        "Tab" => ("Tab", "Tab", 9, None),
        "Return" => ("Enter", "Enter", 13, Some("\r")),
        "Escape" => ("Escape", "Escape", 27, None),
        "space" => (" ", "Space", 32, Some(" ")),
        "Page_Up" => ("PageUp", "PageUp", 33, None),
        "Page_Down" => ("PageDown", "PageDown", 34, None),
        "End" => ("End", "End", 35, None),
        "Home" => ("Home", "Home", 36, None),
        "Left" => ("ArrowLeft", "ArrowLeft", 37, None),
        "Up" => ("ArrowUp", "ArrowUp", 38, None),
        "Right" => ("ArrowRight", "ArrowRight", 39, None),
        "Down" => ("ArrowDown", "ArrowDown", 40, None),
        "Delete" => ("Delete", "Delete", 46, None),
        _ => {
            let number = name.strip_prefix('F')?.parse::<u16>().ok()?;
            if !(1..=12).contains(&number) || name.len() > 3 {
                return None;
            }
            return Some((name.to_owned(), name.to_owned(), 111 + number, None));
        }
    };
    Some((
        key.to_owned(),
        code.to_owned(),
        number,
        text.map(str::to_owned),
    ))
}

/// One native action of the model, in the pixels of the picture it observed.
pub fn gesture<E: Scene + ?Sized>(
    engine: &mut E,
    session: &str,
    input: Value,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let action: Action = serde_json::from_value(input).map_err(|_| invalid())?;
    let point = |x: u16, y: u16| -> io::Result<(f64, f64)> {
        if x >= width || y >= height {
            return Err(invalid());
        }
        Ok((f64::from(x), f64::from(y)))
    };
    if let Some(dialog) = engine.dialog(session) {
        // Only an answer reaches a page that waits in a dialog.
        let accept = match &action {
            Action::Key { key, modifiers } if modifiers.is_empty() => {
                match key.as_str() {
                    "Return" => true,
                    "Escape" => false,
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        };
        engine.call(
            Some(&dialog),
            "Page.handleJavaScriptDialog",
            json!({"accept":accept}),
        )?;
        return Ok(());
    }
    let mouse = |engine: &mut E, kind: &str, x: f64, y: f64, extra: Value| {
        let mut params = json!({"type":kind,"x":x,"y":y});
        if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
            params.extend(extra.clone());
        }
        engine.call(Some(session), "Input.dispatchMouseEvent", params)
    };
    match action {
        Action::Move { x, y } => {
            let (x, y) = point(x, y)?;
            engine.pointed(session, x, y);
            mouse(engine, "mouseMoved", x, y, json!({}))?;
        }
        Action::ClickAt {
            x,
            y,
            button,
            count,
        } => {
            if !(1..=2).contains(&count) {
                return Err(invalid());
            }
            let (x, y) = point(x, y)?;
            let (name, held) = match button {
                Button::Left => ("left", 1),
                Button::Right => ("right", 2),
                Button::Middle => ("middle", 4),
            };
            engine.pointed(session, x, y);
            mouse(engine, "mouseMoved", x, y, json!({}))?;
            // A press would open the list outside the page, where neither the picture nor
            // the next observation shows it. The list gets the keyboard instead, and the
            // observation names its choices.
            let list = (matches!(button, Button::Left) && count == 1)
                .then(|| closed_select(engine, session, x, y))
                .flatten();
            if let Some(object) = list {
                let focused = engine.call(
                    Some(session),
                    "Runtime.callFunctionOn",
                    json!({"objectId":object,"functionDeclaration":"function(){this.focus()}"}),
                );
                engine.post(
                    Some(session),
                    "Runtime.releaseObject",
                    json!({"objectId":object}),
                );
                focused?;
                return Ok(());
            }
            for click in 1..=count {
                if click > 1 {
                    thread::sleep(Duration::from_millis(100));
                }
                mouse(
                    engine,
                    "mousePressed",
                    x,
                    y,
                    json!({"button":name,"buttons":held,"clickCount":click}),
                )?;
                mouse(
                    engine,
                    "mouseReleased",
                    x,
                    y,
                    json!({"button":name,"buttons":0,"clickCount":click}),
                )?;
            }
        }
        Action::Scroll {
            x,
            y,
            delta_x,
            delta_y,
        } => {
            let (x, y) = point(x, y)?;
            if delta_x.unsigned_abs() > 2400 || delta_y.unsigned_abs() > 2400 {
                return Err(invalid());
            }
            engine.pointed(session, x, y);
            mouse(
                engine,
                "mouseWheel",
                x,
                y,
                json!({"deltaX":delta_x,"deltaY":delta_y}),
            )?;
        }
        Action::Drag { x, y, to_x, to_y } => {
            let (from, to) = (point(x, y)?, point(to_x, to_y)?);
            engine.pointed(session, from.0, from.1);
            mouse(engine, "mouseMoved", from.0, from.1, json!({}))?;
            mouse(
                engine,
                "mousePressed",
                from.0,
                from.1,
                json!({"button":"left","buttons":1,"clickCount":1}),
            )?;
            let moved = (|| -> io::Result<()> {
                for step in 1..=12 {
                    let part = f64::from(step) / 12.0;
                    let at = (
                        from.0 + (to.0 - from.0) * part,
                        from.1 + (to.1 - from.1) * part,
                    );
                    engine.pointed(session, at.0, at.1);
                    mouse(
                        engine,
                        "mouseMoved",
                        at.0,
                        at.1,
                        json!({"button":"left","buttons":1}),
                    )?;
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(())
            })();
            // The button comes up even when a move failed, so no drag is left hanging.
            let released = mouse(
                engine,
                "mouseReleased",
                to.0,
                to.1,
                json!({"button":"left","buttons":0,"clickCount":1}),
            );
            moved?;
            released?;
        }
        Action::Key {
            key: name,
            modifiers,
        } => {
            if modifiers.len() > 4 {
                return Err(invalid());
            }
            let mut mask = 0;
            let mut held = Vec::new();
            for modifier in &modifiers {
                let (bit, key, code, number) = match modifier.as_str() {
                    "ctrl" => (CTRL, "Control", "ControlLeft", 17),
                    "shift" => (SHIFT, "Shift", "ShiftLeft", 16),
                    "alt" => (ALT, "Alt", "AltLeft", 18),
                    "super" => (META, "Meta", "MetaLeft", 91),
                    _ => return Err(invalid()),
                };
                if mask & bit != 0 {
                    return Err(invalid());
                }
                mask |= bit;
                held.push((key, code, number, mask));
            }
            let (key, code, number, text) =
                key(&name, mask & SHIFT != 0).ok_or_else(invalid)?;
            let text = text.filter(|_| mask & (CTRL | ALT | META) == 0);
            let press = |engine: &mut E, kind: &str, params: Value| {
                let mut event = json!({"type":kind});
                if let (Some(event), Some(params)) =
                    (event.as_object_mut(), params.as_object())
                {
                    event.extend(params.clone());
                }
                engine.call(Some(session), "Input.dispatchKeyEvent", event)
            };
            let mut down = 0;
            let result = (|| -> io::Result<()> {
                for (key, code, number, mask) in &held {
                    press(
                        engine,
                        "rawKeyDown",
                        json!({"key":key,"code":code,"windowsVirtualKeyCode":number,"modifiers":mask,"location":1}),
                    )?;
                    down += 1;
                }
                let mut main = json!({"key":key,"code":code,"windowsVirtualKeyCode":number,"nativeVirtualKeyCode":number,"modifiers":mask});
                let kind = if let Some(text) = &text {
                    main["text"] = json!(text);
                    main["unmodifiedText"] = json!(text);
                    "keyDown"
                } else {
                    "rawKeyDown"
                };
                press(engine, kind, main)?;
                press(
                    engine,
                    "keyUp",
                    json!({"key":key,"code":code,"windowsVirtualKeyCode":number,"nativeVirtualKeyCode":number,"modifiers":mask}),
                )?;
                Ok(())
            })();
            for (index, (key, code, number, _)) in
                held.iter().enumerate().take(down).rev()
            {
                let left = if index == 0 { 0 } else { held[index - 1].3 };
                let _ = press(
                    engine,
                    "keyUp",
                    json!({"key":key,"code":code,"windowsVirtualKeyCode":number,"modifiers":left,"location":1}),
                );
            }
            result?;
        }
        Action::TypeText { text } => {
            if text.is_empty()
                || text.contains('\0')
                || text.encode_utf16().count() > 4000
            {
                return Err(invalid());
            }
            engine.call(Some(session), "Input.insertText", json!({"text":text}))?;
        }
    }
    Ok(())
}

/// The text the operator copies out of the page: the selection of its focused document.
/// `inner` says the focus is in a frame of another site, which this document cannot read.
const SELECTION: &str = "(()=>{let d=document;for(let i=0;i<8;i++){const f=d.activeElement;if(!f||(f.tagName!=='IFRAME'&&f.tagName!=='FRAME'))break;let c=null;try{c=f.contentDocument}catch{}if(!c)return{inner:true,focused:d.hasFocus(),text:''};d=c}const e=d.activeElement;const text=e&&(e.tagName==='TEXTAREA'||(e.tagName==='INPUT'&&e.type!=='password'))&&typeof e.selectionStart==='number'?e.value.slice(e.selectionStart,e.selectionEnd):String(d.getSelection()||'');return{inner:false,focused:document.hasFocus(),text}})()";

/// The selection of the document that has the keyboard. A frame of another site runs in a
/// process of its own, so it is asked there: the frames under this page are attached for
/// the question and released again.
fn selection<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<String> {
    let read = |engine: &mut E, session: &str| -> io::Result<Value> {
        let found = engine.call(
            Some(session),
            "Runtime.evaluate",
            json!({"expression":SELECTION,"returnByValue":true}),
        )?;
        Ok(found["result"]["value"].clone())
    };
    let frames = |engine: &mut E, session: &str, known: &mut Vec<String>| {
        let Ok(tree) = engine.call(Some(session), "Page.getFrameTree", json!({})) else {
            return;
        };
        let mut pending = vec![&tree["frameTree"]];
        while let Some(node) = pending.pop() {
            if let Some(id) = node["frame"]["id"].as_str() {
                known.push(id.to_owned());
            }
            pending.extend(node["childFrames"].as_array().into_iter().flatten());
        }
    };
    let top = read(engine, session)?;
    if top["inner"] != true {
        return top["text"].as_str().map(str::to_owned).ok_or_else(invalid);
    }
    let mut known = Vec::new();
    frames(engine, session, &mut known);
    let listed = engine.call(
        None,
        "Target.getTargets",
        json!({"filter":[{"type":"iframe"}]}),
    )?;
    let mut waiting: Vec<(String, String)> = listed["targetInfos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            Some((
                t["targetId"].as_str()?.to_owned(),
                t["parentFrameId"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let mut answer = None;
    // A frame is reached through its parent, so the frames are walked from the page down.
    for _ in 0..16 {
        let Some(at) = waiting
            .iter()
            .position(|(_, parent)| known.contains(parent))
        else {
            break;
        };
        let (target, _) = waiting.swap_remove(at);
        let Ok(attached) = engine.call(
            None,
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
        ) else {
            continue;
        };
        let Some(inner) = attached["sessionId"].as_str().map(str::to_owned) else {
            continue;
        };
        frames(engine, &inner, &mut known);
        let seen = read(engine, &inner);
        let _ = engine.call(None, "Target.detachFromTarget", json!({"sessionId":inner}));
        if let Ok(seen) = seen
            && seen["focused"] == true
            && seen["inner"] != true
        {
            answer = seen["text"].as_str().map(str::to_owned);
            break;
        }
    }
    // Rather no text than the text of another document.
    answer.ok_or_else(invalid)
}

/// Text moves between the operator's device and the page without a clipboard in between:
/// a paste is typed where the caret is, and a copy reads the page's selection.
pub fn clipboard<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
    command: Clipboard,
) -> Value {
    let result = (|| -> io::Result<String> {
        match command {
            Clipboard::Paste { text } => {
                if text.encode_utf16().count() > 8192 {
                    return Err(invalid());
                }
                if !text.is_empty() {
                    engine.call(
                        Some(session),
                        "Input.insertText",
                        json!({"text":text}),
                    )?;
                }
                Ok(String::new())
            }
            Clipboard::Copy {} | Clipboard::Read {} => {
                let text = selection(engine, session)?;
                if text.encode_utf16().count() > 8192 {
                    return Err(invalid());
                }
                Ok(text)
            }
        }
    })();
    match result {
        Ok(text) => json!({"ok":true,"text":text}),
        Err(_) => json!({"ok":false}),
    }
}
