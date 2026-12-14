//! Qualify the checkout's pins before executing any of its code or configuration.
use super::{Checkout, Commands, Report, Result};
use homelab_workspace::{
    check::{BUN_REVISION, BUN_VERSION},
    commit_id,
};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Default)]
pub(super) struct Verified {
    pub bun: Option<String>,
    pub bun_revision: Option<String>,
    pub rust: Option<String>,
    pub rust_revision: Option<String>,
}

fn pin(root: &Path, name: &str, limit: u64) -> Result<String> {
    let path = root.join(name);
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= limit)
    {
        return Err(format!("Missing or invalid toolchain pin file: {name}").into());
    }
    Ok(fs::read_to_string(path)?)
}

fn stable(version: &str) -> bool {
    let parts = version.split('.');
    parts.clone().count() == 3
        && parts.into_iter().all(|part| {
            !part.is_empty()
                && (part == "0" || !part.starts_with('0'))
                && part.bytes().all(|b| b.is_ascii_digit())
                && part.parse::<u32>().is_ok()
        })
}

async fn bun_identity(
    report: &mut Report,
    cmds: &Commands,
    dir: &Path,
    binary: &str,
) -> Result<(String, String)> {
    let data = report
        .step(
            cmds,
            dir,
            "Read Bun version and revision",
            binary,
            &["--no-env-file", "-p", "Bun.version + ' ' + Bun.revision"],
            true,
        )
        .await?;
    let (version, revision) = std::str::from_utf8(&data)?
        .trim()
        .split_once(' ')
        .ok_or("Invalid Bun identity.")?;
    if !stable(version) || !commit_id(revision) {
        return Err("Invalid stable Bun version or revision.".into());
    }
    Ok((version.into(), revision.into()))
}

async fn bun(
    report: &mut Report,
    cmds: &mut Commands,
    root: &Path,
    dir: &Path,
) -> Result<()> {
    let version = pin(root, ".bun-version", 128)?;
    let revision = pin(root, ".bun-revision", 128)?;
    let (version, revision) = (version.trim(), revision.trim());
    if !stable(version) || !commit_id(revision) {
        return Err("Expected an exact stable Bun version and full revision.".into());
    }
    let image = "/usr/local/bin/bun";
    let mut actual = bun_identity(report, cmds, dir, image).await?;
    if actual.0 != BUN_VERSION.trim() || actual.1 != BUN_REVISION.trim() {
        return Err("The checker image contains an unexpected bootstrap Bun.".into());
    }
    if actual.0 != version || actual.1 != revision {
        let package = match std::env::consts::ARCH {
            "x86_64" => "@oven/bun-linux-x64-baseline",
            "aarch64" => "@oven/bun-linux-aarch64",
            _ => {
                return Err(
                    "No official Bun package for this checker architecture.".into()
                );
            }
        };
        fs::write(
            dir.join("package.json"),
            r#"{"name":"homelab-check-tools","private":true}"#,
        )?;
        report
            .step(
                cmds,
                dir,
                "Install pinned official Bun package",
                image,
                &[
                    "add",
                    "--exact",
                    "--ignore-scripts",
                    "--registry=https://registry.npmjs.org",
                    &format!("{package}@{version}"),
                ],
                true,
            )
            .await?;
        let bin = dir.join("node_modules").join(package).join("bin");
        actual = bun_identity(
            report,
            cmds,
            dir,
            bin.join("bun").to_str().ok_or("Invalid Bun path.")?,
        )
        .await?;
        cmds.prefer_bin(&bin);
    }
    let matched = actual.0 == version && actual.1 == revision;
    report.tools.bun = Some(actual.0);
    report.tools.bun_revision = Some(actual.1);
    if !matched {
        return Err(
            "Official Bun binary does not match the selected version and revision."
                .into(),
        );
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RustPin {
    channel: String,
    profile: Option<String>,
    #[serde(default)]
    components: Vec<String>,
    #[serde(default)]
    targets: Vec<String>,
}
async fn rust_pin(
    report: &mut Report,
    cmds: &Commands,
    root: &Path,
    dir: &Path,
) -> Result<RustPin> {
    if !root
        .join("rust-toolchain")
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        return Err("Use only rust-toolchain.toml for the Rust toolchain.".into());
    }
    let raw = pin(root, "rust-toolchain.toml", 4096)?;
    // Keep the filename unrecognizable to rustup so the checkout cannot
    // influence the bootstrap rustup/rustc process or supply a custom path.
    fs::write(dir.join("selected-rust.toml"), raw)?;
    let parse = "JSON.stringify(Bun.TOML.parse(await Bun.file('selected-rust.toml').text()).toolchain)";
    let json = report
        .step(
            cmds,
            dir,
            "Read selected Rust toolchain",
            "/usr/local/bin/bun",
            &["--no-env-file", "-p", parse],
            true,
        )
        .await?;
    let selected: RustPin = serde_json::from_slice(&json)?;
    if !stable(&selected.channel)
        || !matches!(
            selected.profile.as_deref(),
            None | Some("minimal" | "default" | "complete")
        )
        || !selected
            .components
            .iter()
            .all(|s| matches!(s.as_str(), "rustfmt" | "clippy"))
        || !selected.targets.is_empty()
    {
        return Err(
            "Expected an exact stable host Rust toolchain with rustfmt and clippy."
                .into(),
        );
    }
    Ok(selected)
}

async fn rust_identity(
    report: &mut Report,
    cmds: &Commands,
    dir: &Path,
) -> Result<(String, String)> {
    let bytes = report
        .step(
            cmds,
            dir,
            "Read Rust compiler version and revision",
            "rustc",
            &["-vV"],
            true,
        )
        .await?;
    let text = std::str::from_utf8(&bytes)?;
    let version = text
        .lines()
        .find_map(|l| l.strip_prefix("release: "))
        .filter(|s| stable(s))
        .ok_or("Invalid stable Rust compiler release.")?;
    let revision = text
        .lines()
        .find_map(|l| l.strip_prefix("commit-hash: "))
        .filter(|s| commit_id(s))
        .ok_or("Missing Rust compiler commit.")?;
    Ok((version.into(), revision.into()))
}

async fn rust(
    report: &mut Report,
    cmds: &mut Commands,
    root: &Path,
    dir: &Path,
) -> Result<()> {
    let pin = rust_pin(report, cmds, root, dir).await?;
    let mut actual = rust_identity(report, cmds, dir).await?;
    let version = pin.channel;
    if version == actual.0 {
        let bytes = report
            .step(
                cmds,
                dir,
                "Identify installed Rust toolchain",
                "rustup",
                &["show", "active-toolchain"],
                true,
            )
            .await?;
        let installed = std::str::from_utf8(&bytes)?
            .split_whitespace()
            .next()
            .ok_or("Missing installed Rust toolchain.")?;
        cmds.select_rust(installed, None);
    } else {
        cmds.select_rust(&version, Some(&dir.join("rustup")));
        let profile = pin.profile.as_deref().unwrap_or("minimal");
        report
            .step(
                cmds,
                dir,
                "Install pinned official Rust toolchain",
                "rustup",
                &[
                    "toolchain",
                    "install",
                    &version,
                    "--profile",
                    profile,
                    "--component",
                    "rustfmt",
                    "--component",
                    "clippy",
                    "--no-self-update",
                ],
                true,
            )
            .await?;
        actual = rust_identity(report, cmds, dir).await?;
    }
    let matched = actual.0 == version;
    report.tools.rust = Some(actual.0);
    report.tools.rust_revision = Some(actual.1);
    if !matched {
        return Err("Official Rust compiler does not match the selected release.".into());
    }
    Ok(())
}

pub(super) async fn select(report: &mut Report, repo: &Checkout<'_>) -> Result<Commands> {
    if !repo
        .root
        .join("Cargo.toml")
        .symlink_metadata()
        .is_ok_and(|file| file.is_file())
    {
        return Err("Repository checks require a regular Cargo.toml.".into());
    }
    let dir = repo
        .root
        .parent()
        .ok_or("Missing check work directory.")?
        .join("tools");
    fs::create_dir(&dir)?;
    let mut cmds = repo.cmds.clone();
    bun(report, &mut cmds, repo.root, &dir).await?;
    rust(report, &mut cmds, repo.root, &dir).await?;
    Ok(cmds)
}
