//! Browser files cross the host pipe in contiguous chunks tied to one approved observation.
use super::{
    page::{Observation, document},
    tabs::{Tab, Tabs, invalid},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Instant,
};
use tempfile::TempDir;
use uuid::Uuid;

const LIMIT: usize = 25 << 20;
const CHUNK: usize = 24 << 10;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Element {
    observation_id: Uuid,
    #[serde(rename = "ref")]
    reference: String,
    chat_origin: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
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
pub(super) struct Part {
    offset: usize,
    data: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offset {
    pub(super) offset: usize,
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
    fn resolve(
        tabs: &mut Tabs,
        seen: Observation,
        element: Element,
        upload: bool,
    ) -> io::Result<Self> {
        if !tabs.control
            || (if upload {
                !tabs.uploads
            } else {
                !tabs.downloads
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
    fn object(&self, tabs: &mut Tabs) -> io::Result<String> {
        let world = self.tab.call(
            &mut tabs.browser,
            "Page.createIsolatedWorld",
            json!({"frameId":self.frame,"worldName":"mira-file-transfer"}),
        )?;
        let result=self.tab.call(&mut tabs.browser,"DOM.resolveNode",json!({"backendNodeId":self.node,"executionContextId":world["executionContextId"]}))?;
        result["object"]["objectId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(invalid)
    }
    fn release(&self, tabs: &mut Tabs, object: &str) {
        let _ = self.tab.call(
            &mut tabs.browser,
            "Runtime.releaseObject",
            json!({"objectId":object}),
        );
    }
    fn upload(&self, tabs: &mut Tabs, path: &Path) -> io::Result<()> {
        let object = self.object(tabs)?;
        let result = (|| -> io::Result<()> {
            let check=self.tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"objectId":object,"returnByValue":true,"arguments":[{"value":self.origin},{"value":self.field}],"functionDeclaration":homelab_browser::renderer::FILE_INPUT}))?;
            if check["result"]["value"] != true {
                return Err(invalid());
            }
            self.tab.call(
                &mut tabs.browser,
                "DOM.setFileInputFiles",
                json!({"objectId":object,"files":[path]}),
            )?;
            Ok(())
        })();
        self.release(tabs, &object);
        result
    }
    fn download(&self, tabs: &mut Tabs) -> io::Result<Vec<u8>> {
        let object = self.object(tabs)?;
        let reply=tabs.browser.file_data(&self.tab.session,json!({"objectId":object,"awaitPromise":true,"returnByValue":true,
            "arguments":[{"value":self.origin},{"value":LIMIT},{"value":self.href},{"value":self.document_only}],"functionDeclaration":homelab_browser::renderer::FILE_LINK}));
        self.release(tabs, &object);
        let reply = reply?;
        let data = reply["result"]["value"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= LIMIT.div_ceil(3) * 4)
            .ok_or_else(invalid)?;
        let bytes = STANDARD.decode(data).map_err(|_| invalid())?;
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(invalid());
        }
        Ok(bytes)
    }
}

struct Upload {
    header: Header,
    root: TempDir,
    file: File,
    offset: usize,
    sha: Sha256,
}
enum Pending {
    Upload(Box<Upload>),
    Download { bytes: Vec<u8>, offset: usize },
}
#[derive(Default)]
pub(super) struct Transfers {
    pending: Option<Pending>,
    staged: Vec<TempDir>,
    upload_bytes: usize,
    downloads: usize,
    download_bytes: usize,
}
impl Transfers {
    pub(super) fn uploading(&self) -> bool {
        matches!(self.pending, Some(Pending::Upload(_)))
    }
    pub(super) fn downloading(&self) -> bool {
        matches!(self.pending, Some(Pending::Download { .. }))
    }
    pub(super) fn start_upload(
        &mut self,
        tabs: &Tabs,
        header: Header,
    ) -> io::Result<Value> {
        let f = &header.file;
        if self.pending.is_some()
            || !tabs.control
            || !tabs.uploads
            || self.staged.len() >= 16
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
        let root = tempfile::Builder::new()
            .prefix("mira-file-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(root.path().join(&f.name))?;
        self.upload_bytes += f.size;
        self.pending = Some(Pending::Upload(Box::new(Upload {
            header,
            root,
            file,
            offset: 0,
            sha: Sha256::new(),
        })));
        Ok(json!({"accepted":true}))
    }
    pub(super) fn upload_part(&mut self, part: Part) -> io::Result<Value> {
        let Some(Pending::Upload(p)) = self.pending.as_mut() else {
            return Err(invalid());
        };
        if part.offset != p.offset || part.data.len() > CHUNK.div_ceil(3) * 4 {
            return Err(invalid());
        }
        let data = STANDARD.decode(part.data).map_err(|_| invalid())?;
        if data.is_empty()
            || data.len() > CHUNK
            || data.len() > p.header.file.size - p.offset
        {
            return Err(invalid());
        }
        p.file.write_all(&data)?;
        p.sha.update(&data);
        p.offset += data.len();
        Ok(json!({"accepted":true}))
    }
    pub(super) fn finish_upload(
        &mut self,
        tabs: &mut Tabs,
        seen: Observation,
    ) -> io::Result<Value> {
        let Some(Pending::Upload(p)) = self.pending.take() else {
            return Err(invalid());
        };
        if p.offset != p.header.file.size
            || hex::encode(p.sha.finalize()) != p.header.file.sha256
        {
            return Err(invalid());
        }
        drop(p.file);
        let target = Target::resolve(tabs, seen, p.header.input, true)?;
        target.upload(tabs, &p.root.path().join(p.header.file.name))?;
        self.staged.push(p.root);
        Ok(json!({"effect":"unverified"}))
    }
    pub(super) fn start_download(
        &mut self,
        tabs: &mut Tabs,
        seen: Observation,
        input: Element,
    ) -> io::Result<Value> {
        if self.pending.is_some() || self.downloads >= 16 {
            return Err(invalid());
        }
        let target = Target::resolve(tabs, seen, input, false)?;
        let bytes = target.download(tabs)?;
        if self.download_bytes + bytes.len() > 100 << 20 {
            return Err(invalid());
        }
        self.downloads += 1;
        self.download_bytes += bytes.len();
        let header =
            json!({"size":bytes.len(),"sha256":hex::encode(Sha256::digest(&bytes))});
        self.pending = Some(Pending::Download { bytes, offset: 0 });
        Ok(header)
    }
    pub(super) fn download_part(&mut self, at: usize) -> io::Result<Value> {
        let Some(Pending::Download { bytes, offset }) = self.pending.as_mut() else {
            return Err(invalid());
        };
        if at != *offset || at >= bytes.len() {
            return Err(invalid());
        }
        *offset = (at + CHUNK).min(bytes.len());
        Ok(json!({"offset":at,"data":STANDARD.encode(&bytes[at..*offset])}))
    }
    pub(super) fn finish_download(&mut self) -> io::Result<Value> {
        match self.pending.take() {
            Some(Pending::Download { bytes, offset }) if offset == bytes.len() => {
                Ok(json!({"accepted":true}))
            }
            _ => Err(invalid()),
        }
    }
}
