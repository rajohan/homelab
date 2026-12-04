use super::config::{dir, invalid_skills, open_regular, read_regular};
use crate::{Error, mira::skills::SkillPackage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Default)]
pub(super) struct Installed {
    pub roots: Vec<PathBuf>,
    pub entries: BTreeSet<PathBuf>,
}

pub(super) type Selections = BTreeMap<String, PathBuf>;

pub(super) fn mentions(text: &str, skills: &Selections) -> Vec<Value> {
    static MENTION: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\$([a-zA-Z0-9][a-zA-Z0-9:_-]*)").expect("valid skill mention")
    });
    let mut names: BTreeSet<_> = MENTION
        .captures_iter(text)
        .map(|c| c.get(1).unwrap().as_str())
        .collect();
    if names.contains("intent") {
        names.insert("intent:intent");
    }
    if names.contains("impeccable:impeccable") {
        names.insert("impeccable");
    }
    names
        .into_iter()
        .filter_map(|name| {
            skills
                .get(name)
                .map(|path| json!({"type":"skill","name":name,"path":path}))
        })
        .collect()
}

fn engine(package: &SkillPackage) -> Result<Option<(PathBuf, &str)>, Error> {
    if package.id != "impeccable" {
        return Ok(None);
    }
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "windows",
        _ => return Err(invalid_skills()),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return Err(invalid_skills()),
    };
    let dir = ".agents/skills/impeccable/scripts";
    let version = package
        .files
        .get(&format!("{dir}/VERSION"))
        .ok_or_else(invalid_skills)?
        .trim();
    let (asset_arch, ext) = if os == "windows" {
        ("x64", ".exe")
    } else {
        (arch, "")
    };
    let asset = format!("impeccable-{os}-{asset_arch}{ext}");
    let sums = package
        .files
        .get(&format!("{dir}/engine-checksums.txt"))
        .ok_or_else(invalid_skills)?;
    let mut sums = sums
        .lines()
        .map(str::split_whitespace)
        .filter_map(|mut row| {
            (row.next() == Some(version) && row.next() == Some(&asset))
                .then(|| row.next())
                .flatten()
        });
    let sum = sums
        .next()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid_skills)?;
    if sums.next().is_some() {
        return Err(invalid_skills());
    }
    Ok(Some((
        PathBuf::from(format!("{dir}/bin/{os}-{arch}/impeccable{ext}")),
        sum,
    )))
}

fn verify_engine(path: &Path, expected: &str) -> Result<(), Error> {
    const MAX: u64 = 128 * 1024 * 1024;
    let file = open_regular(path, MAX)?;
    let meta = file.metadata().map_err(|_| invalid_skills())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(invalid_skills());
        }
    }
    let mut file = file.take(MAX + 1);
    let mut buf = [0_u8; 65536];
    let mut hash = Sha256::new();
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buf).map_err(|_| invalid_skills())?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hash.update(&buf[..read]);
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if size == 0 || size != meta.len() || actual != expected {
        return Err(invalid_skills());
    }
    Ok(())
}

impl Installed {
    /// Codex parses the original SKILL.md files. Only reviewed package directories and
    /// their pinned native executable may participate in process-local discovery.
    pub fn verify(command: &Path, packages: Vec<SkillPackage>) -> Result<Self, Error> {
        let mut installed = Self::default();
        if packages.is_empty() {
            return Ok(installed);
        }
        let root = command.parent().ok_or_else(invalid_skills)?.join("skills");
        let _ = dir(&root)?;
        for package in packages {
            let base = root.join(package.id);
            let skill_root = Path::new(package.entrypoint)
                .parent()
                .and_then(Path::parent)
                .ok_or_else(invalid_skills)?;
            let mut files: BTreeMap<_, _> = package
                .files
                .iter()
                .map(|(p, s)| (PathBuf::from(p), s))
                .collect();
            let mut binary = engine(&package)?;
            let mut directories = BTreeSet::new();
            for path in files.keys().chain(binary.iter().map(|(p, _)| p)) {
                for parent in path.ancestors().skip(1) {
                    directories.insert(parent.to_owned());
                }
            }
            let mut pending = vec![PathBuf::new()];
            while let Some(relative) = pending.pop() {
                for item in dir(&base.join(&relative))? {
                    let key = relative.join(item.file_name());
                    let typ = item.file_type().map_err(|_| invalid_skills())?;
                    if typ.is_dir() && directories.contains(&key) {
                        pending.push(key);
                    } else if typ.is_file()
                        && let Some(source) = files.remove(&key)
                    {
                        if read_regular(&item.path(), source.len() as u64)?
                            != source.as_bytes()
                        {
                            return Err(invalid_skills());
                        }
                        if key.file_name().is_some_and(|n| n == "SKILL.md")
                            && key.parent().and_then(Path::parent) == Some(skill_root)
                        {
                            installed.entries.insert(
                                item.path()
                                    .canonicalize()
                                    .map_err(|_| invalid_skills())?,
                            );
                        }
                    } else if typ.is_file()
                        && binary.as_ref().is_some_and(|(p, _)| p == &key)
                    {
                        verify_engine(&item.path(), binary.take().unwrap().1)?;
                    } else {
                        return Err(invalid_skills());
                    }
                }
            }
            if !files.is_empty() || binary.is_some() {
                return Err(invalid_skills());
            }
            installed.roots.push(base.join(skill_root));
        }
        Ok(installed)
    }
}
