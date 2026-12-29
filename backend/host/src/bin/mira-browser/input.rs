//! Pointer, keyboard and text input, sent to the selected tab as Chromium input events.
//!
//! The operator's events arrive over the input stream; the model's come with a fresh
//! observation. Both end as the same few `Input.*` calls.
use super::{
    pipe::TIMEOUT,
    stream::{Choice, Context, Hub, Interaction, Menu, Page},
};
use homelab_browser::page::ALT;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};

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
// The combined Linux build enables serde_json's arbitrary_precision. Internally
// tagged enums buffer decimals as JSON numbers that f64 cannot read directly.
fn decimal(value: Number) -> io::Result<f64> {
    value.as_f64().filter(|v| v.is_finite()).ok_or_else(invalid)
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
        x: Number,
        y: Number,
        button: u8,
        buttons: u8,
        count: u8,
        modifiers: u8,
    },
    Wheel {
        x: Number,
        y: Number,
        delta_x: Number,
        delta_y: Number,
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
        x: Number,
        y: Number,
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
    fn point(page: &Page, x: Number, y: Number) -> io::Result<(f64, f64)> {
        let (x, y) = (decimal(x)?, decimal(y)?);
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
        let object = homelab_browser::page::closed_select(
            &mut self.hub.cdp().as_ref(),
            &page.session,
            x,
            y,
        )?;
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
            "expression":"(()=>{const s={};const seen=e=>{s.event=e};addEventListener('contextmenu',seen,{capture:true,once:true});s.off=()=>removeEventListener('contextmenu',seen,{capture:true});return s})()"}))?;
        let object = watch["result"]["objectId"].as_str().ok_or_else(invalid)?;
        // What the click lands on is read before the page answers the click.
        let at = homelab_browser::page::target_at(
            &mut self.hub.cdp().as_ref(),
            &page.session,
            x,
            y,
        );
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
            "functionDeclaration":"function(){this.off();return !!this.event&&this.event.defaultPrevented}"}));
        self.hub.cdp().post(
            Some(&page.session),
            "Runtime.releaseObject",
            json!({"objectId":object}),
        );
        pressed?;
        released?;
        if seen?["result"]["value"] != true {
            self.hub.context(
                page,
                Context {
                    id,
                    link: at.link,
                    image: at.image,
                },
            );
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
            page,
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
        // A hover changes nothing Mira saw. A move with a button down drags.
        let input = match event {
            Event::Pointer {
                phase: Phase::Move,
                buttons: 0,
                ..
            } => Interaction::Hover,
            Event::Pointer { .. } | Event::Key { .. } | Event::Text { .. } => {
                Interaction::Press
            }
            _ => Interaction::Change,
        };
        let Some(page) = self.hub.input_page(input)? else {
            return Ok(());
        };
        if self.held.as_ref().is_some_and(|held| held.0 != page) {
            self.release();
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
                if let Some(index) = index
                    && menu
                        .options
                        .get(index as usize)
                        .is_some_and(|o| !o.disabled)
                {
                    let _ = self.hub.cdp().call(Some(&menu.session), "Runtime.callFunctionOn", json!({"objectId":menu.object,"userGesture":true,"returnByValue":true,"arguments":[{"value":index}],
                        "functionDeclaration":"function(i){const o=this.options[i];if(!this.isConnected||this.matches(':disabled')||!o||o.matches(':disabled'))return false;this.focus();if(this.selectedIndex!==i){this.selectedIndex=i;this.dispatchEvent(new Event('input',{bubbles:true}));this.dispatchEvent(new Event('change',{bubbles:true}))}return true}"}), TIMEOUT);
                }
                self.hub.release_menu(menu);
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
                            self.hub.open_menu(&page, menu);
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
                if modifiers > 15 {
                    return Err(invalid());
                }
                let (delta_x, delta_y) = (decimal(delta_x)?, decimal(delta_y)?);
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
                    self.hub.open_menu(&page, menu);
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
