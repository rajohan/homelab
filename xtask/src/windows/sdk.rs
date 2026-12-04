//! Stage pinned, signed vendor artifacts. A cache hit undergoes the same verification.
use super::*;
use std::{fs::File, io};
use tempfile::{NamedTempFile, tempdir};

pub(super) fn digest(path: &Path) -> Result<String> {
    Ok(hash_reader(File::open(path)?)?.1)
}
fn obtain(url: &str, sha: &str, file: &Path) -> Result {
    if sha.len() != 64
        || !sha
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || !url.starts_with("https://")
    {
        return Err("Invalid Windows download pin.".into());
    }
    let cache = env::var_os("HOMELAB_WINDOWS_DOWNLOAD_CACHE")
        .map(PathBuf::from)
        .map(|d| {
            d.join(sha)
                .with_extension(file.extension().unwrap_or_default())
        });
    if let Some(ref p) = cache
        && p.is_file()
    {
        fs::copy(p, file)?;
        if digest(file)? == sha {
            return Ok(());
        }
    }
    command(
        Command::new(system()?.join("System32/curl.exe"))
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-time",
                "210",
                "--output",
            ])
            .arg(file)
            .arg(url),
    )?;
    if digest(file)? != sha {
        return Err("Windows build dependency checksum mismatch.".into());
    }
    if let Some(p) = cache {
        let dir = p.parent().ok_or("Invalid cache path.")?;
        fs::create_dir_all(dir)?;
        let tmp = NamedTempFile::new_in(dir)?;
        fs::copy(file, tmp.path())?;
        tmp.persist(p)?;
    }
    Ok(())
}
#[cfg(not(windows))]
fn authenticate(_: &Path, _: &str) -> Result {
    Err("Windows Authenticode is required".into())
}
#[cfg(windows)]
fn authenticate(path: &Path, publisher: &str) -> Result {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Security::{Cryptography::*, WinTrust::*},
    };
    let name = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as _,
        pcwszFilePath: name.as_ptr(),
        ..Default::default()
    };
    // Select the standard Authenticode provider with its normal machine policy and no interactive UI.
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as _,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let status =
        unsafe { WinVerifyTrustEx(INVALID_HANDLE_VALUE, &mut action, &mut data) };
    let subject = (|| -> Result<String> {
        if status != 0 {
            return Err(format!(
                "Authenticode rejected {} ({status:#x})",
                path.display()
            )
            .into());
        }
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            if provider.is_null() {
                return Err("Missing Authenticode provider".into());
            }
            let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
            if signer.is_null() {
                return Err("Missing Authenticode signer".into());
            }
            let cert = WTHelperGetProvCertFromChain(signer, 0)
                .as_ref()
                .and_then(|p| p.pCert.as_ref())
                .ok_or("Missing signer certificate")?;
            let info = cert.pCertInfo.as_ref().ok_or("Missing signer identity")?;
            let flags = CERT_X500_NAME_STR | CERT_NAME_STR_REVERSE_FLAG;
            let len = CertNameToStrW(
                cert.dwCertEncodingType,
                &info.Subject,
                flags,
                null_mut(),
                0,
            );
            if !(2..=4096).contains(&len) {
                return Err("Invalid publisher identity".into());
            }
            let mut name = vec![0u16; len as usize];
            if CertNameToStrW(
                cert.dwCertEncodingType,
                &info.Subject,
                flags,
                name.as_mut_ptr(),
                len,
            ) != len
                || name.pop() != Some(0)
            {
                return Err("Could not read publisher identity".into());
            }
            Ok(String::from_utf16(&name)?)
        }
    })();
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    let closed =
        unsafe { WinVerifyTrustEx(INVALID_HANDLE_VALUE, &mut action, &mut data) };
    if subject? != publisher || closed != 0 {
        return Err(
            format!("Invalid Authenticode publisher for {}", path.display()).into(),
        );
    }
    Ok(())
}
pub(super) fn webview(b: &Build, dir: &Path) -> Result {
    let scratch = tempdir()?;
    let pin = &b.metadata["config"]["windows"]["webview2"];
    let version = string(&pin["version"])?;
    if !version.starts_with("1.0.") || !numeric_version(version, 4) {
        return Err("Invalid WebView2 SDK version.".into());
    }
    let file = scratch.path().join("webview2.nupkg");
    let url = format!(
        "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/{version}/microsoft.web.webview2.{version}.nupkg"
    );
    obtain(&url, string(&pin["sha256"])?, &file)?;
    let mut zip = zip::ZipArchive::new(File::open(file)?)?;
    for (name, destination) in [
        // The 1.0.1 updater checks these two signed files before it will reopen the new application.
        (
            "lib/net462/Microsoft.Web.WebView2.Core.dll",
            "Microsoft.Web.WebView2.Core.dll",
        ),
        (
            "lib/net462/Microsoft.Web.WebView2.WinForms.dll",
            "Microsoft.Web.WebView2.WinForms.dll",
        ),
        ("build/native/x64/WebView2Loader.dll", "WebView2Loader.dll"),
        ("LICENSE.txt", "WebView2-LICENSE.txt"),
    ] {
        let mut member = zip.by_name(name)?;
        if !member.is_file() || member.size() > 2 * 1024 * 1024 {
            return Err("Invalid SDK member.".into());
        }
        let path = dir.join(destination);
        io::copy(&mut member, &mut File::create(&path)?)?;
        if destination.ends_with(".dll") {
            authenticate(&path, string(&pin["publisher"])?)?
        }
    }
    Ok(())
}
pub(super) fn runtime(b: &Build, dir: &Path) -> Result {
    let settings = &b.metadata["config"]["windows"];
    let pin = &settings["browserRuntime"];
    let version = string(&pin["version"])?;
    let stem = format!("Microsoft.WebView2.FixedVersionRuntime.{version}.x64");
    let url = string(&pin["url"])?;
    let valid = url
        .strip_prefix(
            "https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/",
        )
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(id, f)| {
            !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                && f == format!("{stem}.cab")
        });
    if !numeric_version(version, 4) || !valid {
        return Err("Invalid fixed browser runtime pin.".into());
    }
    // Windows can only rename an unpacked directory on the destination volume.
    let staging = tempfile::tempdir_in(dir)?;
    let scratch = staging.path();
    let file = scratch.join("fixed-webview2.cab");
    obtain(url, string(&pin["sha256"])?, &file)?;
    authenticate(&file, string(&settings["webview2"]["publisher"])?)?;
    let status = Command::new(system()?.join("System32/expand.exe"))
        .arg("-F:*")
        .arg(file)
        .arg(scratch)
        .stdout(std::process::Stdio::null())
        .status()?;
    let engine = scratch.join(stem);
    if !status.success() || !engine.join("msedgewebview2.exe").is_file() {
        return Err("Could not unpack fixed browser engine.".into());
    }
    let target = dir.join("browser-runtime");
    if target.try_exists()? {
        return Err("Browser engine output exists.".into());
    }
    fs::rename(engine, target)?;
    Ok(())
}
pub(super) fn inno(b: &Build, dir: &Path) -> Result {
    fresh(dir)?;
    let pin = &b.metadata["config"]["windows"]["inno"];
    let installer = dir.join("inno-setup.exe");
    obtain(string(&pin["url"])?, string(&pin["sha256"])?, &installer)?;
    authenticate(&installer, string(&pin["publisher"])?)?;
    let portable = dir.join("portable");
    command(
        Command::new(installer)
            .args([
                "/PORTABLE=1",
                "/CURRENTUSER",
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/SP-",
            ])
            .arg(format!("/DIR={}", portable.display())),
    )?;
    if !portable.join("ISCC.exe").is_file() {
        return Err("Missing portable Inno Setup compiler.".into());
    }
    Ok(())
}
