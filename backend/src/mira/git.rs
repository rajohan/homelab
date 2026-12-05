//! Git object identities used by both public release imports and Homelab repository reads.
use homelab_workspace::commit_id;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashSet;

pub(super) const REPOSITORY: &str = "rajohan/homelab";
pub(super) const REPO_ID: u64 = 1_370_070_466;
pub(super) const ACCOUNT_ID: u64 = 264_348_558;

#[derive(Deserialize)]
pub(super) struct Object {
    pub sha: String,
    #[serde(rename = "type")]
    pub kind: String,
}
#[derive(Deserialize)]
pub(super) struct Ref {
    #[serde(rename = "ref")]
    pub name: String,
    pub object: Object,
}
#[derive(Deserialize)]
pub(super) struct Commit {
    pub sha: String,
    pub tree: TreeId,
}
#[derive(Deserialize)]
pub(super) struct TreeId {
    pub sha: String,
}
#[derive(Deserialize)]
pub(super) struct Tree {
    pub sha: String,
    pub truncated: bool,
    pub tree: Vec<Entry>,
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct Entry {
    pub path: String,
    pub sha: String,
    pub mode: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "usize")]
    pub size: Option<usize>,
}
impl Entry {
    pub fn regular(&self) -> bool {
        self.kind == "blob" && matches!(self.mode.as_str(), "100644" | "100755")
    }
}
impl Tree {
    pub fn complete(&self, sha: &str) -> bool {
        let mut paths = HashSet::new();
        self.sha == sha
            && !self.truncated
            && self.tree.len() <= 10_000
            && self.tree.iter().all(|entry| {
                (1..=4096).contains(&entry.path.len())
                    && paths.insert(&entry.path)
                    && commit_id(&entry.sha)
                    && (entry.regular()
                        || matches!(
                            (entry.mode.as_str(), entry.kind.as_str()),
                            ("120000", "blob")
                                | ("040000", "tree")
                                | ("160000", "commit")
                        ))
            })
    }
}
// Git's SHA-1 object name includes the exact byte length and a NUL delimiter.
pub(super) fn blob_id(bytes: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", bytes.len()));
    hash.update(bytes);
    hex::encode(hash.finalize())
}
