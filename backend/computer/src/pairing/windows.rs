use super::{Result, SERVICE};
use std::{ptr, slice};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
        CredFree, CredReadW, CredWriteW,
    },
};
const UNAVAILABLE: &str = "The Windows credential store is unavailable.";
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
fn target(account: &str) -> Vec<u16> {
    wide(&format!("{SERVICE}/{account}"))
}

struct Entry(*mut CREDENTIALW);
impl Drop for Entry {
    fn drop(&mut self) {
        unsafe { CredFree(self.0.cast()) };
    }
}
pub(super) async fn read(account: &str) -> Result<Option<Vec<u8>>> {
    let name = target(account);
    let mut raw = ptr::null_mut();
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            Ok(None)
        } else {
            Err(UNAVAILABLE)
        };
    }
    let entry = Entry(raw);
    let stored = unsafe { entry.0.as_ref() }.ok_or(UNAVAILABLE)?;
    if stored.CredentialBlob.is_null() || !(1..=1024).contains(&stored.CredentialBlobSize)
    {
        return Err(super::INVALID);
    }
    // Previous Windows releases stored the exact JSON bytes as a generic UTF-8 blob.
    Ok(Some(
        unsafe {
            slice::from_raw_parts(
                stored.CredentialBlob,
                stored.CredentialBlobSize as usize,
            )
        }
        .to_vec(),
    ))
}
pub(super) async fn save(account: &str, bytes: &[u8]) -> Result<()> {
    let mut name = target(account);
    let mut user = wide(account);
    let value = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlob: bytes.as_ptr().cast_mut(),
        CredentialBlobSize: bytes.len().try_into().map_err(|_| UNAVAILABLE)?,
        ..Default::default()
    };
    if unsafe { CredWriteW(&value, 0) } == 0 {
        return Err(UNAVAILABLE);
    }
    Ok(())
}
pub(super) async fn remove(account: &str) -> Result<()> {
    let name = target(account);
    if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
        && unsafe { GetLastError() } != ERROR_NOT_FOUND
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}
