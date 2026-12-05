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

pub(super) fn user_instance() -> io::Result<OwnedHandle> {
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
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Homelab is already running for this Windows account.",
            ));
        }
        Ok(OwnedHandle::from_raw_handle(handle.0))
    }
}

fn folder(id: &windows::core::GUID) -> io::Result<PathBuf> {
    let p = unsafe { SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) }?;
    let path = unsafe { p.to_hstring() };
    unsafe { CoTaskMemFree(Some(p.0.cast())) };
    Ok(PathBuf::from(path.to_os_string()))
}
fn startup_paths() -> io::Result<(PathBuf, PathBuf)> {
    let template = folder(&FOLDERID_LocalAppData)?
        .join(r"Programs\Homelab\MiraComputer\Homelab startup.lnk");
    let shortcut = folder(&FOLDERID_Startup)?.join("Homelab.lnk");
    for p in [&template, &shortcut] {
        installation::local_path(p, true).map_err(io::Error::other)?;
    }
    if !template.is_file() {
        return Err(io::Error::other(
            "Install Homelab for this Windows account to change startup.",
        ));
    }
    Ok((template, shortcut))
}
pub(super) fn start_on_login(change: Option<bool>) -> io::Result<bool> {
    let (template, shortcut) = startup_paths()?;
    match change {
        Some(true) if !shortcut.exists() => {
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
        Some(false) if shortcut.exists() => fs::remove_file(&shortcut)?,
        _ => (),
    }
    shortcut.try_exists()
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
    for part in [
        "mira-computer-desktop.exe",
        "mira-device-work.exe",
        "mira-computer.exe",
        "mira-computer-consent.exe",
        "mira-computer-worker-host.exe",
        "mira-computer-worker.exe",
        "mira-window-capture.exe",
        "mira-browser.exe",
        "WebView2Loader.dll",
        "cua_driver_sdk.dll",
    ] {
        let p = base.join(part);
        installation::local_path(&p, false).map_err(io::Error::other)?;
        if !p.is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, part));
        }
    }
    crate::loader::browser_engine(base).map_err(io::Error::other)?;
    Ok(())
}
pub(super) fn relaunch(version: &str, reconnect: bool) -> io::Result<()> {
    let executable = folder(&FOLDERID_LocalAppData)?
        .join(r"Programs\Homelab\MiraComputer\versions")
        .join(version)
        .join("mira-computer-desktop.exe");
    installation::local_path(&executable, false).map_err(io::Error::other)?;
    if !executable.is_file() {
        return Err(io::Error::other("The installed update is unavailable."));
    }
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
    cmd.current_dir(executable.parent().unwrap()).spawn()?;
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
