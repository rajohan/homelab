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
/// Hash a regular file without loading an archive or database dump into memory.
#[cfg(unix)]
pub(crate) fn file_hash(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::{self, Read};
    let mut file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected_regular_file",
        ));
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hex::encode(hash.finalize()));
        }
        hash.update(&buffer[..n]);
    }
}
pub(crate) fn json_hash(value: &Value) -> Result<String> {
    let mut normalized = value.clone();
    normalized.sort_all_objects();
    Ok(bytes_hash(&serde_json::to_vec(&normalized)?))
}
