//! A fresh operator ticket and a local Windows action are both required. Restore
//! missing entries only. Never replace an existing setting or extension version.
use super::{
    FILE_LIMIT, PROFILE_LIMIT, Profile, Receipt, client, installed, known_folder,
    local_path, read,
};
use crate::editor::{extensions, jsonc};
use reqwest_mcp::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{process::Command, time::timeout};
use uuid::Uuid;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_RoamingAppData,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    profile: Profile,
}

pub(super) async fn run(
    http: &Client,
    url: &Url,
    token: &str,
    connection: Uuid,
    grant: Uuid,
) {
    let request =
        |stage: &str| json!({"connectionId":connection,"grant":grant,"restore":stage});
    let Ok(snapshot) = client::post_bounded::<Snapshot>(
        http,
        url.clone(),
        token,
        &request("start"),
        false,
        (4096, PROFILE_LIMIT + 512),
        None,
    )
    .await
    else {
        return;
    };
    let status = timeout(Duration::from_secs(480), apply(snapshot.profile))
        .await
        .unwrap_or("partial");
    let _ =
        client::post::<Receipt>(http, url.clone(), token, &request(status), false).await;
}

async fn apply(profile: Profile) -> &'static str {
    if profile.validate().is_err() {
        return "failed";
    }
    let Ok(Some(exe)) = tokio::task::spawn_blocking(installed).await else {
        return "missing";
    };
    let Ok(Some((index, missing))) =
        tokio::task::spawn_blocking(move || prepare(profile)).await
    else {
        return "failed";
    };
    if missing.is_empty() {
        return "restored";
    }
    let (Some(cli), Some(extensions_dir), Ok(roaming), Ok(local)) = (
        cli_path(&exe),
        index.parent(),
        known_folder(&FOLDERID_RoamingAppData),
        known_folder(&FOLDERID_LocalAppData),
    ) else {
        return "partial";
    };
    // Use the installed CLI entry point directly, without a command shell or
    // parsing executable instructions from code.cmd. Keep arguments bounded.
    for batch in missing.chunks(30) {
        let mut cmd = Command::new(&exe);
        cmd.arg(&cli)
            .arg("--user-data-dir")
            .arg(roaming.join("Code"))
            .arg("--extensions-dir")
            .arg(extensions_dir)
            .arg("--do-not-include-pack-dependencies")
            // The supervised process inherits a deliberately small environment.
            .env("APPDATA", &roaming)
            .env("LOCALAPPDATA", &local)
            .env("ELECTRON_RUN_AS_NODE", "1")
            .env_remove("VSCODE_DEV")
            .current_dir(exe.parent().expect("installed file"))
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (id, v) in batch {
            cmd.arg("--install-extension").arg(format!("{id}@{v}"));
        }
        if cmd.status().await.is_err() {
            break;
        }
    }
    if tokio::task::spawn_blocking(move || {
        let Some(actual) = read(&index, FILE_LIMIT).and_then(|s| extensions(&s).ok())
        else {
            return false;
        };
        missing.iter().all(|(id, v)| actual.get(id) == Some(v))
    })
    .await
    .unwrap_or(false)
    {
        "restored"
    } else {
        "partial"
    }
}

/// VS Code ships either a fixed 'resources' path or a build-specific subdirectory.
fn cli_path(exe: &Path) -> Option<PathBuf> {
    let base = exe.parent()?;
    let suffix = r"resources\app\out\cli.js";
    let path = base.join(suffix);
    if local_path(&path, true).is_ok() && path.is_file() {
        return Some(path);
    }
    let launcher = read(&base.join(r"bin\code.cmd"), 16_384)?;
    let dir = launcher.lines().find_map(|line| {
        line.strip_prefix(r#""%~dp0..\Code.exe" "%~dp0..\"#)?
            .strip_suffix(r#"\resources\app\out\cli.js" %*"#)
    })?;
    if !(7..=40).contains(&dir.len()) || !dir.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let path = base.join(dir).join(suffix);
    local_path(&path, true).ok()?;
    path.is_file().then_some(path)
}

type Missing = (PathBuf, Vec<(String, String)>);

fn prepare(profile: Profile) -> Option<Missing> {
    let index = known_folder(&FOLDERID_Profile)
        .ok()?
        .join(r".vscode\extensions\extensions.json");
    local_path(&index, true).ok()?;
    let existing = if index.try_exists().ok()? {
        extensions(&read(&index, FILE_LIMIT)?).ok()?
    } else {
        // An absent index with a populated directory can be an interrupted update.
        let parent = index.parent()?;
        if parent.try_exists().ok()? && fs::read_dir(parent).ok()?.next().is_some() {
            return None;
        }
        BTreeMap::new()
    };
    let settings = known_folder(&FOLDERID_RoamingAppData)
        .ok()?
        .join(r"Code\User\settings.json");
    merge(&settings, profile.settings)?;
    Some((
        index,
        profile
            .extensions
            .into_iter()
            .filter(|(id, _)| !existing.contains_key(id))
            .collect(),
    ))
}

/// Insert missing keys after the opening brace. Preserve JSONC comments, whitespace
/// and local values, then parse the result again before atomically replacing it.
fn merge(path: &Path, mut additions: BTreeMap<String, Value>) -> Option<()> {
    local_path(path, true).ok()?;
    let existed = path.try_exists().ok()?;
    let original = if existed {
        read(path, FILE_LIMIT)?
    } else {
        "{}".into()
    };
    let mut values: BTreeMap<String, Value> = jsonc(&original).ok()?;
    additions.retain(|k, _| !values.contains_key(k));
    if additions.is_empty() {
        return Some(());
    }
    let mut body = original.trim_start_matches('\u{feff}').trim_start();
    loop {
        if body.starts_with("//") {
            body = body.split_once('\n')?.1.trim_start();
        } else if body.starts_with("/*") {
            body = body.split_once("*/")?.1.trim_start();
        } else {
            break;
        }
    }
    let at = original.len() - body.strip_prefix('{')?.len();
    let mut updated = original.clone();
    let encoded = serde_json::to_string_pretty(&additions).ok()?;
    let comma = if values.is_empty() { "" } else { "," };
    updated.insert_str(
        at,
        &format!("{}{comma}\n", encoded[1..encoded.len() - 1].trim_end()),
    );
    values.extend(additions);
    if updated.len() > FILE_LIMIT
        || jsonc::<BTreeMap<String, Value>>(&updated).ok()? != values
    {
        return None;
    }
    let parent = path.parent()?;
    fs::create_dir_all(parent).ok()?;
    local_path(parent, true).ok()?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).ok()?;
    temp.write_all(updated.as_bytes()).ok()?;
    temp.as_file().sync_all().ok()?;
    if existed {
        if read(path, FILE_LIMIT)? != original {
            return None;
        }
        temp.persist(path).ok()?;
    } else {
        temp.persist_noclobber(path).ok()?;
    }
    (read(path, FILE_LIMIT)? == updated).then_some(())
}
