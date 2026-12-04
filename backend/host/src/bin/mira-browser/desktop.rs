//! Display :99 belongs to this disposable Linux browser. Only fixed X11 operations are accepted.
mod input;
use serde::Deserialize;
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

fn invalid() -> io::Error {
    io::Error::other("Invalid browser desktop operation.")
}

pub(super) fn tool(path: &'static str) -> io::Result<Command> {
    let mut cmd = Command::new(path);
    cmd.env_clear()
        .env("DISPLAY", ":99")
        .env("XAUTHORITY", "/tmp/mira-browser.xauth")
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let parent = std::process::id() as libc::pid_t;
        // Stop a paste/gesture helper when the session owner cancels its operation.
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() != parent {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            })
        };
    }
    Ok(cmd)
}
fn xdo<I, S>(args: I) -> io::Result<()>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    if !tool("/usr/bin/xdotool")?.args(args).status()?.success() {
        return Err(invalid());
    }
    Ok(())
}
fn bounded(reader: impl Read, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(invalid());
    }
    Ok(bytes)
}
fn paste(text: &str) -> io::Result<()> {
    let mut child = tool("/usr/bin/xclip")?
        .args(["-selection", "clipboard", "-in", "-quiet"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let send = (|| {
        child
            .stdin
            .take()
            .expect("clipboard stdin")
            .write_all(text.as_bytes())?;
        let mut progress = child.stderr.take().expect("clipboard readiness");
        let mut bytes = Vec::new();
        let mut part = [0; 256];
        const READY: &[u8] = b"Waiting for selection requests";
        while !bytes.windows(READY.len()).any(|s| s == READY) {
            let n = progress.read(&mut part)?;
            if n == 0 || bytes.len() + n > 8192 {
                return Err(invalid());
            }
            bytes.extend_from_slice(&part[..n]);
        }
        xdo(["key", "--clearmodifiers", "ctrl+v"])?;
        thread::sleep(Duration::from_millis(500));
        Ok(())
    })();
    let _ = child.kill();
    child.wait()?;
    send
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Clipboard {
    Copy,
    Read,
    Paste { text: String },
}
fn clipboard(action: Clipboard) -> io::Result<String> {
    match action {
        Clipboard::Paste { text } => {
            if text.encode_utf16().count() > 8192 {
                return Err(invalid());
            }
            paste(&text)?;
            return Ok(String::new());
        }
        Clipboard::Copy => {
            xdo(["key", "--clearmodifiers", "ctrl+c"])?;
            thread::sleep(Duration::from_millis(150));
        }
        Clipboard::Read => (),
    }
    let mut child = tool("/usr/bin/xclip")?
        .args(["-selection", "clipboard", "-out", "-target", "UTF8_STRING"])
        .stdout(Stdio::piped())
        .spawn()?;
    let result = bounded(child.stdout.take().expect("clipboard output"), 32 << 10);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let text = String::from_utf8(result?).map_err(|_| invalid())?;
    if !status.success() || text.encode_utf16().count() > 8192 {
        return Err(invalid());
    }
    Ok(text)
}
pub(super) fn release_drag() -> io::Result<()> {
    let _ = io::stdin().lock().read(&mut [0u8; 1])?;
    xdo(["mouseup", "1"])
}
pub(super) fn clipboard_result(command: Clipboard) -> serde_json::Value {
    match clipboard(command) {
        Ok(text) => serde_json::json!({"ok":true,"text":text}),
        Err(_) => serde_json::json!({"ok":false}),
    }
}

pub(super) fn gesture(
    input: serde_json::Value,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let request =
        serde_json::json!({"input":input,"frame":{"width":width,"height":height}});
    input::perform(serde_json::from_value(request)?)
}

pub(super) fn serve(op: &str) -> io::Result<()> {
    let bytes = bounded(io::stdin().lock(), 64 << 10)?;
    match op {
        "input" => input::perform(serde_json::from_slice(&bytes).map_err(|_| invalid())?),
        "clipboard" => {
            let command = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            let reply = clipboard_result(command);
            serde_json::to_writer(io::stdout().lock(), &reply).map_err(io::Error::other)
        }
        _ => Err(invalid()),
    }
}
