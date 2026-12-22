//! Private control plane contract. A paired device supplies a profile only.
//! Approval decisions and the activation ID come from the operator database.
use crate::editor::{MAX_EXTENSIONS, Profile, extension_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Only existing, previously reviewed installations may carry their approval forward.
pub const LEGACY: [&str; 17] = [
    "bradlc.vscode-tailwindcss",
    "christian-kohler.npm-intellisense",
    "codeandstuff.package-json-upgrade",
    "dsznajder.es7-react-js-snippets",
    "editorconfig.editorconfig",
    "fabiospampinato.vscode-monokai-night",
    "formulahendry.auto-rename-tag",
    "mrmlnc.vscode-json5",
    "ms-vscode.hexeditor",
    "naumovs.color-highlight",
    "oderwat.indent-rainbow",
    "oxc.oxc-vscode",
    "pkief.material-icon-theme",
    "qwtel.sqlite-viewer",
    "streetsidesoftware.code-spell-checker",
    "wix.vscode-import-cost",
    "xabikos.javascriptsnippets",
];

pub type Decisions = BTreeMap<String, bool>;
pub const REQUEST_LIMIT: usize = 192 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub activation: String,
    pub initial: bool,
    pub profile: Profile,
    pub decisions: Decisions,
}

impl Request {
    pub fn valid(&self) -> bool {
        self.activation.len() == 64
            && self.activation.bytes().all(|c| c.is_ascii_hexdigit())
            && self.profile.validate().is_ok()
            && self.decisions.len() <= MAX_EXTENSIONS * 2
            && self.decisions.keys().all(|id| extension_id(id))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Waiting,
    Unavailable,
    Restricted,
    Failed,
    Managed,
    Installed,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub changed: usize,
    pub removed: usize,
    pub installed: usize,
    pub uninstalled: usize,
    pub existing: Vec<String>,
    pub extensions: BTreeMap<String, Outcome>,
}
