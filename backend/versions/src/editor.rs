//! The portable subset of the default VS Code profile. Enforced on Windows before
//! transport, by the paired receiver, and by the unprivileged installer on Main.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const PROFILE_LIMIT: usize = 96 * 1024;
pub const MAX_EXTENSIONS: usize = 300;
pub const RETIRED: &str = "nonoroazoro.syncing";
pub const FILE_LIMIT: usize = 1_000_000;
pub const ALLOWED_SETTINGS: [&str; 28] = [
    "workbench.iconTheme",
    "workbench.colorTheme",
    "editor.fontLigatures",
    "editor.fontFamily",
    "editor.fontSize",
    "editor.lineHeight",
    "editor.rulers",
    "editor.defaultFormatter",
    "editor.formatOnSave",
    "editor.codeActionsOnSave",
    "oxc.fixKind",
    "oxc.lint.run",
    "oxc.typeAware",
    "oxc.unusedDisableDirectives",
    "editor.detectIndentation",
    "editor.insertSpaces",
    "editor.tabSize",
    "files.eol",
    "material-icon-theme.activeIconPack",
    "cSpell.userWords",
    "reactSnippets.settings.importReactOnTop",
    "explorer.fileNesting.patterns",
    "tailwindCSS.classAttributes",
    "tailwindCSS.classFunctions",
    "chat.viewSessions.orientation",
    "terminal.integrated.initialHint",
    "files.associations",
    "cSpell.language",
];
/// JSON with comments and trailing commas, as VS Code writes its settings.
pub fn jsonc<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let source: Vec<char> = text.chars().collect();
    let mut clean = String::with_capacity(text.len());
    let (mut string, mut escaped) = (false, false);
    let mut i = 0;
    while i < source.len() {
        let c = source[i];
        if string {
            clean.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                string = false;
            }
        } else if c == '"' {
            string = true;
            clean.push(c);
        } else if c == '/' && source.get(i + 1) == Some(&'/') {
            while i < source.len() && source[i] != '\n' {
                i += 1;
            }
            clean.push('\n');
        } else if c == '/' && source.get(i + 1) == Some(&'*') {
            let end = (i + 2..source.len().saturating_sub(1))
                .find(|at| source[*at] == '*' && source[at + 1] == '/')
                .ok_or("Unterminated JSONC comment")?;
            clean.push(' ');
            i = end + 1;
        } else {
            clean.push(c);
        }
        i += 1;
    }
    if string {
        return Err("Unterminated JSONC string".into());
    }
    // The comments are gone, so a comma before a closing bracket is a trailing one.
    let source: Vec<char> = clean.chars().collect();
    let mut result = String::with_capacity(clean.len());
    (string, escaped) = (false, false);
    for (i, c) in source.iter().copied().enumerate() {
        if string {
            result.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                string = false;
            }
            continue;
        }
        if c == '"' {
            string = true;
        } else if c == ','
            && matches!(
                source[i + 1..].iter().find(|c| !c.is_whitespace()),
                Some(']' | '}')
            )
            && !matches!(
                result.trim_end().as_bytes().last(),
                Some(b'[' | b'{' | b',')
            )
        {
            continue;
        }
        result.push(c);
    }
    Ok(serde_json::from_str(result.trim_start_matches('\u{feff}'))?)
}

/// These IDs enter both a registry URL and a CLI argument. Accept exactly two
/// conservative, canonical segments, without escapes, flags or path syntax.
pub fn extension_id(id: &str) -> bool {
    let part = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
            })
    };
    id.len() <= 128
        && id != RETIRED
        && id.split_once('.').is_some_and(|(a, b)| part(a) && part(b))
}

pub fn version(text: &str) -> bool {
    let (numbers, suffix) = match text.split_once('-') {
        Some((numbers, suffix)) => (numbers, Some(suffix)),
        None => (text, None),
    };
    let parts: Vec<&str> = numbers.split('.').collect();
    text.len() <= 64
        && !text.to_ascii_lowercase().ends_with(".vsix")
        && parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        && suffix.is_none_or(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub settings: BTreeMap<String, Value>,
    pub extensions: BTreeMap<String, String>,
}

impl Profile {
    /// Discard everything else locally, including extension paths and metadata.
    pub fn from_files(settings: &str, index: &str) -> Result<Self> {
        let mut settings: BTreeMap<String, Value> = jsonc(settings)?;
        settings.retain(|key, _| ALLOWED_SETTINGS.contains(&key.as_str()));
        let profile = Self {
            settings,
            extensions: extensions(index)?,
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<()> {
        if self.settings.is_empty()
            || self.settings.len() > ALLOWED_SETTINGS.len()
            || self.extensions.len() > MAX_EXTENSIONS
            || !self
                .extensions
                .iter()
                .all(|(id, v)| extension_id(id) && version(v))
            || serde_json::to_vec(self)?.len() > PROFILE_LIMIT
        {
            return Err("Invalid portable editor profile".into());
        }
        static PRIVATE: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
            r"(?i)[a-z]:[\\/]|\\\\\\\\|https?://|-----BEGIN .*PRIVATE KEY-----|gh[pousr]_[a-z0-9]{20,}|github_pat_|sk-[a-z0-9_-]{20,}|\x00"
        ).expect("static pattern")
        });
        for (key, value) in &self.settings {
            let text = serde_json::to_string(value)?;
            if text.len() > 65_536 || PRIVATE.is_match(&text) || !setting(key, value) {
                return Err("Invalid or private editor setting".into());
            }
        }
        Ok(())
    }
}

/// Both editors store the extension inventory in this format. Never treat a broken
/// index as an empty list or copy the unfiltered entries into the profile.
pub fn extensions(index: &str) -> Result<BTreeMap<String, String>> {
    let entries: Vec<Value> = serde_json::from_str(index.trim_start_matches('\u{feff}'))?;
    if entries.len() > MAX_EXTENSIONS {
        return Err("Invalid extension index".into());
    }
    let mut selected = BTreeMap::new();
    for item in entries {
        let id = item
            .pointer("/identifier/id")
            .and_then(Value::as_str)
            .ok_or("Missing extension ID")?
            .to_ascii_lowercase();
        let v = item["version"]
            .as_str()
            .ok_or("Missing extension version")?;
        if id == RETIRED
            || item.pointer("/metadata/isBuiltin").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        if !extension_id(&id)
            || !version(v)
            || selected.insert(id, v.to_owned()).is_some()
        {
            return Err("Duplicate or invalid extension version".into());
        }
    }
    Ok(selected)
}

fn setting(key: &str, value: &Value) -> bool {
    let strings =
        |v: &Value| v.as_array().is_some_and(|a| a.iter().all(Value::is_string));
    match key {
        "editor.defaultFormatter" => {
            value.is_null()
                || value
                    .as_str()
                    .is_some_and(|id| extension_id(&id.to_ascii_lowercase()))
        }
        "editor.tabSize" | "editor.lineHeight" | "editor.fontSize" => value.is_number(),
        "editor.fontLigatures" => value.is_string() || value.is_boolean(),
        "editor.formatOnSave"
        | "editor.detectIndentation"
        | "editor.insertSpaces"
        | "reactSnippets.settings.importReactOnTop"
        | "terminal.integrated.initialHint"
        | "oxc.typeAware" => value.is_boolean(),
        "editor.rulers" => value.as_array().is_some_and(|a| {
            a.iter().all(|v| {
                v.is_u64()
                    || v.as_object().is_some_and(|r| {
                        r.get("column").is_some_and(Value::is_u64)
                            && r.iter().all(|(key, val)| {
                                key == "column" || key == "color" && val.is_string()
                            })
                    })
            })
        }),
        "editor.codeActionsOnSave" => {
            strings(value)
                || value
                    .as_object()
                    .is_some_and(|o| o.values().all(|v| v.is_boolean() || v.is_string()))
        }
        "files.associations" | "explorer.fileNesting.patterns" => value
            .as_object()
            .is_some_and(|o| o.values().all(Value::is_string)),
        "tailwindCSS.classAttributes"
        | "tailwindCSS.classFunctions"
        | "cSpell.userWords" => strings(value),
        _ => ALLOWED_SETTINGS.contains(&key) && value.is_string(),
    }
}
