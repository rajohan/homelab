use super::config::{dir, invalid_skills, read_regular};
use crate::{
    Error,
    mira::{runtime::skills::mentioned, skills::SkillPackage},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Installed {
    pub roots: Vec<PathBuf>,
    pub entries: BTreeSet<PathBuf>,
}

pub(super) type Selections = BTreeMap<String, PathBuf>;

/// Codex's own skill items for the skills `text` names that Codex discovered.
pub(super) fn mentions(text: &str, skills: &Selections) -> Vec<Value> {
    mentioned(text)
        .into_iter()
        .filter_map(|name| {
            skills
                .get(name)
                .map(|path| json!({"type":"skill","name":name,"path":path}))
        })
        .collect()
}

impl Installed {
    /// Only reviewed package files may participate in process-local discovery.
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
            let mut directories = BTreeSet::new();
            for path in files.keys() {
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
                    } else {
                        return Err(invalid_skills());
                    }
                }
            }
            if !files.is_empty() {
                return Err(invalid_skills());
            }
            installed.roots.push(base.join(skill_root));
        }
        Ok(installed)
    }
}
