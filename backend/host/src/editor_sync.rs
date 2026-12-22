//! One-way import into code-server. Only report counts and extension states.
use crate::{Result, command, editor_extensions, local, python_json::Node};
use homelab_versions::{
    editor::{ALLOWED_SETTINGS, FILE_LIMIT as LIMIT, jsonc},
    editor_sync::{REQUEST_LIMIT, Report, Request},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Duration,
};
pub(super) const ROOT: &str = "/srv/appdata/code-server/.local/share/code-server";
const SETTINGS: &str =
    "/srv/appdata/code-server/.local/share/code-server/User/settings.json";
pub(super) const EXTENSIONS: &str =
    "/srv/appdata/code-server/.local/share/code-server/extensions";
const STATE: &str =
    "/srv/appdata/code-server/.local/share/code-server/.homelab-editor.json";
pub(super) fn ensure(ok: bool, reason: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(reason.into()) }
}

/// Keep the layout and ordering of existing, code-server-only settings.
fn render(node: &Node, depth: Option<usize>, out: &mut String) -> Result<()> {
    let line = |out: &mut String, depth: Option<usize>| {
        if let Some(depth) = depth {
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
        }
    };
    let inner = depth.map(|depth| depth + 1);
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::Number(value) => match value.as_f64() {
            // JavaScript has one number type and writes a whole number without a fraction.
            Some(float)
                if value.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 =>
            {
                out.push_str(&format!("{float:.0}"));
            }
            _ => out.push_str(&value.to_string()),
        },
        Node::Text(value) => out.push_str(&serde_json::to_string(value)?),
        Node::List(items) if items.is_empty() => out.push_str("[]"),
        Node::Map(items) if items.is_empty() => out.push_str("{}"),
        Node::List(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, inner);
                render(item, inner, out)?;
            }
            line(out, depth);
            out.push(']');
        }
        Node::Map(items) => {
            out.push('{');
            for (index, (key, item)) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, inner);
                out.push_str(&serde_json::to_string(key)?);
                out.push(':');
                if depth.is_some() {
                    out.push(' ');
                }
                render(item, inner, out)?;
            }
            line(out, depth);
            out.push('}');
        }
    }
    Ok(())
}

type Settings = Vec<(String, Node)>;

struct Merged {
    result: Settings,
    changed: usize,
    removed: usize,
}

/// The local settings with the source's reviewed keys laid over them. A key the importer
/// set earlier and the source no longer has is removed; every other local key stays, and
/// every key keeps its place.
fn merge(current: &Node, upstream: &Settings, previous: &[String]) -> Result<Merged> {
    let current = current.entries().ok_or("Invalid current state")?;
    ensure(
        previous
            .iter()
            .all(|key| ALLOWED_SETTINGS.contains(&key.as_str())),
        "Invalid current state",
    )?;
    let mut result = current.to_vec();
    let before = result.len();
    result.retain(|(key, _)| {
        !previous.contains(key) || upstream.iter().any(|(name, _)| name == key)
    });
    let removed = before - result.len();
    let mut changed = 0;
    for (key, value) in upstream {
        match result.iter_mut().find(|(name, _)| name == key) {
            Some(entry) if entry.1 == *value => (),
            Some(entry) => {
                entry.1 = value.clone();
                changed += 1;
            }
            None => {
                result.push((key.clone(), value.clone()));
                changed += 1;
            }
        }
    }
    Ok(Merged {
        result,
        changed,
        removed,
    })
}

/// The metadata of a file or directory that no symbolic link leads to and `owner` owns.
pub(super) fn safe(path: &str, directory: bool, owner: u32) -> Result<fs::Metadata> {
    let mut cursor = std::path::PathBuf::from("/");
    for component in path.trim_start_matches('/').split('/') {
        cursor.push(component);
        ensure(
            !fs::symlink_metadata(&cursor)?.file_type().is_symlink(),
            "Symbolic path refused",
        )?;
    }
    let found = fs::symlink_metadata(path)?;
    ensure(
        if directory {
            found.is_dir()
        } else {
            found.is_file()
        },
        "Unexpected file type",
    )?;
    ensure(found.uid() == owner, "Unexpected owner")?;
    Ok(found)
}

struct Local {
    found: fs::Metadata,
    bytes: Vec<u8>,
    value: Node,
}

fn read_settings(owner: u32) -> Result<Local> {
    let found = safe(SETTINGS, false, owner)?;
    ensure(found.len() <= LIMIT as u64, "Local settings too large")?;
    let bytes = fs::read(SETTINGS)?;
    let value = jsonc(std::str::from_utf8(&bytes)?)?;
    Ok(Local {
        found,
        bytes,
        value,
    })
}

/// Write beside the target and rename over it, then make the rename durable.
fn atomic(path: &str, bytes: &[u8], mode: u32, owner: u32) -> Result<()> {
    let parent = Path::new(path).parent().ok_or("Unexpected file type")?;
    safe(parent.to_str().ok_or("Unexpected file type")?, true, owner)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".editor-sync-")
        .tempfile_in(parent)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

fn pretty(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Managed {
    keys: Vec<String>,
    extensions: editor_extensions::Manager,
}

/// Only the outer, argument-free operation is in sudoers. The unprivileged
/// transient unit inherits the profile on stdin and exits after this import.
pub(crate) async fn sync() -> Result<Value> {
    ensure(
        local::root() && crate::short_hostname()? == "main",
        "Wrong host or account",
    )?;
    let request: Request = crate::read_bounded(REQUEST_LIMIT)?;
    ensure(request.valid(), "Invalid editor request")?;
    let cmd = command::prepared(
        "/usr/bin/systemd-run",
        [
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--unit=homelab-editor-sync",
            "--uid=code-server",
            "--gid=code-server",
            "--property=RuntimeMaxSec=310",
            "--property=TimeoutStopSec=5",
            "--property=UMask=0077",
            "--property=NoNewPrivileges=true",
            "--property=PrivateTmp=true",
            "--property=ProtectHome=true",
            "--property=ProtectSystem=strict",
            "--property=ProtectKernelTunables=true",
            "--property=ProtectKernelModules=true",
            "--property=ProtectControlGroups=true",
            "--property=RestrictSUIDSGID=true",
            "--property=CapabilityBoundingSet=",
            "--property=ReadWritePaths=/srv/appdata/code-server/.local/share/code-server /srv/appdata/code-server/.cache",
            "/usr/local/libexec/homelab-host",
            "code-server-import",
        ],
        false,
        None,
    )?;
    let (status, out, _) = command::capture_command(
        cmd,
        Some(&serde_json::to_vec(&request)?),
        Duration::from_secs(325),
    )
    .await?;
    ensure(status.success(), "Editor import failed")?;
    let report: Report = serde_json::from_str(&out)?;
    Ok(serde_json::to_value(report)?)
}

pub(crate) async fn import() -> Result<Value> {
    // The entry is read before anything else can replace the static buffer.
    let entry = unsafe { libc::getpwnam(c"code-server".as_ptr()) };
    ensure(!entry.is_null(), "Wrong service account")?;
    let owner = unsafe { (*entry).pw_uid };
    ensure(
        !local::root()
            && crate::short_hostname()? == "main"
            && unsafe { libc::geteuid() } == owner,
        "Run only as unprivileged code-server on Main",
    )?;
    let request: Request = crate::read_bounded(REQUEST_LIMIT)?;
    ensure(request.valid(), "Invalid editor request")?;
    safe(ROOT, true, owner)?;
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(format!("{ROOT}/.homelab-editor.lock"))?;
    lock.try_lock()?;
    let mut managed = if Path::new(STATE).try_exists()? {
        ensure(
            safe(STATE, false, owner)?.len() < LIMIT as u64,
            "Unexpected editor state",
        )?;
        serde_json::from_slice::<Managed>(&fs::read(STATE)?)?
    } else {
        Managed::default()
    };
    let before = read_settings(owner)?;
    let mut report = managed.extensions.apply(&request, owner).await?;
    // Persist ownership even if a simultaneous local settings edit defers the merge.
    atomic(STATE, &pretty(&managed)?, 0o600, owner)?;
    let selected: Settings = request
        .profile
        .settings
        .into_iter()
        .map(|(key, value)| Ok((key, serde_json::from_value(value)?)))
        .collect::<Result<_>>()?;
    let settings = merge(&before.value, &selected, &managed.keys)?;
    let after = read_settings(owner)?;
    ensure(
        after.bytes == before.bytes && after.found.ino() == before.found.ino(),
        "Concurrent local settings write; defer",
    )?;
    if settings.changed > 0 || settings.removed > 0 {
        let mut text = String::new();
        render(&Node::Map(settings.result), Some(0), &mut text)?;
        text.push('\n');
        ensure(text.len() <= LIMIT, "Resulting settings too large")?;
        atomic(
            SETTINGS,
            text.as_bytes(),
            before.found.mode() & 0o777,
            owner,
        )?;
        ensure(
            read_settings(owner)?.bytes == text.as_bytes(),
            "Settings changed during import",
        )?;
    }
    managed.keys = selected.into_iter().map(|(key, _)| key).collect();
    atomic(STATE, &pretty(&managed)?, 0o600, owner)?;
    report.changed = settings.changed;
    report.removed = settings.removed;
    Ok(serde_json::to_value(report)?)
}
