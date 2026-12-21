//! Install only on a clean user profile. Trust comes from the paired HTTPS
//! receiver, never from the dashboard document or an SSH first-use prompt.
use super::{Outcome, Prompt};
use crate::{
    desktop::protocol::COMPUTER,
    installation::{known_folder, local_path, package_file},
    worker::{Job, environment},
};
use homelab_browser::wire::ssh::{Hosts, Reply, ed25519};
use std::{
    ffi::OsString,
    fs,
    io::Read,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    Storage::FileSystem::MoveFileW,
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{
            CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTUPINFOW,
            WaitForSingleObject,
        },
    },
    UI::Shell::FOLDERID_Profile,
};

const CONFIG: &str = "config";
const PINS: &str = "known_hosts_homelab";
const PRIVATE: &str = "id_ed25519_home";
const PUBLIC: &str = "id_ed25519_home.pub";
const MISSING: &str = "Install OpenSSH Client in Windows Optional Features first.";
const LOCAL: &str =
    "Check the local .ssh folder and file permissions. Existing files were not replaced.";
const CONFLICT: &str = "This PC has a different SSH configuration or saved host keys. Review the existing files in .ssh.";
const CREDENTIAL: &str =
    "Check the existing id_ed25519_home key pair in .ssh. Homelab never replaces a key.";
const UNAVAILABLE: &str = "Could not verify all SSH hosts. Check the paired connection and the trusted host list on Main.";
const READY: &str = "SSH shortcuts are ready. Server access requires separate approval of id_ed25519_home.pub.";

/// The packaged companion owns the paired credential. It returns only the
/// operator's verified public host set over a private, short-lived pipe.
fn hosts(computer: Uuid) -> Result<Hosts, &'static str> {
    let exe = package_file("mira-computer.exe").map_err(|_| UNAVAILABLE)?;
    let mut job = Job::spawn(
        &exe,
        &["ssh-hosts".into(), COMPUTER.into(), "--supervised".into()],
        true,
    )
    .map_err(|_| UNAVAILABLE)?;
    drop(job.input.take());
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
    Ok(reply.hosts)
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

fn key_pair(dir: &Path) -> Result<bool, &'static str> {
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
        if line.len() > 4096
            || line.lines().count() != 1
            || parts.next() != Some("ssh-ed25519")
            || !parts.next().is_some_and(ed25519)
        {
            return Err(CREDENTIAL);
        }
    }
    Ok(private)
}

fn openssh() -> Result<PathBuf, &'static str> {
    let mut data = [0_u16; 1024];
    let size =
        unsafe { GetSystemDirectoryW(data.as_mut_ptr(), data.len() as u32) } as usize;
    if size == 0 || size >= data.len() {
        return Err(MISSING);
    }
    let dir = PathBuf::from(OsString::from_wide(&data[..size])).join("OpenSSH");
    let exe = dir.join("ssh-keygen.exe");
    if !present(&exe)? || !present(&dir.join("ssh.exe"))? {
        return Err(MISSING);
    }
    Ok(exe)
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn generate(exe: &Path, dir: &Path) -> Result<(), &'static str> {
    let mut args: Vec<u16> = "ssh-keygen.exe -t ed25519 -C homelab -f id_ed25519_home"
        .encode_utf16()
        .chain([0])
        .collect();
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
            return Err("Windows could not start OpenSSH key generation.");
        }
        CloseHandle(process.hThread);
        let mut code = 1;
        let ok = WaitForSingleObject(process.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(process.hProcess, &mut code) != 0
            && code == 0;
        CloseHandle(process.hProcess);
        ok
    };
    if !ok || !key_pair(dir)? {
        return Err("OpenSSH did not finish generating the local key.");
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
    let dir = known_folder(&FOLDERID_Profile)
        .map_err(|_| LOCAL)?
        .join(".ssh");
    let exe = openssh()?;
    let trusted = hosts(computer)?;
    let (config, pins) = render(&trusted);
    let configured = matches(&dir.join(CONFIG), &config)?;
    let verified = matches(&dir.join(PINS), &pins)?;
    let existing = key_pair(&dir)?;
    if configured && verified && existing {
        return Ok(READY);
    }
    if !prompt.confirm(
        if existing {
            "Set up SSH shortcuts for 12 Homelab hosts using the existing id_ed25519_home key? The app will pin their public host keys. Server access is unchanged."
        } else {
            "Set up SSH shortcuts and verified host keys for 12 Homelab hosts? Windows OpenSSH will open a console to create a local Ed25519 key. Choose a passphrase there. Server access requires separate approval."
        },
    )? {
        return Ok("");
    }
    fs::create_dir_all(&dir).map_err(|_| LOCAL)?;
    local_path(&dir, true).map_err(|_| LOCAL)?;
    let temp = tempfile::Builder::new()
        .prefix(".homelab-")
        .tempdir_in(&dir)
        .map_err(|_| LOCAL)?;
    let stage = temp.path();
    if !existing {
        generate(&exe, stage)?;
    }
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
    if !existing {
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
        || !key_pair(&dir)?
    {
        return Err(LOCAL);
    }
    Ok(READY)
}
