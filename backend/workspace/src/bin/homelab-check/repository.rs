use super::{Result, process::Commands};
use homelab_workspace::{Plan, check::ARTIFACT_BYTES, commit_id, repo_path, text_ok};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const GIT: &str = "/usr/bin/git";
pub const OPTIONS: &[&str] = &[
    "--no-replace-objects",
    "--literal-pathspecs",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "credential.helper=",
    "-c",
    "protocol.file.allow=never",
    "-c",
    "http.followRedirects=false",
];

pub struct Checkout<'a> {
    pub cmds: &'a Commands,
    pub root: &'a Path,
}
struct Object {
    mode: String,
    sha: String,
    size: Option<usize>,
}
impl Checkout<'_> {
    async fn git(&self, args: &[&str], input: &[u8], cap: usize) -> Result<Vec<u8>> {
        let argv = [OPTIONS, args].concat();
        let out = self.cmds.run(self.root, GIT, &argv, input, cap).await?;
        if out.code != 0 || out.truncated || out.expired {
            return Err("Git did not finish within the check limits.".into());
        }
        Ok(out.stdout)
    }
    async fn tree(&self) -> Result<BTreeMap<String, Object>> {
        let data = self
            .git(
                &["ls-tree", "-r", "-t", "-l", "-z", "--full-tree", "HEAD"],
                &[],
                8 << 20,
            )
            .await?;
        let mut tree = BTreeMap::new();
        for line in std::str::from_utf8(&data)?.split_terminator('\0') {
            let (head, path) =
                line.split_once('\t').ok_or("Unexpected Git tree record.")?;
            let meta = head.split_ascii_whitespace().collect::<Vec<_>>();
            let [mode, _, sha, size] = meta.as_slice() else {
                return Err("Invalid Git tree metadata.".into());
            };
            if !commit_id(sha) || tree.contains_key(path) {
                return Err("Inconsistent Git tree record.".into());
            }
            tree.insert(
                path.into(),
                Object {
                    mode: (*mode).into(),
                    sha: (*sha).into(),
                    size: if *size == "-" {
                        None
                    } else {
                        Some(size.parse()?)
                    },
                },
            );
        }
        Ok(tree)
    }
    async fn original(
        &self,
        tree: &BTreeMap<String, Object>,
        path: &str,
        limit: usize,
    ) -> Result<Option<(String, String)>> {
        if !repo_path(path)
            || path
                .match_indices('/')
                .any(|(i, _)| tree.get(&path[..i]).is_some_and(|v| v.mode != "040000"))
        {
            return Err("The selected path traverses a non-directory Git entry.".into());
        }
        let Some(entry) = tree.get(path) else {
            return Ok(None);
        };
        if !matches!(entry.mode.as_str(), "100644" | "100755")
            || entry.size.is_none_or(|n| n > limit)
        {
            return Err("Choose a bounded regular text file.".into());
        }
        let bytes = self
            .git(&["cat-file", "blob", &entry.sha], &[], limit)
            .await?;
        if Some(bytes.len()) != entry.size {
            return Err("Git blob size changed.".into());
        }
        let text = String::from_utf8(bytes)?;
        if !text_ok(&text) {
            return Err("The selected source contains binary data.".into());
        }
        Ok(Some((text, entry.mode.clone())))
    }
    pub async fn sources(
        &self,
        commit: &str,
        paths: &[String],
    ) -> Result<(String, String)> {
        let tree = self.tree().await?;
        let all: Vec<_> = tree
            .iter()
            .filter(|(_, o)| o.mode != "040000")
            .map(|(path, _)| path)
            .collect();
        let index = format!(
            "{}\n",
            serde_json::to_string_pretty(
                &json!({"commit":commit,"paths":all,"trust":"untrusted_repository_source"})
            )?
        );
        if index.len() > ARTIFACT_BYTES {
            return Err("The source tree exceeds the result limit.".into());
        }
        let mut seen = BTreeSet::new();
        let mut files = Vec::new();
        for path in paths.iter().filter(|p| seen.insert(p.as_str())) {
            let source = self.original(&tree, path, 256 << 10).await?;
            let record = if let Some((content, mode)) = source {
                json!({"path":path,"sha256":hex::encode(Sha256::digest(content.as_bytes())),"mode":mode,"content":content})
            } else {
                json!({"path":path,"sha256":Value::Null,"mode":Value::Null,"content":Value::Null})
            };
            files.push(record);
        }
        let selected = format!(
            "{}\n",
            serde_json::to_string_pretty(
                &json!({"commit":commit,"files":files,"trust":"untrusted_repository_source"})
            )?
        );
        if selected.len() > ARTIFACT_BYTES {
            return Err("Select fewer source files to fit within one MiB.".into());
        }
        Ok((index, selected))
    }
    pub async fn edits(&self, commit: &str, bytes: &[u8]) -> Result<()> {
        let plan = Plan::parse(bytes, commit)?;
        let tree = self.tree().await?;
        let mut total = 0;
        for edit in plan.into_files() {
            let path = edit.path();
            let original = self.original(&tree, path, 16 << 20).await?;
            let content = edit.resolve(original.as_ref().map(|(s, _)| s.as_str()))?;
            total += original
                .as_ref()
                .map_or(0, |(s, _)| s.len())
                .max(content.as_ref().map_or(0, String::len));
            if total > 32 << 20 {
                return Err("Selected edit sources exceed 32 MiB.".into());
            }
            if let Some(after) = content {
                let blob = self
                    .git(&["hash-object", "-w", "--stdin"], after.as_bytes(), 128)
                    .await?;
                let sha = std::str::from_utf8(&blob)?.trim_end();
                if !commit_id(sha) {
                    return Err("Invalid new Git blob.".into());
                }
                let mode = original
                    .as_ref()
                    .map_or("100644", |(_, mode)| mode.as_str());
                self.git(
                    &["update-index", "--add", "--cacheinfo", mode, sha, path],
                    &[],
                    65536,
                )
                .await?;
            } else {
                self.git(&["update-index", "--force-remove", "--", path], &[], 65536)
                    .await?;
            }
        }
        Ok(())
    }
    pub async fn patch(&self, bytes: &[u8]) -> Result<()> {
        for args in [
            &["apply", "--cached", "--check", "-"][..],
            &["apply", "--cached", "-"],
        ] {
            self.git(args, bytes, 65536).await?;
        }
        Ok(())
    }
    pub async fn diff(&self) -> Result<String> {
        let args = [
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
        ];
        let run = |args: Vec<&'static str>| async move {
            self.cmds
                .run(self.root, GIT, &args, &[], ARTIFACT_BYTES)
                .await
        };
        let mut result = run([OPTIONS, &args].concat()).await?;
        if result.code == 0 && result.truncated {
            // A small edit to a generated single-line file can print megabytes of
            // unchanged text. Git's binary patch records an applicable delta instead.
            // The private checkout is initialized with an empty Git template.
            let info = self.root.join(".git/info");
            tokio::fs::create_dir_all(&info).await?;
            let attributes = info.join("attributes");
            tokio::fs::write(&attributes, b"* -diff\n").await?;
            let compact = run([OPTIONS, &args].concat()).await;
            tokio::fs::remove_file(attributes).await?;
            result = compact?;
        }
        if result.expired || result.code != 0 {
            return Err("Git could not produce the recovery patch.".into());
        }
        if result.truncated {
            return Err("The normalized patch exceeds the recovery limit.".into());
        }
        Ok(String::from_utf8(result.stdout)?)
    }
    pub async fn revision(&self, tree: bool) -> Result<String> {
        let args = if tree {
            &["write-tree"][..]
        } else {
            &["rev-parse", "HEAD"]
        };
        let bytes = self.git(args, &[], 128).await?;
        let sha = std::str::from_utf8(&bytes)?.trim_end();
        if !commit_id(sha) {
            return Err("Git returned an invalid revision.".into());
        }
        Ok(sha.into())
    }
}
