use crate::Result;
use regex::{Captures, Regex};
use std::{collections::BTreeMap, sync::LazyLock};

pub(crate) fn replace_images(
    source: &[u8],
    mut pairs: BTreeMap<&str, (&str, usize, usize)>,
) -> Result<Vec<u8>> {
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)^([ \t]+image:[ \t]*)("[^"\r\n]*"|'[^'\r\n]*'|[^\s#'"]+)([ \t]*(?:#[^\r\n]*)?\r?)$"#).expect("literal compose image")
    });
    let source = std::str::from_utf8(source)?;
    let result = IMAGE.replace_all(source, |matched: &Captures<'_>| {
        let literal = &matched[2];
        let quoted = literal.starts_with(['\'', '"']);
        let content = if quoted {
            &literal[1..literal.len() - 1]
        } else {
            literal
        };
        if let Some((after, _, count)) = pairs.get_mut(content) {
            *count += 1;
            let quote = if quoted { &literal[..1] } else { "" };
            format!("{}{quote}{after}{quote}{}", &matched[1], &matched[3])
        } else {
            matched[0].to_owned()
        }
    });
    if pairs.values().any(|(_, required, count)| required != count) {
        return Err("configuration_ambiguous".into());
    }
    Ok(result.as_bytes().to_vec())
}

/// Environment names per service.
pub(crate) type Names = BTreeMap<String, std::collections::BTreeSet<String>>;

/// A mapping header without its trailing comment: `environment: # from the store`
/// gives `environment:`.
fn header(text: &str) -> &str {
    match text.find(" #").or_else(|| text.find("\t#")) {
        Some(at) => text[..at].trim_end_matches([' ', '\t']),
        None => text,
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

struct Block {
    /// The line after the last entry.
    end: usize,
    /// Entry lines by name; only entries written as `NAME:` or `NAME: null` have true.
    entries: BTreeMap<String, (usize, bool)>,
    prefix: String,
    mapping: bool,
}

/// Finds each service's `environment` mapping in Compose text, whether in one file or
/// in several files one after another.
fn environments(lines: &[&str]) -> BTreeMap<String, Block> {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Za-z_][A-Za-z0-9_]*):[ \t]*(null|~)?[ \t]*(?:#.*)?$")
            .expect("literal entry")
    });
    let mut found = BTreeMap::new();
    let (mut services, mut level) = (false, None);
    let mut service: Option<(String, Option<usize>)> = None;
    let mut open: Option<(String, usize)> = None;
    for (number, raw) in lines.iter().enumerate() {
        let line = raw.trim_end_matches('\r');
        let text = line.trim_start_matches([' ', '\t']);
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let depth = indent(line);
        if let Some((name, at)) = &open {
            if depth > *at {
                let block: &mut Block = found.get_mut(name).expect("open block");
                block.end = number + 1;
                if block.prefix.is_empty() {
                    block.prefix = line[..depth].to_owned();
                }
                match text.split_once(':') {
                    Some((key, _)) if !text.starts_with('-') => {
                        let plain = ENTRY.is_match(text);
                        block.entries.insert(key.to_owned(), (number, plain));
                    }
                    _ => block.mapping = false,
                }
                continue;
            }
            open = None;
        }
        if depth == 0 {
            services = header(text) == "services:";
            (level, service) = (None, None);
            continue;
        }
        if !services {
            continue;
        }
        if *level.get_or_insert(depth) == depth {
            service = header(text)
                .strip_suffix(':')
                .map(|name| (name.trim_matches(['"', '\'']).to_owned(), None));
            continue;
        }
        let Some((name, child)) = &mut service else {
            continue;
        };
        if *child.get_or_insert(depth) == depth && header(text) == "environment:" {
            found.entry(name.clone()).or_insert(Block {
                end: number + 1,
                entries: BTreeMap::new(),
                prefix: String::new(),
                mapping: true,
            });
            open = Some((name.clone(), depth));
        }
    }
    found
}

/// The names a Compose source passes through from the environment without a value of
/// its own.
pub(crate) fn passed_through(source: &str) -> Names {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut names = Names::new();
    for (service, block) in environments(&lines) {
        let plain = block.entries.into_iter().filter(|(_, (_, plain))| *plain);
        names
            .entry(service)
            .or_default()
            .extend(plain.map(|(name, _)| name));
    }
    names
}

/// Adds `add` as pass-through names and removes those of `remove` that are written as
/// pass-through names. Returns the text and what was removed.
pub(crate) fn sync_environment(
    source: &[u8],
    add: &Names,
    remove: &Names,
) -> Result<(Vec<u8>, Names)> {
    let source = std::str::from_utf8(source)?;
    let lines: Vec<&str> = source.split('\n').collect();
    let blocks = environments(&lines);
    let mut dropped = std::collections::BTreeSet::new();
    let mut inserted: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut removed = Names::new();
    for (service, names) in remove {
        let Some(block) = blocks.get(service) else {
            continue;
        };
        for name in names {
            if let Some((line, true)) = block.entries.get(name) {
                dropped.insert(*line);
                removed
                    .entry(service.clone())
                    .or_default()
                    .insert(name.clone());
            }
        }
    }
    for (service, names) in add {
        if names.is_empty() {
            continue;
        }
        let block = blocks
            .get(service)
            .filter(|b| b.mapping && !b.prefix.is_empty())
            .ok_or("configuration_ambiguous")?;
        let ending = if lines[block.end - 1].ends_with('\r') {
            "\r"
        } else {
            ""
        };
        for name in names {
            if block.entries.contains_key(name) {
                return Err("configuration_ambiguous".into());
            }
            inserted
                .entry(block.end)
                .or_default()
                .push(format!("{}{name}: null{ending}", block.prefix));
        }
    }
    let mut result: Vec<&str> = Vec::with_capacity(lines.len());
    for (number, line) in lines.iter().enumerate() {
        if let Some(new) = inserted.get(&number) {
            result.extend(new.iter().map(String::as_str));
        }
        if !dropped.contains(&number) {
            result.push(line);
        }
    }
    if let Some(new) = inserted.get(&lines.len()) {
        result.extend(new.iter().map(String::as_str));
    }
    Ok((result.join("\n").into_bytes(), removed))
}
