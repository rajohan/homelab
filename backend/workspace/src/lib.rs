//! Shared edit protocol for the offline workspace, checked jobs and publication.
#[cfg(unix)]
pub mod bridge;
#[cfg(unix)]
pub mod broker;
pub mod check;
#[cfg(unix)]
pub mod engine;
#[cfg(unix)]
pub mod retained;
mod splices;
pub mod tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// The moby/profiles release the browser engine's vendored seccomp profile comes from (tag
/// `seccomp/v…`). The dependency check compares it with upstream's releases. It lives here
/// because the engine only builds on Unix and the check builds everywhere.
pub const SECCOMP_VERSION: &str = "0.3.0";

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Splice {
    pub start: u32,
    pub delete_count: u32,
    pub insert: String,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FileEdit {
    Replace(Replace),
    Splice(Spliced),
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Replace {
    path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    before_sha256: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    content: Option<String>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Spliced {
    path: String,
    before_sha256: String,
    splices: Vec<Splice>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    #[schemars(extend("const" = 1))]
    version: u8,
    commit: String,
    files: Vec<FileEdit>,
}

pub fn text_ok(s: &str) -> bool {
    s.bytes()
        .all(|b| b >= 32 || matches!(b, b'\t' | b'\n' | b'\r'))
}
impl FileEdit {
    pub fn path(&self) -> &str {
        match self {
            Self::Replace(f) => &f.path,
            Self::Splice(f) => &f.path,
        }
    }
    fn validate(&self) -> bool {
        match self {
            Self::Replace(f) => {
                f.before_sha256.as_ref().is_none_or(|h| valid_hash(h))
                    && f.content
                        .as_ref()
                        .is_none_or(|s| s.len() <= 262144 && text_ok(s))
            }
            Self::Splice(f) => {
                if !valid_hash(&f.before_sha256) || !(1..=4096).contains(&f.splices.len())
                {
                    return false;
                }
                let mut prev = None;
                for s in &f.splices {
                    if s.start > 16 * 1024 * 1024
                        || s.delete_count > 16 * 1024 * 1024
                        || s.insert.is_empty() && s.delete_count == 0
                        || !text_ok(&s.insert)
                        || prev
                            .is_some_and(|(start, end)| s.start <= start || s.start < end)
                    {
                        return false;
                    }
                    prev = Some((s.start, s.start + s.delete_count));
                }
                true
            }
        }
    }
}
impl Plan {
    pub fn parse(data: &[u8], commit: &str) -> Result<Self, &'static str> {
        if data.is_empty() || data.len() > 1048576 {
            return Err("Invalid edit plan size.");
        }
        let plan: Self =
            serde_json::from_slice(data).map_err(|_| "Invalid structured edit plan.")?;
        if !commit_id(commit)
            || plan.version != 1
            || plan.commit != commit
            || !(1..=20).contains(&plan.files.len())
        {
            return Err("Invalid edit plan version, base commit or file count.");
        }
        let mut paths = HashSet::new();
        for file in &plan.files {
            if !repo_path(file.path()) || !paths.insert(file.path()) || !file.validate() {
                return Err("Invalid edit content or overlapping file paths.");
            }
        }
        if paths
            .iter()
            .any(|p| p.match_indices('/').any(|(i, _)| paths.contains(&p[..i])))
        {
            return Err("Edit paths must not overlap.");
        }
        Ok(plan)
    }
}
pub fn commit_id(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
pub fn repo_path(s: &str) -> bool {
    (1..=240).contains(&s.len())
        && s.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.eq_ignore_ascii_case(".git")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.@()[]$-".contains(&b))
        })
}
pub fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

impl FileEdit {
    pub fn between(path: String, before: Option<&str>, after: Option<&str>) -> Self {
        let hash = before.map(|s| hex::encode(Sha256::digest(s.as_bytes())));
        match (before, hash, after) {
            (Some(old), Some(hash), Some(new)) => Self::Splice(Spliced {
                path,
                before_sha256: hash,
                splices: splices::changes(old, new),
            }),
            (_, hash, content) => Self::Replace(Replace {
                path,
                before_sha256: hash,
                content: content.map(str::to_owned),
            }),
        }
    }
    /// Bind a proposed edit to the bytes actually present at the reviewed commit.
    pub fn resolve(&self, before: Option<&str>) -> Result<Option<String>, &'static str> {
        let hash = before.map(|s| hex::encode(Sha256::digest(s.as_bytes())));
        let fingerprint = match self {
            Self::Replace(f) => f.before_sha256.as_deref(),
            Self::Splice(f) => Some(f.before_sha256.as_str()),
        };
        if hash.as_deref() != fingerprint {
            return Err("Original fingerprint changed.");
        }
        let after = match self {
            Self::Replace(f) => f.content.clone(),
            Self::Splice(f) => {
                let old = before.ok_or("The original file is missing.")?;
                let mut result = String::new();
                let (mut pos, mut units) = (0usize, 0u32);
                for splice in &f.splices {
                    let from = pos;
                    advance(old, &mut pos, &mut units, splice.start)?;
                    result.push_str(&old[from..pos]);
                    result.push_str(&splice.insert);
                    advance(
                        old,
                        &mut pos,
                        &mut units,
                        splice
                            .start
                            .checked_add(splice.delete_count)
                            .ok_or("Invalid edit range.")?,
                    )?;
                    if result.len() > 16 << 20 {
                        return Err("The resulting text exceeds 16 MiB.");
                    }
                }
                result.push_str(&old[pos..]);
                if result.len() > 16 << 20 {
                    return Err("The resulting text exceeds 16 MiB.");
                }
                Some(result)
            }
        };
        if after.as_deref() == before {
            return Err("No content change.");
        }
        Ok(after)
    }
}
impl Plan {
    pub fn into_files(self) -> Vec<FileEdit> {
        self.files
    }

    pub fn document(commit: &str, files: Vec<FileEdit>) -> Result<Vec<u8>, &'static str> {
        let raw = serde_json::to_vec(&Self {
            version: 1,
            commit: commit.into(),
            files,
        })
        .map_err(|_| "Invalid structured edit plan.")?;
        Self::parse(&raw, commit)?;
        Ok(raw)
    }
}

fn advance(
    text: &str,
    pos: &mut usize,
    units: &mut u32,
    end: u32,
) -> Result<(), &'static str> {
    for c in text[*pos..].chars() {
        if *units >= end {
            break;
        }
        *units += c.len_utf16() as u32;
        *pos += c.len_utf8();
    }
    if *units != end {
        return Err("Invalid UTF-16 edit boundary.");
    }
    Ok(())
}
