use super::protocol::Result;
use std::{
    ffi::OsString,
    fs::File,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HWND},
    Security::{GetTokenInformation, TOKEN_QUERY, TokenElevation},
    Storage::FileSystem::{FILE_READ_ATTRIBUTES, GetFinalPathNameByHandleW},
    System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::WindowsAndMessaging::*,
};
#[derive(Clone)]
pub(crate) struct Identity {
    pub hwnd: usize,
    pub pid: u32,
    pub started: u64,
    pub exe: PathBuf,
    pub title: String,
}
impl Identity {
    pub fn same(&self, other: &Self) -> bool {
        self.hwnd == other.hwnd
            && self.pid == other.pid
            && self.started == other.started
            && self
                .exe
                .as_os_str()
                .eq_ignore_ascii_case(other.exe.as_os_str())
    }
    pub fn current(&self) -> bool {
        self::get(self.hwnd as HWND).is_ok_and(|new| self.same(&new))
    }
    pub fn label(&self) -> String {
        format!(
            "{} · {}",
            self.title,
            self.exe.file_name().unwrap_or_default().to_string_lossy()
        )
    }
}
pub(crate) fn get(hwnd: HWND) -> Result<Identity> {
    let mut pid = 0;
    let mut session = 0;
    let mut current = 0;
    unsafe {
        if hwnd.is_null()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || IsWindowVisible(hwnd) == 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || ProcessIdToSessionId(pid, &mut session) == 0
            || ProcessIdToSessionId(GetCurrentProcessId(), &mut current) == 0
            || session == 0
            || session != current
        {
            return Err("Window unavailable".into());
        }
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return Err("Process unavailable".into());
        }
        let process = OwnedHandle::from_raw_handle(raw);
        let process = process.as_raw_handle();
        let mut raw = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut raw) == 0 {
            return Err("Process token unavailable".into());
        }
        let token = OwnedHandle::from_raw_handle(raw);
        let mut elevated: u32 = 0;
        let mut returned = 0;
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&raw mut elevated).cast(),
            4,
            &mut returned,
        ) == 0
            || returned != 4
            || elevated != 0
        {
            return Err("Elevated window".into());
        }
        let path = |native| -> Result<OsString> {
            let mut buffer = [0u16; 4096];
            let mut n = buffer.len() as u32;
            if QueryFullProcessImageNameW(process, native, buffer.as_mut_ptr(), &mut n)
                == 0
                || n == 0
                || n as usize >= buffer.len()
            {
                return Err("No executable path".into());
            }
            Ok(OsString::from_wide(&buffer[..n as usize]))
        };
        let native = path(PROCESS_NAME_NATIVE)?
            .to_string_lossy()
            .to_ascii_lowercase();
        if !native
            .strip_prefix(r"\device\harddiskvolume")
            .is_some_and(|s| s.as_bytes().first().is_some_and(u8::is_ascii_digit))
        {
            return Err("Local volume required".into());
        }
        let file = File::options()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(7)
            .open(path(0)?)?;
        let mut buffer = [0u16; 4096];
        let n = GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        ) as usize;
        if n == 0 || n >= buffer.len() {
            return Err("Invalid local executable path".into());
        }
        let units = buffer[..n]
            .strip_prefix(&[92, 92, 63, 92])
            .unwrap_or(&buffer[..n]);
        if units.len() < 4
            || units[1] != 58
            || units[2] != 92
            || !((65..=90).contains(&units[0]) || (97..=122).contains(&units[0]))
        {
            return Err("Local drive required".into());
        }
        let exe = PathBuf::from(OsString::from_wide(units));
        if !exe
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err("Local executable required".into());
        }
        let (mut created, mut exited, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        if GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)
            == 0
        {
            return Err("Process identity unavailable".into());
        }
        let mut title = [0u16; 513];
        let len =
            GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
        Ok(Identity {
            hwnd: hwnd as usize,
            pid,
            started: (u64::from(created.dwHighDateTime) << 32)
                | u64::from(created.dwLowDateTime),
            exe,
            title: String::from_utf16_lossy(&title[..len]),
        })
    }
}
pub(crate) const MAX_WINDOWS: usize = 200;
pub(crate) fn inventory() -> Result<Vec<Identity>> {
    crate::browser::ready_desktop()?;
    unsafe extern "system" fn enumerate(hwnd: HWND, data: isize) -> i32 {
        let result = unsafe { &mut *(data as *mut Vec<Identity>) };
        if let Ok(window) = get(hwnd)
            && window.pid != std::process::id()
            && !window.title.is_empty()
        {
            result.push(window);
        }
        i32::from(result.len() < MAX_WINDOWS)
    }
    let mut out = Vec::new();
    let ok = unsafe { EnumWindows(Some(enumerate), (&raw mut out) as isize) };
    if ok == 0 && out.len() < MAX_WINDOWS {
        return Err("Window enumeration unavailable".into());
    }
    Ok(out)
}
