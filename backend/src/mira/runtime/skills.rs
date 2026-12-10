//! Installed skill packages, the same for every provider. A run's instructions list the
//! packages it may read, and a skill the operator names with `$name` comes with the
//! request. Codex discovers the packages itself and is given its own skill items for the
//! names it knows. Any other provider is given the named skill's SKILL.md from here and
//! reads the rest of a package with `mira_skills_read`. Reading a skill runs none of the
//! scripts it bundles.
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        skills::{self, SkillPackage},
        text_page::Page,
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

/// Skills whose SKILL.md one message brings along at most. Any others it names are
/// listed for the model to read.
const MENTIONS: usize = 4;

/// The packages a run may read: the owner's enabled ones, only those meant for a
/// repository's context when the run is limited to them, and none when the run may not
/// read skills.
pub(in crate::mira) async fn permitted(
    pool: &PgPool,
    principal: &RunPrincipal,
) -> Result<Vec<SkillPackage>, Error> {
    if !principal.allows("mira_skills_read") {
        return Ok(vec![]);
    }
    let mut packages = skills::permitted_packages(pool, principal.owner(), true).await?;
    if principal.repository_skills_only {
        packages.retain(|package| package.repository_context);
    }
    Ok(packages)
}

/// The part of a run's instructions that lists the packages it may read, or `None` when
/// it may read none.
pub(in crate::mira) fn catalog(packages: &[SkillPackage]) -> Option<String> {
    if packages.is_empty() {
        return None;
    }
    let listed = packages
        .iter()
        .map(|package| {
            json!({
                "id": package.id, "title": package.title,
                "description": package.description, "packageHash": package.hash,
            })
        })
        .collect();
    Some(format!(
        "Installed skills you may use: {}. Each one guides a kind of work. When one fits the request, read its SKILL.md with mira_skills_read, giving its id and packageHash, and follow it. Read the files it refers to the same way, by their paths in the package, and follow nextOffset until it is null. Bundled scripts and programs do not run: where a skill relies on one, follow its documented fallback and never say it ran.",
        Value::Array(listed)
    ))
}

/// The names `text` mentions skills by: each `$name` in it, and the other name Codex
/// knows a few of them by.
pub(in crate::mira) fn mentioned(text: &str) -> BTreeSet<&str> {
    static MENTION: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\$([a-zA-Z0-9][a-zA-Z0-9:_-]*)").expect("valid skill mention")
    });
    let mut names: BTreeSet<_> = MENTION
        .captures_iter(text)
        .map(|c| c.get(1).unwrap().as_str())
        .collect();
    // `$intent` opens Intent's entrypoint. Codex names Impeccable after its plugin when
    // the operator copies a mention from it.
    if names.contains("intent") {
        names.insert("intent:intent");
    }
    if names.contains("impeccable:impeccable") {
        names.insert("impeccable");
    }
    names
}

/// The directory that holds a skill's own directory, when `path` is that skill's SKILL.md.
fn root(path: &str) -> Option<&str> {
    let directory = path.strip_suffix("/SKILL.md")?;
    Some(directory.rsplit_once('/').map_or("", |(root, _)| root))
}

/// The name a SKILL.md gives its skill in its front matter.
fn name(source: &str) -> Option<&str> {
    let mut lines = source.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    lines
        .take_while(|line| line.trim_end() != "---")
        .find_map(|line| line.strip_prefix("name:"))
        .map(|name| name.trim().trim_matches(['"', '\'']))
}

/// A package's skills, each by its name and the path of its SKILL.md, as Codex discovers
/// them: every SKILL.md in a directory of its own beside the entrypoint's.
fn package_skills(
    package: &SkillPackage,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let base = root(package.entrypoint);
    package
        .files
        .iter()
        .filter(move |(path, _)| base.is_some() && root(path) == base)
        .filter_map(|(path, source)| Some((name(source)?, path.as_str())))
}

/// The SKILL.md of each skill `text` names, for a provider that does not select skills
/// itself, or `None` when it names none of `packages`. A skill is named by its own name,
/// alone or after its package's id; a name two packages share names neither. Each file is
/// given up to a page, as `mira_skills_read` gives it, and the model reads on from there.
pub(in crate::mira) fn mentions(text: &str, packages: &[SkillPackage]) -> Option<String> {
    let mut named: BTreeMap<String, BTreeSet<(usize, &str)>> = BTreeMap::new();
    for (index, package) in packages.iter().enumerate() {
        for (name, path) in package_skills(package) {
            for key in [name.to_owned(), format!("{}:{name}", package.id)] {
                named.entry(key).or_default().insert((index, path));
            }
        }
    }
    let chosen: BTreeSet<(usize, &str)> = mentioned(text)
        .into_iter()
        .filter_map(|name| named.get(name).filter(|found| found.len() == 1))
        .flatten()
        .copied()
        .collect();
    if chosen.is_empty() {
        return None;
    }
    let mut block = format!(
        "The operator named these installed skills. Use them for the request: the SKILL.md of each follows, up to {} characters of it. Read on from nextOffset, and read the files it refers to, with mira_skills_read, giving the skill's id and packageHash.",
        skills::PAGE
    );
    for &(index, path) in chosen.iter().take(MENTIONS) {
        let package = &packages[index];
        if let Some(page) = Page::read(&package.files[path], 0, skills::PAGE) {
            block.push_str(&format!(
                "\n<skill id={} packageHash={} path={} nextOffset={}>\n{}\n</skill>",
                json!(package.id),
                json!(package.hash),
                json!(path),
                json!(page.next),
                page.text
            ));
        }
    }
    let rest: Vec<_> = chosen
        .iter()
        .skip(MENTIONS)
        .map(|&(index, path)| {
            let package = &packages[index];
            json!({"id": package.id, "packageHash": package.hash, "path": path})
        })
        .collect();
    if !rest.is_empty() {
        block.push_str(&format!(
            "\nAlso named, to read with mira_skills_read: {}",
            Value::Array(rest)
        ));
    }
    Some(block)
}
