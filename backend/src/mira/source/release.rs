use crate::mira::git::{Commit, Object, Ref, Tree, blob_id};
use crate::{Error, ops::http};
use futures_util::{StreamExt, TryStreamExt, stream};
use homelab_workspace::commit_id;
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pin {
    pub version: String,
    pub revision: String,
    pub entrypoint: String,
    pub include: Vec<String>,
    pub update: Feed,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Feed {
    kind: String,
    pub repository: String,
    tag_prefix: String,
    separator: Option<String>,
}
pub(super) struct Release {
    pub tag: String,
    pub revision: String,
    pub content_hash: String,
    pub files: BTreeMap<String, String>,
}
#[derive(Deserialize)]
struct Tag {
    sha: String,
    object: Object,
}
pub(in crate::mira) fn valid_path(path: &str) -> bool {
    path.len() <= 200
        && path.split('/').all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
}

fn invalid() -> Error {
    Error::precondition(
        "The upstream skill release could not be verified against its Git tag and files.",
    )
}
async fn git<T: DeserializeOwned>(repo: &str, route: &str) -> Result<T, Error> {
    let r = http::client()?
        .get(format!("https://api.github.com/repos/{repo}/git/{route}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| {
            Error::precondition(
                "GitHub could not be reached to verify the selected release.",
            )
        })?;
    http::decode(r, 8 * 1024 * 1024).await
}
// The caller supplies only release-owned repository and file paths and a verified full commit.
pub(super) async fn raw(
    repo: &str,
    revision: &str,
    path: &str,
    limit: usize,
) -> Result<Vec<u8>, Error> {
    let url = format!("https://raw.githubusercontent.com/{repo}/{revision}/{path}");
    let client = http::client()?;
    // The URL identifies immutable bytes. Retry a failed connection without changing the pin or TLS policy.
    let mut attempts = 0;
    loop {
        let result = client
            .get(&url)
            .header("Accept-Encoding", "identity")
            .send()
            .await;
        match result {
            Ok(response) if !response.status().is_server_error() || attempts >= 2 => {
                return http::body(response, limit).await;
            }
            Err(error)
                if attempts >= 2 || !(error.is_connect() || error.is_timeout()) =>
            {
                return Err(Error::precondition(&format!(
                    "Could not download {path} from {repo} at its pinned revision."
                )));
            }
            _ => {
                attempts += 1;
                tokio::time::sleep(std::time::Duration::from_millis(150 * attempts))
                    .await;
            }
        }
    }
}
fn includes(root: &str, path: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}
pub(super) async fn read(pin: &Pin, version: &str) -> Result<Release, Error> {
    let separator = pin.update.separator.as_deref().unwrap_or(".");
    let repo = &pin.update.repository;
    let slug = |s: &str| valid_path(s) && !s.contains('/');
    if pin.update.kind != "github"
        || !matches!(separator, "." | "_")
        || repo
            .split_once('/')
            .is_none_or(|(a, b)| !slug(a) || !slug(b))
        || !pin
            .update
            .tag_prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || super::numeric(version).is_none()
        || !valid_path(&pin.entrypoint)
        || !(1..=12).contains(&pin.include.len())
        || !pin.include.iter().all(|s| valid_path(s))
    {
        return Err(Error::bad(
            "The skill release source in the manifest is invalid.",
        ));
    }
    let tag = format!(
        "{}{}",
        pin.update.tag_prefix,
        version.replace('.', separator)
    );
    let reference: Ref = git(repo, &format!("ref/tags/{tag}")).await?;
    if reference.name != format!("refs/tags/{tag}") {
        return Err(invalid());
    }
    let mut target = reference.object;
    for _ in 0..5 {
        if target.kind != "tag" {
            break;
        }
        if !commit_id(&target.sha) {
            return Err(invalid());
        }
        let obj: Tag = git(repo, &format!("tags/{}", target.sha)).await?;
        if obj.sha != target.sha {
            return Err(invalid());
        }
        target = obj.object;
    }
    let revision = target.sha;
    if target.kind != "commit" || !commit_id(&revision) {
        return Err(invalid());
    }
    let commit: Commit = git(repo, &format!("commits/{revision}")).await?;
    if commit.sha != revision || !commit_id(&commit.tree.sha) {
        return Err(invalid());
    }
    let tree: Tree = git(repo, &format!("trees/{}?recursive=1", commit.tree.sha)).await?;
    if !tree.complete(&commit.tree.sha) {
        return Err(Error::precondition(
            "GitHub did not return the complete tree for the selected release.",
        ));
    }
    let entries: Vec<_> = tree
        .tree
        .into_iter()
        .filter(|e| {
            e.kind != "tree" && pin.include.iter().any(|root| includes(root, &e.path))
        })
        .collect();
    let mut paths = HashSet::new();
    let mut total = 0;
    for entry in &entries {
        let size = entry
            .size
            .filter(|n| (1..=2_097_152).contains(n))
            .ok_or_else(invalid)?;
        if !valid_path(&entry.path) || !entry.regular() || !paths.insert(&entry.path) {
            return Err(invalid());
        }
        total += size;
        if paths.len() > 256 || total > 8_388_608 {
            return Err(invalid());
        }
    }
    if !paths.contains(&pin.entrypoint)
        || !pin
            .include
            .iter()
            .all(|root| paths.iter().any(|p| includes(root, p)))
    {
        return Err(invalid());
    }
    let revision_ref = revision.as_str();
    let files = stream::iter(entries)
        .map(|e| async move {
            let size = e.size.ok_or_else(invalid)?;
            let bytes = raw(repo, revision_ref, &e.path, size).await?;
            if bytes.len() != size || bytes.contains(&0) || blob_id(&bytes) != e.sha {
                return Err(Error::precondition(&format!(
                    "The downloaded skill file does not match its Git blob: {}.",
                    e.path
                )));
            }
            let text = String::from_utf8(bytes).map_err(|_| invalid())?;
            Ok::<_, Error>((e.path, text))
        })
        .buffer_unordered(8)
        .try_collect::<BTreeMap<_, _>>()
        .await?;
    let content_hash = super::super::skills::content_hash(&files)?;
    Ok(Release {
        tag,
        revision,
        content_hash,
        files,
    })
}
