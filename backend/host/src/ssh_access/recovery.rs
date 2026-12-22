//! A local recovery grant for the Terminal service, never a PC enrollment.
//! The host's operator supplies the public identity and the permitted source
//! together with the other private recovery inputs. Nothing comes from the web.
use super::{Change, Outcome, apply, fingerprint};
use homelab_browser::wire::ssh::{ALIASES, ed25519, valid_fingerprint};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read},
    net::Ipv4Addr,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Approval {
    pub(crate) host: String,
    pub(crate) host_fingerprint: String,
    pub(crate) source: Ipv4Addr,
    pub(crate) terminal_key: String,
}

impl Approval {
    pub(crate) fn parse(data: &[u8], host: &str) -> io::Result<Self> {
        if data.len() > 1024 || !ALIASES.contains(&host) {
            return Err(invalid());
        }
        let approved: Self = serde_json::from_slice(data).map_err(|_| invalid())?;
        if approved.host != host
            || !approved.source.is_private()
            || !valid_fingerprint(&approved.host_fingerprint)
            || fingerprint(&approved.terminal_key)
                .is_none_or(|fp| fp == approved.host_fingerprint)
        {
            return Err(invalid());
        }
        Ok(approved)
    }
}

#[derive(PartialEq)]
pub(super) struct Terminal {
    pub(super) key: String,
    source: Ipv4Addr,
    ha: bool,
}

impl Terminal {
    fn new(source: Ipv4Addr, key: &str, ha: bool) -> Option<Self> {
        (source.is_private() && ed25519(key)).then(|| Self {
            source,
            key: key.to_owned(),
            ha,
        })
    }

    pub(super) fn rule(&self) -> String {
        let receiver = if self.ha {
            "/data/homelab-ssh-access"
        } else {
            "/usr/local/libexec/homelab-host ssh-access"
        };
        format!(
            r#"restrict,pty,from="{}",command="if test -t 0; then test -z \"${{SSH_ORIGINAL_COMMAND-}}\" && cd / && exec /bin/bash -l; else exec {receiver}; fi" ssh-ed25519 {}"#,
            self.source, self.key
        )
    }

    pub(super) fn parse(row: &str, ha: bool) -> Option<Self> {
        let (source, rest) = row.strip_prefix("restrict,pty,from=\"")?.split_once('"')?;
        let (_, key) = rest.split_once(" ssh-ed25519 ")?;
        // The caller re-renders the whole file to check the command, options and order.
        Self::new(
            source.parse().ok()?,
            key.strip_suffix(" homelab-terminal")?,
            ha,
        )
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn check_server(approved: &Approval) -> io::Result<()> {
    let path = Path::new("/etc/ssh/ssh_host_ed25519_key.pub");
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 || meta.len() > 4096
    {
        return Err(invalid());
    }
    let text = fs::read_to_string(path)?;
    let mut parts = text.split_ascii_whitespace();
    if parts.next() != Some("ssh-ed25519")
        || parts.next().and_then(fingerprint).as_ref() != Some(&approved.host_fingerprint)
    {
        return Err(invalid());
    }
    Ok(())
}

/// The Linux parent has already switched to the unprivileged operator.
/// The private Home Assistant app has only its own root account.
pub(crate) fn restore(host: &str, ha: bool) -> io::Result<()> {
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    if env::var_os("SSH_ORIGINAL_COMMAND").is_some()
        || (host == "ha") != ha
        || (uid == 0) != ha
    {
        return Err(invalid());
    }
    let mut data = Vec::new();
    io::stdin().take(1025).read_to_end(&mut data)?;
    let approved = Approval::parse(&data, host)?;
    check_server(&approved)?;
    let terminal =
        Terminal::new(approved.source, &approved.terminal_key, ha).ok_or_else(invalid)?;
    let home = Path::new(if ha { "/data" } else { "/home/rajohan" });
    let meta = fs::symlink_metadata(home)?;
    if !meta.is_dir()
        || meta.uid() != uid
        || meta.mode() & 0o022 != 0
        || home.canonicalize()? != home
    {
        return Err(invalid());
    }
    let directory = home.join(".ssh");
    if ha && Path::new("/root/.ssh").canonicalize()? != directory {
        return Err(invalid());
    }
    match fs::DirBuilder::new().mode(0o700).create(&directory) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    match apply(&directory, uid, Change::Restore(terminal)) {
        Ok(Outcome::Ready { .. }) => Ok(()),
        _ => Err(invalid()),
    }
}
