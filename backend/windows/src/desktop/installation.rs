use crate::{browser, installation};
use serde::Deserialize;
use std::{
    fs,
    io::{self, BufRead, BufReader, IsTerminal, Write},
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
        System::{Com::CoTaskMemFree, Threading::CreateMutexW},
        UI::Shell::{
            FOLDERID_LocalAppData, FOLDERID_Startup, IsUserAnAdmin, KNOWN_FOLDER_FLAG,
            SHGetKnownFolderPath,
        },
    },
    core::HSTRING,
};

pub(super) fn user_instance() -> io::Result<Option<OwnedHandle>> {
    if unsafe { IsUserAnAdmin().as_bool() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Open Homelab as a normal Windows user.",
        ));
    }
    let mut session = 0;
    unsafe {
        windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(
            std::process::id(),
            &mut session,
        )?;
    }
    if session == 0 {
        return Err(io::Error::other(
            "An interactive Windows session is required.",
        ));
    }
    let name = HSTRING::from(format!(
        r"Global\Homelab.Mira.Computer.Desktop.{}",
        browser::surface::current_user_sid()?
    ));
    unsafe {
        let handle = CreateMutexW(None, false, &name)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(OwnedHandle::from_raw_handle(handle.0)))
    }
}

fn folder(id: &windows::core::GUID) -> io::Result<PathBuf> {
    let p = unsafe { SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) }?;
    let path = unsafe { p.to_hstring() };
    unsafe { CoTaskMemFree(Some(p.0.cast())) };
    Ok(PathBuf::from(path.to_os_string()))
}
fn shortcut_exists(path: &Path) -> io::Result<bool> {
    installation::local_path(path, true).map_err(io::Error::other)?;
    match fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(true),
        Ok(_) => Err(io::Error::other("Invalid startup shortcut.")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn chat_computer(computer: uuid::Uuid, enabled: bool) -> io::Result<()> {
    let path = installation::chat_computer_path().map_err(io::Error::other)?;
    if enabled {
        save_choice(path, &computer.to_string())?;
    } else if installation::chat_computer(computer) {
        fs::remove_file(path)?;
    }
    if installation::chat_computer(computer) != enabled {
        return Err(io::Error::other(
            "Could not verify the computer preference.",
        ));
    }
    Ok(())
}

/// A remote selection alone must never start a local profile read. This grant is
/// specific to both the current pairing and a single verified activation.
pub(super) fn editor_grant(
    computer: uuid::Uuid,
    grant: uuid::Uuid,
    restore: bool,
) -> io::Result<()> {
    let path = installation::editor_grant_path(restore).map_err(io::Error::other)?;
    save_choice(path, &format!("{computer}:{grant}"))
}

fn save_choice(path: PathBuf, value: &str) -> io::Result<()> {
    let staged = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut file = fs::File::create_new(&staged)?;
    let save = (|| {
        file.write_all(value.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staged, path)
    })();
    if save.is_err() {
        let _ = fs::remove_file(&staged);
    }
    save
}

/// Keep this Windows user's opt-in outside versioned binaries and WebView storage.
pub(super) fn prereleases(change: Option<bool>) -> io::Result<bool> {
    let path = installation::data_directory()
        .map_err(io::Error::other)?
        .join("include-prereleases");
    installation::local_path(&path, true).map_err(io::Error::other)?;
    let enabled = match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() == 0 => true,
        Ok(_) => return Err(io::Error::other("Invalid Windows update preference.")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    match change {
        Some(true) if !enabled => drop(fs::File::create_new(path)?),
        Some(false) if enabled => fs::remove_file(path)?,
        _ => {}
    }
    Ok(change.unwrap_or(enabled))
}

pub(super) fn start_on_login(change: Option<bool>) -> io::Result<Option<bool>> {
    let template = folder(&FOLDERID_LocalAppData)?
        .join(r"Programs\Homelab\MiraComputer\Homelab startup.lnk");
    if !shortcut_exists(&template)? {
        // Only the installed app has a shortcut template.
        return match change {
            None => Ok(None),
            Some(_) => Err(io::Error::other("Windows startup requires setup.")),
        };
    }
    let shortcut = folder(&FOLDERID_Startup)?.join("Homelab.lnk");
    let enabled = shortcut_exists(&shortcut)?;
    match change {
        Some(true) if !enabled => {
            fs::create_dir_all(shortcut.parent().unwrap())?;
            let mut input = fs::File::open(template)?;
            let mut out = fs::File::create_new(&shortcut)?;
            if let Err(err) = io::copy(&mut input, &mut out).and_then(|_| out.sync_all())
            {
                drop(out);
                let _ = fs::remove_file(&shortcut);
                return Err(err);
            }
        }
        Some(false) if enabled => fs::remove_file(&shortcut)?,
        _ => return Ok(Some(enabled)),
    }
    shortcut_exists(&shortcut).map(Some)
}

pub(super) fn package(exe: &Path) -> io::Result<()> {
    if !exe
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("mira-computer-desktop.exe"))
    {
        return Err(io::Error::other("Use the installed desktop executable."));
    }
    let base = exe
        .parent()
        .ok_or_else(|| io::Error::other("Missing installation folder"))?;
    for &part in crate::package_files::BINARIES {
        installation::binary(&base.join(part)).map_err(|_| io::Error::other(part))?;
    }
    crate::loader::browser_engine(base).map_err(io::Error::other)?;
    Ok(())
}
pub(super) fn relaunch(version: &str, reconnect: bool) -> io::Result<()> {
    let executable = folder(&FOLDERID_LocalAppData)?
        .join(r"Programs\Homelab\MiraComputer\versions")
        .join(version)
        .join("mira-computer-desktop.exe");
    installation::binary(&executable).map_err(io::Error::other)?;
    // The target release owns its runtime pin and file inventory.
    let directory = executable
        .parent()
        .ok_or_else(|| io::Error::other("Missing installation folder"))?;
    if !std::process::Command::new(&executable)
        .arg("--check-package")
        .current_dir(directory)
        .status()?
        .success()
    {
        return Err(io::Error::other(
            "The installed update failed its package check.",
        ));
    }
    let mut cmd = std::process::Command::new(&executable);
    if !reconnect {
        cmd.arg("--updated-disconnected");
    }
    cmd.current_dir(directory).spawn()?;
    Ok(())
}

pub(super) fn lease() -> io::Result<()> {
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err(io::Error::other("A private pipe is required"));
    }
    let _held = installation::open().map_err(io::Error::other)?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        use io::Read;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Initialize {
            id: i32,
            method: String,
            params: serde_json::Map<String, serde_json::Value>,
        }
        let mut stdin = BufReader::new(io::stdin());
        let mut data = Vec::new();
        let n = (&mut stdin).take(8193).read_until(b'\n', &mut data)?;
        let req: Initialize = serde_json::from_slice(&data)?;
        if n > 8192
            || data.last() != Some(&b'\n')
            || req.id <= 0
            || req.method != "initialize"
            || !req.params.is_empty()
        {
            return Err(io::Error::other("Invalid lease initialization"));
        }
        tx.send((req.id, stdin)).map_err(io::Error::other)
    });
    let (id, mut stdin) = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(io::Error::other)?;
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "{}",
        serde_json::json!({"id":id,"result":{"protocol":1}})
    )?;
    stdout.flush()?;
    if stdin.fill_buf()?.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other("Unexpected lease command"))
    }
}
