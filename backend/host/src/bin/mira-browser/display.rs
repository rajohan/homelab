use std::{
    fs::{self, File},
    io,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

fn geometry(value: &str) -> io::Result<u32> {
    value
        .parse::<u32>()
        .map_err(|_| io::Error::other("invalid screen size"))
}
fn xrandr(args: &[&str]) -> io::Result<bool> {
    Ok(Command::new("/usr/bin/xrandr")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success())
}
pub(super) fn resize(width: &str, height: &str) -> io::Result<()> {
    let (w, h) = (geometry(width)?, geometry(height)?);
    if !(240..=2560).contains(&w) || !(200..=2160).contains(&h) || w * h > 4_194_304 {
        return Err(io::Error::other("screen size outside supported range"));
    }
    let output = Command::new("/usr/bin/xdotool")
        .arg("getdisplaygeometry")
        .output()?;
    let reply = std::str::from_utf8(&output.stdout).map_err(io::Error::other)?;
    let mut words = reply.split_whitespace();
    let x = geometry(words.next().unwrap_or(""))?;
    let y = geometry(words.next().unwrap_or(""))?;
    if !output.status.success() || words.next().is_some() {
        return Err(io::Error::other("could not read display geometry"));
    }
    if (x, y) == (w, h) {
        return Ok(());
    }
    let mode = format!("mira-{w}x{h}");
    let mut timing = vec!["--newmode".to_owned(), mode.clone(), "120".to_owned()];
    timing
        .extend([w, w + 1, w + 2, w + 3, h, h + 1, h + 2, h + 3].map(|n| n.to_string()));
    // A mode may already exist after an interrupted resize.
    xrandr(&timing.iter().map(String::as_str).collect::<Vec<_>>())?;
    if !xrandr(&["--addmode", "screen", &mode])? {
        xrandr(&["--rmmode", &mode])?;
        return Err(io::Error::other("could not add screen mode"));
    }
    if !xrandr(&["--output", "screen", "--mode", &mode])? {
        xrandr(&["--delmode", "screen", &mode])?;
        xrandr(&["--rmmode", &mode])?;
        return Err(io::Error::other("could not switch screen mode"));
    }
    let old = format!("mira-{x}x{y}");
    if xrandr(&["--delmode", "screen", &old])? {
        xrandr(&["--rmmode", &old])?;
    }
    Ok(())
}

pub(super) fn start() -> io::Result<()> {
    if matches!(
        std::env::var("MIRA_BROWSER_NETWORK").as_deref(),
        Ok("public" | "connected" | "internet")
    ) {
        fs::copy(
            "/opt/mira-browser/proxy-policy.json",
            "/etc/chromium/policies/managed/mira.json",
        )?;
    }
    resize("1280", "800")?;
    let log = File::create("/tmp/mira-browser-wm.log")?;
    let mut wm = Command::new("/usr/bin/openbox")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    for _ in 0..100 {
        if wm.try_wait()?.is_some() {
            return Err(io::Error::other("window manager exited"));
        }
        let r = Command::new("/usr/bin/xprop")
            .args(["-root", "_NET_SUPPORTING_WM_CHECK"])
            .output()?;
        if r.status.success()
            && String::from_utf8_lossy(&r.stdout).contains("window id # 0x")
        {
            let result = super::worker::run();
            let _ = wm.kill();
            let _ = wm.wait();
            return result;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = wm.kill();
    let _ = wm.wait();
    Err(io::Error::other("window manager did not register"))
}
