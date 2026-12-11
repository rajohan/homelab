//! A Raspberry Pi 4 keeps its bootloader in an EEPROM on the board. The `rpi-eeprom` APT
//! package ships newer images, and `rpi-eeprom-update` stages one in the boot partition,
//! which the board flashes at its next restart. Its boot-time service skips the images
//! of the default release, so staging one is an update of its own. A staged image counts
//! as installed while a restart is requested, the way APT counts a new kernel.
use super::*;
use chrono::DateTime;
use std::{
    fs,
    io::{ErrorKind, Read, Write},
};

const UPDATER: &str = "/usr/bin/rpi-eeprom-update";
const REBOOT: &str = "/var/run/reboot-required";
const PACKAGES: &str = "/var/run/reboot-required.pkgs";

/// The bootloader's build times, in seconds since the epoch.
struct Status {
    current: i64,
    latest: i64,
}
async fn status() -> Result<Status> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("status.json");
    let (code, _) = crate::command::capture_with_timeout(
        UPDATER,
        [
            "-j",
            "-m",
            file.to_str().ok_or("invalid_bootloader_status")?,
        ],
        false,
        Duration::from_secs(60),
    )
    .await?;
    // It exits with 1 when an update is available.
    if !matches!(code.code(), Some(0 | 1)) {
        return Err("invalid_bootloader_status".into());
    }
    let data: Value = serde_json::from_str(&fs::read_to_string(file)?)?;
    let time = |key: &str| {
        data[key]
            .as_i64()
            .filter(|t| *t > 0)
            .ok_or("invalid_bootloader_status")
    };
    Ok(Status {
        current: time("BOOTLOADER_CURRENT")?,
        latest: time("BOOTLOADER_LATEST")?,
    })
}
/// A bootloader release is named by the day it was built.
fn date(time: i64) -> Result<String> {
    Ok(DateTime::from_timestamp(time, 0)
        .ok_or("invalid_bootloader_status")?
        .format("%Y-%m-%d")
        .to_string())
}
/// The build time of the image staged in the boot partition, if there is one.
async fn staged() -> Result<Option<i64>> {
    let path =
        Path::new(&software::run(UPDATER, &["-b"], 60).await?).join("pieeprom.upd");
    let mut image = Vec::new();
    match File::open(path) {
        Ok(file) => file.take(32 << 20).read_to_end(&mut image)?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    const KEY: &[u8] = b"BUILD_TIMESTAMP=";
    let time = image
        .windows(KEY.len())
        .position(|w| w == KEY)
        .map(|at| {
            image[at + KEY.len()..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .map(|b| char::from(*b))
                .collect::<String>()
        })
        .and_then(|digits| digits.parse().ok());
    Ok(time)
}
async fn pending(latest: i64) -> Result<bool> {
    Ok(Path::new(REBOOT).try_exists()? && staged().await? == Some(latest))
}

/// The bootloader as the software inventory reports it.
pub(crate) struct Observed {
    pub installed: String,
    pub available: String,
    pub current: bool,
}
pub(crate) async fn observe(updater: &Path) -> Result<Observed> {
    if updater != Path::new(UPDATER) {
        return Err("invalid_bootloader_updater".into());
    }
    let status = status().await?;
    let installed = if status.current < status.latest && pending(status.latest).await? {
        status.latest
    } else {
        status.current
    };
    Ok(Observed {
        installed: date(installed)?,
        available: date(status.latest)?,
        current: installed >= status.latest,
    })
}

/// Stages the newest bootloader image and requests a restart, which flashes it.
pub(super) async fn install(r: &Value, old: &str, new: &str) -> Result<Active> {
    if text(r, "updater")? != UPDATER {
        return Err("invalid_bootloader_updater".into());
    }
    let status = status().await?;
    if status.latest <= status.current
        || date(status.current)? != old
        || date(status.latest)? != new
        || pending(status.latest).await?
    {
        return Err("native_version_changed".into());
    }
    software::run(UPDATER, &["-A", "bootloader"], 300).await?;
    if staged().await? != Some(status.latest) {
        return Err("bootloader_not_staged".into());
    }
    if !Path::new(REBOOT).try_exists()? {
        fs::write(REBOOT, "*** System restart required ***\n")?;
    }
    let listed = match fs::read_to_string(PACKAGES) {
        Ok(text) => text.lines().any(|l| l == "rpi-eeprom"),
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    if !listed {
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(PACKAGES)?
            .write_all(b"rpi-eeprom\n")?;
    }
    Ok(Active::NoService)
}
