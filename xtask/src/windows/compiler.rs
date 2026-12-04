//! Build the Rust Windows binaries once and attach the two offline React documents.
use super::*;
use sha2::{Digest, Sha256};

const TARGET: &str = "x86_64-pc-windows-msvc";
pub(super) const SHELL: &[&str] =
    &["desktop", "consent", "worker-host", "capture", "browser"];
pub(super) const COMPANION: &[&str] = &["mira-computer.exe", "mira-device-work.exe"];
pub(super) const WORKER: &[&str] = &["mira-computer-worker.exe"];
pub(super) const ALL: &[&str] = &[
    "mira-computer.exe",
    "mira-device-work.exe",
    "mira-computer-worker.exe",
];
fn packaged(name: &str) -> Result<&str> {
    match name {
        "desktop" => Ok("mira-computer-desktop.exe"),
        "consent" => Ok("mira-computer-consent.exe"),
        "worker-host" => Ok("mira-computer-worker-host.exe"),
        "capture" => Ok("mira-window-capture.exe"),
        "capture-fixture" => Ok("mira-capture-fixture.exe"),
        "consent-fixture" => Ok("mira-consent-fixture.exe"),
        "browser" => Ok("mira-browser.exe"),
        _ => Err("Unknown Windows binary".into()),
    }
}
fn assets(b: &Build, bins: &[&str]) -> Result<Option<PathBuf>> {
    if !bins
        .iter()
        .any(|name| matches!(*name, "desktop" | "consent" | "browser"))
    {
        return Ok(None);
    }
    b.verify_frontend()?;
    // CI prunes files from Cargo target directories before caching them.
    let cache = b.root.join(".cache/windows-web-assets");
    fs::create_dir_all(&cache)?;
    let tmp = tempfile::tempdir_in(&cache)?;
    let mut files = Vec::new();
    for (kind, css, needed) in [
        (
            "desktopDialog",
            "dialog.css",
            bins.iter().any(|s| matches!(*s, "desktop" | "consent")),
        ),
        ("desktopBrowser", "chrome.css", bins.contains(&"browser")),
    ] {
        if !needed {
            continue;
        }
        let dir = tmp.path().join(kind);
        crate::web::desktop(kind, &dir).map_err(|e| e.to_string())?;
        fs::copy(
            b.root
                .join("apps/dashboard/src/browser")
                .join(kind)
                .join("index.html"),
            dir.join("index.html"),
        )?;
        for name in ["index.html", "main.js", css] {
            let relative = PathBuf::from(kind).join(name);
            let (size, hash) = hash_reader(fs::File::open(tmp.path().join(&relative))?)?;
            if size == 0 {
                return Err("Empty local UI resource".into());
            }
            files.push((relative, hash));
        }
    }
    if files.is_empty() {
        return Ok(None);
    }
    let mut id = Sha256::new();
    for (name, sha) in &files {
        id.update(name.as_os_str().as_encoded_bytes());
        id.update(sha.as_bytes());
    }
    let destination = cache.join(hex::encode(id.finalize()));
    match fs::rename(tmp.path(), &destination) {
        Ok(()) => {}
        Err(_) if destination.is_dir() => {
            for (name, sha) in &files {
                if hash_reader(fs::File::open(destination.join(name))?)?.1 != *sha {
                    return Err("UI resource cache changed".into());
                }
            }
        }
        Err(e) => return Err(e.into()),
    }
    Ok(Some(destination))
}
pub(super) fn compile(
    b: &Build,
    out: &Path,
    bins: &[&str],
    companion_names: &[&str],
) -> Result {
    fs::create_dir_all(out)?;
    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--locked",
        "--release",
        "--target",
        TARGET,
        "--target-dir",
    ])
    .arg(b.root.join("target"));
    if !companion_names.is_empty() {
        cmd.args(["-p", "homelab-computer", "--bin", "homelab-computer"]);
    }
    if !bins.is_empty() {
        cmd.args(["-p", "homelab-windows"]);
        for name in bins {
            packaged(name)?;
            cmd.args(["--bin", name]);
        }
    }
    if let Some(dir) = assets(b, bins)? {
        cmd.env("HOMELAB_WINDOWS_WEB_ASSETS", dir);
    } else {
        cmd.env_remove("HOMELAB_WINDOWS_WEB_ASSETS");
    }
    command(&mut cmd)?;
    let built = b.root.join("target").join(TARGET).join("release");
    if !companion_names.is_empty() {
        let companion = built.join("homelab-computer.exe");
        for name in companion_names {
            copy_new(&companion, &out.join(name))?
        }
    }
    for name in bins {
        copy_new(
            &built.join(format!("{name}.exe")),
            &out.join(packaged(name)?),
        )?;
    }
    Ok(())
}
