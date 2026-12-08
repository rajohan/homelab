//! The dashboard worker's SSH identities and registry credentials: taken from the Doppler
//! environment and written to protected memory before Compose starts.
use super::{Outcome, directory, fail};
use crate::python_json::quoted;
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, chown, fchown},
    path::Path,
};

const HOSTS: [&str; 11] = [
    "main",
    "pve",
    "sentinel",
    "adguard",
    "pbs",
    "mesh",
    "monitor",
    "db",
    "edge",
    "nas",
    "nextcloud",
];
const RUNTIME: &str = "/run/homelab-dashboard";
/// The account the worker container runs as.
const WORKER: u32 = 1000;

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_owned()
}

/// Validates every credential, then replaces the worker's files one by one. Returns the
/// environment variables it took them from, which Compose must not inherit.
pub(super) fn deliver() -> Outcome<Vec<String>> {
    let runtime = Path::new(RUNTIME);
    if !directory(runtime, 0, 0o700) {
        return fail("The deployment RAM directory is not root-protected");
    }
    let mut taken = Vec::new();
    let mut files: Vec<(&str, Vec<u8>)> = Vec::new();
    for host in HOSTS {
        let name = format!("HOMELAB_DASHBOARD_UPDATE_{}_SSH_KEY", host.to_uppercase());
        let value = variable(&name);
        if !value.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n")
            || !value.ends_with("\n-----END OPENSSH PRIVATE KEY-----")
            || value.len() > 8192
            || !value.is_ascii()
            || value.contains('\0')
        {
            return Err(format!(
                "The update identity for {host} is missing or invalid"
            ));
        }
        files.push((host, format!("{value}\n").into_bytes()));
        taken.push(name);
    }
    let github = fs::read_to_string("/run/homelab-secrets/github-token")
        .map_err(|_| "GitHub release credential is invalid".to_owned())?;
    let github = github.trim();
    if !(20..=255).contains(&github.len())
        || !github
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return fail("GitHub release credential is invalid");
    }
    files.push(("github-token", github.as_bytes().to_vec()));
    let names = [
        "HOMELAB_DASHBOARD_DOCKER_HUB_USERNAME",
        "HOMELAB_DASHBOARD_DOCKER_HUB_TOKEN",
    ];
    let (username, token) = (variable(names[0]), variable(names[1]));
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-');
    if !(2..=100).contains(&username.len())
        || !username.as_bytes()[0].is_ascii_alphanumeric()
        || !username.bytes().all(plain)
        || !(10..=1024).contains(&token.len())
        || !token.bytes().all(|b| b.is_ascii_graphic())
    {
        return fail("Docker Hub credential is invalid");
    }
    let hub = format!(
        "{{\"username\": {}, \"token\": {}}}",
        quoted(&username),
        quoted(&token)
    );
    files.push(("docker-hub.json", hub.into_bytes()));
    taken.extend(names.map(str::to_owned));

    // Only root reaches the parent. The worker sees the child through a read-only mount.
    let lock = fs::File::open(runtime)
        .map_err(|_| "The deployment RAM directory is not root-protected".to_owned())?;
    lock.lock()
        .map_err(|_| "The deployment RAM directory could not be locked".to_owned())?;
    let keys = runtime.join("updates");
    let io = |_| "The worker identity directory could not be written".to_owned();
    if fs::symlink_metadata(&keys).is_err() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&keys)
            .map_err(io)?;
        chown(&keys, Some(WORKER), Some(WORKER)).map_err(io)?;
    }
    if !directory(&keys, WORKER, 0o700) {
        return fail("The worker identity directory has unexpected ownership");
    }
    for (name, contents) in files {
        let target = keys.join(name);
        match fs::symlink_metadata(&target) {
            Ok(found) => {
                if !found.is_file()
                    || found.uid() != WORKER
                    || found.permissions().mode() & 0o7777 != 0o400
                {
                    return fail("An update identity has unexpected ownership");
                }
                if fs::read(&target).map_err(io)? == contents {
                    continue;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(io(e)),
        }
        let mut staged = tempfile::Builder::new()
            .prefix(".identity-")
            .tempfile_in(&keys)
            .map_err(io)?;
        staged.write_all(&contents).map_err(io)?;
        fchown(staged.as_file(), Some(WORKER), Some(WORKER)).map_err(io)?;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o400))
            .map_err(io)?;
        staged.as_file().sync_all().map_err(io)?;
        staged.persist(&target).map_err(|e| io(e.error))?;
    }
    Ok(taken)
}
