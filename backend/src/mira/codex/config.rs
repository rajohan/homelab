use crate::Error;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Config {
    pub command: PathBuf,
    pub codex_home: PathBuf,
    pub workspace: PathBuf,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Manifest {
    pub version: String,
    pub entries: BTreeMap<String, Option<String>>,
}

pub(super) fn invalid() -> Error {
    Error::precondition("The isolated Mira Codex configuration is invalid.")
}
pub(super) fn invalid_skills() -> Error {
    Error::precondition("The installed Codex skills do not match the reviewed release.")
}

pub(super) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn absent(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(_) => Err(invalid()),
    }
}

pub(super) fn open_regular(path: &Path, maximum: u64) -> Result<fs::File, Error> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let handle = options.open(path).map_err(|_| invalid())?;
    let meta = handle.metadata().map_err(|_| invalid())?;
    if !meta.is_file() || is_link(&meta) || meta.len() > maximum {
        return Err(invalid());
    }
    Ok(handle)
}
pub(in crate::mira) fn read_regular(path: &Path, maximum: u64) -> Result<Vec<u8>, Error> {
    let handle = open_regular(path, maximum)?;
    let length = handle.metadata().map_err(|_| invalid())?.len();
    let mut bytes = Vec::with_capacity(length as usize);
    handle
        .take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.len() as u64 != length {
        return Err(invalid());
    }
    Ok(bytes)
}
pub(super) fn dir(path: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let meta = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(invalid());
    }
    fs::read_dir(path)
        .map_err(|_| invalid())?
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())
}

impl Config {
    pub(super) fn load(path: &Path) -> Result<(Self, Manifest), Error> {
        let mut config: Self = serde_json::from_slice(&read_regular(path, 65_536)?)
            .map_err(|_| invalid())?;
        for p in [
            &mut config.command,
            &mut config.codex_home,
            &mut config.workspace,
        ] {
            if !p.is_absolute() {
                return Err(invalid());
            }
            *p = p.canonicalize().map_err(|_| invalid())?;
        }
        if config.workspace.starts_with(&config.codex_home)
            || config.codex_home.starts_with(&config.workspace)
            || !dir(&config.workspace)?.is_empty()
        {
            return Err(invalid());
        }
        let mut magic = [0; 4];
        fs::File::open(&config.command)
            .and_then(|mut f| f.read_exact(&mut magic))
            .map_err(|_| invalid())?;
        if !matches!(
            magic,
            [0x7f, 0x45, 0x4c, 0x46]
                | [0xcf, 0xfa, 0xed, 0xfe]
                | [0xfe, 0xed, 0xfa, 0xcf]
                | [0xca, 0xfe, 0xba, 0xbe]
                | [0xbe, 0xba, 0xfe, 0xca]
                | [0x4d, 0x5a, _, _]
        ) {
            return Err(invalid());
        }
        for parent in config.workspace.ancestors() {
            for name in [
                ".git",
                ".codex",
                ".agents",
                "AGENTS.md",
                "AGENTS.override.md",
            ] {
                if !absent(&parent.join(name))? {
                    return Err(Error::precondition(
                        "The Mira workspace inherits project configuration.",
                    ));
                }
            }
        }
        for name in ["AGENTS.md", "AGENTS.override.md", ".agents"] {
            if !absent(&config.codex_home.join(name))? {
                return Err(invalid());
            }
        }
        let profile = config.codex_home.join("config.toml");
        if !absent(&profile)?
            && !std::str::from_utf8(&read_regular(&profile, 65_536)?)
                .map_err(|_| invalid())?
                .trim()
                .is_empty()
        {
            return Err(invalid());
        }
        let manifest: Manifest = serde_json::from_slice(&read_regular(
            &config
                .command
                .parent()
                .ok_or_else(invalid)?
                .join("system-skills.json"),
            1_000_000,
        )?)
        .map_err(|_| invalid_skills())?;
        let release: Value =
            serde_json::from_str(include_str!("../../../../package.json"))?;
        if release["dependencies"]["@openai/codex"] != manifest.version
            || !manifest
                .entries
                .keys()
                .any(|key| key.ends_with("/SKILL.md"))
        {
            return Err(invalid_skills());
        }
        config.verify_cache(&manifest)?;
        Ok((config, manifest))
    }

    pub(super) fn process(&self) -> Command {
        let mut command = Command::new(&self.command);
        command
            .current_dir(&self.workspace)
            .env_clear()
            .env("CODEX_HOME", &self.codex_home)
            .env("HOME", &self.codex_home)
            .env("USERPROFILE", &self.codex_home);
        for key in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        #[cfg(windows)]
        {
            command.creation_flags(0x08000000);
        }
        command.kill_on_drop(true).stderr(Stdio::null());
        command
    }

    pub(super) fn verify_cache(&self, manifest: &Manifest) -> Result<(), Error> {
        let root = self.codex_home.join("skills");
        if absent(&root)? {
            return Ok(());
        }
        let children = dir(&root)?;
        if children.iter().any(|e| e.file_name() != ".system") {
            return Err(invalid_skills());
        }
        if children.is_empty() {
            return Ok(());
        }
        let root = root.join(".system");
        let mut stack = vec![(root, String::new())];
        let mut seen = BTreeSet::new();
        while let Some((directory, prefix)) = stack.pop() {
            for e in dir(&directory)? {
                let name = e.file_name().into_string().map_err(|_| invalid_skills())?;
                if prefix.is_empty() && name == ".codex-system-skills.marker" {
                    read_regular(&e.path(), 128)?;
                    continue;
                }
                let mut key = format!("{prefix}{name}");
                let typ = e.file_type().map_err(|_| invalid_skills())?;
                if typ.is_dir() {
                    key.push('/');
                }
                let expected = manifest.entries.get(&key).ok_or_else(invalid_skills)?;
                seen.insert(key.clone());
                match (typ.is_dir(), typ.is_file(), expected) {
                    (true, false, None) => stack.push((e.path(), key)),
                    (false, true, Some(expected)) => {
                        let digest = Sha256::digest(read_regular(&e.path(), 1_000_000)?)
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>();
                        if &digest != expected {
                            return Err(invalid_skills());
                        }
                    }
                    _ => return Err(invalid_skills()),
                }
            }
        }
        if seen.len() != manifest.entries.len() {
            return Err(invalid_skills());
        }
        Ok(())
    }
}

pub(super) const ON: &[&str] =
    &["code_mode", "code_mode_interrupt", "code_mode_tool_search"];
pub(super) const OFF: &[&str] = &[
    "sleep_tool",
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "hooks",
    "computer_use",
    "browser_use",
    "browser_use_external",
    "multi_agent",
    "multi_agent_v2",
    "multi_agent_v2_dynamic_tools",
    "image_generation",
    "view_image",
    "workspace_dependencies",
    "remote_plugin",
    "remote_control",
    "tool_suggest",
    "memories",
];

pub(super) fn safe_config(value: &Value) -> Result<(), Error> {
    let c = &value["config"];
    if c["mcp_servers"].as_object().is_none_or(|m| !m.is_empty())
        || (!c["model_providers"].is_null()
            && c["model_providers"]
                .as_object()
                .is_none_or(|m| !m.is_empty()))
        || c["project_doc_max_bytes"] != 0
        || c["web_search"] != "disabled"
        || c["model_provider"] != "openai"
        || c["cli_auth_credentials_store"] != "file"
        || ON.iter().any(|k| c["features"][*k] != true)
        || OFF.iter().any(|k| c["features"][*k] != false)
        || [
            "instructions",
            "developer_instructions",
            "model_instructions_file",
            "compact_prompt",
            "experimental_compact_prompt_file",
            "model_catalog_json",
            "notify",
            "otel",
            "experimental_thread_store",
            "experimental_thread_store_endpoint",
            "sqlite_home",
        ]
        .iter()
        .any(|k| !c[*k].is_null())
    {
        return Err(invalid());
    }
    for (key, expected) in [
        ("openai_base_url", "https://api.openai.com/v1"),
        ("chatgpt_base_url", "https://chatgpt.com/backend-api"),
    ] {
        if !c[key].is_null()
            && c[key]
                .as_str()
                .is_none_or(|url| url.trim_end_matches('/') != expected)
        {
            return Err(invalid());
        }
    }
    Ok(())
}
