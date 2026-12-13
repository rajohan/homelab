use super::*;
use crate::mira::text_page::Index;
use base64::{Engine, engine::general_purpose::STANDARD};
use homelab_workspace::{repo_path, text_ok};
use std::cell::RefCell;

const FILE_LIMIT: usize = 16 << 20;
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TreeQuery {
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    prefix: Option<String>,
    #[schemars(length(max = 4096))]
    after: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FileQuery {
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    #[schemars(length(min = 1, max = 240))]
    path: String,
    #[schemars(range(max = 16777216))]
    offset: Option<usize>,
}

const PAGE_UNITS: usize = 8192;

struct Cached {
    info: Value,
    text: String,
    index: Index,
}
impl Cached {
    fn new(info: Value, text: String) -> Self {
        let index = Index::new(&text);
        Self { info, text, index }
    }

    fn page(&self, offset: usize) -> Result<Value, Error> {
        let page = self
            .index
            .read(&self.text, offset, PAGE_UNITS)
            .ok_or_else(|| Error::bad("Choose a valid UTF-16 offset within the file."))?;
        let mut data = self.info.clone();
        data["status"] = json!("slice");
        data["content"] = json!(page.text);
        data["offset"] = json!(offset);
        data["nextOffset"] = json!(page.next);
        data["length"] = json!(self.index.length);
        Ok(data)
    }
}
tokio::task_local! {static FILE:RefCell<Option<Cached>>;}
pub(in crate::mira) async fn with_cache<T>(work: impl Future<Output = T>) -> T {
    FILE.scope(RefCell::default(), work).await
}

#[derive(Deserialize)]
struct Blob {
    encoding: String,
    size: usize,
    sha: String,
    content: String,
}

impl Reader<'_> {
    pub(super) async fn base_tree(&self, commit: &str) -> Result<git::Tree, Error> {
        if !commit_id(commit) {
            return Err(Error::bad("Choose a full current main commit."));
        }
        self.require_main(commit).await?;
        let entry: git::Commit = self
            .repository(&format!("/git/commits/{commit}"), 4 << 20)
            .await?;
        if entry.sha != commit || !commit_id(&entry.tree.sha) {
            return Err(invalid());
        }
        self.tree_at(&entry.tree.sha).await
    }
    pub(super) async fn tree_at(&self, sha: &str) -> Result<git::Tree, Error> {
        if !commit_id(sha) {
            return Err(invalid());
        }
        let tree: git::Tree = self
            .repository(&format!("/git/trees/{sha}?recursive=1"), 8 << 20)
            .await?;
        if !tree.complete(sha) {
            return Err(invalid());
        }
        Ok(tree)
    }
    pub(super) async fn tree_page(&self, q: TreeQuery) -> Result<Value, Error> {
        if q.prefix.as_ref().is_some_and(|v| !repo_path(v))
            || q.after.as_ref().is_some_and(|v| v.len() > 4096)
        {
            return Err(Error::bad("Invalid tree prefix or continuation."));
        }
        let mut tree = self.base_tree(&q.commit).await?.tree;
        tree.retain(|e| {
            q.prefix.as_ref().is_none_or(|p| {
                &e.path == p
                    || e.path
                        .strip_prefix(p)
                        .is_some_and(|suffix| suffix.starts_with('/'))
            }) && q
                .after
                .as_ref()
                .is_none_or(|a| e.path.encode_utf16().cmp(a.encode_utf16()).is_gt())
        });
        tree.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
        let more = tree.len() > 100;
        tree.truncate(100);
        self.require_main(&q.commit).await?;
        Ok(
            json!({"commit":q.commit,"rows":tree,"nextAfter":tree.last().filter(|_|more).map(|e|&e.path)}),
        )
    }
    pub(super) async fn source_text(
        &self,
        entry: &git::Entry,
        size: usize,
    ) -> Result<String, Error> {
        let encoded = 4 * size.div_ceil(3);
        let limit = encoded + 4 * encoded.div_ceil(60) + 16_384;
        let blob: Blob = self
            .repository(&format!("/git/blobs/{}", entry.sha), limit)
            .await?;
        if blob.encoding != "base64" || blob.size != size || blob.sha != entry.sha {
            return Err(invalid());
        }
        let mut base64 = blob.content;
        base64.retain(|ch| !matches!(ch, '\r' | '\n'));
        if base64.len() != encoded {
            return Err(invalid());
        }
        let bytes = STANDARD.decode(base64.as_bytes()).map_err(|_| invalid())?;
        if bytes.len() != size || git::blob_id(&bytes) != entry.sha {
            return Err(invalid());
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::bad("This repository file is binary."))?;
        if !text_ok(&text) {
            return Err(Error::bad(
                "This repository file contains binary control bytes.",
            ));
        }
        Ok(text)
    }
    pub(super) async fn file(&self, q: FileQuery) -> Result<Value, Error> {
        if !commit_id(&q.commit)
            || !repo_path(&q.path)
            || q.offset.is_some_and(|v| v > FILE_LIMIT)
        {
            return Err(Error::bad("Invalid source file, commit or offset."));
        }
        if let Some(offset) = q.offset
            && let Some(cached) = FILE
                .try_with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .filter(|f| {
                            f.info["commit"] == q.commit && f.info["path"] == q.path
                        })
                        .map(|f| f.page(offset))
                })
                .ok()
                .flatten()
        {
            self.require_main(&q.commit).await?;
            return cached;
        }
        let tree = self.base_tree(&q.commit).await?.tree;
        let entry = tree.iter().find(|e| e.path == q.path);
        let mut guidance = vec!["AGENTS.md".to_string()];
        guidance.extend(
            q.path
                .match_indices('/')
                .map(|(i, _)| format!("{}/AGENTS.md", &q.path[..i])),
        );
        guidance.retain(|path| tree.iter().any(|e| &e.path == path));
        let mut data = json!({"commit":q.commit,"path":q.path,"guidance":guidance});
        match entry {
            None => data["status"] = json!("missing"),
            Some(e) if !e.regular() => data["status"] = json!("unsupported"),
            Some(e)
                if e.size.is_none_or(|s| {
                    s > FILE_LIMIT || s > 65_536 && q.offset.is_none()
                }) =>
            {
                data["status"] = json!("too_large");
                if let Some(size) = e.size {
                    data["bytes"] = json!(size);
                }
                data["nextOffset"] =
                    json!(e.size.filter(|s| *s <= FILE_LIMIT).map(|_| 0));
            }
            Some(e) => {
                let size = e.size.ok_or_else(invalid)?;
                let text = self.source_text(e, size).await?;
                data["mode"] = json!(e.mode);
                data["bytes"] = json!(size);
                data["gitSha"] = json!(e.sha);
                data["sha256"] = json!(crate::ops::sha256(text.as_bytes()));
                if let Some(offset) = q.offset {
                    let cached = Cached::new(data, text);
                    data = cached.page(offset)?;
                    let _ = FILE.try_with(|slot| slot.replace(Some(cached)));
                } else {
                    data["status"] = json!("ready");
                    data["content"] = Value::String(text);
                }
            }
        }
        self.require_main(&q.commit).await?;
        Ok(data)
    }
}
