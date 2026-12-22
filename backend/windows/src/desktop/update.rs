//! A downloaded installer is offered only after its exact bytes and remaining lifetime are verified.
use crate::{installation, worker::Job};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

#[path = "../../../computer/src/release_receipt.rs"]
mod receipt;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Windows update receipt")
}

pub(super) fn line<R: BufRead>(src: &mut R, max: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    src.take((max + 1) as u64).read_until(b'\n', &mut bytes)?;
    if bytes.pop() != Some(b'\n')
        || bytes.len() > max
        || !bytes.iter().all(|c| matches!(c, 32..=126))
    {
        return Err(invalid());
    }
    String::from_utf8(bytes).map_err(|_| invalid())
}

#[derive(Deserialize, Debug, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub(super) enum Status {
    Current,
    Unavailable,
    Publishing,
    Unverified,
    Failed,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    version: Option<String>,
    status: Option<Status>,
}
pub(super) enum OfferResult {
    State(Status, Option<String>),
    Available(String),
    Download(Artifact),
}

pub(super) fn offer(
    mut input: impl BufRead,
    download: bool,
    include_prereleases: bool,
    directory: &Path,
    notify: impl Fn(&str, u8),
) -> io::Result<OfferResult> {
    let info: Offer =
        serde_json::from_str(&line(&mut input, 1024)?).map_err(|_| invalid())?;
    if let Some(version) = &info.version {
        let offered =
            receipt::version(version, include_prereleases).map_err(|_| invalid())?;
        if offered
            <= crate::product::parse(env!("CARGO_PKG_VERSION")).ok_or_else(invalid)?
        {
            return Err(invalid());
        }
    }
    let answer = match (info.status, info.version) {
        (Some(s @ (Status::Current | Status::Unavailable)), None) => {
            OfferResult::State(s, None)
        }
        (
            Some(s @ (Status::Publishing | Status::Unverified | Status::Failed)),
            Some(v),
        ) => OfferResult::State(s, Some(v)),
        (None, Some(v)) if download => {
            // Only strictly increasing percentages precede the signed-off
            // receipt and bytes. Progress itself grants no trust to the file.
            let mut percent = 0;
            notify(&v, percent);
            while percent < 100 {
                let next: u8 =
                    serde_json::from_str(&line(&mut input, 3)?).map_err(|_| invalid())?;
                if next <= percent || next > 100 {
                    return Err(invalid());
                }
                percent = next;
                notify(&v, percent);
            }
            return Ok(OfferResult::Download(Artifact::receive(
                input,
                directory,
                &v,
                include_prereleases,
            )?));
        }
        (None, Some(v)) => OfferResult::Available(v),
        _ => return Err(invalid()),
    };
    if !input.fill_buf()?.is_empty() {
        return Err(invalid());
    }
    Ok(answer)
}

pub(super) struct Artifact {
    pub version: String,
    folder: PathBuf,
    file: PathBuf,
    locked: Option<File>,
    deadline: Instant,
    running: bool,
}
impl Artifact {
    fn receive(
        mut input: impl BufRead,
        parent: &Path,
        expected: &str,
        include_prereleases: bool,
    ) -> io::Result<Self> {
        let metadata = line(&mut input, 1024)?;
        let start = Instant::now();
        let r: receipt::Release =
            serde_json::from_str(&metadata).map_err(|_| invalid())?;
        r.asset_url(include_prereleases).map_err(|_| invalid())?;
        if expected != r.version {
            return Err(invalid());
        }
        installation::local_path(parent, true).map_err(io::Error::other)?;
        sweep(parent);
        let folder = parent.join(format!("mira-update-{}", Uuid::new_v4().simple()));
        fs::create_dir(&folder)?;
        let file = folder.join("setup.exe");
        let mut result = Self {
            version: r.version,
            folder,
            file,
            locked: None,
            deadline: start + Duration::from_millis(r.valid_for_ms),
            running: false,
        };
        let mut out = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(&result.file)?;
        let mut chunk = [0u8; 65536];
        let mut remaining = r.size;
        while remaining > 0 {
            result.require_fresh()?;
            let len = usize::try_from(remaining.min(chunk.len() as u64)).unwrap();
            input.read_exact(&mut chunk[..len])?;
            out.write_all(&chunk[..len])?;
            remaining -= len as u64;
        }
        if !input.fill_buf()?.is_empty() {
            return Err(invalid());
        }
        out.sync_all()?;
        drop(out);
        installation::local_path(&result.file, true).map_err(io::Error::other)?;
        let mut locked = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&result.file)?;
        let meta = locked.metadata()?;
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || meta.len() != r.size
        {
            return Err(invalid());
        }
        let mut hash = Sha256::new();
        loop {
            let n = locked.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
        }
        if hex::encode(hash.finalize()) != r.sha256 {
            return Err(invalid());
        }
        result.locked = Some(locked);
        result.require_fresh()?;
        Ok(result)
    }
    pub fn require_fresh(&self) -> io::Result<()> {
        if Instant::now() >= self.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "The verified download expired",
            ));
        }
        Ok(())
    }
    pub fn install(mut self, progress_id: u32) -> io::Result<bool> {
        self.require_fresh()?;
        let progress = format!("/HOMELABPROGRESS={progress_id}");
        let args = [
            "/CURRENTUSER",
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/SP-",
            &progress,
        ]
        .map(String::from);
        let mut job = Job::spawn(&self.file, &args, false)?;
        self.running = true;
        let ok = job.finish_installer()?;
        self.running = false;
        Ok(ok)
    }
}
/// Remove downloads that an earlier process left behind. An installer that replaces the
/// application ends the process that would have removed its own download. Only a folder this
/// module could have made is touched: its name carries a UUID, it is a real directory, and it
/// holds nothing except the installer.
fn sweep(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name
            .to_str()
            .and_then(|name| name.strip_prefix("mira-update-"))
            .is_some_and(|id| {
                id.len() == 32
                    && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            });
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        // `file_type` does not follow links, so a link or junction is never entered.
        if !ours || !stale || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let folder = entry.path();
        let Ok(contents) = fs::read_dir(&folder) else {
            continue;
        };
        let contents: Vec<_> = contents.flatten().collect();
        let expected = contents.iter().all(|item| {
            item.file_name() == "setup.exe"
                && item.file_type().is_ok_and(|kind| kind.is_file())
        });
        if expected {
            for item in contents {
                let _ = fs::remove_file(item.path());
            }
            // Fails, and leaves the folder, if anything appeared in it meanwhile.
            let _ = fs::remove_dir(&folder);
        }
    }
}
impl Drop for Artifact {
    fn drop(&mut self) {
        self.locked.take();
        if !self.running {
            let _ = fs::remove_file(&self.file);
            let _ = fs::remove_dir(&self.folder);
        }
    }
}
