//! PostgreSQL provisioning, PgBouncer activation and the selected logical backups on the
//! database host. Every verb reports a failure by its kind only: SQL, verifiers, passwords
//! and the output of the PostgreSQL tools never reach standard output, standard error or
//! the log.
pub(crate) mod backup;
pub(crate) mod backup_health;
mod plan;
pub(crate) mod provision;

use std::{fs, io, path::Path};

/// Why an operation stopped. `kind` is the only part the provisioning verbs print.
#[derive(Debug)]
pub(crate) struct Stop {
    kind: &'static str,
    detail: String,
}
type Checked<T> = std::result::Result<T, Stop>;

impl Stop {
    fn value(detail: &str) -> Self {
        Self::new("ValueError", detail)
    }
    fn runtime(detail: impl Into<String>) -> Self {
        Self::new("RuntimeError", detail)
    }
    fn new(kind: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}
impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind as Kind;
        let kind = match error.kind() {
            Kind::NotFound => "FileNotFoundError",
            Kind::PermissionDenied => "PermissionError",
            Kind::AlreadyExists => "FileExistsError",
            Kind::NotADirectory => "NotADirectoryError",
            Kind::IsADirectory => "IsADirectoryError",
            Kind::WouldBlock => "BlockingIOError",
            Kind::InvalidData => "UnicodeDecodeError",
            _ => "OSError",
        };
        Self::new(kind, "")
    }
}
impl From<serde_json::Error> for Stop {
    fn from(_: serde_json::Error) -> Self {
        Self::new("JSONDecodeError", "")
    }
}

fn root() -> bool {
    // geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}
fn hostname() -> Checked<String> {
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    Ok(name.trim().split('.').next().unwrap_or("").to_owned())
}
fn token() -> Checked<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|_| Stop::new("OSError", ""))?;
    Ok(hex::encode(bytes))
}
fn sync_directory(path: &Path) -> Checked<()> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?
        .sync_all()?;
    Ok(())
}
fn write_new(path: &Path, data: &[u8]) -> Checked<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
