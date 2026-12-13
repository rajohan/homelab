//! Read-only access to the pinned provider's rollout format, from its latest durable checkpoint.
use super::{Connection, config::open_regular};
use crate::Error;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Component, Path},
    sync::LazyLock,
    time::SystemTime,
};
use tokio::{
    fs::File,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, BufReader, SeekFrom},
};
use uuid::Uuid;

const RECORD: u64 = 36 * 1024 * 1024;
const VISUAL_BYTES: usize = 8 * 1024 * 1024;
const IMAGE_MESSAGE: &str = "[Historical screenshot expired. Use the surrounding observations for context and a fresh observation for the current screen.]";
static INLINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)data:image/[a-z0-9.+-]+;base64,[a-z0-9+/=]{32,}")
        .expect("constant image pattern")
});
pub(super) fn invalid() -> Error {
    Error::precondition("Mira could not verify the saved Codex context.")
}
#[derive(Default)]
pub(super) struct Images {
    count: usize,
    bytes: usize,
}
impl Images {
    pub fn add(&mut self, value: &Value) {
        if let Some(s) = generated(value) {
            self.count += 1;
            self.bytes += s.len();
            return;
        }
        match value {
            Value::String(s) => {
                for image in INLINE.find_iter(s) {
                    self.count += 1;
                    self.bytes += image.len();
                }
            }
            Value::Object(o) => o.values().for_each(|v| self.add(v)),
            Value::Array(a) => a.iter().for_each(|v| self.add(v)),
            _ => {}
        }
    }
}
fn generated(v: &Value) -> Option<&str> {
    if v.get("type")?.as_str()? != "image_generation_call" {
        return None;
    }
    v.get("result")?.as_str().filter(|s| !s.is_empty())
}
fn expire(v: &mut Value) {
    if generated(v).is_some() {
        let mut text = String::from(
            "[Historical generated image pixels expired. Refer to saved conversation attachments for retained images.]",
        );
        if let Some(prompt) = v["revised_prompt"].as_str() {
            text.push_str("\nImage prompt: ");
            text.push_str(&INLINE.replace_all(prompt, IMAGE_MESSAGE));
        }
        *v = json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]});
        return;
    }
    if v.get("type").and_then(Value::as_str) == Some("input_image") {
        *v = json!({"type":"input_text","text":IMAGE_MESSAGE});
        return;
    }
    match v {
        Value::String(s) if s.as_bytes().contains(&b':') => {
            if let std::borrow::Cow::Owned(text) = INLINE.replace_all(s, IMAGE_MESSAGE) {
                *s = text;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(expire),
        Value::Object(o) => o.values_mut().for_each(expire),
        _ => {}
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    payload: Value,
}
fn items(record: Record) -> Result<Vec<Value>, Error> {
    match record.kind.as_str() {
        "response_item" => Ok(vec![record.payload]),
        "compacted" => match record.payload {
            Value::Object(mut o) => match o.remove("replacement_history") {
                Some(Value::Array(items)) => Ok(items),
                _ => Err(invalid()),
            },
            _ => Err(invalid()),
        },
        _ => Ok(vec![]),
    }
}
pub(super) struct History {
    reader: BufReader<File>,
    size: u64,
    modified: SystemTime,
    pub checkpoint: u64,
    images: Images,
    items: std::vec::IntoIter<Value>,
}
impl History {
    pub fn oversized_images(&self) -> bool {
        self.images.bytes > 2 * VISUAL_BYTES
    }
    pub fn needs_replacement(&self) -> bool {
        // At a new operator message, the preceding turn's screenshots have expired.
        self.images.count > 0 || self.size >= 2 * VISUAL_BYTES as u64
    }
    pub fn verified_checkpoint(&self, after: u64) -> bool {
        self.checkpoint > after && self.images.count == 0
    }
    pub async fn read(
        rpc: &mut Connection,
        home: &Path,
        thread: &str,
    ) -> Result<Option<Self>, Error> {
        let r = rpc
            .request("thread/read", json!({"threadId":thread}))
            .await?;
        if r["thread"]["id"] != thread {
            return Err(invalid());
        }
        match &r["thread"]["path"] {
            Value::Null => Ok(None),
            Value::String(path) => {
                Self::open(home, thread, Path::new(path)).await.map(Some)
            }
            _ => Err(invalid()),
        }
    }
    pub(super) async fn open(
        home: &Path,
        thread: &str,
        path: &Path,
    ) -> Result<Self, Error> {
        if Uuid::parse_str(thread)
            .ok()
            .is_none_or(|u| u.to_string() != thread)
            || !path.is_absolute()
            || !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.ends_with(&format!("-{thread}.jsonl")))
        {
            return Err(invalid());
        }
        let home = home.canonicalize().map_err(|_| invalid())?;
        let canonical = path.canonicalize().map_err(|_| invalid())?;
        let mut components = canonical
            .strip_prefix(&home)
            .map_err(|_| invalid())?
            .components();
        if !matches!(components.next(), Some(Component::Normal(s)) if s=="sessions" || s=="archived_sessions")
        {
            return Err(invalid());
        }
        let (file, info) = open_regular(path, u64::MAX)?;
        let mut h = Self {
            reader: BufReader::new(File::from_std(file)),
            size: info.len(),
            modified: info.modified().map_err(|_| invalid())?,
            checkpoint: 0,
            images: Images::default(),
            items: vec![].into_iter(),
        };
        let mut offset = 0;
        let mut data = Vec::new();
        while let Some((r, n)) = h.record(&mut data).await? {
            if offset == 0 && (r.kind != "session_meta" || r.payload["id"] != thread) {
                return Err(invalid());
            }
            if r.kind == "compacted" {
                h.checkpoint = offset;
                h.images = Images::default();
            }
            for item in items(r)? {
                if !item["type"].is_string() {
                    return Err(invalid());
                }
                h.images.add(&item);
            }
            offset += n;
        }
        if offset == 0 || offset != h.size {
            return Err(invalid());
        }
        h.unchanged().await?;
        h.reader
            .seek(SeekFrom::Start(h.checkpoint))
            .await
            .map_err(|_| invalid())?;
        Ok(h)
    }
    async fn record(
        &mut self,
        data: &mut Vec<u8>,
    ) -> Result<Option<(Record, u64)>, Error> {
        data.clear();
        let n = (&mut self.reader)
            .take(RECORD + 1)
            .read_until(b'\n', data)
            .await
            .map_err(|_| invalid())? as u64;
        if n == 0 {
            return Ok(None);
        }
        if n > RECORD || data.pop() != Some(b'\n') {
            return Err(invalid());
        }
        Ok(Some((
            serde_json::from_slice(data).map_err(|_| invalid())?,
            n,
        )))
    }
    async fn unchanged(&self) -> Result<(), Error> {
        let info = self
            .reader
            .get_ref()
            .metadata()
            .await
            .map_err(|_| invalid())?;
        if info.len() != self.size || info.modified().ok() != Some(self.modified) {
            return Err(invalid());
        }
        Ok(())
    }
    /// Never compact between a tool call and its output. Imported history cannot execute tools.
    pub async fn next_batch(&mut self) -> Result<Vec<(Value, usize)>, Error> {
        self.unchanged().await?;
        let mut batch = Vec::new();
        let mut data = Vec::new();
        let mut pending = HashSet::new();
        let mut bytes = 0;
        loop {
            if let Some(mut item) = self.items.next() {
                expire(&mut item);
                match (
                    item["type"].as_str().ok_or_else(invalid)?,
                    item["call_id"].as_str(),
                ) {
                    ("function_call" | "custom_tool_call", Some(id)) => {
                        pending.insert(id.to_owned());
                    }
                    ("function_call_output" | "custom_tool_call_output", Some(id)) => {
                        pending.remove(id);
                    }
                    _ => {}
                }
                data.clear();
                serde_json::to_writer(&mut data, &item)?;
                bytes += data.len();
                if bytes > 32 * 1024 * 1024 {
                    return Err(invalid());
                }
                batch.push((item, data.len()));
                if bytes >= 256 * 1024 && pending.is_empty() {
                    return Ok(batch);
                }
            } else if let Some((r, _)) = self.record(&mut data).await? {
                self.items = items(r)?.into_iter();
            } else {
                self.unchanged().await?;
                if !pending.is_empty() {
                    return Err(invalid());
                }
                return Ok(batch);
            }
        }
    }
}
