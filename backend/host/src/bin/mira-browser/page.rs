//! Inspect the selected top-level document. Element IDs are valid for one observation.
use super::{
    pipe::Browser,
    tabs::{Tab, Tabs, invalid},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn bounded(s: &str, max: usize) -> &str {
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
pub(super) struct Document {
    pub(super) id: String,
    pub(super) loader: String,
    pub(super) url: String,
}
pub(super) fn document(tabs: &mut Tabs, tab: &Tab) -> io::Result<Option<Document>> {
    let f = match tab.frame(&mut tabs.browser) {
        // A page that waits in a dialog names no document until it is answered.
        Err(error) if super::pipe::waits(&error) => return Ok(None),
        frame => frame?,
    };
    let url = f["url"].as_str().ok_or_else(invalid)?.to_owned()
        + f["urlFragment"].as_str().unwrap_or("");
    let Some(url) = homelab_browser::website(&url, &tabs.scope) else {
        return Ok(None);
    };
    Ok(Some(Document {
        id: f["id"].as_str().ok_or_else(invalid)?.to_owned(),
        loader: f["loaderId"].as_str().ok_or_else(invalid)?.to_owned(),
        url: url.into(),
    }))
}
pub(super) struct Handle {
    pub(super) node: u64,
    pub(super) action: &'static str,
    pub(super) link: bool,
    pub(super) href: Option<String>,
}
pub(super) struct Observation {
    pub(super) id: Uuid,
    pub(super) tab: Uuid,
    pub(super) document: Option<Document>,
    pub(super) until: Instant,
    pub(super) operator: bool,
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) handles: HashMap<String, Handle>,
    pub(super) gesture: Option<super::gestures::Binding>,
    /// The tab's change count when it was observed.
    pub(super) generation: u64,
}

/// Looks for a secret in a tab. Called with `false` it answers `"filled"` when a field for
/// a password or a one-time code holds a value, `true` when such a field has the focus,
/// and `"opaque"` when the focus is where the page cannot be looked into. Called with
/// `true` it answers whether any field for text holds a value: a password that the page
/// reveals, or moves to another field, is still on the page then.
const SECRET: &str = "(h=>{const s=e=>{const a=String(e.getAttribute('autocomplete')||'').toLowerCase();return e.tagName==='INPUT'&&String(e.type).toLowerCase()==='password'||/(^|\\s)(one-time-code|current-password|new-password)(\\s|$)/.test(a)};const t=e=>e.tagName==='TEXTAREA'||/^(|text|search|email|tel|url|number|password)$/.test(String(e.getAttribute('type')||'').toLowerCase());const filled=(r,n)=>{if(n>8)return true;for(const e of r.querySelectorAll('*')){if((e.tagName==='INPUT'||e.tagName==='TEXTAREA')&&(h?t(e):s(e))&&e.value!=='')return true;if(e.shadowRoot&&filled(e.shadowRoot,n+1))return true;if(e.tagName==='IFRAME'||e.tagName==='FRAME'){try{if(e.contentDocument&&filled(e.contentDocument,n+1))return true}catch(_){}}}return false};if(h)return filled(document,0);if(filled(document,0))return 'filled';let d=document;for(let i=0;i<16;i++){let e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(!e)return false;if(e.tagName==='IFRAME'||e.tagName==='FRAME'){try{if(!e.contentDocument)return 'opaque';d=e.contentDocument;continue}catch(_){return 'opaque'}}return s(e)}return 'opaque'})";

/// The element that has the focus, as deep as the page's own script can follow it.
const FOCUSED: &str = "(()=>{let d=document,e=null;for(let i=0;i<16;i++){e=d.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(e&&(e.tagName==='IFRAME'||e.tagName==='FRAME')){try{if(e.contentDocument){d=e.contentDocument;continue}}catch(_){}}break}return e})()";

/// Whether a field for a secret has the focus in a tab or still holds what was entered.
/// A closed shadow root and a frame of another site show neither their focus nor their
/// fields once the focus has left them, so focus seen there closes the document to Mira
/// until the tab loads another one. A document where a secret was entered stays closed
/// while any of its fields for text holds a value.
fn secret(tabs: &mut Tabs, tab: &Tab) -> io::Result<bool> {
    let hub = tabs.browser.hub().clone();
    let frame = tab.frame(&mut tabs.browser)?;
    let document = frame["loaderId"].as_str().unwrap_or_default();
    let sealed = hub
        .sealed(&tab.session)
        .filter(|(sealed, _)| sealed == document);
    if sealed.as_ref().is_some_and(|(_, opaque)| *opaque) {
        return Ok(true);
    }
    let world = tab.call(
        &mut tabs.browser,
        "Page.createIsolatedWorld",
        json!({"frameId":frame["id"],"worldName":"mira-input"}),
    )?;
    let context = &world["executionContextId"];
    let mut look = |held: bool| {
        tab.call(
            &mut tabs.browser,
            "Runtime.evaluate",
            json!({"expression":format!("{SECRET}({held})"),"returnByValue":true,"contextId":context}),
        )
    };
    if sealed.is_some() && look(true)?["result"]["value"] != false {
        return Ok(true);
    }
    let found = look(false)?;
    if found["result"]["value"] == "filled" {
        hub.seal(&tab.session, document, false);
        return Ok(true);
    }
    let mut opaque = found["result"]["value"] == "opaque";
    if found["result"]["value"] == false {
        let focused = tab.call(
            &mut tabs.browser,
            "Runtime.evaluate",
            json!({"expression":FOCUSED,"contextId":context}),
        )?;
        let Some(object) = focused["result"]["objectId"].as_str() else {
            return Ok(false);
        };
        let node = tab.call(
            &mut tabs.browser,
            "DOM.describeNode",
            json!({"objectId":object,"depth":0}),
        )?;
        opaque = node["node"]["shadowRoots"]
            .as_array()
            .is_some_and(|roots| roots.iter().any(|r| r["shadowRootType"] == "closed"));
        if !opaque {
            return Ok(false);
        }
    }
    if opaque {
        hub.seal(&tab.session, document, true);
    }
    Ok(true)
}

/// Whether Mira is kept out of a tab: the operator typed there last, and a field for a
/// secret has the focus or still holds what was entered.
pub(super) fn shielded(tabs: &mut Tabs, tab: &Tab) -> bool {
    let hub = tabs.browser.hub().clone();
    // A page that waits in a dialog cannot say where its focus is. It stays closed to
    // Mira while the operator typed there last.
    let on = hub.human(&tab.session)
        && (hub.dialog_of(&tab.session).is_some()
            // A page that cannot say where its focus is keeps Mira out.
            || secret(tabs, tab).unwrap_or(true));
    hub.shield(&tab.session, on);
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
fn read_field(
    browser: &mut Browser,
    tab: &Tab,
    node: &Value,
    id: u64,
) -> io::Result<(&'static str, bool)> {
    let entry = tab.call(
        browser,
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
    fn read(
        tabs: &mut Tabs,
        tab: &Tab,
        doc: &Document,
        operator: bool,
    ) -> io::Result<Self> {
        let tree = tab.call(
            &mut tabs.browser,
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
                field =
                    read_field(&mut tabs.browser, tab, node, id).unwrap_or(("", false));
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
            if !tabs.control
                || outline.refs.len() >= 200
                || property(node, "disabled").is_some_and(|v| v == true)
            {
                continue;
            }
            let action = match field.0 {
                "upload" if operator && tabs.uploads => "upload",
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

pub(super) fn observe(
    tabs: &mut Tabs,
    operator: bool,
) -> io::Result<(Value, Option<Observation>)> {
    for attempt in 0..2 {
        let tab = tabs.tab_for(operator)?;
        let generation = tabs.browser.hub().generation(&tab.session);
        let doc = document(tabs, &tab)?;
        // A page that waits in a dialog answers nothing else, its outline included.
        let dialog = tabs.browser.hub().dialog_of(&tab.session);
        let hidden = !operator && shielded(tabs, &tab);
        let mut outline = match &dialog {
            Some(dialog) => Outline {
                text: format!(
                    "The page shows a {} dialog and waits for an answer: {}\nPress Return to accept it or Escape to dismiss it.",
                    dialog.kind, dialog.message
                ),
                ..Default::default()
            },
            None => doc.as_ref().and_then(|d|Outline::read(tabs,&tab,d,operator).ok()).unwrap_or_else(||Outline{
                text:"Use the Chromium screenshot for native input. Website element refs are unavailable.".into(),..Default::default()
            }),
        };
        if !hidden
            && dialog.is_none()
            && let Some(list) =
                super::input::focused_choices(&mut tabs.browser, &tab.session)
            && outline.text.encode_utf16().count() + list.encode_utf16().count() < 48000
        {
            if !outline.text.is_empty() {
                outline.text.push('\n');
            }
            outline.text.push_str(&list);
        }
        let mut frame = if hidden {
            super::stream::blank()?
        } else {
            super::stream::snapshot(&mut tabs.browser, &tab.session)?
        };
        // The secret may have been reached while the picture was taken.
        let hidden = hidden || (!operator && shielded(tabs, &tab));
        if hidden {
            frame = super::stream::blank()?;
            outline = Outline {
                text: "The operator is entering a password or a code in this tab. It is hidden until they have finished. Work in another tab, or wait and observe again.".into(),
                ..Default::default()
            };
        }
        let strip = tabs.listing(operator)?;
        let active = tabs.held(operator)?;
        let end = document(tabs, &active)?;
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
        let problems = if operator || hidden {
            Vec::new()
        } else if tabs.browser.hub().human(&tab.session) {
            // A page can write what its operator typed to the console. None of what it
            // reported since they typed is kept for the model.
            tabs.browser.hub().problems(&tab.session);
            Vec::new()
        } else {
            tabs.browser.hub().problems(&tab.session)
        };
        if !problems.is_empty() {
            page["diagnostics"] = json!(problems);
        }
        return Ok((page, state));
    }
    Err(invalid())
}
impl Observation {
    pub(super) fn act(self, tabs: &mut Tabs, action: Value) -> io::Result<Value> {
        let hub = tabs.browser.hub().clone();
        let result = self.perform(tabs, action);
        hub.released();
        result
    }
    fn perform(self, tabs: &mut Tabs, mut action: Value) -> io::Result<Value> {
        let input = action.as_object_mut().ok_or_else(invalid)?;
        if self.gesture.is_some() || !tabs.control {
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
        if tab.id != self.tab
            || document(tabs, &tab)? != self.document
            || Instant::now() >= self.until
            || tabs.browser.hub().generation(&tab.session) != self.generation
            || (!self.operator && shielded(tabs, &tab))
        {
            return Ok(stale());
        }
        if !tabs.browser.hub().taken(&tab.session, self.generation) {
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
            let world = tab.call(
                &mut tabs.browser,
                "Page.createIsolatedWorld",
                json!({"frameId":doc.id,"worldName":"mira-input"}),
            )?;
            let target=tab.call(&mut tabs.browser,"DOM.resolveNode",json!({"backendNodeId":handle.node,"executionContextId":world["executionContextId"]}))?;
            let id = target["object"]["objectId"].as_str().ok_or_else(invalid)?;
            // Shows the model's pointer on the element it acts on.
            if let Ok(model) = tab.call(
                &mut tabs.browser,
                "DOM.getBoxModel",
                json!({"backendNodeId":handle.node}),
            ) && let Some(quad) = model["model"]["content"].as_array()
                && let [Some(a), Some(b), Some(c), Some(d)] =
                    [0, 1, 4, 5].map(|i| quad.get(i).and_then(Value::as_f64))
            {
                tabs.browser
                    .hub()
                    .agent(&tab.session, (a + c) / 2.0, (b + d) / 2.0);
            }
            let result=tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"objectId":id,"userGesture":true,"returnByValue":true,"arguments":[{"value":action}],"functionDeclaration":homelab_browser::renderer::INPUT}));
            let _ = tab.call(
                &mut tabs.browser,
                "Runtime.releaseObject",
                json!({"objectId":id}),
            );
            match result {
                // The action opened a dialog, and the page answers after it.
                Err(error) if super::pipe::waits(&error) => (),
                result => {
                    if result?["result"]["value"] != true {
                        return Err(invalid());
                    }
                }
            }
        } else {
            match super::input::gesture(
                &mut tabs.browser,
                &tab.session,
                action,
                self.width,
                self.height,
            ) {
                // The input opened a dialog, and the page takes the rest after it.
                Err(error) if super::pipe::waits(&error) => (),
                result => result?,
            }
        }
        Ok(json!({"effect":"unverified"}))
    }
}
