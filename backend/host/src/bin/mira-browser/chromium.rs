//! Launch only the release Chromium on the two private CDP descriptors supplied by its controller.
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};
const EXECUTABLE: &str = "/usr/lib/chromium/chromium";
const SAVED: &str = "/var/lib/mira-browser-profile/saved";
fn invalid() -> io::Error {
    io::Error::other("Invalid private browser launch configuration.")
}
fn profile(path: &Path) -> io::Result<PathBuf> {
    let configured = std::env::var_os("MIRA_BROWSER_PROFILE");
    match configured.as_deref().and_then(|s| s.to_str()) {
        Some("saved") if path == Path::new(SAVED) => {
            match DirBuilder::new().mode(0o700).create(path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                result => result?,
            }
        }
        None if configured.is_none() && path.parent() == Some(Path::new("/tmp")) => (),
        _ => return Err(invalid()),
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir()
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o777 != 0o700
        || path.canonicalize()? != path
    {
        return Err(invalid());
    }
    Ok(path.to_owned())
}
pub(super) fn start(scope: &str, flags: &[String]) -> io::Result<()> {
    let [a, b] = flags else { return Err(invalid()) };
    let arg = if a == "--remote-debugging-pipe" {
        b
    } else if b == "--remote-debugging-pipe" {
        a
    } else {
        return Err(invalid());
    };
    let path = Path::new(arg.strip_prefix("--user-data-dir=").ok_or_else(invalid)?);
    Err(command(scope, path)?.exec())
}

pub(super) fn command(scope: &str, path: &Path) -> io::Result<Command> {
    let network = std::env::var("MIRA_BROWSER_NETWORK").map_err(|_| invalid())?;
    if !matches!(scope, "public" | "connected" | "internet")
        || !(network == scope || network == "internet" && scope == "public")
    {
        return Err(invalid());
    }
    let profile = profile(path)?;
    let policy = serde_json::json!({
        "URLBlocklist":["*"],"URLAllowlist":["http://*","https://*"],
        "DownloadRestrictions":3,"DefaultPopupsSetting":2,"AllowFileSelectionDialogs":false,"PasswordManagerEnabled":false
    });
    let mut dest = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open("/etc/chromium/policies/managed/mira-public.json")?;
    serde_json::to_writer(&mut dest, &policy)?;
    dest.flush()?;
    drop(dest);
    // Chromium runs with its own sandbox. It must fail to start rather than run without one,
    // so there is no flag here that turns the sandbox or any of its layers off.
    // The browser has no window and no display. The worker reads each tab's picture from
    // Chromium itself and sends input the same way.
    let flags = [
        "--headless=new",
        "--remote-debugging-pipe",
        "--disable-gpu",
        "--disable-dev-shm-usage",
        "--disable-extensions",
        "--disable-background-networking",
        "--disable-background-timer-throttling",
        "--disable-backgrounding-occluded-windows",
        "--disable-renderer-backgrounding",
        "--disable-breakpad",
        "--disable-crash-reporter",
        "--disable-default-apps",
        "--disable-component-extensions-with-background-pages",
        "--disable-sync",
        "--no-first-run",
        "--disable-search-engine-choice-screen",
        "--no-default-browser-check",
        "--metrics-recording-only",
        "--password-store=basic",
        "--force-color-profile=srgb",
        "--export-tagged-pdf",
        "--generate-pdf-document-outline",
        "--enable-features=PdfOopif",
        "--disable-features=Translate,AcceptCHFrame,MediaRouter,OptimizationHints,WebUIReloadButton,WebUIOmniboxPopup,WebUIOmniboxAimPopup,ProcessPerSiteUpToMainFrameThreshold,IsolateSandboxedIframes",
        "--window-size=1280,800",
        "--no-startup-window",
    ];
    let mut command = Command::new(EXECUTABLE);
    command
        .args(flags)
        .arg(format!("--user-data-dir={}", profile.display()));
    Ok(command)
}
