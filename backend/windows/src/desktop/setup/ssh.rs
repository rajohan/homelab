//! Install only on a clean or matching profile. Trust comes from the paired HTTPS
//! receiver, never from the dashboard document or an SSH first-use prompt.
mod client;
mod scope;
mod verify;
use super::{Outcome, Prompt};
use crate::{
    desktop::protocol::COMPUTER,
    installation::{known_folder, local_path, package_file},
    worker::{Job, environment},
};
use homelab_browser::wire::{
    desktop::{LocalSsh, SetupReport},
    ssh::{Hosts, Reply, Request, ed25519, fingerprint},
};
use std::{
    fs,
    io::Read,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    Storage::FileSystem::MoveFileW,
    System::Threading::{
        CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
        GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTUPINFOW,
        WaitForSingleObject,
    },
    UI::Shell::FOLDERID_Profile,
};

const CONFIG: &str = "config";
const PINS: &str = "known_hosts_homelab";
const PRIVATE: &str = "id_ed25519_home";
const PUBLIC: &str = "id_ed25519_home.pub";
const LOCAL: &str =
    "Check the local .ssh folder and file permissions. Existing files were not replaced.";
const CONFLICT: &str = "This PC has a different SSH configuration or saved host keys. Review the existing files in .ssh.";
const CREDENTIAL: &str =
    "Check the existing id_ed25519_home key pair in .ssh. Homelab never replaces a key.";
const UNAVAILABLE: &str = "Could not verify all SSH hosts. Check the paired connection and the trusted host list on Main.";
const READY: &str = "SSH shortcuts and the Windows key are ready.";
const LOCKED: &str = "OpenSSH did not unlock this key. Try again on this PC.";

/// Only the signed companion owns the pairing. The public key, when present,
/// travels through an inherited pipe, never the command line or WebView.
fn hosts(computer: Uuid, public_key: Option<String>) -> Result<Reply, &'static str> {
    let exe = package_file("mira-computer.exe").map_err(|_| UNAVAILABLE)?;
    let mut job = Job::spawn(
        &exe,
        &["ssh-hosts".into(), COMPUTER.into(), "--supervised".into()],
        true,
    )
    .map_err(|_| UNAVAILABLE)?;
    serde_json::to_writer(
        job.input.take().ok_or(UNAVAILABLE)?,
        &Request {
            computer,
            public_key,
        },
    )
    .map_err(|_| UNAVAILABLE)?;
    let start = Instant::now();
    while !job.exited().map_err(|_| UNAVAILABLE)? {
        if start.elapsed() > Duration::from_secs(20) {
            return Err(UNAVAILABLE);
        }
        thread::sleep(Duration::from_millis(50));
    }
    if job.exit_code().map_err(|_| UNAVAILABLE)? != 0 {
        return Err(UNAVAILABLE);
    }
    let mut bytes = Vec::new();
    job.output
        .take()
        .ok_or(UNAVAILABLE)?
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() > 4096 {
        return Err(UNAVAILABLE);
    }
    let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    if reply.computer != computer || !reply.hosts.valid() {
        return Err(UNAVAILABLE);
    }
    Ok(reply)
}

fn render(hosts: &Hosts) -> (String, String) {
    let mut config = String::from("# Homelab SSH shortcuts\n");
    let mut pins = String::new();
    for (name, host) in &hosts.0 {
        let aliases = if name == "ha" {
            "homeassistant ha"
        } else {
            name
        };
        let user = if name == "ha" { "root" } else { "rajohan" };
        let aliases = format!("{aliases} {name}.home.rajohan.no");
        config.push_str(&format!(
            "
Host {aliases}
    HostName {ip}
Host {aliases} {ip} {ipv6}
    User {user}
    Port 22
    IdentityFile ~/.ssh/{PRIVATE}
    IdentitiesOnly yes
    PreferredAuthentications publickey
    HostKeyAlias homelab-{name}
    HostKeyAlgorithms ssh-ed25519
    StrictHostKeyChecking yes
    GlobalKnownHostsFile none
    VerifyHostKeyDNS no
    UpdateHostKeys no
    UserKnownHostsFile ~/.ssh/{PINS}
",
            ip = host.address,
            ipv6 = host.ipv6
        ));
        pins.push_str(&format!("homelab-{name} ssh-ed25519 {}\n", host.key));
    }
    (config, pins)
}

fn present(path: &Path) -> Result<bool, &'static str> {
    local_path(path, true).map_err(|_| LOCAL)?;
    if !path.try_exists().map_err(|_| LOCAL)? {
        return Ok(false);
    }
    let m = fs::metadata(path).map_err(|_| LOCAL)?;
    if !m.is_file() || m.len() == 0 {
        return Err(CONFLICT);
    }
    Ok(true)
}

/// Existing material must match byte for byte. Never append to an arbitrary
/// OpenSSH config where Includes or earlier Host rules can change the result.
fn matches(path: &Path, contents: &str) -> Result<bool, &'static str> {
    if !present(path)? {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(contents.len() as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| LOCAL)?;
    if bytes != contents.as_bytes() {
        return Err(CONFLICT);
    }
    Ok(true)
}

fn key_pair(dir: &Path) -> Result<Option<String>, &'static str> {
    // Only inspect private-file metadata. OpenSSH owns the key and its passphrase.
    let private = present(&dir.join(PRIVATE))?;
    let public = dir.join(PUBLIC);
    if present(&public)? != private {
        return Err(CREDENTIAL);
    }
    if private {
        let mut line = String::new();
        fs::File::open(public)
            .and_then(|f| f.take(4097).read_to_string(&mut line))
            .map_err(|_| CREDENTIAL)?;
        let mut parts = line.split_ascii_whitespace();
        let algorithm = parts.next();
        let key = parts.next().filter(|v| ed25519(v)).ok_or(CREDENTIAL)?;
        if line.len() > 4096
            || line.lines().count() != 1
            || algorithm != Some("ssh-ed25519")
        {
            return Err(CREDENTIAL);
        }
        return Ok(Some(key.to_owned()));
    }
    Ok(None)
}

fn profile() -> Result<PathBuf, &'static str> {
    Ok(known_folder(&FOLDERID_Profile)
        .map_err(|_| LOCAL)?
        .join(".ssh"))
}

pub(super) fn inspect(
    computer: Uuid,
    report: &mut SetupReport,
    selection: Option<(String, Vec<String>)>,
    probe_at: Instant,
) -> Result<LocalSsh, &'static str> {
    let dir = profile()?;
    let Some(key) = key_pair(&dir)? else {
        return Ok(LocalSsh::Missing);
    };
    let id = fingerprint(&key).ok_or(CREDENTIAL)?;
    if let Some((expected, aliases)) = selection {
        if id != expected {
            return Err(CREDENTIAL);
        }
        // Keep the selected aliases even if the receiver disconnects before
        // verification. Re-read the pins and agent state after any cooldown.
        scope::save(&id, &aliases)?;
        if let Some(wait) = probe_at.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
            if key_pair(&dir)?.as_ref() != Some(&key) {
                return Err(CREDENTIAL);
            }
        }
    }
    let Some(tools) = client::tools()? else {
        return Ok(LocalSsh::Missing);
    };
    let Reply {
        hosts: mut trusted,
        offer,
        ..
    } = hosts(computer, None)?;
    let (config, pins) = render(&trusted);
    if !matches(&dir.join(CONFIG), &config)? || !matches(&dir.join(PINS), &pins)? {
        return Ok(LocalSsh::Missing);
    }
    if !client::agent()?.ready() || !verify::unlocked(&tools, &dir) {
        return Ok(LocalSsh::Locked);
    }
    scope::filter(&id, &mut trusted)?;
    report.checked_hosts = Some(trusted.0.keys().cloned().collect());
    report.offer = offer.filter(|o| o.fingerprint == id).map(|o| o.id);
    report.fingerprint = Some(id);
    report.accessible = verify::accessible(&tools, &dir, &trusted);
    Ok(LocalSsh::Configured)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn console(exe: &Path, dir: &Path, command: &'static str) -> Result<(), &'static str> {
    let mut args: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as _,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // A fresh visible console with no inherited handles. OpenSSH prompts there,
    // without a passphrase argument, stdin pipe, clipboard or WebView field.
    // Use the worker's allowlist so SSH_ASKPASS and related variables are absent.
    let env = environment();
    let ok = unsafe {
        if CreateProcessW(
            wide(exe).as_ptr(),
            args.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
            env.as_ptr().cast(),
            wide(dir).as_ptr(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err("Windows could not start OpenSSH.");
        }
        CloseHandle(process.hThread);
        let mut code = 1;
        let ok = WaitForSingleObject(process.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(process.hProcess, &mut code) != 0
            && code == 0;
        CloseHandle(process.hProcess);
        ok
    };
    if !ok {
        return Err("OpenSSH did not finish. Try again on this PC.");
    }
    Ok(())
}

fn publish(stage: &Path, dir: &Path, name: &str) -> Result<(), &'static str> {
    let target = dir.join(name);
    let source = stage.join(name);
    if !present(&source)? || present(&target)? {
        return Err(CONFLICT);
    }
    // MoveFileW without replacement keeps a concurrent user-created file intact.
    if unsafe { MoveFileW(wide(&source).as_ptr(), wide(&target).as_ptr()) } == 0 {
        return Err(LOCAL);
    }
    Ok(())
}

pub(super) fn install(prompt: &Prompt, computer: Uuid) -> Outcome {
    let dir = profile()?;
    let trusted = hosts(computer, None)?.hosts;
    let (config, pins) = render(&trusted);
    let configured = matches(&dir.join(CONFIG), &config)?;
    let verified = matches(&dir.join(PINS), &pins)?;
    let existing = key_pair(&dir)?;
    let tools = client::tools()?;
    if configured
        && verified
        && let Some(key) = &existing
        && let Some(tools) = &tools
        && client::agent()?.ready()
        && verify::unlocked(tools, &dir)
    {
        let id = fingerprint(key).ok_or(CREDENTIAL)?;
        if !prompt.confirm(&format!("Request SSH access for this PC?\n\n{id}\n\nOnly this public key goes to Homelab. Select hosts and approve access separately in Settings."))? {
            return Ok("");
        }
        return propose(computer, &dir, key, &trusted);
    }
    let message = if existing.is_some() {
        "Use the existing id_ed25519_home key for 12 verified SSH shortcuts? Windows OpenSSH may ask you to unlock it."
    } else {
        "Create an Ed25519 key and 12 verified SSH shortcuts? Choose a passphrase in OpenSSH, then enter it once more to unlock the key. Homelab will receive only the public key for your approval."
    };
    let mut consent = format!(
        "{message}\n\nThe Windows SSH agent will remember this key after sign-in. This does not grant server access."
    );
    if tools.is_none() || !client::agent()?.ready() {
        consent.push_str("\n\nWindows will ask for administrator approval to install the OpenSSH Client if missing and enable automatic SSH agent startup.");
    }
    if !prompt.confirm(&consent)? {
        return Ok("");
    }
    let tools = client::prepare(prompt)?;
    prompt.check_session()?;
    fs::create_dir_all(&dir).map_err(|_| LOCAL)?;
    local_path(&dir, true).map_err(|_| LOCAL)?;
    let temp = tempfile::Builder::new()
        .prefix(".homelab-")
        .tempdir_in(&dir)
        .map_err(|_| LOCAL)?;
    let stage = temp.path();
    let created = if existing.is_none() {
        console(
            &tools.join("ssh-keygen.exe"),
            stage,
            "ssh-keygen.exe -t ed25519 -C homelab -f id_ed25519_home",
        )?;
        let key = key_pair(stage)?.ok_or(CREDENTIAL)?;
        // Never try logging in with a newly created key before approval.
        scope::save(&fingerprint(&key).ok_or(CREDENTIAL)?, &[])?;
        Some(key)
    } else {
        None
    };
    if !configured {
        fs::write(stage.join(CONFIG), &config).map_err(|_| LOCAL)?;
    }
    if !verified {
        fs::write(stage.join(PINS), &pins).map_err(|_| LOCAL)?;
    }
    // Check again after the interactive prompt. Publish the config last.
    prompt.check_session()?;
    if matches(&dir.join(CONFIG), &config)? != configured
        || matches(&dir.join(PINS), &pins)? != verified
        || key_pair(&dir)? != existing
    {
        return Err(CONFLICT);
    }
    if existing.is_none() {
        publish(stage, &dir, PRIVATE)?;
        publish(stage, &dir, PUBLIC)?;
    }
    if !verified {
        publish(stage, &dir, PINS)?;
    }
    if !configured {
        publish(stage, &dir, CONFIG)?;
    }
    if !matches(&dir.join(CONFIG), &config)?
        || !matches(&dir.join(PINS), &pins)?
        || key_pair(&dir)?.is_none()
    {
        return Err(LOCAL);
    }
    if !verify::unlocked(&tools, &dir) {
        prompt.check_session()?;
        console(
            &tools.join("ssh-add.exe"),
            &dir,
            "ssh-add.exe id_ed25519_home",
        )?;
        prompt.check_session()?;
        if !verify::unlocked(&tools, &dir) {
            return Err(LOCKED);
        }
    }
    if let Some(key) = created {
        prompt.check_session()?;
        return propose(computer, &dir, &key, &trusted);
    }
    Ok(READY)
}

fn propose(computer: Uuid, dir: &Path, key: &str, trusted: &Hosts) -> Outcome {
    let id = fingerprint(key).ok_or(CREDENTIAL)?;
    if key_pair(dir)?.as_deref() != Some(key) {
        return Err(CREDENTIAL);
    }
    let reply = hosts(computer, Some(key.to_owned()))?;
    if render(&reply.hosts) != render(trusted)
        || !reply.offer.is_some_and(|offer| offer.fingerprint == id)
    {
        return Err(UNAVAILABLE);
    }
    Ok(READY)
}
