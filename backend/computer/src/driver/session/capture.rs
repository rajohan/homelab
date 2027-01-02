use super::{Result, Window};
use crate::installation::package_file;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
const MAX_IMAGE_BYTES: usize = 1792 * 1024;
const INVALID: &str = "Window-only capture is unavailable.";
// Warm protocol, mirrored in backend/windows/src/capture/mod.rs.
const REQUEST_MAGIC: &[u8; 4] = b"MWQ1";
const COMPACT_MAGIC: &[u8; 4] = b"MWC1";
const RESPONSE_MAGIC: &[u8; 4] = b"MWR1";
const BUSY_MAGIC: &[u8; 4] = b"MWB1";
// Shorter than the helper's own idle limit, so a reused helper is never mid-exit.
const REUSE_LIMIT: Duration = Duration::from_secs(45);

struct Frame {
    nonce: [u8; 16],
    bytes: Option<Vec<u8>>,
}

pub(super) struct Image {
    pub data: String,
    pub size: (usize, usize),
}

/// A capture process bound to one window grant. Dropping it ends the process.
pub(super) struct Helper {
    child: Child,
    input: ChildStdin,
    frames: Receiver<Frame>,
    used: Instant,
}
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // Bounded, because a process stuck in a graphics driver may exit late.
        for _ in 0..100 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
pub(super) struct Pending<'a> {
    helper: &'a mut Helper,
    nonce: [u8; 16],
    compact: bool,
    start: Instant,
}
impl Helper {
    /// Returns the grant's live helper, or starts one without requesting a frame.
    pub(super) fn ensure<'a>(
        slot: &'a mut Option<Self>,
        window: &Window,
    ) -> Result<&'a mut Self> {
        if !slot.as_mut().is_some_and(Self::reusable) {
            *slot = None;
            *slot = Some(Self::spawn(window)?);
        }
        slot.as_mut().ok_or(INVALID)
    }
    fn reusable(&mut self) -> bool {
        self.used.elapsed() < REUSE_LIMIT
            && matches!(self.child.try_wait(), Ok(None))
            && matches!(self.frames.try_recv(), Err(TryRecvError::Empty))
    }
    fn spawn(window: &Window) -> Result<Self> {
        let path = package_file("mira-window-capture.exe")?;
        let mut cmd = Command::new(&path);
        cmd.current_dir(path.parent().ok_or(INVALID)?).env_clear();
        for key in [
            "ProgramData",
            "SystemDrive",
            "SYSTEMROOT",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        let used = Instant::now();
        let mut child = cmd
            .args([
                window.pid.to_string().as_str(),
                &window.window_id,
                &window.started_at,
                "warm",
            ])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| INVALID)?;
        // Without its pipes the helper sees EOF and exits by itself.
        let input = child.stdin.take().ok_or(INVALID)?;
        let output = child.stdout.take().ok_or(INVALID)?;
        let (sender, frames) = sync_channel(1);
        // Never joined: it ends once the helper's output closes.
        thread::spawn(move || receive(output, &sender));
        Ok(Self {
            child,
            input,
            frames,
            used,
        })
    }
    /// Requests one new frame. The caller must drop the helper after any error.
    pub(super) fn begin(
        &mut self,
        stop: &AtomicBool,
        compact: bool,
    ) -> Result<Pending<'_>> {
        if stop.load(Ordering::Acquire) {
            return Err(INVALID);
        }
        let nonce = Uuid::new_v4().into_bytes();
        let mut request = [0; 20];
        request[..4].copy_from_slice(if compact {
            COMPACT_MAGIC
        } else {
            REQUEST_MAGIC
        });
        request[4..].copy_from_slice(&nonce);
        // Cannot block: at most one such request is ever outstanding in the pipe.
        self.input.write_all(&request).map_err(|_| INVALID)?;
        Ok(Pending {
            helper: self,
            nonce,
            compact,
            start: Instant::now(),
        })
    }
}
impl Pending<'_> {
    pub(super) fn finish(self, stop: &AtomicBool) -> Result<Option<Image>> {
        let Self {
            helper,
            nonce,
            compact,
            start,
        } = self;
        let frame = loop {
            if stop.load(Ordering::Acquire)
                || start.elapsed() >= Duration::from_millis(4500)
            {
                return Err(INVALID);
            }
            match helper.frames.recv_timeout(Duration::from_millis(10)) {
                Ok(frame) => break frame,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(INVALID),
            }
        };
        helper.used = start;
        if stop.load(Ordering::Acquire) || frame.nonce != nonce {
            return Err(INVALID);
        }
        let Some(bytes) = frame.bytes else {
            return Ok(None);
        };
        let complete = if compact {
            bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9")
        } else {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                && bytes.ends_with(b"IEND\xae\x42\x60\x82")
        };
        if !complete {
            return Err(INVALID);
        }
        let d = imagesize::blob_size(&bytes).map_err(|_| INVALID)?;
        if !(1..=8192).contains(&d.width)
            || !(1..=8192).contains(&d.height)
            || d.width * d.height > 8 * 1024 * 1024
            || compact && d.width.max(d.height) > 1600
        {
            return Err(INVALID);
        }
        Ok(Some(Image {
            data: STANDARD.encode(&bytes),
            size: (d.width, d.height),
        }))
    }
}
// Validates each length before allocating. The channel holds one frame, so unsolicited
// output stalls the helper instead of growing memory.
fn receive(mut output: ChildStdout, sender: &SyncSender<Frame>) {
    loop {
        let mut header = [0; 24];
        if output.read_exact(&mut header).is_err() {
            return;
        }
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&header[4..20]);
        let mut length = [0; 4];
        length.copy_from_slice(&header[20..]);
        let length = u32::from_le_bytes(length) as usize;
        let bytes = if header.starts_with(BUSY_MAGIC) && length == 0 {
            None
        } else if header.starts_with(RESPONSE_MAGIC)
            && (1..=MAX_IMAGE_BYTES).contains(&length)
        {
            let mut bytes = vec![0; length];
            if output.read_exact(&mut bytes).is_err() {
                return;
            }
            Some(bytes)
        } else {
            return;
        };
        if sender.send(Frame { nonce, bytes }).is_err() {
            return;
        }
    }
}
