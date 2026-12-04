use std::{io, mem::size_of};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{RemoteDesktop::*, StationsAndDesktops::*},
    },
    core::PWSTR,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct DesktopSession {
    pub session_id: u32,
    pub connected_at: i64,
}

/// Bind local disclosure and input to one connected, unlocked normal user desktop.
pub fn ready_desktop() -> io::Result<DesktopSession> {
    let denied = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Interactive user desktop unavailable.",
        )
    };
    let mut id = 0;
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut id)?;
        if id == 0 {
            return Err(denied());
        }
        let mut buf = PWSTR::null();
        let mut len = 0;
        WTSQuerySessionInformationW(None, id, WTSSessionInfoEx, &mut buf, &mut len)?;
        if buf.is_null() {
            return Err(denied());
        }
        let info = (len as usize >= size_of::<WTSINFOEXW>())
            .then(|| *buf.0.cast::<WTSINFOEXW>());
        WTSFreeMemory(buf.0.cast());
        let info = info
            .filter(|v| v.Level == 1)
            .ok_or_else(denied)?
            .Data
            .WTSInfoExLevel1;
        if info.SessionId != id
            || info.SessionState != WTSActive
            || info.SessionFlags != WTS_SESSIONSTATE_UNLOCK as i32
        {
            return Err(denied());
        }
        let desk =
            OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)?;
        let mut name = [0u16; 256];
        let result = GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            (name.len() * 2) as u32,
            None,
        );
        let _ = CloseDesktop(desk);
        result?;
        let end = name.iter().position(|v| *v == 0).ok_or_else(denied)?;
        if !name[..end].iter().copied().eq("Default".encode_utf16()) {
            return Err(denied());
        }
        Ok(DesktopSession {
            session_id: id,
            connected_at: info.ConnectTime,
        })
    }
}
