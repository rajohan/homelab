use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf};

pub fn content_hash(
    files: &BTreeMap<String, String>,
) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(&files.iter().collect::<Vec<_>>())?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub fn valid_path(path: &str) -> bool {
    path.len() <= 200
        && path.split('/').all(|p| {
            !p.is_empty()
                && !matches!(p, "." | "..")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
}

pub fn version(value: &str) -> bool {
    value.len() <= 40
        && value.split('.').count() == 3
        && value
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

pub const ENGINE_DIR: &str = ".agents/skills/impeccable/scripts";
pub const ENGINE_MAX: u64 = 128 * 1024 * 1024;

/// Resolve the installation path, pinned digest and official release asset.
pub fn engine(
    files: &BTreeMap<String, String>,
) -> Result<(PathBuf, &str, String), &'static str> {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "windows",
        _ => return Err("Unsupported Impeccable engine platform."),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("Unsupported Impeccable engine architecture."),
    };
    let version = files
        .get(&format!("{ENGINE_DIR}/VERSION"))
        .map(|v| v.trim())
        .filter(|v| version(v))
        .ok_or("Invalid Impeccable engine version.")?;
    let (asset_arch, ext) = if platform == "windows" {
        ("x64", ".exe")
    } else {
        (arch, "")
    };
    let asset = format!("impeccable-{platform}-{asset_arch}{ext}");
    let sums = files
        .get(&format!("{ENGINE_DIR}/engine-checksums.txt"))
        .ok_or("Missing Impeccable engine checksums.")?;
    let mut matches = sums
        .lines()
        .map(str::split_whitespace)
        .filter(|fields| fields.clone().take(2).eq([version, &asset]));
    let digest = matches
        .next()
        .and_then(|mut fields| fields.nth(2))
        .filter(|sum| {
            sum.len() == 64
                && sum
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        })
        .ok_or("Missing pinned Impeccable engine checksum.")?;
    if matches.next().is_some() {
        return Err("Duplicate Impeccable engine checksum.");
    }
    Ok((
        PathBuf::from(format!(
            "{ENGINE_DIR}/bin/{platform}-{arch}/impeccable{ext}"
        )),
        digest,
        format!("engine-v{version}/{asset}"),
    ))
}
