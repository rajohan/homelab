use super::{Result, Window};
use crate::installation::package_file;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
const MAX_PNG_BYTES: usize = 1792 * 1024;

pub(super) fn read(
    window: &Window,
    stop: &AtomicBool,
) -> Result<(String, (usize, usize))> {
    let invalid = "Window-only capture is unavailable.";
    let path = package_file("mira-window-capture.exe")?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().ok_or(invalid)?).env_clear();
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
    let mut child = cmd
        .args([
            &window.pid.to_string(),
            &window.window_id,
            &window.started_at,
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| invalid)?;
    let output = child.stdout.take().ok_or(invalid)?;
    let read = thread::spawn(move || {
        let mut bytes = Vec::new();
        output
            .take((MAX_PNG_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let start = Instant::now();
    let succeeded = loop {
        if stop.load(Ordering::Acquire) || start.elapsed() >= Duration::from_millis(4500)
        {
            break false;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break false,
        }
    };
    if !succeeded {
        let _ = child.kill();
    }
    child.wait().map_err(|_| invalid)?;
    let bytes = read.join().map_err(|_| invalid)?.map_err(|_| invalid)?;
    if !succeeded
        || bytes.len() > MAX_PNG_BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || !bytes.ends_with(b"IEND\xae\x42\x60\x82")
    {
        return Err(invalid);
    }
    let d = imagesize::blob_size(&bytes).map_err(|_| invalid)?;
    if !(1..=8192).contains(&d.width)
        || !(1..=8192).contains(&d.height)
        || d.width * d.height > 8 * 1024 * 1024
    {
        return Err(invalid);
    }
    Ok((STANDARD.encode(&bytes), (d.width, d.height)))
}
