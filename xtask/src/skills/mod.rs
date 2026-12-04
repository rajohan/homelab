mod runtime;
#[path = "../../../backend/src/mira/skill_source.rs"]
mod source;
mod sync;

use serde::{Deserialize, Serialize};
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
    "agentmail",
    "github",
    "here-now",
    "moltbook",
    "frontend-improvement",
    "impeccable",
    "intent",
];

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
    id: String,
    title: String,
    description: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<String>,
    #[serde(default = "entrypoint")]
    entrypoint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    integration: Option<String>,
    repository_context: bool,
    sources: Vec<String>,
    tools: Vec<String>,
    controls: Vec<String>,
    files: BTreeMap<String, String>,
}

fn entrypoint() -> String {
    "SKILL.md".into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pin {
    version: String,
    revision: String,
    entrypoint: String,
    include: Vec<String>,
    paths: Vec<String>,
    content_hash: String,
    update: Upstream,
}
#[derive(Deserialize)]
struct Upstream {
    repository: String,
    kind: String,
}

use source::valid_path;
fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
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
            || p.revision.as_ref().is_some_and(|s| !hex(s, 40))
            || !(1..=8).contains(&p.sources.len())
            || p.sources.iter().any(|s| {
                !text(s, 500)
                    || !s.starts_with("https://")
                    || reqwest::Url::parse(s).is_err()
            })
            || p.tools.len() > 30
            || p.tools.iter().any(|s| {
                !text(s, 100)
                    || !s.strip_prefix("mira_").is_some_and(|v| {
                        !v.is_empty()
                            && v.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    })
            })
            || p.controls.len() > 8
            || p.controls.iter().any(|s| {
                !text(s, 100)
                    || !s.strip_prefix("integration:").is_some_and(|v| {
                        !v.is_empty()
                            && v.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                    })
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
fn pins(manifest: &Value) -> Result<BTreeMap<String, Pin>> {
    let pins: BTreeMap<String, Pin> =
        serde_json::from_value(manifest["config"]["skills"].clone())?;
    if pins.keys().map(String::as_str).ne(["impeccable", "intent"]) {
        return Err("Unexpected upstream skills.".into());
    }
    for (id, p) in &pins {
        let repo = if id == "impeccable" {
            "pbakaus/impeccable"
        } else {
            "ghaida/intent"
        };
        if p.update.repository != repo
            || p.update.kind != "github"
            || !source::version(&p.version)
            || !hex(&p.revision, 40)
            || !hex(&p.content_hash, 64)
            || !valid_path(&p.entrypoint)
            || p.include.is_empty()
            || p.paths.is_empty()
            || p.include.iter().chain(&p.paths).any(|s| !valid_path(s))
        {
            return Err(format!("Invalid source pin for {id}.").into());
        }
    }
    Ok(pins)
}
fn verify(manifest: &Value, packages: &[Package]) -> Result<()> {
    validate(packages)?;
    for (id, p) in pins(manifest)? {
        let entry = packages
            .iter()
            .find(|e| e.id == id)
            .ok_or("Missing upstream skill.")?;
        if p.version != entry.version
            || Some(&p.revision) != entry.revision.as_ref()
            || p.entrypoint != entry.entrypoint
            || p.paths.iter().any(|s| !entry.files.contains_key(s))
            || source::content_hash(&entry.files)? != p.content_hash
        {
            return Err(format!("{id} does not match its pin in package.json. Run cargo xtask skills sync.").into());
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let manifest_text = fs::read_to_string("package.json")?;
    let manifest: Value = serde_json::from_str(&manifest_text)?;
    let packages = serde_json::from_slice::<Vec<Package>>(&fs::read(BUNDLE)?)?;
    match args {
        [op] if op == "verify" => {
            verify(&manifest,&packages)?;
            println!("Verified all {} skill packages and upstream pins.",packages.len());
            Ok(())
        }
        [op] if op == "sync" => sync::synchronize(manifest_text,manifest,packages),
        [op,dir] if op == "runtime" && Path::new(dir).is_absolute() => {
            verify(&manifest,&packages)?;
            runtime::build(&manifest,&packages,Path::new(dir))
        }
        _ => Err("Usage: cargo xtask skills verify | sync | runtime <absolute output directory>".into())
    }
}
