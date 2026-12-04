use crate::Result;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek},
    path::Path,
};

pub(super) fn single(
    mut archive: File,
    asset: &str,
    wanted: &str,
    to: &Path,
    limit: u64,
    expanded: u64,
) -> Result<()> {
    archive.rewind()?;
    if asset.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(archive)?;
        if zip.len() > 20_000 {
            return Err("excessive_archive".into());
        }
        let mut found = false;
        for index in 0..zip.len() {
            if zip.by_index_data(index)?.name_raw() != wanted.as_bytes() {
                continue;
            }
            let mut entry = zip.by_index(index)?;
            if found
                || entry.is_dir()
                || entry.is_symlink()
                || entry.unix_mode().is_some_and(|m| {
                    m & 0o7000 != 0 || !matches!(m & 0o170000, 0 | 0o100000)
                })
            {
                return Err("invalid_release_member".into());
            }
            let size = entry.size();
            write(&mut entry, size, limit, to)?;
            found = true;
        }
        if !found {
            return Err("missing_release_member".into());
        }
    } else {
        let uncompressed = flate2::read::GzDecoder::new(archive);
        let mut tar = tar::Archive::new(uncompressed.take(expanded + 1));
        let mut found = false;
        for (i, entry) in tar.entries()?.enumerate() {
            let mut entry = entry?;
            if i >= 10_000
                || entry
                    .raw_file_position()
                    .checked_add(entry.size())
                    .is_none_or(|p| p > expanded)
            {
                return Err("excessive_archive".into());
            }
            let path = entry.path_bytes();
            if path.strip_prefix(b"./").unwrap_or(&path) != wanted.as_bytes() {
                continue;
            }
            if found
                || !entry.header().entry_type().is_file()
                || entry.header().mode()? & 0o7000 != 0
            {
                return Err("invalid_release_member".into());
            }
            let size = entry.size();
            write(&mut entry, size, limit, to)?;
            found = true;
        }
        if !found {
            return Err("missing_release_member".into());
        }
    }
    Ok(())
}
pub(super) fn write(input: impl Read, size: u64, limit: u64, path: &Path) -> Result<()> {
    if size > limit {
        return Err("native_binary_too_large".into());
    }
    if size == 0 {
        return Err("empty_release_member".into());
    }
    let mut out = OpenOptions::new().write(true).create_new(true).open(path)?;
    if io::copy(&mut input.take(size + 1), &mut out)? != size {
        return Err("incomplete_release_member".into());
    }
    out.sync_all()?;
    Ok(())
}

pub(super) fn linux_binary(path: &Path) -> Result<()> {
    let mut magic = [0; 4];
    File::open(path)?.read_exact(&mut magic)?;
    if &magic != b"\x7fELF" {
        return Err("invalid_release_executable".into());
    }
    Ok(())
}
