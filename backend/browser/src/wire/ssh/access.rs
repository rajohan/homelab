//! The private protocol between the terminal host and one OpenSSH forced command.
//! No shell text, paths, key options or whole-file replacements cross this boundary.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const COMMAND: &str = "homelab-ssh-access-v1";
pub const MAX_KEYS: usize = 32;

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operation {
    Inspect {},
    Grant { computer: Uuid, key: String },
    Revoke { computer: Uuid, fingerprint: String },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase", deny_unknown_fields)]
pub enum Outcome {
    Ready {
        fingerprints: BTreeMap<String, Uuid>,
    },
    External,
    Conflict,
}
