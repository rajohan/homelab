//! Provision the release-pinned Bun in a fresh provider sandbox. No API credential is used here.
use super::{Result, process::Commands};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use homelab_workspace::check::{RUST_VERSION, RUSTUP_LINUX_X64_SHA256, RUSTUP_VERSION};
use sha2::{Digest, Sha256, Sha512};
use std::{
    fs::{self, File, OpenOptions, Permissions},
    io::{self, BufReader, Read, Seek},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

const VERSION: &str = include_str!("../../../../../.bun-version");
const REVISION: &str = include_str!("../../../../../.bun-revision");
const ARCHIVE_MAX: u64 = 96 << 20;
const BINARY_MAX: u64 = 256 << 20;

pub(super) async fn prepare_bun(cmds: &mut Commands, work: &Path) -> Result<()> {
    let revision = cmds
        .run(
            work,
            "bun",
            &["--no-env-file", "-e", "process.stdout.write(Bun.revision)"],
            &[],
            128,
        )
        .await;
    if revision.is_ok_and(|o| {
        o.code == 0 && !o.truncated && o.stdout == REVISION.trim().as_bytes()
    }) {
        return Ok(());
    }
    if !cfg!(all(
        target_os = "linux",
        target_env = "gnu",
        target_arch = "x86_64"
    )) {
        return Err("The Daytona program requires Linux x86_64 with glibc.".into());
    }
    let tools = work.join("tools");
    fs::DirBuilder::new().mode(0o700).create(&tools)?;
    let archive = tempfile::NamedTempFile::new_in(&tools)?;
    let version = VERSION.trim();
    let url = format!(
        "https://registry.npmjs.org/@oven/bun-linux-x64/-/bun-linux-x64-{version}.tgz"
    );
    download(cmds, work, &url, archive.path(), ARCHIVE_MAX).await?;
    let binary = tools.join("bun");
    tokio::task::spawn_blocking(move || extract(archive.as_file(), &binary)).await??;
    cmds.prepend_bin(&tools);
    Ok(())
}

fn extract(mut source: &File, target: &Path) -> io::Result<()> {
    let invalid =
        || io::Error::other("The Linux Bun package does not match its release pin.");
    let size = source.metadata()?.len();
    if !(1..=ARCHIVE_MAX).contains(&size) {
        return Err(invalid());
    }
    let mut hash = Sha512::new();
    let mut buffer = [0u8; 32768];
    let mut total = 0u64;
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err(invalid());
        }
        hash.update(&buffer[..n]);
    }
    if total != size
        || STANDARD.encode(hash.finalize()) != env!("HOMELAB_LINUX_BUN_SHA512")
    {
        return Err(invalid());
    }
    source.rewind()?;
    let mut package = tar::Archive::new(
        GzDecoder::new(BufReader::new(source)).take(BINARY_MAX + (16 << 20)),
    );
    for entry in package.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() != Path::new("package/bin/bun") {
            continue;
        }
        let length = entry.size();
        if !entry.header().entry_type().is_file() || !(1..=BINARY_MAX).contains(&length) {
            return Err(invalid());
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(target)?;
        if io::copy(&mut entry, &mut output)? != length {
            return Err(invalid());
        }
        output.set_permissions(Permissions::from_mode(0o500))?;
        return Ok(());
    }
    Err(invalid())
}

async fn download(
    cmds: &Commands,
    work: &Path,
    url: &str,
    dest: &Path,
    limit: u64,
) -> Result<()> {
    let path = dest.to_str().ok_or("Invalid tool directory.")?;
    let args = [
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
        "--max-time",
        "90",
        "--max-filesize",
        &limit.to_string(),
        "--output",
        path,
        url,
    ];
    let download = cmds.run(work, "/usr/bin/curl", &args, &[], 256).await?;
    if download.code != 0 || download.expired {
        return Err("Could not fetch a pinned Linux tool.".into());
    }
    Ok(())
}

async fn installed(cmds: &Commands, work: &Path) -> bool {
    let version = cmds.run(work, "rustc", &["--version"], &[], 256).await;
    if !version.is_ok_and(|o| {
        o.code == 0
            && std::str::from_utf8(&o.stdout)
                .ok()
                .and_then(|s| s.split_whitespace().nth(1))
                == Some(RUST_VERSION)
    }) {
        return false;
    }
    for component in ["fmt", "clippy"] {
        let check = cmds
            .run(work, "cargo", &[component, "--version"], &[], 256)
            .await;
        if !check.is_ok_and(|o| o.code == 0) {
            return false;
        }
    }
    true
}
pub(super) async fn prepare_rust(cmds: &mut Commands, work: &Path) -> Result<()> {
    if installed(cmds, work).await {
        return Ok(());
    }
    if !cfg!(all(
        target_os = "linux",
        target_env = "gnu",
        target_arch = "x86_64"
    )) {
        return Err("The platform compiler requires Linux x86_64 with glibc.".into());
    }
    let directory = tempfile::tempdir_in(work)?;
    let path = directory.path().join("rustup-init");
    const LIMIT: u64 = 32 << 20;
    let url = format!(
        "https://static.rust-lang.org/rustup/archive/{RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init"
    );
    download(cmds, work, &url, &path, LIMIT).await?;
    let mut bytes = Vec::new();
    File::open(&path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT
        || hex::encode(Sha256::digest(&bytes)) != RUSTUP_LINUX_X64_SHA256
    {
        return Err("The platform Rust installer does not match the release pin.".into());
    }
    drop(bytes);
    fs::set_permissions(&path, Permissions::from_mode(0o500))?;
    cmds.private_rust(work);
    let args = [
        "-y",
        "--no-modify-path",
        "--default-host",
        "x86_64-unknown-linux-gnu",
        "--default-toolchain",
        RUST_VERSION,
        "--profile",
        "minimal",
        "--component",
        "rustfmt,clippy",
    ];
    let result = cmds
        .run(
            work,
            path.to_str().ok_or("Invalid installer path.")?,
            &args,
            &[],
            2048,
        )
        .await?;
    if result.code != 0 || !installed(cmds, work).await {
        return Err(
            "The pinned Rust compiler, rustfmt and Clippy could not be installed.".into(),
        );
    }
    Ok(())
}
