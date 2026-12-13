//! The fixed-check protocol is shared by queue admission, the container and result collection.
use super::{commit_id, repo_path, valid_hash};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

// Main's fixed check and the operator's permission dialog share these limits.
// Temporary files consume part of the container's memory budget.
pub const SANDBOX_CPUS: u8 = 4;
pub const CHECK_TMP_GIB: u8 = 10;
pub const CHECK_MEMORY_GIB: u8 = CHECK_TMP_GIB + 8;

pub const CHECK_OUTPUTS: [&str; 3] =
    ["check-result.json", "check-log.txt", "changes.txt"];
pub const SOURCE_OUTPUTS: [&str; 4] = [
    "check-result.json",
    "check-log.txt",
    "source-files.json",
    "source-tree.json",
];
pub const RUST_VERSION: &str = env!("HOMELAB_CHECK_RUST_VERSION");
pub const BUN_VERSION: &str = include_str!("../../../.bun-version");
pub const BUN_REVISION: &str = include_str!("../../../.bun-revision");
pub const ARTIFACT_BYTES: usize = 1 << 20;
pub const REPOSITORY: &str = "https://github.com/rajohan/homelab.git";

// The interactive checkout and fixed verifier must use the same Git policy.
pub const GIT: &str = "/usr/bin/git";
pub const GIT_OPTIONS: &[&str] = &[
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

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
pub enum Request {
    Patch {
        id: Uuid,
        commit: String,
        #[serde(deserialize_with = "Option::deserialize")]
        patch_sha256: Option<String>,
    },
    Edits {
        id: Uuid,
        commit: String,
        edits_sha256: String,
    },
    Sources {
        id: Uuid,
        commit: String,
        paths: Vec<String>,
    },
}

impl Request {
    pub fn id(&self) -> Uuid {
        match self {
            Self::Patch { id, .. }
            | Self::Edits { id, .. }
            | Self::Sources { id, .. } => *id,
        }
    }
    pub fn commit(&self) -> &str {
        match self {
            Self::Patch { commit, .. }
            | Self::Edits { commit, .. }
            | Self::Sources { commit, .. } => commit,
        }
    }
    pub fn input(&self) -> Option<(&'static str, &str)> {
        match self {
            Self::Patch {
                patch_sha256: Some(hash),
                ..
            } => Some(("changes.txt", hash)),
            Self::Edits { edits_sha256, .. } => Some(("edits.json", edits_sha256)),
            _ => None,
        }
    }
    pub fn outputs(&self) -> &'static [&'static str] {
        match self {
            Self::Sources { .. } => &SOURCE_OUTPUTS,
            _ => &CHECK_OUTPUTS,
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if !commit_id(self.commit()) || self.input().is_some_and(|(_, s)| !valid_hash(s))
        {
            return Err("Invalid check revision or input digest.");
        }
        if let Self::Sources { paths, .. } = self
            && (paths.len() > 20 || paths.iter().any(|p| !repo_path(p)))
        {
            return Err("Choose up to 20 valid relative text paths.");
        }
        Ok(())
    }
    pub fn validate_input(&self, bytes: Option<&[u8]>) -> Result<(), &'static str> {
        self.validate()?;
        match (self.input(), bytes) {
            (None, None) => Ok(()),
            (Some((_, hash)), Some(data))
                if !data.is_empty()
                    && data.len() <= ARTIFACT_BYTES
                    && hex::encode(Sha256::digest(data)) == hash =>
            {
                Ok(())
            }
            _ => Err("The check input does not match the selected attachment."),
        }
    }
    /// Human-readable command arguments on the durable job. No shell parsing or evaluation.
    pub fn arguments(&self) -> String {
        let mut args = format!("{} {}", self.id(), self.commit());
        match self {
            Self::Patch {
                patch_sha256: Some(s),
                ..
            } => {
                args.push(' ');
                args.push_str(s);
            }
            Self::Patch { .. } => {}
            Self::Edits { edits_sha256, .. } => {
                args.push_str(" --edits ");
                args.push_str(edits_sha256);
            }
            Self::Sources { paths, .. } => {
                args.push_str(" --source");
                for path in paths {
                    args.push_str(&format!(" '{path}'"));
                }
            }
        }
        args
    }
    pub fn from_argv(args: &[&str]) -> Result<Self, &'static str> {
        let [id, commit, tail @ ..] = args else {
            return Err("Missing check ID or revision.");
        };
        let id = Uuid::parse_str(id).map_err(|_| "Invalid check ID.")?;
        let commit = (*commit).to_owned();
        let request = match tail {
            ["--source", paths @ ..] if paths.len() <= 20 => Self::Sources {
                id,
                commit,
                paths: paths.iter().map(|p| (*p).to_owned()).collect(),
            },
            ["--edits", edits] => Self::Edits {
                id,
                commit,
                edits_sha256: (*edits).to_owned(),
            },
            [] | [_] => Self::Patch {
                id,
                commit,
                patch_sha256: tail.first().map(|s| (*s).to_owned()),
            },
            _ => return Err("Invalid fixed check arguments."),
        };
        request.validate()?;
        Ok(request)
    }
    pub fn from_record(args: &str) -> Result<Self, &'static str> {
        let fields = args
            .split(' ')
            .map(|s| {
                s.strip_prefix('\'')
                    .and_then(|v| v.strip_suffix('\''))
                    .unwrap_or(s)
            })
            .collect::<Vec<_>>();
        let request = Self::from_argv(&fields)?;
        if request.arguments() != args {
            return Err("The recorded command is not canonical.");
        }
        Ok(request)
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub request: Request,
    #[serde(deserialize_with = "Option::deserialize")]
    pub input: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub name: String,
    pub text: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Outcome {
    pub exit_code: i32,
    pub files: Vec<Artifact>,
}
impl Outcome {
    pub fn validate(&self, request: &Request) -> Result<(), &'static str> {
        let expected = request.outputs();
        if !matches!(self.exit_code, 0 | 1)
            || self.files.len() != expected.len()
            || self.files.iter().any(|f| f.text.len() > ARTIFACT_BYTES)
            || !expected
                .iter()
                .all(|name| self.files.iter().any(|f| &f.name == name))
        {
            return Err("The check returned a different set of artifacts.");
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Egress {
    pub network_id: String,
    pub proxy_id: String,
    pub proxy_image_id: String,
}
impl Egress {
    pub fn valid(&self) -> bool {
        crate::valid_hash(&self.network_id)
            && crate::valid_hash(&self.proxy_id)
            && self
                .proxy_image_id
                .strip_prefix("sha256:")
                .is_some_and(crate::valid_hash)
    }
}
