//! Shared host checks, fixed error categories and atomic writes for private files.
use std::{
    fmt, fs, io,
    io::Write,
    os::unix::fs::{PermissionsExt, fchown},
    path::Path,
};

/// A failure named by fixed text only. No value, command output or path can reach a log
/// or a caller through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fault(pub(crate) &'static str);

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Fault {}
impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        Fault(match error.kind() {
            io::ErrorKind::NotFound => "FileNotFoundError",
            io::ErrorKind::PermissionDenied => "PermissionError",
            io::ErrorKind::WouldBlock => "BlockingIOError",
            _ => "OSError",
        })
    }
}
impl From<serde_json::Error> for Fault {
    fn from(_: serde_json::Error) -> Self {
        Fault("JSONDecodeError")
    }
}
impl From<std::string::FromUtf8Error> for Fault {
    fn from(_: std::string::FromUtf8Error) -> Self {
        Fault("UnicodeDecodeError")
    }
}

/// This tool's own file, or where it is installed when that file was replaced meanwhile.
pub(crate) fn host_tool() -> String {
    std::env::current_exe()
        .ok()
        .filter(|path| path.is_file())
        .and_then(|path| path.to_str().map(str::to_owned))
        .unwrap_or_else(|| "/usr/local/libexec/homelab-host".to_owned())
}

pub(crate) fn root() -> bool {
    // geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

pub(crate) fn gid(name: &str) -> Option<u32> {
    let name = std::ffi::CString::new(name).ok()?;
    // The entry is copied out before anything else can call into the group database:
    // the host tool runs on one thread.
    unsafe {
        let entry = libc::getgrnam(name.as_ptr());
        (!entry.is_null()).then(|| (*entry).gr_gid)
    }
}

/// Files and directories created from here on are private to their owner.
pub(crate) fn private_umask() -> libc::mode_t {
    // umask has no preconditions.
    unsafe { libc::umask(0o077) }
}

pub(crate) fn restore_umask(mask: libc::mode_t) {
    // umask has no preconditions.
    unsafe { libc::umask(mask) };
}

/// Write beside the target and rename over it, so a reader sees the old or the new
/// content. `group` also makes root the owner.
pub(crate) fn write(
    path: &Path,
    prefix: &str,
    data: &[u8],
    mode: u32,
    group: Option<u32>,
) -> Result<(), Fault> {
    let parent = path.parent().ok_or(Fault("OSError"))?;
    let mut staged = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(parent)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    if let Some(gid) = group {
        fchown(staged.as_file(), Some(0), Some(gid))?;
    }
    staged.write_all(data)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|e| Fault::from(e.error))?;
    Ok(())
}

/// The first certificate of a PEM bundle as DER.
pub(crate) fn leaf_der(pem: &[u8]) -> Option<Vec<u8>> {
    use base64::Engine;
    let block = certificates(pem).into_iter().next()?;
    let text = std::str::from_utf8(block).ok()?;
    let body = text
        .strip_prefix(BEGIN)?
        .strip_suffix(END)?
        .split_ascii_whitespace()
        .collect::<String>();
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// Every certificate block of a PEM bundle, markers included.
pub(crate) fn certificates(pem: &[u8]) -> Vec<&[u8]> {
    let find = |from: usize, mark: &str| {
        pem[from..]
            .windows(mark.len())
            .position(|window| window == mark.as_bytes())
            .map(|at| from + at)
    };
    let mut blocks = Vec::new();
    let mut at = 0;
    while let Some(start) = find(at, BEGIN) {
        let Some(end) = find(start + BEGIN.len(), END) else {
            break;
        };
        at = end + END.len();
        blocks.push(&pem[start..at]);
    }
    blocks
}

/// Public unicast IPv4 for both DNS updates and Sentinel's outbound checks.
pub(crate) fn public_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, c, d] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0 && !matches!(d, 9 | 10))
        || (a == 198 && matches!(b, 18 | 19)))
}
