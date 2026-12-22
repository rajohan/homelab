//! Optional Windows components. Elevate only the built-in, absolute Windows
//! executables for fixed operations after the local user's explicit consent.
use super::{Prompt, present, wide};
use std::{
    ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null, thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::{
        Services::*,
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    },
    UI::{
        Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
        WindowsAndMessaging::SW_HIDE,
    },
};

const MISSING: &str =
    "Windows could not install OpenSSH Client. Check Windows Update and try again.";
const AGENT: &str =
    "The Windows OpenSSH agent is unavailable. Allow Windows to start it and try again.";
const APPROVAL: &str =
    "Windows setup was cancelled or administrator approval is unavailable.";

fn system() -> Result<PathBuf, &'static str> {
    let mut data = [0_u16; 1024];
    let size =
        unsafe { GetSystemDirectoryW(data.as_mut_ptr(), data.len() as u32) } as usize;
    if size == 0 || size >= data.len() {
        return Err(MISSING);
    }
    Ok(PathBuf::from(OsString::from_wide(&data[..size])))
}

pub(super) fn tools() -> Result<Option<PathBuf>, &'static str> {
    let dir = system()?.join("OpenSSH");
    for file in ["ssh-keygen.exe", "ssh.exe", "ssh-add.exe"] {
        if !present(&dir.join(file))? {
            return Ok(None);
        }
    }
    Ok(Some(dir))
}

#[derive(Default)]
pub(super) struct Agent {
    automatic: bool,
    running: bool,
}

impl Agent {
    pub fn ready(&self) -> bool {
        self.automatic && self.running
    }
}

pub(super) fn agent() -> Result<Agent, &'static str> {
    unsafe {
        let manager = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return Err(AGENT);
        }
        let service = OpenServiceW(
            manager,
            windows_sys::w!("ssh-agent"),
            SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
        );
        CloseServiceHandle(manager);
        if service.is_null() {
            return Err(AGENT);
        }
        // QueryServiceConfigW requires an aligned buffer of at most 8 KiB.
        let mut storage = [0_usize; 8192 / size_of::<usize>()];
        let config = storage.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        let mut needed = 0;
        let mut status = SERVICE_STATUS::default();
        let ok = QueryServiceConfigW(service, config, 8192, &mut needed) != 0
            && QueryServiceStatus(service, &mut status) != 0;
        CloseServiceHandle(service);
        if !ok {
            return Err(AGENT);
        }
        Ok(Agent {
            automatic: (*config).dwStartType == SERVICE_AUTO_START,
            running: status.dwCurrentState == SERVICE_RUNNING,
        })
    }
}

enum Component {
    Client,
    Automatic,
    Start,
}

fn enable(prompt: &Prompt, component: Component) -> Result<(), &'static str> {
    prompt.check_session()?;
    let (name, parameters, failure) = match component {
        Component::Client => (
            "dism.exe",
            "/Online /Add-Capability /CapabilityName:OpenSSH.Client~~~~0.0.1.0 /Quiet /NoRestart",
            MISSING,
        ),
        Component::Automatic => ("sc.exe", "config ssh-agent start= auto", AGENT),
        Component::Start => ("sc.exe", "start ssh-agent", AGENT),
    };
    let dir = system()?;
    let exe = dir.join(name);
    if !present(&exe)? {
        return Err(failure);
    }
    let (exe, cwd) = (wide(&exe), wide(&dir));
    let args: Vec<u16> = parameters.encode_utf16().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: prompt.owner,
        lpVerb: windows_sys::w!("runas"),
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        lpDirectory: cwd.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    let mut code = 1;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err(APPROVAL);
        }
        let completed = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        if !completed {
            return Err(failure);
        }
    }
    match code {
        0 => prompt.check_session(),
        3010 => Err(
            "Restart Windows to finish installing OpenSSH, then choose Set up SSH again.",
        ),
        _ => Err(failure),
    }
}

pub(super) fn prepare(prompt: &Prompt) -> Result<PathBuf, &'static str> {
    if tools()?.is_none() {
        enable(prompt, Component::Client)?;
    }
    let dir = tools()?.ok_or(MISSING)?;
    let status = agent()?;
    if !status.automatic {
        enable(prompt, Component::Automatic)?;
    }
    if !agent()?.running {
        enable(prompt, Component::Start)?;
    }
    for _ in 0..30 {
        if agent()?.ready() {
            return Ok(dir);
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(AGENT)
}
