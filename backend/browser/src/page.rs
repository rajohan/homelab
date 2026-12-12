//! One Chromium page, driven over the DevTools protocol.
//!
//! The server's headless Chromium and the WebView2 of the Windows app speak the same
//! protocol, so what Mira does to a page and what is read out of one is written once, here.
//! Each host supplies the connection and what only it can know: where a pointer is drawn
//! and which page waits in a dialog.
use crate::wire::viewer::Clipboard;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io, thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const ALT: u8 = 1;
const CTRL: u8 = 2;
const META: u8 = 4;
const SHIFT: u8 = 8;

pub fn invalid() -> io::Error {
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

/// Remembers, out of the page's reach, that the focus went into a frame the page's own
/// script cannot look into: a frame of another site. Such a frame shows neither its
/// focus nor its fields once the focus has left it. A host runs this in every new
/// document, in the world named `mira-input`.
pub const WATCH: &str = "(()=>{let f=false;const seen=new WeakSet();const look=()=>{let d=document;for(let i=0;i<16;i++){let e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(!e||e.tagName!=='IFRAME'&&e.tagName!=='FRAME')return;try{if(!e.contentDocument){f=true;return}d=e.contentDocument;watch(d.defaultView)}catch(_){f=true;return}}};const watch=w=>{if(!w||seen.has(w))return;seen.add(w);w.addEventListener('blur',()=>setTimeout(look,0),{capture:true})};watch(globalThis);Object.defineProperty(globalThis,'miraForeign',{get:()=>f,set:()=>{f=false}})})()";

/// Looks for a secret in a tab. A field for a secret is one for a password, a one-time
/// code or a payment card by its type or its autocomplete purpose, and a field for text
/// whose name, label or placeholder says it takes a password, a code, a recovery value,
/// a token or a card. Called with `false` it answers `"filled"` when such a field holds
/// a value, `true` when such a field has the focus,
/// and `"opaque"` when the focus is where the page cannot be looked into. Called with
/// `true` it answers whether any field for text holds a value: a password that the page
/// reveals, or moves to another field, is still on the page then.
pub const SECRET: &str = "(h=>{const w=(...p)=>p.filter(Boolean).join(' ').replace(/([a-z])([A-Z])/g,'$1 $2').replace(/[^\\p{L}\\p{N}]+/gu,' ').toLowerCase();const s=e=>{const a=String(e.getAttribute('autocomplete')||'').toLowerCase();if(e.tagName==='INPUT'&&String(e.type).toLowerCase()==='password'||/(^|\\s)(one-time-code|current-password|new-password|cc-number|cc-csc|cc-exp|cc-exp-month|cc-exp-year)(\\s|$)/.test(a))return true;if(e.tagName!=='INPUT'&&e.tagName!=='TEXTAREA'||!t(e))return false;let l='';try{for(const x of e.labels||[])l+=' '+String(x.textContent).slice(0,80)}catch(_){}return /(^| )(password|passcode|passord|passphrase|pin|otp|totp|one time|engangskode|verification code|security code|sikkerhetskode|recovery|secret|token|api key|cvv|cvc|csc|card number|kortnummer)( |$)/.test(w(e.name,e.id,e.getAttribute('aria-label'),e.getAttribute('placeholder'),l))};const t=e=>e.tagName==='TEXTAREA'||/^(|text|search|email|tel|url|number|password)$/.test(String(e.getAttribute('type')||'').toLowerCase());const filled=(r,n)=>{if(n>8)return true;for(const e of r.querySelectorAll('*')){if((e.tagName==='INPUT'||e.tagName==='TEXTAREA')&&(h?t(e):s(e))&&e.value!=='')return true;if(e.shadowRoot&&filled(e.shadowRoot,n+1))return true;if(e.tagName==='IFRAME'||e.tagName==='FRAME'){try{if(e.contentDocument&&filled(e.contentDocument,n+1))return true}catch(_){}}}return false};if(h)return filled(document,0);if(filled(document,0))return 'filled';if(globalThis.miraForeign)return 'opaque';let d=document;for(let i=0;i<16;i++){let e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(!e)return false;if(e.tagName==='IFRAME'||e.tagName==='FRAME'){try{if(!e.contentDocument)return 'opaque';d=e.contentDocument;continue}catch(_){return 'opaque'}}return s(e)}return 'opaque'})";

fn once() -> u8 {
    1
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    /// Without a button or a count it is one press of the left button.
    ClickAt {
        x: u16,
        y: u16,
        #[serde(default)]
        button: Button,
        #[serde(default = "once")]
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
        #[serde(default)]
        modifiers: Vec<String>,
    },
    TypeText {
        text: String,
    },
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Button {
    #[default]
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
            let before = loader(engine, session);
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
                // The page hears the pointer move and may answer by loading another
                // page, as the first click may, or a dialog may have opened: a press
                // was not meant for that.
                if before.is_none() || loader(engine, session) != before {
                    break;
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
            let before = loader(engine, session);
            engine.pointed(session, from.0, from.1);
            mouse(engine, "mouseMoved", from.0, from.1, json!({}))?;
            // The page hears the pointer move and may answer by loading another page:
            // the press was not meant for that.
            if before.is_none() || loader(engine, session) != before {
                return Ok(());
            }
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
            let before = loader(engine, session);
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
                // The page hears each modifier go down and may answer by loading another
                // page: the key itself was not meant for that.
                if !held.is_empty()
                    && (before.is_none() || loader(engine, session) != before)
                {
                    return Ok(());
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
/// a paste is typed where the caret is, and a copy reads the page's selection. An image
/// the page shows is read the same way.
pub fn clipboard<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
    command: Clipboard,
) -> Value {
    let result = (|| -> io::Result<Value> {
        let text = match command {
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
                String::new()
            }
            Clipboard::Copy {} => {
                let text = selection(engine, session)?;
                if text.encode_utf16().count() > 8192 {
                    return Err(invalid());
                }
                text
            }
            Clipboard::Select {} => {
                select_all(engine, session)?;
                String::new()
            }
            Clipboard::Image { url } => {
                return Ok(json!({"ok":true,"image":image(engine, session, &url)?}));
            }
        };
        Ok(json!({"ok":true,"text":text}))
    })();
    result.unwrap_or_else(|_| json!({"ok":false}))
}

/// Selects all of the field that has the keyboard, or all of the page, as the browser's
/// own menu does. The command reaches the focused document, also in a frame of another site.
fn select_all<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<()> {
    engine.call(
        Some(session),
        "Input.dispatchKeyEvent",
        json!({"type":"rawKeyDown","commands":["selectAll"]}),
    )?;
    engine.call(
        Some(session),
        "Input.dispatchKeyEvent",
        json!({"type":"keyUp"}),
    )?;
    Ok(())
}

/// The largest image a page hands to the operator's clipboard, so that it fits one reply
/// of either host.
pub const IMAGE: usize = 2 << 20;

/// The bytes of an image the page has loaded, in base64. They come from the browser's own
/// copy, so an image of another site is read too and nothing is fetched for it.
fn image<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
    url: &str,
) -> io::Result<String> {
    // Chromium answers for the resources of a page only once the page is listened to.
    engine.call(Some(session), "Page.enable", json!({}))?;
    let tree = engine.call(Some(session), "Page.getResourceTree", json!({}))?;
    let mut pending = vec![&tree["frameTree"]];
    let mut holder = None;
    while let Some(node) = pending.pop() {
        let frame = &node["frame"];
        let alone = frame["url"] == url
            && frame["mimeType"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("image/"));
        let size = if alone {
            // A picture shown alone is the document of its frame, which knows its size.
            (|| {
                let world = engine
                    .call(
                        Some(session),
                        "Page.createIsolatedWorld",
                        json!({"frameId":frame["id"],"worldName":"mira-context"}),
                    )
                    .ok()?;
                let size = engine
                    .call(
                        Some(session),
                        "Runtime.evaluate",
                        json!({"contextId":world["executionContextId"],"returnByValue":true,
                            "expression":"performance.getEntriesByType('navigation')[0]?.encodedBodySize"}),
                    )
                    .ok()?;
                size["result"]["value"].as_f64().filter(|size| *size > 0.0)
            })()
        } else {
            node["resources"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["url"] == url && r["type"] == "Image" && r["failed"] != true)
                .and_then(|r| r["contentSize"].as_f64())
        };
        if size.is_some_and(|size| size <= IMAGE as f64) {
            holder = frame["id"].as_str();
            break;
        }
        pending.extend(node["childFrames"].as_array().into_iter().flatten());
    }
    let read = engine.call(
        Some(session),
        "Page.getResourceContent",
        json!({"frameId":holder.ok_or_else(invalid)?,"url":url}),
    )?;
    read["content"]
        .as_str()
        .filter(|data| {
            read["base64Encoded"] == true
                && !data.is_empty()
                && data.len() <= IMAGE.div_ceil(3) * 4
        })
        .map(str::to_owned)
        .ok_or_else(invalid)
}

/// What a secondary click of the operator lands on.
pub struct Target {
    /// The address its link opens.
    pub link: Option<String>,
    /// The address of the image shown there.
    pub image: Option<String>,
}

/// The link and the image around a node, looked for through the shadow trees it is in.
const TARGET: &str = "function(){let e=this.nodeType===1?this:this.parentElement,link=null,image=null;while(e){if(image===null&&e.tagName==='IMG'&&typeof e.currentSrc==='string'&&e.currentSrc)image=e.currentSrc;if(link===null&&e.matches('a[href],area[href]')&&typeof e.href==='string')link=e.href;e=e.parentElement||e.getRootNode().host||null}return{link,image}}";

/// The link and the image at a point of the page. The page chooses these words, so only a
/// web address of bounded length is passed on.
pub fn target_at<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
    x: f64,
    y: f64,
) -> Target {
    let found = (|| {
        let mut call =
            |method: &str, params: Value| engine.call(Some(session), method, params).ok();
        let at = call(
            "DOM.getNodeForLocation",
            json!({"x":x as i64,"y":y as i64,"includeUserAgentShadowDOM":false}),
        )?;
        let world = call(
            "Page.createIsolatedWorld",
            json!({"frameId":at["frameId"],"worldName":"mira-context"}),
        )?;
        let node = call(
            "DOM.resolveNode",
            json!({"backendNodeId":at["backendNodeId"],"executionContextId":world["executionContextId"]}),
        )?;
        let node = node["object"]["objectId"].as_str()?;
        let found = call(
            "Runtime.callFunctionOn",
            json!({"objectId":node,"returnByValue":true,"functionDeclaration":TARGET}),
        );
        engine.post(
            Some(session),
            "Runtime.releaseObject",
            json!({"objectId":node}),
        );
        Some(found?["result"]["value"].clone())
    })();
    let address = |name: &str| {
        found
            .as_ref()?
            .get(name)?
            .as_str()
            .filter(|a| {
                a.len() <= 2048 && (a.starts_with("https://") || a.starts_with("http://"))
            })
            .map(str::to_owned)
    };
    Target {
        link: address("link"),
        image: address("image"),
    }
}

/// A tab as the page code names it.
#[derive(Clone)]
pub struct Tab {
    pub id: Uuid,
    pub session: String,
}

/// A browser with tabs that the operator and Mira use at the same time. The host keeps
/// the tabs and their pictures; the rules for what Mira sees and may do are here.
pub trait Workspace: Scene {
    /// The tab an observation of this side is of: Mira's own, or the one on show.
    fn tab_for(&mut self, operator: bool) -> io::Result<Tab>;
    /// That tab once the tabs were listed, which may have closed or moved it.
    fn held(&mut self, operator: bool) -> io::Result<Tab>;
    /// The tab strip as this side sees it.
    fn listing(&mut self, operator: bool) -> io::Result<Value>;
    /// The network scope that bounds the addresses of this browser.
    fn scope(&self) -> &str;
    /// Input is allowed in this session.
    fn control(&self) -> bool;
    /// File controls may be offered to the operator.
    fn uploads(&self) -> bool;
    /// How often the operator changed this tab.
    fn generation(&mut self, session: &str) -> u64;
    /// The operator typed in this tab after Mira last acted there.
    fn human(&mut self, session: &str) -> bool;
    /// Mira takes the tab as she saw it. The mark of the operator's typing goes only when
    /// nothing has reached the tab since; otherwise this is false and the mark stays.
    /// From here until `released` the operator's input for the tab waits.
    fn taken(&mut self, session: &str, generation: u64) -> bool;
    /// Mira's action is over: the operator's input goes on.
    fn released(&mut self);
    /// The document of this tab where a secret was entered, and whether its secrets
    /// cannot be looked for.
    fn sealed(&mut self, session: &str) -> Option<(String, bool)>;
    /// The operator entered a secret in this document, or (`opaque`) had the focus where
    /// it cannot be searched for one.
    fn seal(&mut self, session: &str, document: &str, opaque: bool);
    /// Tells the viewers whether Mira is kept out of this tab.
    fn shield(&mut self, session: &str, on: bool);
    /// The kind and message of the dialog this page waits in.
    fn dialog_text(&mut self, session: &str) -> Option<(String, String)>;
    /// A picture of the tab: `mediaType`, `data`, `width` and `height`.
    fn snapshot(&mut self, session: &str) -> io::Result<Value>;
    /// What the page reported since Mira last looked, as a list.
    fn problems(&mut self, session: &str) -> Value;
}

/// A picture that shows nothing: one white pixel as PNG.
pub const BLANK: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/// That picture in the form of a snapshot, for a tab the model may not see now.
pub fn blank() -> Value {
    json!({"width":1,"height":1,"mediaType":"image/png","data":BLANK})
}

/// The call ended because its page waits in a dialog.
pub fn waits(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
}

fn frame<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<Value> {
    Ok(
        engine.call(Some(session), "Page.getFrameTree", json!({}))?["frameTree"]["frame"]
            .take(),
    )
}

/// The document a tab shows, which changes with every page it loads.
fn loader<E: Engine + ?Sized>(engine: &mut E, session: &str) -> Option<String> {
    frame(engine, session)
        .ok()
        .and_then(|frame| frame["loaderId"].as_str().map(str::to_owned))
}

/// Loads the tab's page again from the network, without what the browser kept of it.
pub fn refresh<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<()> {
    engine
        .call(Some(session), "Page.reload", json!({"ignoreCache":true}))
        .map(|_| ())
}

/// The site of the page in this tab, which alone loses what is removed for it.
fn site<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<String> {
    let frame = frame(engine, session)?;
    frame["url"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| url.origin().ascii_serialization())
        .ok_or_else(invalid)
}

/// Removes the cookies and the data the site in this tab stored in the browser, and loads
/// the page again. It signs the operator out there. Other sites keep theirs.
pub fn clear_cookies<E: Engine + ?Sized>(
    engine: &mut E,
    session: &str,
) -> io::Result<()> {
    let origin = site(engine, session)?;
    engine.call(
        Some(session),
        "Storage.clearDataForOrigin",
        json!({"origin":origin,"storageTypes":"cookies,local_storage,indexeddb,websql,file_systems"}),
    )?;
    refresh(engine, session)
}

/// Removes what the browser kept to load pages faster: the copies of fetched files, and
/// the caches and service workers of the site in this tab. Then loads the page again.
pub fn clear_cache<E: Engine + ?Sized>(engine: &mut E, session: &str) -> io::Result<()> {
    let origin = site(engine, session)?;
    engine.call(
        Some(session),
        "Storage.clearDataForOrigin",
        json!({"origin":origin,"storageTypes":"cache_storage,service_workers,shader_cache"}),
    )?;
    engine.call(Some(session), "Network.clearBrowserCache", json!({}))?;
    refresh(engine, session)
}

pub fn bounded(s: &str, max: usize) -> &str {
    let mut units = 0;
    for (at, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &s[..at];
        }
    }
    s
}
#[derive(Clone, PartialEq)]
pub struct Document {
    pub id: String,
    pub loader: String,
    pub url: String,
}
pub fn document<W: Workspace + ?Sized>(
    tabs: &mut W,
    session: &str,
) -> io::Result<Option<Document>> {
    let f = match frame(tabs, session) {
        // A page that waits in a dialog names no document until it is answered.
        Err(error) if waits(&error) => return Ok(None),
        frame => frame?,
    };
    let url = f["url"].as_str().ok_or_else(invalid)?.to_owned()
        + f["urlFragment"].as_str().unwrap_or("");
    let Some(url) = crate::website(&url, tabs.scope()) else {
        return Ok(None);
    };
    Ok(Some(Document {
        id: f["id"].as_str().ok_or_else(invalid)?.to_owned(),
        loader: f["loaderId"].as_str().ok_or_else(invalid)?.to_owned(),
        url: url.into(),
    }))
}
pub struct Handle {
    pub node: u64,
    pub action: &'static str,
    pub link: bool,
    pub href: Option<String>,
}
pub struct Observation {
    pub id: Uuid,
    pub tab: Uuid,
    pub document: Option<Document>,
    pub until: Instant,
    pub operator: bool,
    pub width: u16,
    pub height: u16,
    pub handles: HashMap<String, Handle>,
    /// The file control of the operator this observation was made for.
    pub gesture: Option<crate::files::Binding>,
    /// The tab's change count when it was observed.
    pub generation: u64,
}

/// Whether Mira is kept out of a tab: the operator typed there last and the focus is in a
/// field for a secret.
/// The element that has the focus, as deep as the page's own script can follow it.
const FOCUSED: &str = "(()=>{let d=document,e=null;for(let i=0;i<16;i++){e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(e&&(e.tagName==='IFRAME'||e.tagName==='FRAME')){try{if(e.contentDocument){d=e.contentDocument;continue}}catch(_){}}break}return e})()";

/// Whether a field for a secret has the focus in a tab or still holds what was entered.
/// A closed shadow root and a frame of another site show neither their focus nor their
/// fields once the focus has left them, so focus seen there closes the document to Mira
/// until the tab loads another one. Focus in a frame of another site is remembered by
/// [`WATCH`], also when it came and went between two looks. A document where a secret was entered stays closed
/// while any of its fields for text holds a value.
fn secret<W: Workspace + ?Sized>(tabs: &mut W, tab: &Tab) -> io::Result<bool> {
    let frame = frame(tabs, &tab.session)?;
    let document = frame["loaderId"].as_str().unwrap_or_default();
    let sealed = tabs
        .sealed(&tab.session)
        .filter(|(sealed, _)| sealed == document);
    if sealed.as_ref().is_some_and(|(_, opaque)| *opaque) {
        return Ok(true);
    }
    let world = tabs.call(
        Some(&tab.session),
        "Page.createIsolatedWorld",
        json!({"frameId":frame["id"],"worldName":"mira-input"}),
    )?;
    let context = &world["executionContextId"];
    let mut look = |held: bool| {
        tabs.call(
            Some(&tab.session),
            "Runtime.evaluate",
            json!({"expression":format!("{SECRET}({held})"),"returnByValue":true,"contextId":context}),
        )
    };
    if sealed.is_some() && look(true)?["result"]["value"] != false {
        return Ok(true);
    }
    let found = look(false)?;
    if found["result"]["value"] == "filled" {
        tabs.seal(&tab.session, document, false);
        return Ok(true);
    }
    if found["result"]["value"] == false {
        let focused = tabs.call(
            Some(&tab.session),
            "Runtime.evaluate",
            json!({"expression":FOCUSED,"contextId":context}),
        )?;
        let Some(object) = focused["result"]["objectId"].as_str() else {
            return Ok(false);
        };
        let node = tabs.call(
            Some(&tab.session),
            "DOM.describeNode",
            json!({"objectId":object,"depth":0}),
        )?;
        if !node["node"]["shadowRoots"]
            .as_array()
            .is_some_and(|roots| roots.iter().any(|r| r["shadowRootType"] == "closed"))
        {
            return Ok(false);
        }
        tabs.seal(&tab.session, document, true);
    } else if found["result"]["value"] == "opaque" {
        tabs.seal(&tab.session, document, true);
    }
    Ok(true)
}

pub fn shielded<W: Workspace + ?Sized>(tabs: &mut W, tab: &Tab) -> bool {
    // A page that waits in a dialog cannot say where its focus is. It stays closed to
    // Mira while the operator typed there last.
    let human = tabs.human(&tab.session);
    if !human {
        // Focus that went into a frame of another site before the operator typed here
        // was Mira's own.
        if let Ok(frame) = frame(tabs, &tab.session)
            && let Ok(world) = tabs.call(
                Some(&tab.session),
                "Page.createIsolatedWorld",
                json!({"frameId":frame["id"],"worldName":"mira-input"}),
            )
        {
            let _ = tabs.call(
                Some(&tab.session),
                "Runtime.evaluate",
                json!({"expression":"globalThis.miraForeign=false","contextId":world["executionContextId"]}),
            );
        }
    }
    let on = human
        && (tabs.dialog(&tab.session).is_some()
            // A page that cannot say where its focus is keeps Mira out.
            || secret(tabs, tab).unwrap_or(true));
    tabs.shield(&tab.session, on);
    on
}

/// What the model is told when an action met a page other than the one it observed.
fn stale() -> Value {
    json!({"effect":"stale"})
}
fn property<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node["properties"]
        .as_array()?
        .iter()
        .find(|p| p["name"] == name)
        .and_then(|p| p["value"].get("value"))
}
fn read_field<W: Workspace + ?Sized>(
    tabs: &mut W,
    tab: &Tab,
    node: &Value,
    id: u64,
) -> io::Result<(&'static str, bool)> {
    let entry = tabs.call(
        Some(&tab.session),
        "DOM.describeNode",
        json!({"backendNodeId":id,"depth":0}),
    )?;
    let input = &entry["node"];
    let mut secret = false;
    if input["localName"] == "input" {
        let kind = input["attributes"]
            .as_array()
            .and_then(|a| {
                a.as_chunks::<2>()
                    .0
                    .iter()
                    .find(|p| p[0] == "type")
                    .and_then(|p| p[1].as_str())
            })
            .unwrap_or("text")
            .to_ascii_lowercase();
        match kind.as_str() {
            "file" => return Ok(("upload", false)),
            "password" => secret = true,
            "" | "text" | "url" | "search" | "tel" | "email" => (),
            _ => return Ok(("", false)),
        }
    }
    let editable = property(node, "editable")
        .is_some_and(|v| v == true || v.as_str().is_some_and(|s| !s.is_empty()))
        && !["readonly", "disabled"]
            .iter()
            .any(|n| property(node, n).is_some_and(|v| v == true));
    Ok(if editable {
        ("type", !secret)
    } else {
        ("", false)
    })
}

#[derive(Default)]
struct Outline {
    text: String,
    refs: Vec<Value>,
    handles: HashMap<String, Handle>,
}
impl Outline {
    fn read<W: Workspace + ?Sized>(
        tabs: &mut W,
        tab: &Tab,
        doc: &Document,
        operator: bool,
    ) -> io::Result<Self> {
        let tree = tabs.call(
            Some(&tab.session),
            "Accessibility.getFullAXTree",
            json!({"frameId":doc.id,"depth":18}),
        )?;
        let mut outline = Self::default();
        let mut units = 0;
        let mut fields = 0;
        for node in tree["nodes"].as_array().ok_or_else(invalid)? {
            if node["ignored"] == true
                || node["frameId"].as_str().is_some_and(|f| f != doc.id)
            {
                continue;
            }
            let role = bounded(node["role"]["value"].as_str().unwrap_or(""), 64);
            let label = bounded(node["name"]["value"].as_str().unwrap_or(""), 384);
            let href = property(node, "url").and_then(Value::as_str).unwrap_or("");
            let backend = node["backendDOMNodeId"].as_u64();
            let mut field = ("", false);
            if let Some(id) = backend
                && fields < 200
                && matches!(role, "textbox" | "searchbox" | "button")
            {
                fields += 1;
                field = read_field(tabs, tab, node, id).unwrap_or(("", false));
            }
            if !label.is_empty() || !href.is_empty() {
                let text = if field.1 {
                    bounded(node["value"]["value"].as_str().unwrap_or(""), 256)
                } else {
                    ""
                };
                let line = [role, label, text, bounded(href, 2048)]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                units += line.encode_utf16().count() + 1;
                if units > 32000 {
                    break;
                }
                if !outline.text.is_empty() {
                    outline.text.push('\n');
                }
                outline.text.push_str(&line);
            }
            let Some(id) = backend else {
                continue;
            };
            if !tabs.control()
                || outline.refs.len() >= 200
                || property(node, "disabled").is_some_and(|v| v == true)
            {
                continue;
            }
            let action = match field.0 {
                "upload" if operator && tabs.uploads() => "upload",
                "upload" => continue,
                "type" => "type",
                _ if matches!(
                    role,
                    "button"
                        | "link"
                        | "checkbox"
                        | "radio"
                        | "tab"
                        | "menuitem"
                        | "switch"
                ) =>
                {
                    "click"
                }
                _ => continue,
            };
            let reference = format!("p1:{}", outline.refs.len() + 1);
            outline.refs.push(json!({"ref":reference,"role":role,"label":bounded(label,256),"actions":[action]}));
            outline.handles.insert(
                reference,
                Handle {
                    node: id,
                    action,
                    link: role == "link",
                    href: (role == "link" && !href.is_empty() && href.len() <= 8192)
                        .then(|| href.to_owned()),
                },
            );
        }
        Ok(outline)
    }
}

pub fn observe<W: Workspace + ?Sized>(
    tabs: &mut W,
    operator: bool,
) -> io::Result<(Value, Option<Observation>)> {
    for attempt in 0..2 {
        let tab = tabs.tab_for(operator)?;
        let generation = tabs.generation(&tab.session);
        let doc = document(tabs, &tab.session)?;
        // A page that waits in a dialog answers nothing else, its outline included.
        let dialog = tabs.dialog_text(&tab.session);
        let hidden = !operator && shielded(tabs, &tab);
        let mut outline = match &dialog {
            Some(dialog) => Outline {
                text: format!(
                    "The page shows a {} dialog and waits for an answer: {}\nPress Return to accept it or Escape to dismiss it.",
                    dialog.0, dialog.1
                ),
                ..Default::default()
            },
            None => doc.as_ref().and_then(|d|Outline::read(tabs,&tab,d,operator).ok()).unwrap_or_else(||Outline{
                text:"Use the Chromium screenshot for native input. Website element refs are unavailable.".into(),..Default::default()
            }),
        };
        if !hidden
            && dialog.is_none()
            && let Some(list) = focused_choices(tabs, &tab.session)
            && outline.text.encode_utf16().count() + list.encode_utf16().count() < 48000
        {
            if !outline.text.is_empty() {
                outline.text.push('\n');
            }
            outline.text.push_str(&list);
        }
        let mut frame = if hidden {
            blank()
        } else {
            tabs.snapshot(&tab.session)?
        };
        // The secret may have been reached while the picture was taken.
        let hidden = hidden || (!operator && shielded(tabs, &tab));
        if hidden {
            frame = blank();
            outline = Outline {
                text: "The operator is entering a password or a code in this tab. It is hidden until they have finished. Work in another tab, or wait and observe again.".into(),
                ..Default::default()
            };
        }
        let strip = tabs.listing(operator)?;
        let active = tabs.held(operator)?;
        let end = document(tabs, &active.session)?;
        let item = strip["items"]
            .as_array()
            .and_then(|l| l.iter().find(|p| p["id"] == json!(active.id)))
            .ok_or_else(invalid)?;
        // A page that waits in a dialog stays as it is until the dialog is answered.
        let stable = !hidden
            && tab.id == active.id
            && (dialog.is_some()
                || (doc == end
                    && item["url"].as_str() == doc.as_ref().map(|d| d.url.as_str())));
        if !stable && attempt == 0 {
            continue;
        }
        if !stable && !hidden {
            outline.text =
                "The page is navigating. Observe again before using input.".into();
            outline.refs.clear();
        }
        let id = Uuid::new_v4();
        let width = frame["width"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(invalid)?;
        let height = frame["height"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(invalid)?;
        let state = stable.then(|| Observation {
            id,
            tab: tab.id,
            document: doc,
            until: Instant::now() + Duration::from_secs(if operator { 60 } else { 10 }),
            operator,
            width,
            height,
            handles: outline.handles,
            gesture: None,
            generation,
        });
        let image = json!({"type":"image","mediaType":frame["mediaType"].take(),"data":frame["data"].take()});
        let mut page = json!({"observationId":id,"url":item["url"],"title":item["title"],"outline":outline.text,"complete":false,"refs":outline.refs,"width":width,"height":height,"tabs":strip,"content":{"content":[image]}});
        // The operator's own observations leave them for the model.
        if !operator && !hidden {
            // A page can write what its operator typed to the console. None of what it
            // reported since they typed is kept for the model.
            let typed = tabs.human(&tab.session);
            let problems = tabs.problems(&tab.session);
            if !typed && problems.as_array().is_some_and(|list| !list.is_empty()) {
                page["diagnostics"] = problems;
            }
        }
        return Ok((page, state));
    }
    Err(invalid())
}
impl Observation {
    /// Does what Mira asked of the page she observed. `held` is the tab in which the
    /// operator has a file choice under way.
    pub fn act<W: Workspace + ?Sized>(
        self,
        tabs: &mut W,
        action: Value,
        held: Option<Uuid>,
    ) -> io::Result<Value> {
        let result = self.perform(tabs, action, held);
        tabs.released();
        result
    }
    fn perform<W: Workspace + ?Sized>(
        self,
        tabs: &mut W,
        mut action: Value,
        held: Option<Uuid>,
    ) -> io::Result<Value> {
        let input = action.as_object_mut().ok_or_else(invalid)?;
        if !tabs.control() {
            return Err(invalid());
        }
        // The operator may use the browser too, so the page may no longer be the one that
        // was observed. That is told, and the model observes again.
        if input.remove("observationId") != Some(json!(self.id))
            || Instant::now() >= self.until
        {
            return Ok(stale());
        }
        let tab = tabs.tab_for(self.operator)?;
        // A file the operator chose is theirs: nothing of Mira's reaches its tab meanwhile.
        if tab.id != self.tab
            || held == Some(tab.id)
            || document(tabs, &tab.session)? != self.document
            || Instant::now() >= self.until
            || tabs.generation(&tab.session) != self.generation
            || (!self.operator && shielded(tabs, &tab))
        {
            return Ok(stale());
        }
        if !tabs.taken(&tab.session, self.generation) {
            return Ok(stale());
        }
        if let Some(reference) = action.get("ref") {
            let handle = self
                .handles
                .get(reference.as_str().ok_or_else(invalid)?)
                .ok_or_else(invalid)?;
            if action["action"] != handle.action
                || !matches!(handle.action, "click" | "type")
            {
                return Err(invalid());
            }
            let object = action.as_object_mut().ok_or_else(invalid)?;
            object.remove("ref");
            let valid = match handle.action {
                "click" => object.len() == 1,
                "type" => {
                    object.len() == 3
                        && object.get("replace").is_some_and(Value::is_boolean)
                        && object.get("text").and_then(Value::as_str).is_some_and(|s| {
                            s.encode_utf16().count() <= 4000 && !s.contains('\0')
                        })
                }
                _ => false,
            };
            if !valid {
                return Err(invalid());
            }
            let doc = self.document.ok_or_else(invalid)?;
            let world = tabs.call(
                Some(&tab.session),
                "Page.createIsolatedWorld",
                json!({"frameId":doc.id,"worldName":"mira-input"}),
            )?;
            let target=tabs.call(Some(&tab.session), "DOM.resolveNode",json!({"backendNodeId":handle.node,"executionContextId":world["executionContextId"]}))?;
            let id = target["object"]["objectId"].as_str().ok_or_else(invalid)?;
            // Shows the model's pointer on the element it acts on.
            if let Ok(model) = tabs.call(
                Some(&tab.session),
                "DOM.getBoxModel",
                json!({"backendNodeId":handle.node}),
            ) && let Some(quad) = model["model"]["content"].as_array()
                && let [Some(a), Some(b), Some(c), Some(d)] =
                    [0, 1, 4, 5].map(|i| quad.get(i).and_then(Value::as_f64))
            {
                tabs.pointed(&tab.session, (a + c) / 2.0, (b + d) / 2.0);
            }
            let result=tabs.call(Some(&tab.session), "Runtime.callFunctionOn",json!({"objectId":id,"userGesture":true,"returnByValue":true,"arguments":[{"value":action}],"functionDeclaration":crate::renderer::INPUT}));
            let _ = tabs.call(
                Some(&tab.session),
                "Runtime.releaseObject",
                json!({"objectId":id}),
            );
            match result {
                // The action opened a dialog, and the page answers after it.
                Err(error) if waits(&error) => (),
                result => {
                    if result?["result"]["value"] != true {
                        return Err(invalid());
                    }
                }
            }
        } else {
            match gesture(tabs, &tab.session, action, self.width, self.height) {
                // The input opened a dialog, and the page takes the rest after it.
                Err(error) if waits(&error) => (),
                result => result?,
            }
        }
        Ok(json!({"effect":"unverified"}))
    }
}
