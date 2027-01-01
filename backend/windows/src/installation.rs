//! Share the same installation.lock as the Windows shell and the Inno installer.
type Result<T> = std::result::Result<T, &'static str>;
use std::{
    ffi::OsString,
    fs::{self, File},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr,
};
use windows_sys::Win32::{
    Foundation::GENERIC_READ,
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        GetDriveTypeW,
    },
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

const UNAVAILABLE: &str =
    "The installed Windows package is unavailable or being maintained.";
pub fn editor_grant_path(restore: bool) -> Result<PathBuf> {
    let path = data_directory()?.join(if restore {
        "editor-restore"
    } else {
        "editor-sync"
    });
    local_path(&path, true)?;
    Ok(path)
}
/// Local to the signed-in Windows user, outside the web profile and updates.
/// The contents identify just one pairing, never a reusable credential.
pub fn chat_computer_path() -> Result<PathBuf> {
    let path = data_directory()?.join("chat-computer");
    local_path(&path, true)?;
    Ok(path)
}

pub fn chat_computer(computer: uuid::Uuid) -> bool {
    chat_computer_path().is_ok_and(|path| {
        fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == 36)
            && fs::read(&path).is_ok_and(|v| v == computer.to_string().as_bytes())
    })
}
pub fn data_directory() -> Result<PathBuf> {
    Ok(known_folder(&FOLDERID_LocalAppData)?
        .join("Homelab")
        .join("MiraComputer"))
}
pub fn known_folder(id: &windows_sys::core::GUID) -> Result<PathBuf> {
    let mut raw = ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(id, 0, ptr::null_mut(), &mut raw) } < 0
        || raw.is_null()
    {
        return Err(UNAVAILABLE);
    }
    let mut len = 0;
    // SHGetKnownFolderPath returns a newly allocated, NUL-terminated UTF-16 path.
    while unsafe { *raw.add(len) } != 0 {
        len += 1;
    }
    let path = OsString::from_wide(unsafe { std::slice::from_raw_parts(raw, len) });
    unsafe {
        CoTaskMemFree(raw.cast());
    }
    Ok(PathBuf::from(path))
}

pub fn local_path(path: &Path, settings: bool) -> Result<()> {
    let drive = match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
            _ => return Err(UNAVAILABLE),
        },
        _ => return Err(UNAVAILABLE),
    };
    let root = [u16::from(drive), 58, 92, 0];
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if (settings && kind != 3) || !matches!(kind, 2 | 3 | 5 | 6) {
        return Err(UNAVAILABLE);
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err(UNAVAILABLE);
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(UNAVAILABLE),
        }
    }
    Ok(())
}
pub fn open() -> Result<File> {
    let exe = std::env::current_exe().map_err(|_| UNAVAILABLE)?;
    local_path(&exe, false)?;
    open_at(&data_directory()?)
}

fn open_at(directory: &Path) -> Result<File> {
    let path = directory.join("installation.lock");
    local_path(&path, true)?;
    fs::create_dir_all(directory).map_err(|_| UNAVAILABLE)?;
    let file = File::options()
        .read(true)
        .write(true)
        .access_mode(GENERIC_READ)
        .share_mode(FILE_SHARE_READ)
        .create(true)
        .truncate(false)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
        .map_err(|_| UNAVAILABLE)?;
    let m = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(UNAVAILABLE);
    }
    Ok(file)
}

/// Resolve an installed sibling without following reparse points.
pub fn package_file(name: &str) -> Result<PathBuf> {
    if std::path::Path::new(name).components().count() != 1
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err(UNAVAILABLE);
    }
    let exe = std::env::current_exe().map_err(|_| UNAVAILABLE)?;
    let file = exe.parent().ok_or(UNAVAILABLE)?.join(name);
    binary(&file)?;
    Ok(file)
}

/// Reject missing or empty package binaries and paths through reparse points.
pub(crate) fn binary(path: &Path) -> Result<()> {
    local_path(path, false)?;
    let meta = fs::metadata(path).map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(UNAVAILABLE);
    }
    Ok(())
}
