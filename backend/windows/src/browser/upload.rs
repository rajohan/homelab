//! Transfer one file selected by the operator in the current document.
use super::{
    page::{Page, Result, devtools},
    runtime,
};
use crate::installation;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, SecondsFormat, Utc};
use homelab_browser::renderer::{FILE_GESTURE, FILE_INPUT};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    fs::File,
    io::Write,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};
use uuid::Uuid;
mod manual;
mod share;
use webview2_com::DevToolsProtocolEventReceivedEventHandler;

pub const LIMIT: usize = 25 * 1024 * 1024;
pub const CHUNK: usize = 192 * 1024;
struct Armed {
    doc: Uuid,
    tab: Uuid,
    epoch: Uuid,
    context: i64,
    frame: String,
    last: Option<Instant>,
}
#[derive(Clone)]
struct Target {
    tab: Uuid,
    doc: Uuid,
    epoch: Uuid,
    origin: String,
    node: i64,
    chooser: bool,
    direct_ref: Option<Value>,
    share_link: Option<String>,
    notice: Uuid,
    observation: Uuid,
    reference: String,
    until: Instant,
}
struct Transfer {
    target: Target,
    name: String,
    sha: String,
    size: usize,
    bytes: Vec<u8>,
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}
struct Staging {
    path: PathBuf,
    _lock: File,
}
impl Staging {
    fn root() -> Result<PathBuf> {
        let root = installation::data_directory()?.join("BrowserTransfers");
        installation::local_path(&root, true)?;
        Ok(root)
    }
    fn new() -> Result<Self> {
        let root = Self::root()?;
        let id = Uuid::new_v4();
        let hold = runtime::lock(&root, id, true)?;
        let path = root.join(id.to_string());
        std::fs::create_dir(&path)?;
        Ok(Self { path, _lock: hold })
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        if installation::local_path(&self.path, true).is_ok() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
pub fn recover() -> Result<()> {
    let root = Staging::root()?;
    if !root.try_exists()? {
        return Ok(());
    }
    for item in std::fs::read_dir(&root)? {
        let item = item?;
        let p = item.path();
        let name = item.file_name();
        let Ok(id) = runtime::guid(&json!(name.to_str())) else {
            continue;
        };
        if !item.file_type()?.is_dir() || installation::local_path(&p, true).is_err() {
            continue;
        }
        if let Ok(_lease) = runtime::lock(&root, id, true) {
            std::fs::remove_dir_all(p)?;
        }
    }
    Ok(())
}
struct Chooser {
    frame: String,
    node: i64,
    at: u64,
    tab: Uuid,
}
#[derive(Default)]
pub struct Uploads {
    menu: Option<manual::Menu>,
    documents: Option<manual::Menu>,
    armed: Option<Armed>,
    chooser: Rc<RefCell<Option<Chooser>>>,
    picker: Option<Instant>,
    outbound: share::Outgoing,
    target: Option<Target>,
    transfer: Option<Transfer>,
    staging: Option<Staging>,
    count: usize,
    total: usize,
    generation: u64,
}
fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn value(v: Value) -> Value {
    json!({"value":v})
}
fn checked_name(name: &str) -> bool {
    if name.is_empty()
        || name.trim().is_empty()
        || name.len() > 200
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) && !["COM", "LPT"].iter().any(|s| {
        stem.strip_prefix(s).is_some_and(|n| {
            n.chars().count() == 1
                && n.chars().all(|v| v.is_ascii_digit() || "¹²³".contains(v))
        })
    })
}
fn call(p: &Page, data: Value) -> Result<Value> {
    let reply = devtools(&p.view.core, "Runtime.callFunctionOn", data)?;
    if reply.get("exceptionDetails").is_some() {
        return Err("Page file control changed.".into());
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| "Page file control changed.".into())
}
fn resolve(p: &Page, node: i64, world: i64, group: &str) -> Result<String> {
    let reply = devtools(
        &p.view.core,
        "DOM.resolveNode",
        json!({"backendNodeId":node,"executionContextId":world,"objectGroup":group}),
    )?;
    Ok(reply
        .pointer("/object/objectId")
        .and_then(Value::as_str)
        .ok_or("Invalid file control")?
        .to_owned())
}
fn world(p: &Page) -> Result<(String, i64)> {
    let frames = devtools(&p.view.core, "Page.getFrameTree", json!({}))?;
    let frame = frames
        .pointer("/frameTree/frame/id")
        .and_then(Value::as_str)
        .ok_or("No active document")?;
    let ctx = devtools(
        &p.view.core,
        "Page.createIsolatedWorld",
        json!({"frameId":frame,"worldName":"homelab-browser-files"}),
    )?;
    Ok((
        frame.into(),
        ctx["executionContextId"]
            .as_i64()
            .ok_or("No active document")?,
    ))
}
impl Uploads {
    pub fn listen(&self, p: &Page) -> Result<()> {
        let sink = self.chooser.clone();
        let tab = p.id;
        let mut t = 0;
        unsafe {
            let receiver =
                p.view
                    .core
                    .GetDevToolsProtocolEventReceiver(&crate::view::wide(
                        "Page.fileChooserOpened",
                    ))?;
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                    move |_, e| {
                        let Some(e) = e else { return Ok(()) };
                        let raw = crate::view::string(|v| e.ParameterObjectAsJson(v))?;
                        if raw.len() > 8192 {
                            return Ok(());
                        }
                        if let Ok(data) = serde_json::from_str::<Value>(&raw)
                            && let (Some(frame), Some(node)) =
                                (data["frameId"].as_str(), data["backendNodeId"].as_i64())
                        {
                            *sink.borrow_mut() = Some(Chooser {
                                frame: frame.to_string(),
                                node,
                                tab,
                                at: timestamp(),
                            });
                        }
                        Ok(())
                    },
                )),
                &mut t,
            )?;
        }
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.transfer.is_some() || self.outbound.busy()
    }
    pub fn expire(&mut self) {
        self.outbound.expire();
    }
    pub fn reset(&mut self) {
        self.menu = None;
        self.documents = None;
        self.picker = None;
        self.outbound.clear();
        self.armed = None;
        self.target = None;
        self.transfer = None;
        *self.chooser.borrow_mut() = None;
    }
    fn scope(&mut self, p: &Page, epoch: Uuid) -> Result<()> {
        if !self.armed.as_ref().is_some_and(|a| {
            a.tab == p.id && a.doc == p.document.get() && a.epoch == epoch
        }) {
            self.reset();
            let doc = p.document.get();
            let (frame, context) = world(p)?;
            // A resize can invalidate a document identity without replacing its JS world.
            call(
                p,
                json!({"executionContextId":context,"functionDeclaration":"function(){const s=globalThis.miraFileListener;if(s){s.epoch=null;s.until=0;s.target=null;s.activation=null;s.delivery=null;s.chatPickerUntil=0;}}","returnByValue":true}),
            )?;
            devtools(&p.view.core, "Page.enable", json!({}))?;
            if doc != p.document.get() {
                return Err("Document changed".into());
            }
            self.armed = Some(Armed {
                doc,
                tab: p.id,
                epoch,
                context,
                frame,
                last: None,
            });
        }
        Ok(())
    }
    pub fn arm(&mut self, p: &Page, epoch: Uuid, uploads: bool) -> Result<()> {
        if self.busy() || !runtime::website(&p.source()?) {
            return Ok(());
        }
        self.scope(p, epoch)?;
        let a = self.armed.as_mut().ok_or("No file control")?;
        if a.last
            .is_some_and(|t| t.elapsed() < Duration::from_millis(700))
        {
            return Ok(());
        }
        call(
            p,
            json!({"executionContextId":a.context,"functionDeclaration":FILE_GESTURE,"arguments":[value(json!(epoch)),value(uploads.into()),value(false.into()),value(Value::Null),value(Value::Null),value(0.into()),value(Value::Null),value(0.into()),value(true.into())],"returnByValue":true}),
        )?;
        a.last = Some(Instant::now());
        Ok(())
    }
    pub fn pick(&mut self, p: &Page, epoch: Uuid, uploads: bool) -> Result<()> {
        if self.busy() || !runtime::website(&p.source()?) {
            return Err("No active file control".into());
        }
        self.arm(p, epoch, uploads)?;
        let armed = self.armed.as_ref().ok_or("No active file control")?;
        call(
            p,
            json!({"executionContextId":armed.context,"functionDeclaration":"function(){const s=globalThis.miraFileListener;if(s)s.chatPickerUntil=performance.now()+30000}","returnByValue":true}),
        )?;
        self.picker = Some(Instant::now() + Duration::from_secs(30));
        Ok(())
    }
    pub fn disarm_input(&mut self, p: &Page) -> Result<()> {
        if self.busy() || self.picking() {
            return Err("File selection in progress".into());
        }
        if let Some(a) = &self.armed
            && a.tab == p.id
            && a.doc == p.document.get()
        {
            call(
                p,
                json!({"executionContextId":a.context,"functionDeclaration":"function(){const s=globalThis.miraFileListener;if(s){s.epoch=null;s.until=0;s.target=null;s.activation=null;s.delivery=null;s.chatPickerUntil=0;}}","returnByValue":true}),
            )?;
        }
        self.reset();
        Ok(())
    }
    pub(super) fn forget_document_links(&mut self) {
        self.documents = None;
    }
    pub fn picking(&self) -> bool {
        self.picker
            .is_some_and(|deadline| Instant::now() < deadline)
            || self
                .target
                .as_ref()
                .is_some_and(|t| t.until > Instant::now())
    }
    pub(super) fn human_menu(
        &mut self,
        p: &Page,
        epoch: Uuid,
        preview: &mut Value,
        uploads: bool,
        downloads: bool,
    ) -> Result<()> {
        self.menu = None;
        self.scope(p, epoch)?;
        if let Some(target) = &self.target
            && let Some(reference) = &target.direct_ref
            && target.until > Instant::now()
            && (if target.share_link.is_some() {
                downloads
            } else {
                uploads
            })
        {
            // A preview must preserve the original confirmation and its recipient.
            preview["pendingFileRequest"] = json!(target.notice);
            preview["observationId"] = json!(target.observation);
            preview["refs"] = json!([reference]);
            return Ok(());
        }
        self.generation += 1;
        let (menu, refs) = manual::Menu::observe(
            p,
            epoch,
            runtime::guid(&preview["observationId"])?,
            self.generation,
            uploads,
            downloads,
            None,
        )?;
        self.menu = Some(menu);
        preview["refs"] = refs;
        Ok(())
    }
    pub(super) fn document_menu(
        &mut self,
        p: &Page,
        preview: &mut Value,
        grant: Option<&Value>,
    ) -> Result<()> {
        self.documents = None;
        let Some(grant) = grant else { return Ok(()) };
        let approval = runtime::guid(&grant["approval"])?;
        let origin = grant["origin"].as_str().ok_or("Invalid attachment site")?;
        let site = url::Url::parse(&p.source()?)?;
        if site.scheme() != "https" || site.origin().ascii_serialization() != origin {
            return Ok(());
        }
        self.generation += 1;
        let (menu, links) = manual::Menu::observe(
            p,
            approval,
            runtime::guid(&preview["observationId"])?,
            self.generation,
            false,
            true,
            Some(origin),
        )?;
        if links.as_array().is_some_and(|links| !links.is_empty()) {
            preview["downloadLinks"] = links;
            self.documents = Some(menu);
        }
        Ok(())
    }
    pub fn sample(&mut self, p: &Page, epoch: Uuid, uploads: bool) -> Result<Value> {
        if self.busy() || !runtime::website(&p.source()?) {
            return Ok(Value::Null);
        }
        let cleared = self
            .target
            .as_ref()
            .filter(|t| {
                t.tab != p.id
                    || t.doc != p.document.get()
                    || t.epoch != epoch
                    || t.until <= Instant::now()
            })
            .map(|t| t.notice);
        if cleared.is_some() {
            self.target = None;
        }
        self.scope(p, epoch)?;
        const GROUP: &str = "homelab-file-gesture";
        let doc = p.document.get();
        let a = self.armed.as_mut().ok_or("No file control")?;
        let chooser = self.chooser.borrow_mut().take().filter(|v| {
            v.tab == a.tab
                && v.frame == a.frame
                && timestamp().saturating_sub(v.at) < 1800
        });
        struct Click {
            node: i64,
            label: String,
            chooser: bool,
            href: Option<String>,
            name: Option<String>,
        }
        let picking = self.picker.is_some_and(|until| Instant::now() < until);
        let result = (|| -> Result<Option<Click>> {
            let recent = chooser
                .as_ref()
                .and_then(|v| resolve(p, v.node, a.context, GROUP).ok());
            let reply = call(
                p,
                json!({"executionContextId":a.context,"objectGroup":GROUP,"functionDeclaration":FILE_GESTURE,"arguments":[value(json!(epoch)),value(uploads.into()),value(false.into()),value(Value::Null),value(Value::Null),value(0.into()),recent.map_or(value(Value::Null),|id|json!({"objectId":id})),value(json!(chooser.as_ref().map_or(0,|v|v.at)))]}),
            )?;
            a.last = Some(Instant::now());
            let Some(id) = reply["objectId"].as_str() else {
                return Ok(None);
            };
            let d = call(
                p,
                json!({"objectId":id,"functionDeclaration":"function(){return {kind:this.kind,label:this.label,native:this.native,href:this.href,destination:this.destination,name:this.name}}","returnByValue":true}),
            )?;
            let detail = &d["value"];
            let href = match detail["kind"].as_str() {
                Some("upload") if uploads => None,
                Some("download") if picking && detail["destination"] == "chat" => Some(
                    detail["href"]
                        .as_str()
                        .filter(|s| runtime::website(s))
                        .ok_or("Invalid selected link")?
                        .to_owned(),
                ),
                _ => return Ok(None),
            };
            let name = detail["name"]
                .as_str()
                .filter(|s| checked_name(s))
                .map(str::to_owned);
            let object = call(
                p,
                json!({"objectId":id,"objectGroup":GROUP,"functionDeclaration":"function(){return this.element}"}),
            )?;
            let node = devtools(
                &p.view.core,
                "DOM.describeNode",
                json!({"objectId":object["objectId"]}),
            )?;
            Ok(Some(Click {
                node: node["node"]["backendNodeId"]
                    .as_i64()
                    .ok_or("No file control")?,
                label: detail["label"]
                    .as_str()
                    .unwrap_or(if href.is_some() {
                        "Download file"
                    } else {
                        "Choose file"
                    })
                    .chars()
                    .take(256)
                    .collect(),
                chooser: detail["native"] == true,
                href,
                name,
            }))
        })();
        let _ = devtools(
            &p.view.core,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup":GROUP}),
        );
        let Some(Click {
            node,
            label,
            chooser,
            href,
            name,
        }) = result?
        else {
            return Ok(cleared.map_or(Value::Null, |id| json!({"cleared":id})));
        };
        if doc != p.document.get() {
            return Ok(Value::Null);
        }
        let url = p.source()?;
        let origin = url::Url::parse(&url)?.origin().ascii_serialization();
        if let Some(link) = &href {
            if url::Url::parse(link)?.origin().ascii_serialization() != origin {
                return Ok(Value::Null);
            }
            self.picker = None;
        }
        self.generation += 1;
        let share = href.is_some();
        let reference = format!("p{}:0", self.generation);
        let element = json!({"ref":reference,"role":if share{"link"}else{"button"},"label":label,"actions":[if share{"click"}else{"upload"}]});
        let target = Target {
            tab: p.id,
            doc,
            epoch,
            origin: origin.clone(),
            node,
            chooser,
            direct_ref: Some(element.clone()),
            share_link: href,
            notice: Uuid::new_v4(),
            observation: Uuid::new_v4(),
            reference,
            until: Instant::now() + Duration::from_secs(60),
        };
        let expires = DateTime::<Utc>::from(SystemTime::now() + Duration::from_secs(60))
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut out = json!({"observationId":target.observation,"url":url,"title":"","refs":[element],"fileRequest":{"id":target.notice,"kind":if share{"download"}else{"upload"},"observationId":target.observation,"ref":target.reference,"origin":origin,"label":label,"suggestedName":name,"expiresAt":expires}});
        if share {
            out["fileRequest"]["destination"] = "chat".into();
        }
        self.target = Some(target);
        Ok(out)
    }
    pub fn transfer(
        &mut self,
        p: &Page,
        epoch: Uuid,
        method: &str,
        data: &Value,
        valid: impl Fn() -> bool,
    ) -> Result<Value> {
        if method == "downloadBegin" && data.get("chatOrigin").is_some() {
            if !valid() || self.busy() {
                return Err("Attachment permission changed".into());
            }
            let menu = self.documents.take().ok_or("Refresh the file choices")?;
            let target = menu.select(p, epoch, data, false)?;
            if data["chatOrigin"] != target.origin
                || runtime::guid(&data["chatApproval"])? != target.epoch
            {
                return Err("Attachment permission changed".into());
            }
            self.target = Some(target);
        }
        if data.get("chatOrigin").is_none()
            && matches!(method, "uploadBegin" | "downloadBegin")
        {
            let upload = method == "uploadBegin";
            let input = if upload { &data["input"] } else { data };
            if self.menu.as_ref().is_some_and(|menu| menu.matches(input)) {
                if !valid() || self.busy() {
                    return Err("Operator file control changed".into());
                }
                let menu = self.menu.take().ok_or("File menu expired")?;
                self.target = Some(menu.select(p, epoch, input, upload)?);
            }
        }
        let check = |t: &Target| -> Result<()> {
            if valid()
                && t.tab == p.id
                && t.doc == p.document.get()
                && t.epoch == epoch
                && Instant::now() < t.until
                && url::Url::parse(&p.source()?)?
                    .origin()
                    .ascii_serialization()
                    == t.origin
            {
                return Ok(());
            }
            Err("File target changed".into())
        };
        if matches!(method, "downloadBegin" | "downloadPart" | "downloadFinish") {
            return self
                .outbound
                .transfer(p, method, data, &mut self.target, check);
        }
        let result = (|| -> Result<Value> {
            match method {
                "uploadBegin" => {
                    if self.count >= 16 || self.busy() {
                        return Err("Upload unavailable".into());
                    }
                    let file = &data["file"];
                    let size = file["size"]
                        .as_u64()
                        .filter(|s| *s > 0 && *s <= (LIMIT - self.total) as u64)
                        .ok_or("Invalid upload size")?
                        as usize;
                    let name = file["name"]
                        .as_str()
                        .filter(|n| checked_name(n))
                        .ok_or("Invalid file name")?;
                    let sha = file["sha256"]
                        .as_str()
                        .filter(|s| {
                            s.len() == 64
                                && s.bytes().all(|b| {
                                    b.is_ascii_digit() || matches!(b, b'a'..=b'f')
                                })
                        })
                        .ok_or("Invalid digest")?;
                    let target = self.target.take().ok_or("No local file click")?;
                    check(&target)?;
                    if target.share_link.is_some()
                        || runtime::guid(&data["input"]["observationId"])?
                            != target.observation
                        || data["input"]["ref"] != target.reference
                    {
                        return Err("File control changed".into());
                    }
                    self.transfer = Some(Transfer {
                        target,
                        name: name.into(),
                        sha: sha.into(),
                        size,
                        bytes: Vec::with_capacity(size),
                    });
                    self.count += 1;
                    self.total += size;
                }
                "uploadPart" => {
                    let upload = self.transfer.as_mut().ok_or("No upload")?;
                    check(&upload.target)?;
                    let offset = data["offset"].as_u64().ok_or("Invalid part")?;
                    let s = data["data"]
                        .as_str()
                        .filter(|s| s.len() <= CHUNK / 3 * 4)
                        .ok_or("Invalid part")?;
                    let bytes = STANDARD.decode(s)?;
                    if bytes.is_empty()
                        || bytes.len() > CHUNK
                        || offset != upload.bytes.len() as u64
                        || upload.bytes.len() + bytes.len() > upload.size
                        || STANDARD.encode(&bytes) != s
                    {
                        return Err("Invalid part".into());
                    }
                    upload.bytes.extend_from_slice(&bytes);
                }
                "uploadFinish" => {
                    let upload = self.transfer.take().ok_or("No upload")?;
                    check(&upload.target)?;
                    if upload.bytes.len() != upload.size
                        || hex::encode(Sha256::digest(&upload.bytes)) != upload.sha
                    {
                        return Err("File contents changed".into());
                    }
                    if self.staging.is_none() {
                        self.staging = Some(Staging::new()?);
                    }
                    let dir = self
                        .staging
                        .as_ref()
                        .ok_or("Missing file staging")?
                        .path
                        .join(Uuid::new_v4().to_string());
                    std::fs::create_dir(&dir)?;
                    let filename: PathBuf = dir.join(&upload.name);
                    installation::local_path(&filename, true)?;
                    let mut f = File::options()
                        .write(true)
                        .create_new(true)
                        .open(&filename)?;
                    f.write_all(&upload.bytes)?;
                    drop(f);
                    const GROUP: &str = "homelab-file-transfer";
                    let (_, context) = world(p)?;
                    let result = (|| -> Result<()> {
                        let object = resolve(p, upload.target.node, context, GROUP)?;
                        let manual = upload.target.direct_ref.is_none();
                        if manual && !manual::confirmed_input(p, &object)? {
                            return Err("The confirmed form changed".into());
                        }
                        let allowed = call(
                            p,
                            json!({"objectId":object,"functionDeclaration":FILE_INPUT,"arguments":[value(json!(upload.target.origin)),value(json!(if upload.target.chooser{"chooser"}else if manual{"menu"}else{"label"}))],"returnByValue":true}),
                        )?;
                        check(&upload.target)?;
                        if allowed["value"] != true {
                            return Err("File input changed".into());
                        }
                        devtools(
                            &p.view.core,
                            "DOM.setFileInputFiles",
                            json!({"objectId":object,"files":[filename]}),
                        )?;
                        Ok(())
                    })();
                    let _ = devtools(
                        &p.view.core,
                        "Runtime.releaseObjectGroup",
                        json!({"objectGroup":GROUP}),
                    );
                    result?;
                    return Ok(json!({"effect":"unverified"}));
                }
                _ => return Err("Unknown upload operation".into()),
            }
            Ok(json!({"accepted":true}))
        })();
        if result.is_err() {
            self.transfer = None;
        }
        result
    }
}
