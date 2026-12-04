//! Match the Windows CodeQL database's extracted sources against the revision being checked.
use super::*;
use std::collections::BTreeMap;
use std::io::Read;
pub(super) fn verify(b: &Build, archive: &Path) -> Result {
    let dir = "backend/windows/src";
    let mut pending = BTreeMap::new();
    fn visit(
        base: &Path,
        path: &Path,
        pending: &mut BTreeMap<String, PathBuf>,
    ) -> Result {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                visit(base, &entry.path(), pending)?;
            } else if entry.path().extension().is_some_and(|e| e == "rs") {
                let path = entry.path();
                let relative = path
                    .strip_prefix(base)?
                    .to_str()
                    .ok_or("Invalid Rust source path")?
                    .replace('\\', "/");
                pending.insert(relative, path);
            }
        }
        Ok(())
    }
    visit(&b.root, &b.root.join(dir), &mut pending)?;
    for target in [
        "bin/capture.rs",
        "capture/mod.rs",
        "bin/consent.rs",
        "consent/mod.rs",
    ] {
        if !pending.contains_key(&format!("{dir}/{target}")) {
            return Err("Missing Windows code scanning input".into());
        }
    }
    let count = pending.len();
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut member = zip.by_index(i)?;
        let name = member.name()?.replace('\\', "/");
        let Some(start) = name.find("backend/windows/src/") else {
            continue;
        };
        if start > 0 && name.as_bytes()[start - 1] != b'/' {
            continue;
        }
        let key = &name[start..];
        if let Some(path) = pending.remove(key) {
            let original = fs::read_to_string(path)?.replace("\r\n", "\n");
            if member.size() > 1_048_576 {
                return Err("Unexpected CodeQL source size".into());
            }
            let mut extracted = String::new();
            member.read_to_string(&mut extracted)?;
            if original.is_empty() || original != extracted.replace("\r\n", "\n") {
                return Err(format!("CodeQL source differs from checkout: {key}").into());
            }
        }
    }
    if !pending.is_empty() {
        return Err(format!(
            "Missing extracted Windows sources: {}",
            pending.keys().cloned().collect::<Vec<_>>().join(", ")
        )
        .into());
    }
    println!("Verified {count} Windows Rust sources in the finalized CodeQL database.");
    Ok(())
}
