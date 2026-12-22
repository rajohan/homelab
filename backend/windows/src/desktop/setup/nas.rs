//! Windows owns the SMB interaction. Neither passwords nor arbitrary UNC paths
//! pass through the dashboard, the computer protocol or this app.
use super::{Outcome, Prompt};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{
        ERROR_ALREADY_ASSIGNED, ERROR_CANCELLED, ERROR_CONNECTION_UNAVAIL,
        ERROR_DEVICE_ALREADY_REMEMBERED, ERROR_FILE_NOT_FOUND, ERROR_NOT_CONNECTED,
        ERROR_SESSION_CREDENTIAL_CONFLICT, GetLastError, NO_ERROR,
    },
    NetworkManagement::WNet::{
        CONNECT_INTERACTIVE, CONNECT_UPDATE_PROFILE, NETRESOURCEW, RESOURCETYPE_DISK,
        WNetAddConnection3W, WNetGetConnectionW,
    },
    Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW},
};

const SHARE: &str = r"\\nas.home.rajohan.no\files";
const BUSY: &str = "N: is already in use. The existing drive was left in place.";
const UNKNOWN: &str =
    "Windows could not verify drive N:. Check your network and mapped drives.";

pub(super) fn mapped() -> Result<bool, &'static str> {
    let drive = windows_sys::w!("N:");
    let mut data = [0u16; 1024];
    let mut n = data.len() as u32;
    match unsafe { WNetGetConnectionW(drive, data.as_mut_ptr(), &mut n) } {
        NO_ERROR => {
            let end = data.iter().position(|&c| c == 0).ok_or(UNKNOWN)?;
            let remote = String::from_utf16(&data[..end]).map_err(|_| UNKNOWN)?;
            if !remote.eq_ignore_ascii_case(SHARE) {
                return Err(BUSY);
            }
            return Ok(true);
        }
        ERROR_CONNECTION_UNAVAIL => {
            return Err("A saved N: drive is offline. Reconnect it in File Explorer.");
        }
        ERROR_NOT_CONNECTED => (),
        _ => return Err(UNKNOWN),
    }
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(UNKNOWN);
    }
    if mask & (1 << (b'N' - b'A')) != 0
        || unsafe { QueryDosDeviceW(drive, data.as_mut_ptr(), data.len() as u32) } != 0
    {
        return Err(BUSY);
    }
    if unsafe { GetLastError() } != ERROR_FILE_NOT_FOUND {
        return Err(UNKNOWN);
    }
    Ok(false)
}

pub(super) fn connect(prompt: &Prompt) -> Outcome {
    if mapped()? {
        return Ok("N: is already connected to the NAS.");
    }
    if !prompt.confirm(
        r"Connect N: to \\nas.home.rajohan.no\files and reconnect it at sign-in? Windows will ask for credentials if needed.",
    )? {
        return Ok("");
    }
    if mapped()? {
        return Ok("N: is already connected to the NAS.");
    }
    let mut local = [b'N' as u16, b':' as u16, 0];
    let mut remote: Vec<u16> = SHARE.encode_utf16().chain([0]).collect();
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpLocalName: local.as_mut_ptr(),
        lpRemoteName: remote.as_mut_ptr(),
        ..Default::default()
    };
    let result = unsafe {
        WNetAddConnection3W(
            prompt.owner,
            &resource,
            null(),
            null(),
            CONNECT_INTERACTIVE | CONNECT_UPDATE_PROFILE,
        )
    };
    match result {
        NO_ERROR if mapped()? => {
            Ok("N: is connected to the NAS. Windows will reconnect at sign-in.")
        }
        NO_ERROR => Err(UNKNOWN),
        ERROR_CANCELLED => Ok(""),
        ERROR_ALREADY_ASSIGNED | ERROR_DEVICE_ALREADY_REMEMBERED => Err(BUSY),
        ERROR_SESSION_CREDENTIAL_CONFLICT => {
            Err("Windows is already connected to the NAS with another account.")
        }
        _ => Err(
            "Could not connect to the NAS. Check the network and your Windows sign-in for the share.",
        ),
    }
}
