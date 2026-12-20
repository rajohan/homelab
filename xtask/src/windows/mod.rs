//! Build and qualify the desktop companion and its native Windows SDKs.
mod compiler;
mod coverage;
mod icon;
mod package;
mod sdk;
mod worker;

use crate::product;
use serde_json::Value;
use std::{
    env,
    error::Error,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

struct Build {
    root: PathBuf,
    version: String,
    metadata: Value,
}
impl Build {
    fn new() -> Result<Self> {
        let root = env::current_dir()?;
        let metadata: Value =
            serde_json::from_slice(&fs::read(root.join("package.json"))?)?;
        let version = string(&metadata["version"])?;
        if version != env!("CARGO_PKG_VERSION") || product::parse(version).is_none() {
            return Err("Expected a matching Homelab product version.".into());
        }
        Ok(Self {
            version: version.to_owned(),
            root,
            metadata,
        })
    }
    fn icon(&self) -> PathBuf {
        self.root.join("packages/ui/src/assets/rajohan.ico")
    }
    fn frontend_version(&self) -> Result<String> {
        let pin = fs::read_to_string(self.root.join(".bun-version"))?;
        if !numeric_version(pin.trim(), 3) {
            return Err("Invalid frontend Bun version".into());
        }
        Ok(pin.trim().to_owned())
    }
    fn verify_frontend(&self) -> Result {
        if output(crate::bun().arg("--version"))? != self.frontend_version()? {
            return Err("Use the pinned Bun version to build the frontend.".into());
        }
        Ok(())
    }
}
fn absolute(value: &str) -> Result<&Path> {
    let p = Path::new(value);
    if !p.is_absolute() || value.contains(['"', '\n', '\r']) {
        return Err("Provide a safe absolute build path.".into());
    }
    Ok(p)
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "Invalid package metadata.".into())
}
fn numeric_version(v: &str, count: usize) -> bool {
    v.split('.').count() == count
        && v.split('.').all(|s| {
            !s.is_empty()
                && s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u16>().is_ok()
        })
}
fn system() -> Result<PathBuf> {
    Ok(absolute(&env::var("SystemRoot")?)?.to_owned())
}
fn command(c: &mut Command) -> Result {
    let status = c
        .status()
        .map_err(|e| format!("Could not run {:?}: {e}", c.get_program()))?;
    if !status.success() {
        return Err(format!("{:?} returned {status}", c.get_program()).into());
    }
    Ok(())
}
fn output(c: &mut Command) -> Result<String> {
    let out = c
        .output()
        .map_err(|e| format!("Could not run {:?}: {e}", c.get_program()))?;
    if !out.status.success() {
        return Err(format!(
            "{:?} failed: {}",
            c.get_program(),
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
fn fresh(p: &Path) -> Result {
    fs::create_dir_all(p.parent().ok_or("Build path needs a parent.")?)?;
    fs::create_dir(p)?;
    Ok(())
}
#[cfg(not(windows))]
fn hash_reader(file: fs::File) -> Result<(u64, String)> {
    use sha2::{Digest, Sha256};
    use std::io::{BufRead, BufReader};
    let mut r = BufReader::with_capacity(256 * 1024, file);
    let mut h = Sha256::new();
    let mut size = 0;
    loop {
        let bytes = r.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        let n = bytes.len();
        h.update(bytes);
        size += n as u64;
        r.consume(n);
    }
    Ok((size, hex::encode(h.finalize())))
}
#[cfg(windows)]
fn hash_reader(mut file: fs::File) -> Result<(u64, String)> {
    use std::{
        io::Read,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::Security::Cryptography::*;
    struct Hash(BCRYPT_HASH_HANDLE);
    impl Drop for Hash {
        fn drop(&mut self) {
            unsafe {
                BCryptDestroyHash(self.0);
            }
        }
    }
    fn check(status: i32) -> Result {
        if status < 0 {
            Err(format!("Windows SHA-256 failed ({status:#x})").into())
        } else {
            Ok(())
        }
    }
    let mut handle = null_mut();
    unsafe {
        check(BCryptCreateHash(
            BCRYPT_SHA256_ALG_HANDLE,
            &mut handle,
            null_mut(),
            0,
            null(),
            0,
            0,
        ))?;
    }
    let hash = Hash(handle);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut bytes = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        unsafe {
            check(BCryptHashData(hash.0, buffer.as_ptr(), n as _, 0))?;
        }
        bytes += n as u64;
    }
    let mut digest = [0u8; 32];
    unsafe {
        check(BCryptFinishHash(
            hash.0,
            digest.as_mut_ptr(),
            digest.len() as _,
            0,
        ))?;
    }
    Ok((bytes, hex::encode(digest)))
}
fn copy_new(src: &Path, dst: &Path) -> Result {
    let mut input = fs::File::open(src)?;
    let mut output = fs::File::create_new(dst)?;
    std::io::copy(&mut input, &mut output)?;
    Ok(())
}
fn file_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| "Invalid filename.".into())
}

fn companion(b: &Build, platform: &str, base: &Path) -> Result {
    let dir = base.join(platform);
    if platform == "windows-x64" && cfg!(all(windows, target_arch = "x86_64")) {
        return compiler::compile(b, &dir, &[], compiler::COMPANION);
    }
    if platform != "linux-x64" || !cfg!(all(target_os = "linux", target_arch = "x86_64"))
    {
        return Err("Build on the matching x64 platform".into());
    }
    fs::create_dir_all(&dir)?;
    let target = "x86_64-unknown-linux-gnu";
    command(
        Command::new("cargo")
            .args([
                "build",
                "--locked",
                "--release",
                "--target",
                target,
                "-p",
                "homelab-computer",
                "--target-dir",
            ])
            .arg(b.root.join("target")),
    )?;
    fs::copy(
        b.root
            .join("target")
            .join(target)
            .join("release/homelab-computer"),
        dir.join("mira-computer"),
    )?;
    Ok(())
}
fn payload(b: &Build, base: &Path) -> Result<PathBuf> {
    let dir = base.join("windows-x64");
    fs::create_dir_all(&dir)?;
    if fs::read_dir(&dir)?.next().is_some() {
        return Err("Windows package output must be empty".into());
    }
    // Exclusive ownership prevents two builders from producing a mixed payload in an existing empty directory.
    let guard = tempfile::Builder::new()
        .prefix(".building-")
        .rand_bytes(0)
        .tempfile_in(&dir)?;
    worker::driver(b, &dir)?;
    std::thread::scope(|s| -> Result {
        let sdk = s.spawn(|| -> Result {
            sdk::webview(b, &dir)?;
            sdk::runtime(b, &dir)
        });
        let aliases = [compiler::COMPANION, compiler::WORKER].concat();
        let built = compiler::compile(b, &dir, compiler::SHELL, &aliases);
        sdk.join().map_err(|_| "Windows SDK unpacking panicked")??;
        built
    })?;
    guard.close()?;
    Ok(dir)
}
fn execute(args: &[String]) -> Result {
    let b = Build::new()?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let default = b.root.join("apps/mira/dist/computer");
    if let ["icon", input, out] = args.as_slice() {
        return icon::generate(Path::new(input), Path::new(out));
    }
    if let ["companion", platform, rest @ ..] = args.as_slice() {
        return companion(
            &b,
            platform,
            match rest {
                [] => &default,
                [out] => absolute(out)?,
                _ => return Err("Expected companion PLATFORM [OUT]".into()),
            },
        );
    }
    // The source check only reads the checkout and the archive, so it runs on the scan's host.
    if let ["codeql-coverage", archive] = args.as_slice() {
        return coverage::verify(&b, absolute(archive)?);
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("Windows packaging requires a Windows x64 host".into());
    }
    let stage = |name: &str, dir: &Path| -> Result {
        compiler::compile(&b, dir, &[name], &[])?;
        if matches!(name, "desktop" | "consent" | "browser") {
            sdk::webview(&b, dir)?;
            if name == "browser" {
                sdk::runtime(&b, dir)?;
            }
        }
        Ok(())
    };
    match args.as_slice(){
        ["release",out,iscc]=>package::release(&b,absolute(out)?,absolute(iscc)?),
        ["setup-inno",out]=>sdk::inno(&b,absolute(out)?),
        ["package",out]=>payload(&b,absolute(out)?).map(|_|()),
        ["qualify-capture",out]=>{
            let dir=absolute(out)?;
            compiler::compile(&b,dir,&["capture-fixture","capture"],&[])?;
            command(Command::new(dir.join("mira-capture-fixture.exe")).arg("--self-test"))
        }
        ["qualify-consent",out]=>{
            let dir=absolute(out)?;
            compiler::compile(&b,dir,&["consent-fixture","consent"],&[])?;
            sdk::webview(&b,dir)?;
            command(&mut Command::new(dir.join("mira-consent-fixture.exe")))
        }
        ["worker",out]=>{let dir=absolute(out)?;fs::create_dir_all(dir)?;if fs::read_dir(dir)?.next().is_some(){return Err("Worker output must be empty".into())}compiler::compile(&b,dir,&["worker-host","capture"],compiler::WORKER)?;worker::driver(&b,dir)},
        [name @ ("capture"|"capture-fixture"|"worker-host"|"consent"|"desktop"|"browser"),out]=>stage(name,absolute(out)?),
        ["desktop"]=>stage("desktop",&b.root.join("apps/mira/dist/windows-desktop")),
        [name @ ("consent"|"worker-host")]=>stage(name,&default.join("windows-x64")),
        _=>Err("Use windows release OUT ISCC, setup-inno OUT, package OUT, companion PLATFORM [OUT], worker OUT, worker-host [OUT], capture OUT, capture-fixture OUT, browser OUT, consent [OUT], desktop [OUT], qualify-capture OUT, qualify-consent OUT, codeql-coverage ARCHIVE, or icon SVG ICO|PNG.".into())
    }
}
pub fn run(args: &[String]) -> std::result::Result<(), Box<dyn Error>> {
    execute(args).map_err(|e| e as Box<dyn Error>)
}
