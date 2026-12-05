//! Inventory, archive and qualify the exact payload consumed by the per-user installer.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
};

const MIB: u64 = 1024 * 1024;
const REQUIRED: [&str; 9] = [
    "mira-computer-desktop.exe",
    "mira-device-work.exe",
    "mira-computer.exe",
    "mira-computer-consent.exe",
    "mira-computer-worker-host.exe",
    "mira-computer-worker.exe",
    "mira-window-capture.exe",
    "mira-browser.exe",
    "browser-runtime/msedgewebview2.exe",
];

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    size: u64,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Release {
    schema_version: u8,
    platform: String,
    version: String,
    revision: String,
    driver: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bun: Option<String>,
    archive: Asset,
    #[serde(skip_serializing_if = "Option::is_none")]
    installer: Option<Asset>,
    files: Vec<Entry>,
}

fn filename(s: &str) -> Result {
    if s.len() > 240 {
        return Err("Long Windows package path.".into());
    }
    for part in s.split('/') {
        let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
        let reserved = ["con", "prn", "aux", "nul"].contains(&stem.as_str())
            || ["com", "lpt"].iter().any(|p| {
                stem.strip_prefix(p).is_some_and(|n| {
                    n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit())
                })
            });
        if part.is_empty()
            || part.ends_with('.')
            || reserved
            || !(part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
                || part == "Trust Protection Lists" && s.starts_with("browser-runtime/"))
        {
            return Err(format!("Invalid Windows package path {s}.").into());
        }
    }
    Ok(())
}
fn ordinary(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        } // FILE_ATTRIBUTE_REPARSE_POINT
    }
    !m.is_symlink()
}
fn hash_file(path: &Path, max: u64) -> Result<(u64, String)> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Prevent writes and renames during the read. Open the reparse point itself.
        options.share_mode(1).custom_flags(0x00200000);
    }
    let file = options.open(path)?;
    let before = file.metadata()?;
    if !before.is_file() || !ordinary(&before) || before.len() > max {
        return Err("Invalid release file.".into());
    }
    let (size, sha256) = hash_reader(file)?;
    let after = fs::symlink_metadata(path)?;
    if size != before.len()
        || size != after.len()
        || before.modified()? != after.modified()?
        || !ordinary(&after)
    {
        return Err("File changed while hashing.".into());
    }
    Ok((size, sha256))
}
fn inventory(dir: &Path) -> Result<Vec<Entry>> {
    fn visit(base: &Path, dir: &Path, files: &mut Vec<Entry>, total: &mut u64) -> Result {
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir() || !ordinary(&meta) {
            return Err("Invalid package directory.".into());
        }
        for child in fs::read_dir(dir)? {
            let path = child?.path();
            let name = path
                .strip_prefix(base)?
                .to_str()
                .ok_or("Invalid package path.")?
                .replace('\\', "/");
            filename(&name)?;
            let meta = fs::symlink_metadata(&path)?;
            if !ordinary(&meta) {
                return Err("Links are not allowed in a release.".into());
            }
            if meta.is_dir() {
                visit(base, &path, files, total)?
            } else if meta.is_file() && files.len() < 2048 {
                let (size, sha256) = hash_file(&path, 512 * MIB)?;
                *total += size;
                if *total > 2048 * MIB {
                    return Err("Package too large.".into());
                }
                files.push(Entry {
                    path: name,
                    size,
                    sha256,
                });
            } else {
                return Err("Unsupported or oversized package.".into());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    visit(dir, dir, &mut files, &mut 0)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
impl Release {
    fn validate(&self) -> Result {
        let stem = format!("mira-computer-{}-windows-x64", self.version);
        let runtime = match (&self.node, &self.bun) {
            (Some(v), None) | (None, Some(v)) => v,
            _ => return Err("Invalid runtime identity.".into()),
        };
        if self.schema_version != 1
            || self.platform != "windows-x64"
            || ![&self.version, &self.driver, runtime]
                .iter()
                .all(|v| numeric_version(v, 3))
            || !hex(&self.revision, 40)
            || self.archive.name != format!("{stem}.zip")
            || !self.archive.valid(1024 * MIB)
            || self.installer.as_ref().is_some_and(|a| {
                a.name != format!("{stem}-setup.exe") || !a.valid(512 * MIB)
            })
            || !(5..=2048).contains(&self.files.len())
        {
            return Err("Invalid Windows release identity.".into());
        }
        let mut names = BTreeSet::new();
        let mut total = 0;
        for file in &self.files {
            filename(&file.path)?;
            if !names.insert(file.path.to_ascii_lowercase())
                || file.size > 512 * MIB
                || !hex(&file.sha256, 64)
            {
                return Err("Invalid or duplicate package member.".into());
            }
            total += file.size;
        }
        if total > 2048 * MIB
            || REQUIRED
                .iter()
                .any(|name| !self.files.iter().any(|f| f.path == *name && f.size > 0))
        {
            return Err("Incomplete or oversized Windows package.".into());
        }
        for name in &names {
            for (i, _) in name.match_indices('/') {
                if names.contains(&name[..i]) {
                    return Err("Conflicting Windows package paths.".into());
                }
            }
        }
        Ok(())
    }
    fn verify(&self, dir: &Path) -> Result {
        let actual = inventory(dir)?;
        let mut expected: Vec<_> = self.files.iter().collect();
        expected.sort_by(|a, b| a.path.cmp(&b.path));
        if !actual.iter().eq(expected) {
            return Err("Windows package differs from its manifest.".into());
        }
        Ok(())
    }
}
impl Asset {
    fn read(path: &Path, max: u64) -> Result<Self> {
        let (size, sha256) = hash_file(path, max)?;
        Ok(Self {
            name: file_name(path)?.to_owned(),
            size,
            sha256,
        })
    }
    fn valid(&self, max: u64) -> bool {
        self.size > 0 && self.size <= max && hex(&self.sha256, 64)
    }
}
fn archive(dir: &Path, files: &[Entry], archive: &Path, extracted: &Path) -> Result {
    let tar = system()?.join("System32/tar.exe");
    let mut list = tempfile::NamedTempFile::new()?;
    for f in files {
        writeln!(list, "{}", f.path)?;
    }
    list.flush()?;
    command(
        Command::new(&tar)
            .args(["-a", "-cf"])
            .arg(archive)
            .args([
                "--options",
                "zip:compression=deflate,zip:compression-level=1",
                "-T",
            ])
            .arg(list.path())
            .current_dir(dir),
    )?;
    fresh(extracted)?;
    command(
        Command::new(tar)
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(extracted),
    )
}
fn installer(
    b: &Build,
    dir: &Path,
    out: &Path,
    iscc: &Path,
    release: &Release,
) -> Result<PathBuf> {
    release.verify(dir)?;
    if output(Command::new(iscc).arg("--version"))?
        != b.metadata["config"]["windows"]["inno"]["version"]
    {
        return Err("Use the pinned Inno Setup compiler.".into());
    }
    fresh(out)?;
    let files = out.join("payload-files.iss");
    let inventory = out.join("payload-inventory.iss");
    let mut entries = File::create_new(&files)?;
    let mut hashes = File::create_new(&inventory)?;
    writeln!(
        hashes,
        "SetArrayLength(ExpectedPaths, {});\nSetArrayLength(ExpectedHashes, {});",
        release.files.len(),
        release.files.len()
    )?;
    let engine = string(&b.metadata["config"]["windows"]["browserRuntime"]["version"])?;
    for (i, f) in release.files.iter().enumerate() {
        let relative = f.path.replace('/', "\\");
        let (base, member) =
            if let Some(path) = relative.strip_prefix("browser-runtime\\") {
                (format!("{{app}}\\browser-engines\\{engine}"), path)
            } else {
                (
                    format!("{{app}}\\versions\\{}", release.version),
                    relative.as_str(),
                )
            };
        let dest = match member.rsplit_once('\\') {
            Some((folder, _)) => format!("{base}\\{folder}"),
            None => base,
        };
        writeln!(
            entries,
            "Source: \"{}\"; DestDir: \"{dest}\"; Flags: onlyifdoesntexist",
            dir.join(&f.path).display()
        )?;
        writeln!(
            hashes,
            "ExpectedPaths[{i}] := '{relative}';\nExpectedHashes[{i}] := '{}';",
            f.sha256
        )?;
    }
    drop(entries);
    drop(hashes);
    let mut script = fs::read_to_string(b.root.join("deploy/computer/installer.iss"))?;
    for (key, val) in [
        ("VERSION", release.version.clone()),
        ("ENGINE", engine.to_owned()),
        ("ICON", b.icon().display().to_string()),
        ("OUTPUT", out.display().to_string()),
        ("FILES", files.display().to_string()),
        ("INVENTORY", inventory.display().to_string()),
    ] {
        script = script.replace(&format!("@{key}@"), &val)
    }
    let iss = out.join("installer.iss");
    fs::write(&iss, script)?;
    command(
        Command::new(iscc)
            .args(["--no-ide-signtools", "/Q"])
            .arg(iss),
    )?;
    release.verify(dir)?;
    Ok(out.join(format!("mira-computer-{}-windows-x64-setup.exe", b.version)))
}
fn write_manifest(path: &Path, r: &Release) -> Result {
    r.validate()?;
    let mut file = File::create_new(path)?;
    serde_json::to_writer_pretty(&mut file, r)?;
    writeln!(file)?;
    Ok(())
}
#[cfg(windows)]
fn verify_native_image(path: &Path) -> Result {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let pe = u32::from_le_bytes(dos[60..64].try_into()?);
    file.seek(SeekFrom::Start(u64::from(pe)))?;
    let mut header = [0; 96];
    file.read_exact(&mut header)?;
    let properties = u16::from_le_bytes([header[94], header[95]]);
    // IMAGE_DLLCHARACTERISTICS_HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT | GUARD_CF.
    if &dos[..2] != b"MZ"
        || &header[..4] != b"PE\0\0"
        || header[4..6] != [0x64, 0x86]
        || header[24..26] != [0x0b, 0x02]
        || properties & 0x4160 != 0x4160
    {
        return Err(
            format!("{} lacks the required x64 PE protections.", path.display()).into(),
        );
    }
    Ok(())
}
#[cfg(windows)]
fn verify_pe_version(path: &Path, expected: &str) -> Result {
    use std::{ffi::c_void, mem::offset_of, os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let path_wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut ignored = 0;
    let size = unsafe { GetFileVersionInfoSizeW(path_wide.as_ptr(), &mut ignored) };
    if size == 0 {
        return Err(format!("Missing PE version on {}.", path.display()).into());
    }
    let mut data = vec![0u8; size as usize];
    let mut fixed: *mut c_void = ptr::null_mut();
    let mut length = 0;
    let ok = unsafe {
        GetFileVersionInfoW(path_wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) != 0
            && VerQueryValueW(
                data.as_ptr().cast(),
                [92u16, 0].as_ptr(),
                &mut fixed,
                &mut length,
            ) != 0
    };
    if !ok || fixed.is_null() || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
        return Err("Invalid PE version resource.".into());
    }
    // VerQueryValueW reports a location inside the caller's buffer. Read only
    // from that buffer after validating the complete reported byte range.
    let block = fixed
        .addr()
        .checked_sub(data.as_ptr().addr())
        .and_then(|offset| data.get(offset..))
        .and_then(|tail| tail.get(..length as usize))
        .ok_or("PE version resource points outside its buffer.")?;
    let (words, _) = block.as_chunks::<4>();
    let word = |offset: usize| u32::from_le_bytes(words[offset / 4]);
    let version = |ms, ls| {
        let (ms, ls) = (word(ms), word(ls));
        format!("{}.{}.{}.{}", ms >> 16, ms as u16, ls >> 16, ls as u16)
    };
    let want = format!("{expected}.0");
    if word(offset_of!(VS_FIXEDFILEINFO, dwSignature)) != 0xfeef04bd
        || version(
            offset_of!(VS_FIXEDFILEINFO, dwFileVersionMS),
            offset_of!(VS_FIXEDFILEINFO, dwFileVersionLS),
        ) != want
        || version(
            offset_of!(VS_FIXEDFILEINFO, dwProductVersionMS),
            offset_of!(VS_FIXEDFILEINFO, dwProductVersionLS),
        ) != want
    {
        return Err(format!(
            "{} reports an unexpected PE version (expected {want}).",
            path.display()
        )
        .into());
    }
    Ok(())
}
#[cfg(windows)]
fn verify_web_assets(path: &Path) -> Result {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::*};
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        // A data-only mapping never runs the downloaded image's initialization code.
        let module = LoadLibraryExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        if module.is_null() {
            return Err("Cannot inspect WebView executable".into());
        }
        let valid = [101usize, 102, 103].iter().all(|&id| {
            let resource = FindResourceW(module, id as *const u16, 10usize as *const u16);
            !resource.is_null()
                && SizeofResource(module, resource) > 0
                && !LockResource(LoadResource(module, resource)).is_null()
        });
        FreeLibrary(module);
        if !valid {
            return Err("Missing embedded WebView HTML, JavaScript or stylesheet".into());
        }
    }
    Ok(())
}
#[cfg(windows)]
fn check_installed_layout(b: &Build, extracted: &Path) -> Result {
    let probe = tempfile::tempdir_in(extracted.parent().ok_or("Missing package root")?)?;
    let dir = probe.path().join("versions").join(&b.version);
    fs::create_dir_all(&dir)?;
    let link = |src: &Path, dst: &Path| -> Result {
        if fs::hard_link(src, dst).is_err() {
            copy_new(src, dst)?
        }
        Ok(())
    };
    for child in fs::read_dir(extracted)? {
        let child = child?;
        if child.file_type()?.is_file() && child.file_name() != "cua_driver_sdk.dll" {
            link(&child.path(), &dir.join(child.file_name()))?;
        }
    }
    let engine = probe.path().join("browser-engines").join(string(
        &b.metadata["config"]["windows"]["browserRuntime"]["version"],
    )?);
    fs::create_dir_all(&engine)?;
    link(
        &extracted.join("browser-runtime/msedgewebview2.exe"),
        &engine.join("msedgewebview2.exe"),
    )?;
    let check = || {
        let mut c = Command::new(dir.join("mira-computer-desktop.exe"));
        c.arg("--check-package").current_dir(&dir);
        c
    };
    if check().status()?.success() {
        return Err("Installed package accepted a missing native driver".into());
    }
    link(
        &extracted.join("cua_driver_sdk.dll"),
        &dir.join("cua_driver_sdk.dll"),
    )?;
    command(&mut check())
}
pub(super) fn release(b: &Build, root: &Path, iscc: &Path) -> Result {
    let revision = output(Command::new("git").args(["rev-parse", "HEAD"]))?;
    if !hex(&revision, 40) {
        return Err("Invalid build revision.".into());
    }
    let build = root.join("build");
    let dir = payload(b, &build.join("payload"))?;
    let files = inventory(&dir)?;
    let output_dir = build.join("release");
    fresh(&output_dir)?;
    let stem = format!("mira-computer-{}-windows-x64", b.version);
    let zip = output_dir.join(format!("{stem}.zip"));
    let extracted = build.join("extracted");
    archive(&dir, &files, &zip, &extracted)?;
    let driver = string(&b.metadata["dependencies"]["@trycua/cua-driver"])?;
    let mut release = Release {
        schema_version: 1,
        platform: "windows-x64".into(),
        version: b.version.clone(),
        revision,
        node: None,
        bun: Some(b.frontend_version()?),
        driver: driver.into(),
        archive: Asset::read(&zip, 1024 * MIB)?,
        files,
        installer: None,
    };
    release.validate()?;
    release.verify(&dir)?;
    release.verify(&extracted)?;
    let manifest = format!("{stem}.json");
    write_manifest(&output_dir.join(&manifest), &release)?;
    let smoke = output(
        Command::new(extracted.join("mira-computer-worker.exe"))
            .arg("--check-runtime")
            .current_dir(&extracted),
    )?;
    if serde_json::from_str::<Value>(&smoke)?
        != serde_json::json!({"driverVersion":driver,"embedded":true,"abi":1})
    {
        return Err("Extracted worker failed its runtime qualification.".into());
    }
    command(
        Command::new(extracted.join("mira-computer-desktop.exe"))
            .arg("--check-package")
            .current_dir(&extracted),
    )?;
    #[cfg(windows)]
    check_installed_layout(b, &extracted)?;
    let exe = installer(b, &extracted, &root.join("installer"), iscc, &release)?;
    #[cfg(windows)]
    {
        for name in [
            "mira-computer-desktop.exe",
            "mira-computer-consent.exe",
            "mira-browser.exe",
        ] {
            verify_web_assets(&extracted.join(name))?;
        }
        for f in release.files.iter().filter(|f| {
            f.path.starts_with("mira-")
                && !f.path.contains('/')
                && f.path.ends_with(".exe")
        }) {
            verify_native_image(&extracted.join(&f.path))?;
            verify_pe_version(&extracted.join(&f.path), &b.version)?;
        }
        verify_pe_version(&exe, &b.version)?;
    }
    release.installer = Some(Asset::read(&exe, 512 * MIB)?);
    let target = root.join("release");
    fresh(&target)?;
    for p in [&exe, &zip] {
        copy_new(p, &target.join(file_name(p)?))?
    }
    write_manifest(&target.join(manifest), &release)
}
