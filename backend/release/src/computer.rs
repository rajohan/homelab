use super::*;
use serde_json::json;
use std::{collections::HashSet, path::PathBuf};

fn qualified(r: &Release, dir: &Path) -> Result<[PathBuf; 3]> {
    let stem = format!("mira-computer-{}-windows-x64", r.version);
    let names = [
        format!("{stem}.zip"),
        format!("{stem}.json"),
        format!("{stem}-setup.exe"),
    ];
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err("Invalid Windows release directory.".into());
    }
    let found = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<HashSet<_>>>()?;
    if found.len() != 3 || !names.iter().all(|n| found.contains(OsStr::new(n))) {
        return Err("Unexpected Windows release assets.".into());
    }
    let paths = names.each_ref().map(|s| dir.join(s));
    let meta = fs::symlink_metadata(&paths[1])?;
    if !meta.is_file() || !(1..=2 * 1024 * 1024).contains(&meta.len()) {
        return Err("Invalid Windows release manifest.".into());
    }
    let m = json(&fs::read(&paths[1])?)?;
    if m["schemaVersion"] != 1
        || m["platform"] != "windows-x64"
        || m["version"] != r.version
        || m["revision"] != r.revision
    {
        return Err("Windows release identity mismatch.".into());
    }
    for (i, key) in [(0, "archive"), (2, "installer")] {
        let (size, sha) = file_digest(&paths[i])?;
        if m[key] != json!({"name":names[i],"size":size,"sha256":sha}) {
            return Err("Windows release digest mismatch.".into());
        }
    }
    Ok(paths)
}
pub(super) async fn publish(r: &Release, dir: &Path) -> Result<()> {
    let assets = qualified(r, dir)?;
    super::publish_assets(r, &assets).await
}
