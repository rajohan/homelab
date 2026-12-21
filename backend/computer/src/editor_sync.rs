//! Optional, one-way VS Code sync for a supervised Windows connection.
use crate::{
    client,
    editor::{FILE_LIMIT, PROFILE_LIMIT, Profile},
    installation::{editor_grant_path, known_folder, local_path},
};
mod restore;
use reqwest_mcp::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::Duration,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    },
    UI::Shell::{
        FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramFiles,
        FOLDERID_RoamingAppData,
    },
};

/// Open the file itself without following a final reparse point. Do not read across
/// a writer, from redirected shares, or beyond the limit if the file grows.
fn read(path: &Path, limit: usize) -> Option<String> {
    local_path(path, true).ok()?;
    let file = fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.len() > limit as u64
    {
        return None;
    }
    let mut text = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 == meta.len()).then_some(text)
}

fn grant(computer: Uuid, restore: bool) -> Option<Uuid> {
    let path = editor_grant_path(restore).ok()?;
    let value = read(&path, 73)?;
    let (id, nonce) = value.split_once(':')?;
    if Uuid::parse_str(id).ok()? != computer {
        return None;
    }
    if restore {
        fs::remove_file(path).ok()?;
    }
    Uuid::parse_str(nonce).ok()
}

fn installed() -> Option<std::path::PathBuf> {
    [
        known_folder(&FOLDERID_LocalAppData).map(|dir| dir.join("Programs")),
        known_folder(&FOLDERID_ProgramFiles),
    ]
    .into_iter()
    .flatten()
    .find_map(|dir| {
        let exe = dir.join(r"Microsoft VS Code\Code.exe");
        local_path(&exe, true).ok()?;
        let m = fs::metadata(&exe).ok()?;
        (m.is_file() && m.len() > 0).then_some(exe)
    })
}

fn sample() -> Value {
    if installed().is_none() {
        return json!({"issue":"missing"});
    }
    let profile = || {
        let settings = known_folder(&FOLDERID_RoamingAppData)
            .ok()?
            .join(r"Code\User\settings.json");
        let index = known_folder(&FOLDERID_Profile)
            .ok()?
            .join(r".vscode\extensions\extensions.json");
        Profile::from_files(&read(&settings, FILE_LIMIT)?, &read(&index, FILE_LIMIT)?)
            .ok()
    };
    match profile() {
        Some(profile) => json!({"profile":profile}),
        None => json!({"issue":"unreadable"}),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    active: bool,
}

pub(super) async fn run(
    http: &Client,
    origin: &Url,
    token: &str,
    computer: Uuid,
    generation: Uuid,
) {
    let Ok(url) = origin.join("/api/mira/computers/editor-sync") else {
        return;
    };
    let mut inactive = None;
    let mut sent = None;
    let mut candidate = None;
    let mut timer = tokio::time::interval(Duration::from_secs(20));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        if let Ok(Some(ticket)) =
            tokio::task::spawn_blocking(move || grant(computer, true)).await
        {
            restore::run(http, &url, token, generation, ticket).await;
            candidate = None;
            continue;
        }
        let Ok(Some(local)) =
            tokio::task::spawn_blocking(move || grant(computer, false)).await
        else {
            candidate = None;
            continue;
        };
        // Check the current remote opt-in before opening either editor file.
        let probe = json!({"connectionId":generation,"grant":local});
        if inactive == Some(local) {
            continue;
        }
        match client::post::<Receipt>(http, url.clone(), token, &probe, false).await {
            Ok(Receipt { active: true }) => (),
            reply => {
                // A new opt-in always gets a new grant. A transport error does
                // not revoke the one we have.
                if reply.is_ok() {
                    inactive = Some(local);
                }
                candidate = None;
                continue;
            }
        }
        let Ok(mut body) = tokio::task::spawn_blocking(sample).await else {
            candidate = None;
            continue;
        };
        body["connectionId"] = probe["connectionId"].clone();
        body["grant"] = probe["grant"].clone();
        let Ok(bytes) = serde_json::to_vec(&body) else {
            continue;
        };
        let fingerprint = Sha256::digest(bytes);
        // VS Code rewrites its index during an update. Require two consecutive
        // identical samples, and never resend an acknowledged, unchanged profile.
        if candidate.replace(fingerprint) != Some(fingerprint)
            || sent == Some(fingerprint)
        {
            continue;
        }
        if matches!(
            client::post_bounded::<Receipt>(
                http,
                url.clone(),
                token,
                &body,
                false,
                (PROFILE_LIMIT + 512, 4096),
                None
            )
            .await,
            Ok(Receipt { active: true })
        ) {
            sent = Some(fingerprint);
        }
    }
}
