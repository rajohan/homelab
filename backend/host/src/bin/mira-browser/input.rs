//! Pointer, keyboard and text input, sent to the selected tab as Chromium input events.
//!
//! The operator's events arrive over the input stream; the model's come with a fresh
//! observation. Both end as the same few `Input.*` calls.
use super::{
    pipe::Browser,
    stream::{Choice, Context, Hub, Menu, Page},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
const ALT: u8 = 1;
const CTRL: u8 = 2;
const META: u8 = 4;
const SHIFT: u8 = 8;

fn invalid() -> io::Error {
    io::Error::other("Invalid browser input.")
}

/// The cursors a page may ask for that a viewer shows as they are.
const CURSORS: [&str; 22] = [
    "default",
    "pointer",
    "text",
    "vertical-text",
    "move",
    "grab",
    "grabbing",
    "crosshair",
    "wait",
    "progress",
    "help",
    "not-allowed",
    "no-drop",
    "copy",
    "zoom-in",
    "zoom-out",
    "col-resize",
    "row-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
];

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Move,
    Down,
    Up,
}
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Event {
    /// A position is a fraction of the picture, so a scaled view needs no page size.
    Pointer {
        phase: Phase,
        x: f64,
        y: f64,
        button: u8,
        buttons: u8,
        count: u8,
        modifiers: u8,
    },
    Wheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        modifiers: u8,
    },
    Key {
        down: bool,
        key: String,
        code: String,
        key_code: u16,
        text: Option<String>,
        modifiers: u8,
        repeat: bool,
        location: u8,
    },
    Text {
        text: String,
    },
    Dialog {
        id: u64,
        accept: bool,
        text: Option<String>,
    },
    Menu {
        id: u64,
        index: Option<u32>,
    },
    /// A secondary click whose page actions the viewer draws, unless the page handles it.
    Context {
        id: u64,
        x: f64,
        y: f64,
    },
}

fn button(number: u8) -> io::Result<&'static str> {
    Ok(match number {
        0 => "left",
        1 => "middle",
        2 => "right",
        3 => "back",
        4 => "forward",
        _ => return Err(invalid()),
    })
}

/// One operator's input connection. Whatever it still holds is released when it ends.
pub(super) struct Operator {
    hub: Arc<Hub>,
    held: Option<(Page, &'static str, f64, f64)>,
    /// The keys that are down in a page, each with what lets it go.
    keys: Vec<(String, String, Value)>,
    probed: Option<Instant>,
}
impl Operator {
    pub(super) fn new(hub: Arc<Hub>) -> Self {
        Self {
            hub,
            held: None,
            keys: Vec::new(),
            probed: None,
        }
    }
    fn point(page: &Page, x: f64, y: f64) -> io::Result<(f64, f64)> {
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return Err(invalid());
        }
        Ok((
            (x * f64::from(page.width)).min(f64::from(page.width) - 1.0),
            (y * f64::from(page.height)).min(f64::from(page.height) - 1.0),
        ))
    }
    fn call(&self, page: &Page, method: &str, params: Value) -> io::Result<Value> {
        self.hub
            .cdp()
            .call(Some(&page.session), method, params, TIMEOUT)
    }
    /// A closed `<select>` opens a list Chromium draws outside the page, which the picture
    /// cannot show. The viewer draws the choices instead.
    fn select(&self, page: &Page, x: f64, y: f64) -> Option<Menu> {
        let object = closed_select(self.hub.cdp(), &page.session, x, y)?;
        self.choices(page, object, x, y)
    }
    /// The same list for the `<select>` that has the keyboard, opened below it.
    fn focused_select(&self, page: &Page) -> Option<Menu> {
        let found = self.call(page, "Runtime.evaluate", json!({
            "expression":"(()=>{let e=document.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;return e&&e.tagName==='SELECT'&&!e.multiple&&e.size<=1&&!e.disabled?e:null})()"})).ok()?;
        let object = found["result"]["objectId"].as_str()?.to_owned();
        let placed = self.call(page, "Runtime.callFunctionOn", json!({"objectId":object,"returnByValue":true,
            "functionDeclaration":"function(){const r=this.getBoundingClientRect();return{x:r.left,y:r.bottom}}"})).ok();
        let at = placed.as_ref().map(|p| &p["result"]["value"]);
        let x = at.and_then(|a| a["x"].as_f64()).unwrap_or(0.0);
        let y = at.and_then(|a| a["y"].as_f64()).unwrap_or(0.0);
        self.choices(
            page,
            object,
            x.clamp(0.0, f64::from(page.width)),
            y.clamp(0.0, f64::from(page.height)),
        )
    }
    fn choices(&self, page: &Page, object: String, x: f64, y: f64) -> Option<Menu> {
        let listed = self.call(page, "Runtime.callFunctionOn", json!({"objectId":object,"returnByValue":true,
            "functionDeclaration":"function(){return{selected:this.selectedIndex,options:Array.from(this.options).slice(0,500).map(o=>{const g=o.parentElement&&o.parentElement.tagName==='OPTGROUP'?o.parentElement:null;return{label:String(o.label||o.text||'').slice(0,200),disabled:o.disabled||!!(g&&g.disabled),group:g?String(g.label||'').slice(0,200):null}})}}"})).ok();
        let options = listed.as_ref().and_then(|l| {
            l["result"]["value"]["options"].as_array().map(|list| {
                list.iter()
                    .map(|o| Choice {
                        label: o["label"].as_str().unwrap_or("").to_owned(),
                        disabled: o["disabled"] == true,
                        group: o["group"].as_str().map(str::to_owned),
                    })
                    .collect::<Vec<_>>()
            })
        });
        let Some(options) = options.filter(|o| !o.is_empty()) else {
            self.hub.cdp().post(
                Some(&page.session),
                "Runtime.releaseObject",
                json!({"objectId":object}),
            );
            return None;
        };
        Some(Menu {
            id: 0,
            session: page.session.clone(),
            object,
            x: x / f64::from(page.width),
            y: y / f64::from(page.height),
            selected: listed?["result"]["value"]["selected"]
                .as_i64()
                .unwrap_or(-1),
            options,
        })
    }
    /// Gives the page its secondary click. A page that shows a menu of its own prevents the
    /// browser's, and then the viewer draws none either.
    fn context(&self, page: &Page, id: u64, x: f64, y: f64) -> io::Result<()> {
        // The event stays in the document it happens in, so it is watched in the frame
        // under the pointer. A frame of another site's process is not reachable from here,
        // and then the page's own document stands in.
        let under = self
            .call(
                page,
                "DOM.getNodeForLocation",
                json!({"x":x as i64,"y":y as i64,"includeUserAgentShadowDOM":false}),
            )
            .ok()
            .and_then(|at| at["frameId"].as_str().map(str::to_owned));
        let inner = under.and_then(|frame| {
            self.call(
                page,
                "Page.createIsolatedWorld",
                json!({"frameId":frame,"worldName":"mira-context"}),
            )
            .ok()
        });
        let world = match inner {
            Some(world) => world,
            None => {
                let frame = self.call(page, "Page.getFrameTree", json!({}))?;
                self.call(
                    page,
                    "Page.createIsolatedWorld",
                    json!({"frameId":frame["frameTree"]["frame"]["id"],"worldName":"mira-context"}),
                )?
            }
        };
        let watch = self.call(page, "Runtime.evaluate", json!({"contextId":world["executionContextId"],
            "expression":"(()=>{const s={};const seen=e=>{s.event=e;const a=e.composedPath().find(n=>n instanceof Element&&n.matches('a[href],area[href]'));s.link=a?a.href:null;const i=e.composedPath().find(n=>n instanceof HTMLImageElement&&n.currentSrc);s.image=i?i.currentSrc:null};addEventListener('contextmenu',seen,{capture:true,once:true});s.off=()=>removeEventListener('contextmenu',seen,{capture:true});return s})()"}))?;
        let object = watch["result"]["objectId"].as_str().ok_or_else(invalid)?;
        let click = |kind: &str, buttons: u8| {
            self.call(
                page,
                "Input.dispatchMouseEvent",
                json!({"type":kind,"x":x,"y":y,"button":"right","buttons":buttons,"clickCount":1}),
            )
        };
        let pressed = click("mousePressed", 2);
        let released = click("mouseReleased", 0);
        let seen = self.call(page, "Runtime.callFunctionOn", json!({"objectId":object,"returnByValue":true,
            "functionDeclaration":"function(){this.off();return {prevented:!!this.event&&this.event.defaultPrevented,link:typeof this.link==='string'?this.link:null,image:typeof this.image==='string'?this.image:null}}"}));
        self.hub.cdp().post(
            Some(&page.session),
            "Runtime.releaseObject",
            json!({"objectId":object}),
        );
        pressed?;
        released?;
        let seen = seen?;
        let seen = &seen["result"]["value"];
        if seen["prevented"] != true {
            // The page chooses these words, so only a web address is passed on.
            let address = |name: &str| {
                seen[name]
                    .as_str()
                    .filter(|l| {
                        l.len() <= 2048
                            && (l.starts_with("https://") || l.starts_with("http://"))
                    })
                    .map(str::to_owned)
            };
            self.hub.context(Context {
                id,
                link: address("link"),
                image: address("image"),
            });
        }
        Ok(())
    }
    fn cursor(&mut self, page: &Page, x: f64, y: f64) {
        if self
            .probed
            .is_some_and(|at| at.elapsed() < Duration::from_millis(100))
        {
            return;
        }
        self.probed = Some(Instant::now());
        let expression = format!(
            "(()=>{{const e=document.elementFromPoint({},{});return e?getComputedStyle(e).cursor:''}})()",
            x as i64, y as i64
        );
        let Ok(found) = self.call(
            page,
            "Runtime.evaluate",
            json!({"expression":expression,"returnByValue":true}),
        ) else {
            return;
        };
        // The page chooses this word, so only a known one is passed on.
        let name = found["result"]["value"].as_str().unwrap_or("");
        self.hub.cursor(
            CURSORS
                .iter()
                .find(|known| **known == name)
                .copied()
                .unwrap_or("default"),
        );
    }
    /// Lets go of every key that is down, so no page keeps one held after its operator left.
    fn lift(&mut self) {
        for (session, _, params) in self.keys.drain(..) {
            self.hub
                .cdp()
                .post(Some(&session), "Input.dispatchKeyEvent", params);
        }
    }
    fn release(&mut self) {
        self.lift();
        if let Some((page, name, x, y)) = self.held.take() {
            self.hub.cdp().post(
                Some(&page.session),
                "Input.dispatchMouseEvent",
                json!({"type":"mouseReleased","x":x,"y":y,"button":name,"buttons":0,"clickCount":1}),
            );
        }
    }
    pub(super) fn handle(&mut self, message: &[u8]) -> io::Result<()> {
        let event: Event = serde_json::from_slice(message).map_err(|_| invalid())?;
        let Some(page) = self.hub.selected() else {
            return Ok(());
        };
        if self.held.as_ref().is_some_and(|held| held.0 != page) {
            self.release();
        }
        self.hub.after_action(&page.session);
        // A pointer that only moves changes nothing Mira saw. Anything else may, also a
        // move with a button down, which drags.
        if !matches!(
            event,
            Event::Pointer {
                phase: Phase::Move,
                buttons: 0,
                ..
            }
        ) {
            self.hub.touched(
                &page.session,
                matches!(
                    event,
                    Event::Pointer { .. } | Event::Key { .. } | Event::Text { .. }
                ),
            );
        }
        if self.keys.iter().any(|held| held.0 != page.session) {
            self.lift();
        }
        // The view just moved to another tab for Mira. What was typed at the old picture
        // is not given to the new page.
        if matches!(event, Event::Key { down: true, .. } | Event::Text { .. })
            && self.hub.moved()
        {
            return Ok(());
        }
        let dialog = self.hub.dialog();
        match event {
            Event::Dialog { id, accept, text } => {
                // An answer to a dialog that is no longer the one on show is dropped.
                let Some(dialog) = dialog.filter(|shown| shown.id == id) else {
                    return Ok(());
                };
                let mut params = json!({"accept":accept});
                if let Some(text) = text {
                    if text.encode_utf16().count() > 2000 {
                        return Err(invalid());
                    }
                    params["promptText"] = json!(text);
                }
                self.hub.cdp().post(
                    Some(&dialog.session),
                    "Page.handleJavaScriptDialog",
                    params,
                );
            }
            // A page that waits in a dialog takes no other input.
            _ if dialog.is_some() => (),
            Event::Menu { id, index } => {
                let Some(menu) = self.hub.take_menu(id) else {
                    return Ok(());
                };
                if let Some(index) = index {
                    let _ = self.hub.cdp().call(Some(&menu.session), "Runtime.callFunctionOn", json!({"objectId":menu.object,"userGesture":true,"returnByValue":true,"arguments":[{"value":index}],
                        "functionDeclaration":"function(i){const o=this.options[i];if(!o||o.disabled)return false;this.focus();if(this.selectedIndex!==i){this.selectedIndex=i;this.dispatchEvent(new Event('input',{bubbles:true}));this.dispatchEvent(new Event('change',{bubbles:true}))}return true}"}), TIMEOUT);
                }
                self.hub.cdp().post(
                    Some(&menu.session),
                    "Runtime.releaseObject",
                    json!({"objectId":menu.object}),
                );
            }
            Event::Context { id, x, y } => {
                let (x, y) = Self::point(&page, x, y)?;
                if id > 1 << 53 {
                    return Err(invalid());
                }
                self.release();
                // A page that opens a dialog or leaves gives no answer, and then no menu.
                let _ = self.context(&page, id, x, y);
            }
            Event::Pointer {
                phase,
                x,
                y,
                button: number,
                buttons,
                count,
                modifiers,
            } => {
                let (x, y) = Self::point(&page, x, y)?;
                let name = button(number)?;
                if buttons > 31 || modifiers > 15 || count > 3 {
                    return Err(invalid());
                }
                let kind = match phase {
                    Phase::Move => {
                        if buttons == 0 {
                            self.cursor(&page, x, y);
                        }
                        "mouseMoved"
                    }
                    Phase::Down => {
                        if number == 0
                            && let Some(menu) = self.select(&page, x, y)
                        {
                            self.hub.open_menu(menu);
                            return Ok(());
                        }
                        self.held = Some((page.clone(), name, x, y));
                        "mousePressed"
                    }
                    Phase::Up => {
                        if self.held.take().is_none() {
                            // Its press opened a list or belonged to another tab.
                            return Ok(());
                        }
                        "mouseReleased"
                    }
                };
                if let Some(held) = self.held.as_mut() {
                    (held.2, held.3) = (x, y);
                }
                let pressed = !matches!(phase, Phase::Move);
                self.hub.cdp().post(
                    Some(&page.session),
                    "Input.dispatchMouseEvent",
                    json!({"type":kind,"x":x,"y":y,"modifiers":modifiers,"buttons":buttons,
                        "button":if pressed {name} else {"none"},"clickCount":if pressed {count.max(1)} else {0}}),
                );
            }
            Event::Wheel {
                x,
                y,
                delta_x,
                delta_y,
                modifiers,
            } => {
                let (x, y) = Self::point(&page, x, y)?;
                if modifiers > 15 || !delta_x.is_finite() || !delta_y.is_finite() {
                    return Err(invalid());
                }
                self.hub.cdp().post(
                    Some(&page.session),
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseWheel","x":x,"y":y,"modifiers":modifiers,
                        "deltaX":delta_x.clamp(-4000.0,4000.0),"deltaY":delta_y.clamp(-4000.0,4000.0)}),
                );
            }
            Event::Key {
                down,
                key,
                code,
                key_code,
                text,
                modifiers,
                repeat,
                location,
            } => {
                if key.len() > 32
                    || code.len() > 32
                    || modifiers > 15
                    || location > 3
                    || text
                        .as_ref()
                        .is_some_and(|t| t.is_empty() || t.encode_utf16().count() > 4)
                {
                    return Err(invalid());
                }
                // The keys that open a closed list. Chromium would draw it outside the picture.
                let opens = down
                    && !repeat
                    && match key.as_str() {
                        " " | "F4" => modifiers == 0,
                        "ArrowDown" | "ArrowUp" => modifiers == ALT,
                        _ => false,
                    };
                if opens && let Some(menu) = self.focused_select(&page) {
                    self.hub.open_menu(menu);
                    return Ok(());
                }
                let text = text.filter(|_| down);
                let mut params = json!({"type":if !down {"keyUp"} else if text.is_some() {"keyDown"} else {"rawKeyDown"},
                    "key":key,"code":code,"windowsVirtualKeyCode":key_code,"nativeVirtualKeyCode":key_code,
                    "modifiers":modifiers,"autoRepeat":repeat,"location":location,"isKeypad":location==3});
                if let Some(text) = text {
                    params["text"] = json!(text);
                    params["unmodifiedText"] = json!(text);
                }
                self.keys.retain(|held| held.1 != code);
                if down && self.keys.len() < 16 {
                    self.keys.push((
                        page.session.clone(),
                        code.clone(),
                        json!({"type":"keyUp","key":key,"code":code,"windowsVirtualKeyCode":key_code,
                            "nativeVirtualKeyCode":key_code,"modifiers":0,"location":location,"isKeypad":location==3}),
                    ));
                }
                self.hub.cdp().post(
                    Some(&page.session),
                    "Input.dispatchKeyEvent",
                    params,
                );
            }
            Event::Text { text } => {
                if text.is_empty()
                    || text.contains('\0')
                    || text.encode_utf16().count() > 8192
                {
                    return Err(invalid());
                }
                self.hub.cdp().post(
                    Some(&page.session),
                    "Input.insertText",
                    json!({"text":text}),
                );
            }
        }
        Ok(())
    }
}
impl Drop for Operator {
    fn drop(&mut self) {
        self.release();
    }
}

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
fn closed_select(
    cdp: &super::pipe::Cdp,
    session: &str,
    x: f64,
    y: f64,
) -> Option<String> {
    let call = |method: &str, params: Value| {
        cdp.call(Some(session), method, params, TIMEOUT).ok()
    };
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
    cdp.post(
        Some(session),
        "Runtime.releaseObject",
        json!({"objectId":node}),
    );
    found?["result"]["objectId"].as_str().map(str::to_owned)
}

/// The choices of the closed `<select>` that has the keyboard, for the model's outline.
/// Its list would open outside the page, where no picture shows it.
pub(super) fn focused_choices(browser: &mut Browser, session: &str) -> Option<String> {
    let found = browser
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
pub(super) fn gesture(
    browser: &mut Browser,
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
    let hub = browser.hub().clone();
    if let Some(dialog) = hub.dialog_of(session) {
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
        browser.call(
            Some(&dialog.session),
            "Page.handleJavaScriptDialog",
            json!({"accept":accept}),
        )?;
        return Ok(());
    }
    let mouse = |browser: &mut Browser, kind: &str, x: f64, y: f64, extra: Value| {
        let mut params = json!({"type":kind,"x":x,"y":y});
        if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
            params.extend(extra.clone());
        }
        browser.call(Some(session), "Input.dispatchMouseEvent", params)
    };
    match action {
        Action::Move { x, y } => {
            let (x, y) = point(x, y)?;
            hub.agent(session, x, y);
            mouse(browser, "mouseMoved", x, y, json!({}))?;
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
            hub.agent(session, x, y);
            mouse(browser, "mouseMoved", x, y, json!({}))?;
            // A press would open the list outside the page, where neither the picture nor
            // the next observation shows it. The list gets the keyboard instead, and the
            // observation names its choices.
            let list = (matches!(button, Button::Left) && count == 1)
                .then(|| closed_select(hub.cdp(), session, x, y))
                .flatten();
            if let Some(object) = list {
                let focused = hub.cdp().call(
                    Some(session),
                    "Runtime.callFunctionOn",
                    json!({"objectId":object,"functionDeclaration":"function(){this.focus()}"}),
                    TIMEOUT,
                );
                hub.cdp().post(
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
                    browser,
                    "mousePressed",
                    x,
                    y,
                    json!({"button":name,"buttons":held,"clickCount":click}),
                )?;
                mouse(
                    browser,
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
            hub.agent(session, x, y);
            mouse(
                browser,
                "mouseWheel",
                x,
                y,
                json!({"deltaX":delta_x,"deltaY":delta_y}),
            )?;
        }
        Action::Drag { x, y, to_x, to_y } => {
            let (from, to) = (point(x, y)?, point(to_x, to_y)?);
            hub.agent(session, from.0, from.1);
            mouse(browser, "mouseMoved", from.0, from.1, json!({}))?;
            mouse(
                browser,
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
                    hub.agent(session, at.0, at.1);
                    mouse(
                        browser,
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
                browser,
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
            let press = |browser: &mut Browser, kind: &str, params: Value| {
                let mut event = json!({"type":kind});
                if let (Some(event), Some(params)) =
                    (event.as_object_mut(), params.as_object())
                {
                    event.extend(params.clone());
                }
                browser.call(Some(session), "Input.dispatchKeyEvent", event)
            };
            let mut down = 0;
            let result = (|| -> io::Result<()> {
                for (key, code, number, mask) in &held {
                    press(
                        browser,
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
                press(browser, kind, main)?;
                press(
                    browser,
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
                    browser,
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
            browser.call(Some(session), "Input.insertText", json!({"text":text}))?;
        }
    }
    Ok(())
}

pub(super) use homelab_browser::wire::viewer::Clipboard;

/// The text the operator copies out of the page: the selection of its focused document.
/// `inner` says the focus is in a frame of another site, which this document cannot read.
const SELECTION: &str = "(()=>{let d=document;for(let i=0;i<8;i++){const f=d.activeElement;if(!f||(f.tagName!=='IFRAME'&&f.tagName!=='FRAME'))break;let c=null;try{c=f.contentDocument}catch{}if(!c)return{inner:true,focused:d.hasFocus(),text:''};d=c}const e=d.activeElement;const text=e&&(e.tagName==='TEXTAREA'||(e.tagName==='INPUT'&&e.type!=='password'))&&typeof e.selectionStart==='number'?e.value.slice(e.selectionStart,e.selectionEnd):String(d.getSelection()||'');return{inner:false,focused:document.hasFocus(),text}})()";

/// The selection of the document that has the keyboard. A frame of another site runs in a
/// process of its own, so it is asked there: the frames under this page are attached for
/// the question and released again.
fn selection(browser: &mut Browser, session: &str) -> io::Result<String> {
    let read = |browser: &mut Browser, session: &str| -> io::Result<Value> {
        let found = browser.call(
            Some(session),
            "Runtime.evaluate",
            json!({"expression":SELECTION,"returnByValue":true}),
        )?;
        Ok(found["result"]["value"].clone())
    };
    let frames = |browser: &mut Browser, session: &str, known: &mut Vec<String>| {
        let Ok(tree) = browser.call(Some(session), "Page.getFrameTree", json!({})) else {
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
    let top = read(browser, session)?;
    if top["inner"] != true {
        return top["text"].as_str().map(str::to_owned).ok_or_else(invalid);
    }
    let mut known = Vec::new();
    frames(browser, session, &mut known);
    let listed = browser.call(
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
        let Ok(attached) = browser.call(
            None,
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
        ) else {
            continue;
        };
        let Some(inner) = attached["sessionId"].as_str().map(str::to_owned) else {
            continue;
        };
        frames(browser, &inner, &mut known);
        let seen = read(browser, &inner);
        let _ = browser.call(None, "Target.detachFromTarget", json!({"sessionId":inner}));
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
pub(super) fn clipboard(
    browser: &mut Browser,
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
                    browser.call(
                        Some(session),
                        "Input.insertText",
                        json!({"text":text}),
                    )?;
                }
                Ok(String::new())
            }
            Clipboard::Copy {} | Clipboard::Read {} => {
                let text = selection(browser, session)?;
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
