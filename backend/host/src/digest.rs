use crate::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) fn bytes_hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut value = String::with_capacity(64);
    for byte in bytes {
        write!(value, "{byte:02x}").expect("hex formatting");
    }
    value
}
pub(crate) fn json_hash(value: &Value) -> Result<String> {
    let mut normalized = value.clone();
    normalized.sort_all_objects();
    Ok(bytes_hash(&serde_json::to_vec(&normalized)?))
}
