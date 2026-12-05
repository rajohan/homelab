//! A window ticket is valid only on a private pipe between the installed desktop and browser.
use crate::installation;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows::{
    Win32::{
        Foundation::{FILETIME, HANDLE, HLOCAL, HWND, LocalFree, RECT},
        Security::{
            Authorization::{
                ConvertSidToStringSidW,
                ConvertStringSecurityDescriptorToSecurityDescriptorW,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER, TokenSessionId, TokenUser,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
            SECURITY_SQOS_PRESENT,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW,
                Process32NextW, TH32CS_SNAPPROCESS,
            },
            Pipes::*,
            Threading::{
                GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, OpenProcess,
                OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            HiDpi::{AreDpiAwarenessContextsEqual, GetWindowDpiAwarenessContext},
            WindowsAndMessaging::{
                GA_ROOT, GetAncestor, GetClientRect, GetPropW, GetWindowThreadProcessId,
                RemovePropW, SetPropW,
            },
        },
    },
    core::{HSTRING, PWSTR},
};

pub const ATTACHED: u8 = 1;
pub const LAYOUT: u8 = 2;
pub const FOCUS_ADDRESS: u8 = 3;
pub const CLAIM_PANEL: u8 = 4;

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Browser surface unavailable.",
    )
}
fn owned(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(h.0) })
}
fn handle(h: &impl AsRawHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}
fn marker(ticket: Uuid) -> HSTRING {
    format!("Homelab.BrowserSlot.{}", ticket.simple()).into()
}
fn pipe_name(ticket: Uuid) -> String {
    format!(
        r"\\.\pipe\Homelab.Mira.BrowserSurface.{}",
        hex::encode_upper(Sha256::digest(ticket.to_bytes_le()))
    )
}

pub fn mark_slot(slot: HWND, ticket: Uuid) -> io::Result<()> {
    unsafe { SetPropW(slot, &marker(ticket), Some(HANDLE(1usize as _))) }?;
    Ok(())
}
pub fn unmark_slot(slot: HWND, ticket: Uuid) {
    unsafe {
        let _ = RemovePropW(slot, &marker(ticket));
    }
}

pub fn check_panel(
    slot: HWND,
    page: HWND,
    ticket: Uuid,
    owner: u32,
) -> io::Result<(i32, i32)> {
    let mut bounds = RECT::default();
    let (mut slot_pid, mut root_pid) = (0, 0);
    unsafe {
        let root = GetAncestor(slot, GA_ROOT);
        if root.0.is_null()
            || slot == root
            || owner == 0
            || GetWindowThreadProcessId(slot, Some(&mut slot_pid)) == 0
            || GetWindowThreadProcessId(root, Some(&mut root_pid)) == 0
            || owner != slot_pid
            || owner != root_pid
            || GetPropW(slot, &marker(ticket)).0 as usize != 1
            || !AreDpiAwarenessContextsEqual(
                GetWindowDpiAwarenessContext(slot),
                GetWindowDpiAwarenessContext(page),
            )
            .as_bool()
        {
            return Err(denied());
        }
        GetClientRect(slot, &mut bounds)?;
    }
    if !(1..=32768).contains(&bounds.right) || !(1..=32768).contains(&bounds.bottom) {
        return Err(denied());
    }
    Ok((bounds.right, bounds.bottom))
}

struct Process {
    pid: u32,
    file: OwnedHandle,
}
impl Process {
    fn open(pid: u32) -> io::Result<Self> {
        Ok(Self {
            pid,
            file: owned(unsafe {
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            }?)?,
        })
    }
    fn created(&self) -> io::Result<u64> {
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe { GetProcessTimes(handle(&self.file), &mut c, &mut e, &mut k, &mut u) }?;
        Ok(u64::from(c.dwLowDateTime) | (u64::from(c.dwHighDateTime) << 32))
    }
    fn parent(&self) -> io::Result<Self> {
        let snapshot =
            owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        unsafe { Process32FirstW(handle(&snapshot), &mut entry) }?;
        loop {
            if entry.th32ProcessID == self.pid {
                break;
            }
            unsafe { Process32NextW(handle(&snapshot), &mut entry) }?;
        }
        let parent = Self::open(entry.th32ParentProcessID)?;
        if parent.created()? > self.created()? {
            return Err(denied());
        }
        Ok(parent)
    }
    fn installed(&self, name: &str) -> io::Result<()> {
        let expected = installation::package_file(name).map_err(|_| denied())?;
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        let mut status = 0;
        unsafe {
            QueryFullProcessImageNameW(
                handle(&self.file),
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut n,
            )?;
            GetExitCodeProcess(handle(&self.file), &mut status)?;
        }
        let actual = PathBuf::from(OsString::from_wide(&buf[..n as usize]));
        let current = unsafe { GetCurrentProcess() };
        if status != 259
            || session(handle(&self.file))? != session(current)?
            || !expected
                .as_os_str()
                .eq_ignore_ascii_case(actual.as_os_str())
        {
            return Err(denied());
        }
        Ok(())
    }
    fn browser_chain(&self) -> io::Result<()> {
        self.installed("mira-browser.exe")?;
        let worker = self.parent()?;
        worker.installed("mira-device-work.exe")?;
        worker.parent()?.installed("mira-computer.exe")
    }
}
fn token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut out = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut out) }?;
    owned(out)
}
fn session(process: HANDLE) -> io::Result<u32> {
    let t = token(process)?;
    let (mut id, mut len) = (0u32, 0);
    unsafe {
        GetTokenInformation(
            handle(&t),
            TokenSessionId,
            Some((&raw mut id).cast()),
            4,
            &mut len,
        )
    }?;
    Ok(id)
}
pub(crate) fn installed_desktop(pid: u32) -> io::Result<()> {
    Process::open(pid)?.installed("mira-computer-desktop.exe")
}

pub fn verification_parent() -> io::Result<u32> {
    let parent = Process::open(std::process::id())?.parent()?;
    parent.browser_chain()?;
    Ok(parent.pid)
}
fn peer(file: &File, desktop: bool) -> io::Result<u32> {
    let mut pid = 0;
    unsafe {
        if desktop {
            GetNamedPipeClientProcessId(handle(file), &mut pid)?;
        } else {
            GetNamedPipeServerProcessId(handle(file), &mut pid)?;
        }
    }
    let p = Process::open(pid)?;
    if desktop {
        p.installed("mira-computer-desktop.exe")?;
    } else {
        p.browser_chain()?;
    }
    Ok(pid)
}
fn available(file: &File) -> io::Result<usize> {
    let mut count = 0;
    unsafe { PeekNamedPipe(handle(file), None, 0, None, Some(&mut count), None) }?;
    Ok(count as usize)
}
pub fn connect(ticket: Uuid, slot: HWND) -> io::Result<(File, u32)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let name = pipe_name(ticket);
    let mut pipe = loop {
        match File::options()
            .read(true)
            .write(true)
            .security_qos_flags((SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).0)
            .open(&name)
        {
            Ok(file) => break file,
            Err(e)
                if matches!(e.raw_os_error(), Some(2 | 231))
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(e),
        }
    };
    let pid = peer(&pipe, false)?;
    let mut packet = [0; 24];
    packet[..16].copy_from_slice(&ticket.to_bytes_le());
    packet[16..].copy_from_slice(&(slot.0 as usize as u64).to_le_bytes());
    pipe.write_all(&packet)?;
    while available(&pipe)? == 0 {
        if Instant::now() >= deadline + Duration::from_millis(1500) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(15));
    }
    let mut ack = [0];
    pipe.read_exact(&mut ack)?;
    if ack[0] != ATTACHED {
        return Err(denied());
    }
    Ok((pipe, pid))
}

struct Allocation(HLOCAL);
impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe {
            LocalFree(Some(self.0));
        }
    }
}
pub(crate) fn current_user_sid() -> io::Result<String> {
    let t = token(unsafe { GetCurrentProcess() })?;
    let mut n = 0;
    let _ = unsafe { GetTokenInformation(handle(&t), TokenUser, None, 0, &mut n) };
    if n < size_of::<TOKEN_USER>() as u32 || n > 65536 {
        return Err(denied());
    }
    let mut data = vec![0usize; (n as usize).div_ceil(size_of::<usize>())];
    unsafe {
        GetTokenInformation(
            handle(&t),
            TokenUser,
            Some(data.as_mut_ptr().cast()),
            n,
            &mut n,
        )?;
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid)?;
        let _sid_mem = Allocation(HLOCAL(sid.0.cast()));
        sid.to_string().map_err(|_| denied())
    }
}
fn security_descriptor() -> io::Result<Allocation> {
    let acl = HSTRING::from(format!("D:P(D;;GA;;;NU)(A;;GA;;;{})", current_user_sid()?));
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&acl, 1, &mut sd, None)?;
        Ok(Allocation(HLOCAL(sd.0)))
    }
}
pub struct Listener {
    pipe: File,
    connected: bool,
}
impl Listener {
    pub fn new(ticket: Uuid) -> io::Result<Self> {
        let descriptor = security_descriptor()?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0.0,
            ..Default::default()
        };
        let h = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(pipe_name(ticket)),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE
                    | PIPE_READMODE_BYTE
                    | PIPE_NOWAIT
                    | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                64,
                0,
                Some(&sa),
            )
        };
        Ok(Self {
            pipe: File::from(owned(h)?),
            connected: false,
        })
    }
    /// Called on the UI thread. No Windows message is held up by a half-open client.
    pub fn handshake(&mut self, ticket: Uuid) -> io::Result<Option<(HWND, u32)>> {
        if !self.connected {
            match unsafe { ConnectNamedPipe(handle(&self.pipe), None) } {
                Ok(()) => {}
                Err(e)
                    if e.code()
                        == windows::Win32::Foundation::ERROR_PIPE_CONNECTED
                            .to_hresult() => {}
                Err(e)
                    if e.code()
                        == windows::Win32::Foundation::ERROR_PIPE_LISTENING
                            .to_hresult() =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(e.into()),
            }
            self.connected = true;
        }
        if available(&self.pipe)? < 24 {
            return Ok(None);
        }
        let pid = peer(&self.pipe, true)?;
        let mut packet = [0; 24];
        self.pipe.read_exact(&mut packet)?;
        if packet[..16] != ticket.to_bytes_le() {
            return Err(denied());
        }
        let raw = u64::from_le_bytes(packet[16..24].try_into().unwrap());
        Ok(Some((
            HWND(usize::try_from(raw).map_err(|_| denied())? as _),
            pid,
        )))
    }
    pub fn send(&mut self, byte: u8) -> io::Result<()> {
        self.pipe.write_all(&[byte])
    }
    pub fn command(&mut self) -> io::Result<Option<(u8, u16)>> {
        if available(&self.pipe)? == 0 {
            return Ok(None);
        }
        let mut tag = 0u8;
        unsafe {
            PeekNamedPipe(
                handle(&self.pipe),
                Some((&raw mut tag).cast()),
                1,
                None,
                None,
                None,
            )
        }?;
        let size = match tag {
            LAYOUT => 3,
            CLAIM_PANEL => 1,
            _ => return Err(denied()),
        };
        if available(&self.pipe)? < size {
            return Ok(None);
        }
        let mut bytes = [0; 3];
        self.pipe.read_exact(&mut bytes[..size])?;
        let scale = u16::from_le_bytes([bytes[1], bytes[2]]);
        if scale != 0 && !(100..=300).contains(&scale) {
            return Err(denied());
        }
        Ok(Some((tag, scale)))
    }
}
