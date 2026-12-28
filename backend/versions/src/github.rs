//! Shared GitHub publisher identity and Git file identifiers.
pub mod cli;
use serde_json::Value;
use sha1::{Digest, Sha1};

pub const ACCOUNT_ID: u64 = 264_348_558;
pub const LOGIN: &str = "mira-2026";

pub fn is_mira(user: &Value) -> bool {
    user["id"] == ACCOUNT_ID && user["login"] == LOGIN && user["type"] == "User"
}

// Git's SHA-1 object name includes the exact byte length and a NUL delimiter.
pub fn blob_id(bytes: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", bytes.len()));
    hash.update(bytes);
    hex::encode(hash.finalize())
}
