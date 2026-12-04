use std::{
    fs::File,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn picture(format: &str, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let (extension, quality) = match format {
        "png" => ("png", "80"),
        "jpg" => ("jpg", "80"),
        "jpg-compact" => ("jpg", "45"),
        _ => return Err(io::Error::other("Unsupported screenshot format.")),
    };
    let mut child = super::desktop::tool("/usr/bin/scrot")?
        .args(["--silent", "--format", extension, "--quality", quality, "-"])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    let received = child
        .stdout
        .take()
        .expect("piped capture")
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    if received.is_err() || bytes.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    received?;
    if bytes.len() > limit {
        return Ok(None);
    }
    if !status.success() {
        return Err(io::Error::other("Browser capture failed."));
    }
    Ok(Some(bytes))
}
pub(super) fn capture(format: &str) -> io::Result<()> {
    let bytes = picture(format, 4 << 20)?
        .ok_or_else(|| io::Error::other("Screenshot exceeds its bound."))?;
    io::stdout().lock().write_all(&bytes)
}
/// Retry an oversized observation using JPEG. Pixels never leave process memory as a file.
pub(super) fn snapshot() -> io::Result<serde_json::Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    for (format, mime) in [
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpg-compact", "image/jpeg"),
    ] {
        let Some(bytes) = picture(format, 2 << 20)? else {
            continue;
        };
        let size = imagesize::blob_size(&bytes)
            .map_err(|_| io::Error::other("Invalid browser image."))?;
        if !(1..=8192).contains(&size.width) || !(1..=8192).contains(&size.height) {
            return Err(io::Error::other("Invalid browser frame dimensions."));
        }
        let frame = serde_json::json!({"width":size.width,"height":size.height,"mediaType":mime,"data":STANDARD.encode(bytes)});
        return Ok(frame);
    }
    Err(io::Error::other("Browser frame is too large."))
}

pub(super) fn frame() -> io::Result<()> {
    serde_json::to_writer(io::stdout().lock(), &snapshot()?).map_err(io::Error::other)
}

fn terminate(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    // The unreaped child retains its PID until wait completes.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.kill()?;
    child.wait()?;
    Ok(())
}

// Copy interactive RFB messages as soon as read returns. A Linux socket-to-pipe
// splice can hold the stdout pipe lock while it waits for the next request,
// blocking the client that must read the greeting before sending that request.
fn forward(mut source: impl Read, mut destination: impl Write) -> io::Result<()> {
    let mut buffer = [0; 32768];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => destination.write_all(&buffer[..n])?,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

pub(super) fn relay(mode: &str) -> io::Result<()> {
    let mut args = vec![
        "-inetd",
        "-display",
        ":99",
        "-auth",
        "/tmp/mira-browser.xauth",
        "-quiet",
        "-nosel",
        "-noremote",
        "-xkb",
        "-xrandr",
        "resize",
    ];
    match mode {
        "view" => args.extend(["-viewonly", "-nocursor"]),
        // Input-only clients still need cursor shapes. Keep this channel black even after a resize.
        "input" => args.extend([
            "-blackout",
            "2560x2160+0+0",
            "-cursor",
            "most",
            "-env",
            "X11VNC_AVOID_WINDOWS=never",
        ]),
        "control" => (),
        _ => return Err(io::Error::other("unsupported VNC mode")),
    }
    args.extend(["-sb", "0", "-nonap", "-wait", "10", "-defer", "5"]);
    let (socket, peer) = UnixStream::pair()?;
    let to_peer = socket.try_clone()?;
    let from_peer = socket.try_clone()?;
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let mut child = Command::new("/usr/bin/x11vnc")
        .args(args)
        .stdin(OwnedFd::from(peer.try_clone()?))
        .stdout(OwnedFd::from(peer))
        .stderr(Stdio::null())
        .spawn()?;
    let (sent, closed) = mpsc::channel();
    let received = sent.clone();
    // Docker provides independent pipes. Either peer disconnect must end input ownership,
    // even if the other pipe is blocked while the network or viewer disappears.
    thread::spawn(move || {
        let _ = forward(input, to_peer);
        let _ = sent.send(());
    });
    thread::spawn(move || {
        let _ = forward(from_peer, output);
        let _ = received.send(());
    });
    let _ = closed.recv();
    let _ = socket.shutdown(Shutdown::Both);
    terminate(&mut child)
}
