//! The device credential belongs to one HTTPS origin and stays in the user's OS vault.
use crate::{Result, client};
use chrono::{DateTime, Utc};
use reqwest_mcp::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, IsTerminal, Read},
    time::Duration,
};
use uuid::Uuid;

#[cfg(windows)]
#[path = "pairing/windows.rs"]
mod vault;
#[cfg(target_os = "linux")]
#[path = "pairing/linux.rs"]
mod vault;
#[cfg(not(any(windows, target_os = "linux")))]
#[path = "pairing/unsupported.rs"]
mod vault;

pub(super) const SERVICE: &str = "no.rajohan.homelab.mira.computer";
const INVALID: &str = "The saved computer pairing is invalid. Forget it and pair again.";
const SAVE_FAILED: &str =
    "Pairing could not be saved. Revoke this computer in Settings before pairing again.";

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pairing {
    id: Uuid,
    credential: String,
    expires_at: DateTime<Utc>,
    control_allowed: bool,
}
fn account(origin: &Url) -> String {
    hex::encode(Sha256::digest(
        origin.origin().ascii_serialization().as_bytes(),
    ))
}

pub(crate) fn selector(token: &str, prefix: &str) -> Option<Uuid> {
    let (id, secret) = token.strip_prefix(prefix)?.split_once('.')?;
    let uuid = Uuid::parse_str(id).ok()?;
    (uuid.hyphenated().to_string() == id
        && secret.len() == 43
        && secret
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(uuid)
}

impl Pairing {
    fn validate(&self) -> Result<()> {
        if self.control_allowed
            || selector(&self.credential, "mira_device_") != Some(self.id)
        {
            return Err(INVALID);
        }
        Ok(())
    }
}

pub(crate) async fn credential(origin: &Url) -> Result<(Uuid, String)> {
    let bytes = vault::read(&account(origin))
        .await?
        .ok_or("Pair this computer in Settings.")?;
    if bytes.len() > 1024 {
        return Err(INVALID);
    }
    let record: Pairing = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    record.validate()?;
    // The server renews the lifetime on heartbeats. Local expiry dates from enrollment may be older.
    Ok((record.id, record.credential))
}

fn mutation_lock() -> Result<fs::File> {
    #[cfg(windows)]
    let root = crate::installation::data_directory()?;
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| std::path::PathBuf::from(h).join(".local/state"))
        })
        .filter(|root| root.is_absolute())
        .ok_or("The local user directory is unavailable.")?
        .join("no.rajohan.homelab");
    fs::create_dir_all(&root).map_err(|_| "The local user directory is unavailable.")?;
    let guard = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("computer-pairing.lock"))
        .map_err(|_| "Could not lock computer pairing.")?;
    guard
        .try_lock()
        .map_err(|_| "Another pairing change is in progress.")?;
    Ok(guard)
}

pub(crate) async fn forget(origin: &Url) -> Result<()> {
    let _guard = mutation_lock()?;
    vault::remove(&account(origin)).await?;
    if origin.origin().ascii_serialization() == "https://computer.home.rajohan.no" {
        #[cfg(windows)]
        for restore in [false, true] {
            if let Ok(path) = crate::installation::editor_grant_path(restore) {
                let _ = fs::remove_file(path);
            }
        }
        let retired = client::origin("https://computer.home.rajohan.no:3443")?;
        vault::remove(&account(&retired)).await?;
    }
    println!(
        "Local pairing removed. Revoke the computer in Settings to end existing connections."
    );
    Ok(())
}

async fn read_ticket() -> Result<String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    // Detached so a private input pipe that never supplies a newline cannot delay process exit.
    std::thread::spawn(move || {
        let ticket = if io::stdin().is_terminal() {
            rpassword::prompt_password("Pairing code (hidden): ")
        } else {
            let mut line = String::new();
            io::stdin()
                .lock()
                .take(129)
                .read_line(&mut line)
                .map(|_| line.trim_end_matches(['\r', '\n']).to_owned())
        };
        let _ = send.send(ticket);
    });
    tokio::time::timeout(Duration::from_secs(300), receive)
        .await
        .ok()
        .and_then(|result| result.ok())
        .and_then(|result| result.ok())
        .filter(|token| selector(token, "mira_pair_").is_some())
        .ok_or("Pairing input stopped or invalid.")
}

pub(crate) async fn enroll(origin: &Url) -> Result<()> {
    let _guard = mutation_lock()?;
    let name = account(origin);
    if vault::read(&name).await?.is_some() {
        return Err(
            "This server is already paired. Revoke in Settings and forget locally before replacing it.",
        );
    }
    println!("Pairing with {}", origin.origin().ascii_serialization());
    let token = read_ticket().await?;
    let expected = selector(&token, "mira_pair_").ok_or("Invalid pairing ticket.")?;
    let platform = if cfg!(windows) { "win32" } else { "linux" };
    let metadata = serde_json::json!({"installationId":Uuid::new_v4(),"version":env!("CARGO_PKG_VERSION"),"platform":platform});
    let url = origin
        .join("/api/mira/computers/enroll")
        .map_err(|_| "Invalid computer origin.")?;
    let invalid = "Pairing was not confirmed. Revoke the ticket in Settings and create a new one before retrying.";
    let record: Pairing = client::post(&client::http()?, url, &token, &metadata, false)
        .await
        .map_err(|_| invalid)?;
    record.validate().map_err(|_| invalid)?;
    if record.id != expected || record.expires_at <= Utc::now() {
        return Err(invalid);
    }
    let bytes = serde_json::to_vec(&record).map_err(|_| SAVE_FAILED)?;
    vault::save(&name, &bytes).await.map_err(|_| SAVE_FAILED)?;
    if vault::read(&name)
        .await
        .map_err(|_| SAVE_FAILED)?
        .as_deref()
        != Some(bytes.as_slice())
    {
        return Err(SAVE_FAILED);
    }
    println!("Paired: {}", record.id);
    Ok(())
}
