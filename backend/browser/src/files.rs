//! Files cross between a page and the chat in contiguous parts, tied to one observation.
//!
//! The server's Chromium and the WebView2 of the Windows app run the same transfer. The
//! operator's own press on a file control is offered to the chat, an upload is set on the
//! observed file input, and a download is fetched from the observed link. A host supplies
//! only what differs: where an upload is staged, how long a fetch may take, how large a
//! part is, and whether it saves a page's downloads itself.
use crate::page::{
    Document, Handle, Observation, Tab, Workspace, bounded, document, invalid,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

/// The most bytes of one file, and of all uploads of a session.
const LIMIT: usize = 25 << 20;
/// The most files a session moves in each direction.
const FILES: usize = 16;
/// The most bytes a session downloads.
const TOTAL: usize = 100 << 20;
/// How long a transfer may take from its first part to its last.
const PATIENCE: Duration = Duration::from_secs(60);

/// What a host knows about files beyond the protocol.
pub trait Files: Workspace {
    /// Files of a page may be saved to the chat.
    fn downloads(&self) -> bool;
    /// A download the operator starts on the page is offered to the chat. A host that
    /// saves such a download itself says no.
    fn offers(&self) -> bool;
    /// The file choosers and downloads this page announced since the last call.
    fn announced(&mut self, session: &str) -> Vec<Announced>;
    /// Writes an upload to a private place the browser can read, and names it.
    fn stage(&mut self, name: &str, bytes: &[u8]) -> io::Result<PathBuf>;
    /// A call that waits while the page fetches a file.
    fn fetch(&mut self, session: &str, params: Value) -> io::Result<Value>;
    /// The most bytes one part carries.
    fn chunk(&self) -> usize;
}

/// What a page announced about a file, with the time in milliseconds.
pub enum Announced {
    Chooser {
        frame: String,
        node: u64,
        at: i64,
    },
    Download {
        frame: String,
        url: String,
        name: String,
        at: i64,
    },
}
impl Announced {
    /// Reads the parameters of `Page.fileChooserOpened` and `Page.downloadWillBegin`.
    pub fn read(method: &str, params: &Value) -> Option<Self> {
        let frame = params["frameId"].as_str()?.to_owned();
        let at = Utc::now().timestamp_millis();
        match method {
            "Page.fileChooserOpened" => Some(Self::Chooser {
                frame,
                node: params["backendNodeId"].as_u64()?,
                at,
            }),
            "Page.downloadWillBegin" => Some(Self::Download {
                frame,
                url: params["url"]
                    .as_str()
                    .filter(|u| u.len() <= 8192)?
                    .to_owned(),
                name: bounded(params["suggestedFilename"].as_str().unwrap_or(""), 200)
                    .to_owned(),
                at,
            }),
            _ => None,
        }
    }
}

/// The file control an observation was made for.
pub struct Binding {
    id: Uuid,
    epoch: Uuid,
    field: &'static str,
}

struct Armed {
    tab: Tab,
    document: Document,
    epoch: Uuid,
    context: i64,
    chooser: Option<(u64, i64)>,
    download: Option<(String, String, i64)>,
}
/// Follows the operator's presses on the file controls of the tab on show.
#[derive(Default)]
pub struct Gestures {
    armed: Option<Armed>,
    published: Option<Uuid>,
    /// Until when the next press on a link saves it to the chat.
    picker: Option<Instant>,
}
/// Lets the listener of a page go.
const RELEASE: &str = "function(){const s=globalThis.miraFileListener;if(s){s.epoch=null;s.until=0;s.target=null;s.activation=null;s.trigger=null;s.chatPickerUntil=0}}";
const PICK: &str = "function(){const s=globalThis.miraFileListener;if(s)s.chatPickerUntil=performance.now()+30000}";
const GROUP: &str = "mira-clicked-file";

impl Gestures {
    fn disarm<F: Files + ?Sized>(&mut self, tabs: &mut F) {
        self.picker = None;
        if let Some(old) = self.armed.take() {
            let _ = tabs.call(
                Some(&old.tab.session),
                "Runtime.callFunctionOn",
                json!({"executionContextId":old.context,"functionDeclaration":RELEASE,"returnByValue":true}),
            );
        }
    }
    /// Binds the listener to this tab, document and grant. Gives its script context.
    fn scope<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        tab: &Tab,
        doc: Option<&Document>,
        epoch: Option<Uuid>,
    ) -> io::Result<Option<i64>> {
        if self.armed.as_ref().is_some_and(|a| {
            Some(a.epoch) != epoch || a.tab.id != tab.id || Some(&a.document) != doc
        }) {
            self.disarm(tabs);
        }
        let (Some(doc), Some(epoch)) = (doc, epoch) else {
            return Ok(None);
        };
        if self.armed.is_none() {
            let world = tabs.call(
                Some(&tab.session),
                "Page.createIsolatedWorld",
                json!({"frameId":doc.id,"worldName":"mira-operator-file-controls"}),
            )?;
            let context = world["executionContextId"].as_i64().ok_or_else(invalid)?;
            // A press from before this grant belongs to nobody.
            tabs.call(
                Some(&tab.session),
                "Runtime.callFunctionOn",
                json!({"executionContextId":context,"functionDeclaration":RELEASE,"returnByValue":true}),
            )?;
            tabs.call(Some(&tab.session), "Page.enable", json!({}))?;
            // Nor does what the page announced until now.
            tabs.announced(&tab.session);
            self.armed = Some(Armed {
                tab: tab.clone(),
                document: doc.clone(),
                epoch,
                context,
                chooser: None,
                download: None,
            });
        }
        if let Some(armed) = self.armed.as_mut() {
            for event in tabs.announced(&tab.session) {
                match event {
                    Announced::Chooser { frame, node, at } if frame == doc.id => {
                        armed.chooser = Some((node, at))
                    }
                    Announced::Download {
                        frame,
                        url,
                        name,
                        at,
                    } if frame == doc.id => armed.download = Some((url, name, at)),
                    _ => (),
                }
            }
        }
        Ok(self.armed.as_ref().map(|a| a.context))
    }
    /// Keeps the listener of the tab on show alive between two samples, for a host whose
    /// samples may come further apart than the listener waits.
    pub fn arm<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        epoch: Uuid,
    ) -> io::Result<()> {
        let tab = tabs.tab_for(true)?;
        let doc = document(tabs, &tab.session)?;
        let Some(context) = self.scope(tabs, &tab, doc.as_ref(), Some(epoch))? else {
            return Ok(());
        };
        tabs.call(
            Some(&tab.session),
            "Runtime.callFunctionOn",
            json!({"executionContextId":context,"returnByValue":true,"functionDeclaration":crate::renderer::FILE_GESTURE,"arguments":[
                {"value":epoch},{"value":tabs.uploads()},{"value":tabs.downloads() && tabs.offers()},{"value":null},{"value":null},{"value":0},{"value":null},{"value":0},{"value":true}]}),
        )?;
        Ok(())
    }
    /// The operator asked to save a link to the chat: their next press on one within
    /// thirty seconds is offered there.
    pub fn pick<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        epoch: Uuid,
    ) -> io::Result<()> {
        self.arm(tabs, epoch)?;
        let armed = self.armed.as_ref().ok_or_else(invalid)?;
        tabs.call(
            Some(&armed.tab.session),
            "Runtime.callFunctionOn",
            json!({"executionContextId":armed.context,"functionDeclaration":PICK,"returnByValue":true}),
        )?;
        self.picker = Some(Instant::now() + Duration::from_secs(30));
        Ok(())
    }
    /// The tab in which the operator has a file choice under way: Mira stays out of it.
    pub fn held(&self, seen: Option<&Observation>) -> Option<Uuid> {
        let now = Instant::now();
        if self.picker.is_some_and(|until| now < until) {
            return self.armed.as_ref().map(|a| a.tab.id);
        }
        seen.filter(|o| o.gesture.is_some() && now < o.until)
            .map(|o| o.tab)
    }
    /// Forgets the listener without a word to its page, whose own grant runs out.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// The file control the operator pressed since the last sample, as an observation of
    /// that one element. `cleared` names a request that no longer holds.
    pub fn sample<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        epoch: Option<Uuid>,
        seen: &mut Option<Observation>,
    ) -> io::Result<Value> {
        if !tabs.control() || (!tabs.uploads() && !tabs.downloads()) {
            return Ok(Value::Null);
        }
        let tab = tabs.tab_for(true)?;
        if tabs.dialog(&tab.session).is_some() {
            // A page that waits in a dialog offers no file control.
            return Ok(Value::Null);
        }
        let doc = document(tabs, &tab.session)?;
        let mut cleared = Value::Null;
        if let Some(old) = self.published
            && !seen.as_ref().is_some_and(|o| {
                o.tab == tab.id
                    && o.document == doc
                    && Instant::now() < o.until
                    && o.gesture
                        .as_ref()
                        .is_some_and(|g| g.id == old && Some(g.epoch) == epoch)
            })
        {
            if seen
                .as_ref()
                .and_then(|o| o.gesture.as_ref())
                .is_some_and(|g| g.id == old)
            {
                *seen = None;
            }
            self.published = None;
            cleared = json!({"cleared":old});
        }
        let Some(context) = self.scope(tabs, &tab, doc.as_ref(), epoch)? else {
            return Ok(cleared);
        };
        let (Some(doc), Some(epoch)) = (doc, epoch) else {
            return Ok(cleared);
        };
        let now = Utc::now().timestamp_millis();
        let armed = self.armed.as_mut().ok_or_else(invalid)?;
        let chooser = armed
            .chooser
            .take()
            .filter(|(_, at)| (0..1800).contains(&(now - at)));
        let response = armed
            .download
            .as_ref()
            .filter(|(_, _, at)| (0..6000).contains(&(now - at)));
        let session = Some(tab.session.as_str());
        let inspect = (|| -> io::Result<Option<(Value, u64)>> {
            let chosen = if let Some((node, _)) = chooser {
                tabs.call(
                    session, "DOM.resolveNode",
                    json!({"backendNodeId":node,"objectGroup":GROUP,"executionContextId":context})
                ).ok()
                    .and_then(|r|r["object"]["objectId"].as_str().map(|id|json!({"objectId":id})))
            } else {
                None
            };
            let result = tabs.call(
                session,
                "Runtime.callFunctionOn",
                json!({
                    "executionContextId":context,
                    "objectGroup":GROUP,
                    "functionDeclaration":crate::renderer::FILE_GESTURE,
                    "arguments":[
                        {"value":epoch},
                        {"value":tabs.uploads()},
                        {"value":tabs.downloads() && tabs.offers()},
                        {"value":response.map(|r|&r.0)},
                        {"value":response.map(|r|&r.1)},
                        {"value":response.map(|r|r.2)},
                        chosen.unwrap_or(json!({"value":null})),
                        {"value":chooser.map(|v|v.1)}
                    ]
                }),
            )?;
            let Some(id) = result["result"]["objectId"].as_str() else {
                return Ok(None);
            };
            let mut meta = tabs.call(session, "Runtime.callFunctionOn", json!({
                "objectId": id, "returnByValue": true,
                "functionDeclaration": "function(){return {kind:this.kind,href:this.href,name:this.name,label:this.label,native:this.native,destination:this.destination};}"
            }))?;
            let element = tabs.call(
                session,
                "Runtime.callFunctionOn",
                json!({
                    "objectId": id, "objectGroup": GROUP,
                    "functionDeclaration": "function(){return this.element;}"
                }),
            )?;
            let Some(element) = element["result"]["objectId"].as_str() else {
                return Ok(None);
            };
            let described =
                tabs.call(session, "DOM.describeNode", json!({"objectId":element}))?;
            let meta = meta
                .get_mut("result")
                .and_then(|r| r.get_mut("value"))
                .map(Value::take);
            Ok(meta.zip(described["node"]["backendNodeId"].as_u64()))
        })();
        let _ = tabs.call(
            session,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup":GROUP}),
        );
        let Some((meta, node)) = inspect.unwrap_or(None) else {
            return Ok(cleared);
        };
        // Mira's presses are trusted events too. Only a tab the operator used last
        // offers a file.
        tabs.generation(&tab.session);
        if !tabs.human(&tab.session)
            || document(tabs, &tab.session)?.as_ref() != Some(&doc)
        {
            return Ok(cleared);
        }
        let site = url::Url::parse(&doc.url)
            .map_err(io::Error::other)?
            .origin();
        let href = meta["href"]
            .as_str()
            .map(url::Url::parse)
            .transpose()
            .map_err(io::Error::other)?;
        if href.as_ref().is_some_and(|u| u.origin() != site) {
            return Ok(cleared);
        }
        let chat = meta["destination"] == "chat"
            && self.picker.is_some_and(|until| Instant::now() < until);
        let (kind, role, action) = match meta["kind"].as_str() {
            Some("upload") if tabs.uploads() => ("upload", "button", "upload"),
            Some("download") if tabs.downloads() && (chat || tabs.offers()) => {
                ("download", "link", "click")
            }
            _ => return Ok(cleared),
        };
        if chat {
            self.picker = None;
        }
        armed.download = None;
        let raw = meta["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .or_else(|| href.as_ref().and_then(|u| u.path_segments()?.next_back()));
        let cleaned = raw
            .unwrap_or("")
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        let name = bounded(cleaned.trim(), 200);
        let label = bounded(meta["label"].as_str().unwrap_or(""), 256);
        let observation = Uuid::new_v4();
        let id = Uuid::new_v4();
        let reference = "p1:1";
        let expires = (Utc::now() + chrono::Duration::seconds(60))
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut result = json!({"observationId":observation,"url":doc.url,"title":"","refs":[{"ref":reference,"role":role,"label":label,"actions":[action]}],
            "fileRequest":{"id":id,"kind":kind,"observationId":observation,"ref":reference,"origin":site.ascii_serialization(),"label":label,"suggestedName":(!name.is_empty()).then_some(name),"expiresAt":expires}});
        if chat {
            result["fileRequest"]["destination"] = json!("chat");
        }
        let field = if meta["native"] == true {
            "chooser"
        } else {
            "label"
        };
        *seen = Some(Observation {
            id: observation,
            operator: true,
            generation: 0,
            until: Instant::now() + Duration::from_secs(60),
            document: Some(doc),
            tab: tab.id,
            width: 0,
            height: 0,
            handles: HashMap::from([(
                reference.to_owned(),
                Handle {
                    node,
                    action,
                    link: kind == "download",
                    href: href.map(Into::into),
                },
            )]),
            gesture: Some(Binding { id, epoch, field }),
        });
        self.published = Some(id);
        Ok(result)
    }
}

/// The element of an observation a file goes to or comes from.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Element {
    observation_id: Uuid,
    #[serde(rename = "ref")]
    reference: String,
    chat_origin: Option<String>,
}
impl Element {
    /// Mira asked for it, with the site approved for the chat.
    pub fn approved(&self) -> bool {
        self.chat_origin.is_some()
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    input: Element,
    file: Metadata,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    name: String,
    size: usize,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    offset: usize,
    data: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offset {
    offset: usize,
}

/// Base64 as its encoder writes it, and nothing else that decodes to the same bytes.
fn decode(data: &str) -> io::Result<Wiped> {
    // STANDARD requires canonical padding and rejects non-zero trailing bits.
    STANDARD.decode(data).map(Wiped).map_err(|_| invalid())
}

/// The bytes of a file, cleared when they are let go.
struct Wiped(Vec<u8>);
impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

struct Target {
    tab: Tab,
    frame: String,
    node: u64,
    origin: String,
    href: Option<String>,
    field: Option<&'static str>,
    document_only: bool,
}
impl Target {
    fn resolve<F: Files + ?Sized>(
        tabs: &mut F,
        seen: Observation,
        element: &Element,
        upload: bool,
    ) -> io::Result<Self> {
        if !tabs.control()
            || (if upload {
                !tabs.uploads()
            } else {
                !tabs.downloads()
            })
            || seen.id != element.observation_id
            || Instant::now() >= seen.until
        {
            return Err(invalid());
        }
        let tab = tabs.tab_for(seen.operator)?;
        let doc = document(tabs, &tab.session)?.ok_or_else(invalid)?;
        if seen.tab != tab.id
            || seen.document.as_ref() != Some(&doc)
            || Instant::now() >= seen.until
        {
            return Err(invalid());
        }
        let handle = seen.handles.get(&element.reference).ok_or_else(invalid)?;
        let url = url::Url::parse(&doc.url).map_err(io::Error::other)?;
        let origin = url.origin().ascii_serialization();
        if upload {
            if !seen.operator
                || element.chat_origin.is_some()
                || handle.action != "upload"
            {
                return Err(invalid());
            }
        } else {
            if !handle.link || handle.action != "click" {
                return Err(invalid());
            }
            match element.chat_origin.as_deref() {
                Some(requested)
                    if !seen.operator
                        && url.scheme() == "https"
                        && requested == origin
                        && handle.href.is_some() => {}
                None if seen.operator => (),
                _ => return Err(invalid()),
            }
        }
        let href = if seen.gesture.is_some() || element.chat_origin.is_some() {
            handle.href.clone()
        } else {
            None
        };
        Ok(Self {
            tab,
            frame: doc.id,
            node: handle.node,
            origin,
            href,
            field: seen.gesture.as_ref().map(|g| g.field),
            document_only: element.chat_origin.is_some(),
        })
    }
    fn object<F: Files + ?Sized>(&self, tabs: &mut F) -> io::Result<String> {
        let session = Some(self.tab.session.as_str());
        let world = tabs.call(
            session,
            "Page.createIsolatedWorld",
            json!({"frameId":self.frame,"worldName":"mira-file-transfer"}),
        )?;
        let result = tabs.call(
            session,
            "DOM.resolveNode",
            json!({"backendNodeId":self.node,"executionContextId":world["executionContextId"]}),
        )?;
        result["object"]["objectId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(invalid)
    }
    fn release<F: Files + ?Sized>(&self, tabs: &mut F, object: &str) {
        let _ = tabs.call(
            Some(&self.tab.session),
            "Runtime.releaseObject",
            json!({"objectId":object}),
        );
    }
    fn upload<F: Files + ?Sized>(&self, tabs: &mut F, path: &Path) -> io::Result<()> {
        let session = Some(self.tab.session.as_str());
        let object = self.object(tabs)?;
        let result = (|| -> io::Result<()> {
            let check = tabs.call(
                session,
                "Runtime.callFunctionOn",
                json!({"objectId":object,"returnByValue":true,"arguments":[{"value":self.origin},{"value":self.field}],"functionDeclaration":crate::renderer::FILE_INPUT}),
            )?;
            if check["result"]["value"] != true {
                return Err(invalid());
            }
            tabs.call(
                session,
                "DOM.setFileInputFiles",
                json!({"objectId":object,"files":[path]}),
            )?;
            Ok(())
        })();
        self.release(tabs, &object);
        result
    }
    fn download<F: Files + ?Sized>(&self, tabs: &mut F) -> io::Result<Wiped> {
        let object = self.object(tabs)?;
        let reply = tabs.fetch(
            &self.tab.session,
            json!({"objectId":object,"awaitPromise":true,"returnByValue":true,
            "arguments":[{"value":self.origin},{"value":LIMIT},{"value":self.href},{"value":self.document_only}],"functionDeclaration":crate::renderer::FILE_LINK}),
        );
        self.release(tabs, &object);
        let reply = reply?;
        let data = reply["result"]["value"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= LIMIT.div_ceil(3) * 4)
            .ok_or_else(invalid)?;
        let bytes = decode(data)?;
        if bytes.0.is_empty() || bytes.0.len() > LIMIT {
            return Err(invalid());
        }
        Ok(bytes)
    }
}

enum Pending {
    Upload {
        header: Header,
        bytes: Wiped,
        until: Instant,
    },
    Download {
        bytes: Wiped,
        offset: usize,
        until: Instant,
    },
}
/// One file on its way, and what the session has moved so far.
#[derive(Default)]
pub struct Transfers {
    pending: Option<Pending>,
    uploads: usize,
    upload_bytes: usize,
    downloads: usize,
    download_bytes: usize,
}
impl Transfers {
    /// A file is on its way. One whose time ran out is let go here.
    pub fn busy(&mut self) -> bool {
        self.pending.take_if(|pending| {
            let (Pending::Upload { until, .. } | Pending::Download { until, .. }) =
                pending;
            Instant::now() >= *until
        });
        self.pending.is_some()
    }
    pub fn uploading(&mut self) -> bool {
        self.busy() && matches!(self.pending, Some(Pending::Upload { .. }))
    }
    pub fn downloading(&mut self) -> bool {
        self.busy() && matches!(self.pending, Some(Pending::Download { .. }))
    }
    /// Lets the file on its way go.
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn start_upload<F: Files + ?Sized>(
        &mut self,
        tabs: &F,
        header: Header,
    ) -> io::Result<Value> {
        let f = &header.file;
        if self.busy()
            || !tabs.control()
            || !tabs.uploads()
            || self.uploads >= FILES
            || f.name.trim().is_empty()
            || f.name.len() > 200
            || matches!(f.name.as_str(), "." | "..")
            || f.name.contains(['/', '\\'])
            || f.name.chars().any(char::is_control)
            || !(1..=LIMIT - self.upload_bytes).contains(&f.size)
            || f.sha256.len() != 64
            || !f
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || header.input.chat_origin.is_some()
        {
            return Err(invalid());
        }
        self.uploads += 1;
        self.upload_bytes += f.size;
        self.pending = Some(Pending::Upload {
            bytes: Wiped(Vec::with_capacity(f.size)),
            header,
            until: Instant::now() + PATIENCE,
        });
        Ok(json!({"accepted":true}))
    }
    pub fn upload_part<F: Files + ?Sized>(
        &mut self,
        tabs: &F,
        part: Part,
    ) -> io::Result<Value> {
        let chunk = tabs.chunk();
        let Some(Pending::Upload { header, bytes, .. }) = self.pending.as_mut() else {
            return Err(invalid());
        };
        let data =
            if part.offset == bytes.0.len() && part.data.len() <= chunk.div_ceil(3) * 4 {
                decode(&part.data).ok()
            } else {
                None
            };
        match data {
            Some(data)
                if !data.0.is_empty()
                    && data.0.len() <= chunk
                    && data.0.len() <= header.file.size - bytes.0.len() =>
            {
                bytes.0.extend_from_slice(&data.0);
                Ok(json!({"accepted":true}))
            }
            _ => {
                self.pending = None;
                Err(invalid())
            }
        }
    }
    pub fn finish_upload<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        seen: Observation,
    ) -> io::Result<Value> {
        let Some(Pending::Upload { header, bytes, .. }) = self.pending.take() else {
            return Err(invalid());
        };
        if bytes.0.len() != header.file.size
            || hex::encode(Sha256::digest(&bytes.0)) != header.file.sha256
        {
            return Err(invalid());
        }
        let target = Target::resolve(tabs, seen, &header.input, true)?;
        let path = tabs.stage(&header.file.name, &bytes.0)?;
        target.upload(tabs, &path)?;
        Ok(json!({"effect":"unverified"}))
    }
    pub fn start_download<F: Files + ?Sized>(
        &mut self,
        tabs: &mut F,
        seen: Observation,
        input: Element,
    ) -> io::Result<Value> {
        if self.busy() || self.downloads >= FILES {
            return Err(invalid());
        }
        let target = Target::resolve(tabs, seen, &input, false)?;
        let bytes = target.download(tabs)?;
        if self.download_bytes + bytes.0.len() > TOTAL {
            return Err(invalid());
        }
        self.downloads += 1;
        self.download_bytes += bytes.0.len();
        let header =
            json!({"size":bytes.0.len(),"sha256":hex::encode(Sha256::digest(&bytes.0))});
        self.pending = Some(Pending::Download {
            bytes,
            offset: 0,
            until: Instant::now() + PATIENCE,
        });
        Ok(header)
    }
    pub fn download_part<F: Files + ?Sized>(
        &mut self,
        tabs: &F,
        part: Offset,
    ) -> io::Result<Value> {
        let at = part.offset;
        match self.pending.as_mut() {
            Some(Pending::Download { bytes, offset, .. })
                if at == *offset && at < bytes.0.len() =>
            {
                *offset = (at + tabs.chunk()).min(bytes.0.len());
                Ok(json!({"offset":at,"data":STANDARD.encode(&bytes.0[at..*offset])}))
            }
            _ => {
                self.pending = None;
                Err(invalid())
            }
        }
    }
    pub fn finish_download(&mut self) -> io::Result<Value> {
        match self.pending.take() {
            Some(Pending::Download { bytes, offset, .. }) if offset == bytes.0.len() => {
                Ok(json!({"accepted":true}))
            }
            _ => Err(invalid()),
        }
    }
}
