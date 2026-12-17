mod runtime;
#[path = "../../../backend/src/mira/skill_source.rs"]
mod source;

use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const BUNDLE: &str = "apps/mira/src/server/skills/packages.json";
const MAX_FILE: usize = 2 * 1024 * 1024;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const IDS: &[&str] = &[
    "task-tracking",
    "github",
    "here-now",
    "moltbook",
    "frontend-improvement",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
    id: String,
    title: String,
    description: String,
    version: String,
    entrypoint: String,
    integration: Option<String>,
    #[serde(rename = "repositoryContext")]
    _repository_context: bool,
    sources: Vec<String>,
    files: BTreeMap<String, String>,
}

use source::valid_path;
fn text(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.chars().count() <= limit
}

fn validate(packages: &[Package]) -> Result<()> {
    if packages.len() != IDS.len()
        || packages
            .iter()
            .map(|p| p.id.as_str())
            .collect::<BTreeSet<_>>()
            != IDS.iter().copied().collect()
    {
        return Err("Unexpected installed skill IDs.".into());
    }
    let mut bytes = 0;
    for p in packages {
        bytes += p.files.values().map(String::len).sum::<usize>();
        if !text(&p.title, 80)
            || !text(&p.description, 300)
            || !source::version(&p.version)
            || p.integration.as_ref().is_some_and(|s| !text(s, 3000))
            || !(1..=8).contains(&p.sources.len())
            || p.sources.iter().any(|s| {
                !text(s, 500) || !s.starts_with("https://") || url::Url::parse(s).is_err()
            })
            || !(1..=256).contains(&p.files.len())
            || bytes > MAX_BYTES
            || p.files.iter().any(|(key, s)| {
                !valid_path(key) || !(1..=MAX_FILE).contains(&s.len()) || s.contains('\0')
            })
            || p.entrypoint.split('/').next_back() != Some("SKILL.md")
            || !p.files.contains_key(&p.entrypoint)
        {
            return Err(
                format!("Invalid skill metadata or source files for {}.", p.id).into(),
            );
        }
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let packages = serde_json::from_slice::<Vec<Package>>(&fs::read(BUNDLE)?)?;
    validate(&packages)?;
    match args {
        [op] if op == "verify" => {
            println!("Verified all {} skill packages.", packages.len());
            Ok(())
        }
        [op, dir] if op == "runtime" && Path::new(dir).is_absolute() => {
            let manifest: Value = serde_json::from_slice(&fs::read("package.json")?)?;
            runtime::build(&manifest, &packages, Path::new(dir))
        }
        _ => Err(
            "Usage: cargo xtask skills verify | runtime <absolute output directory>"
                .into(),
        ),
    }
}
