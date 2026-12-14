use super::{Package, Result, source};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tempfile::tempdir;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

fn vendor_dir() -> Result<PathBuf> {
    let (os, suffix) = match env::consts::OS {
        "windows" => ("win32", "pc-windows-msvc"),
        "linux" => ("linux", "unknown-linux-musl"),
        "macos" => ("darwin", "apple-darwin"),
        _ => return Err("Unsupported Codex platform.".into()),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("Unsupported Codex architecture.".into()),
    };
    let package = format!("@openai/codex-{os}-{arch}");
    for base in ["node_modules/@openai/codex/node_modules", "node_modules"] {
        let root = Path::new(base).join(&package);
        if root.join("package.json").is_file() {
            return Ok(root
                .join("vendor")
                .join(format!("{}-{suffix}", env::consts::ARCH)));
        }
    }
    Err(format!("Install the locked native npm package {package}.").into())
}

/// The Claude Code executable from the locked platform package. Linux images run glibc.
fn claude_binary() -> Result<PathBuf> {
    let os = match env::consts::OS {
        "windows" => "win32",
        "linux" => "linux",
        "macos" => "darwin",
        _ => return Err("Unsupported Claude Code platform.".into()),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("Unsupported Claude Code architecture.".into()),
    };
    let package = format!("@anthropic-ai/claude-code-{os}-{arch}");
    let binary = Path::new("node_modules")
        .join(&package)
        .join(format!("claude{}", env::consts::EXE_SUFFIX));
    if !binary.is_file() {
        return Err(format!("Install the locked native npm package {package}.").into());
    }
    Ok(binary)
}

/// The packaged executable must be the version package.json locks.
async fn claude_version(output: &Path, version: &str) -> Result<()> {
    let home = tempdir()?;
    let mut command =
        Command::new(output.join(format!("claude{}", env::consts::EXE_SUFFIX)));
    command
        .current_dir(home.path())
        .env_clear()
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .env("CLAUDE_CONFIG_DIR", home.path().join("config"))
        .env("DISABLE_UPDATES", "1")
        .arg("--version")
        .kill_on_drop(true);
    for key in ["PATH", "SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR"] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    let check = timeout(Duration::from_secs(30), command.output()).await??;
    if !check.status.success()
        || std::str::from_utf8(&check.stdout)?
            .split_whitespace()
            .next()
            != Some(version)
    {
        return Err("Packaged Claude Code version does not match package.json.".into());
    }
    Ok(())
}

pub(super) fn build(
    manifest: &Value,
    packages: &[Package],
    destination: &Path,
) -> Result<()> {
    let Some(parent) = destination.parent() else {
        return Err("Invalid runtime directory.".into());
    };
    fs::create_dir_all(parent)?;
    if let Ok(meta) = destination.symlink_metadata()
        && (!meta.is_dir() || fs::read_dir(destination)?.next().is_some())
    {
        return Err("The runtime output directory must be new or empty.".into());
    }
    let temp = tempfile::tempdir_in(parent)?;
    let output = temp.path().join("runtime");
    fs::create_dir(&output)?;
    let vendor = vendor_dir()?;
    for (directory, name) in [
        ("bin", "codex"),
        ("bin", "codex-code-mode-host"),
        ("codex-path", "rg"),
    ] {
        let name = format!("{name}{}", env::consts::EXE_SUFFIX);
        fs::copy(vendor.join(directory).join(&name), output.join(&name))?;
    }
    fs::copy(
        claude_binary()?,
        output.join(format!("claude{}", env::consts::EXE_SUFFIX)),
    )?;
    let claude = manifest["dependencies"]["@anthropic-ai/claude-code"]
        .as_str()
        .ok_or("Missing locked Claude Code version.")?;
    let app_version = manifest["version"]
        .as_str()
        .ok_or("Missing release version.")?;
    let version = manifest["dependencies"]["@openai/codex"]
        .as_str()
        .ok_or("Missing locked Codex version.")?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            claude_version(&output, claude).await?;
            system_skills(&output, temp.path(), app_version, version).await?;
            install_skills(&output, packages).await
        })?;
    if destination.exists() {
        fs::remove_dir(destination)?;
    }
    fs::rename(output, destination)?;
    println!(
        "Packaged Codex {version}, Claude Code {claude} and {} verified Mira skills.",
        packages.len()
    );
    Ok(())
}

async fn reply(
    output: &mut (impl tokio::io::AsyncBufRead + Unpin),
    id: u64,
) -> Result<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        if output.read_line(&mut line).await? == 0 {
            return Err("Codex closed before answering the build check.".into());
        }
        let frame: Value = serde_json::from_str(&line)?;
        if frame["id"] == id {
            if !frame["error"].is_null() || !frame["result"].is_object() {
                return Err("Codex rejected the build check.".into());
            }
            return Ok(frame["result"].clone());
        }
    }
}

// A bundled skill can be present on disk without being advertised by Codex.
// Pin the exact public list separately from the hash of every installed file.
fn system_catalog(result: &Value, home: &Path) -> Result<BTreeSet<String>> {
    let [row] = result["data"]
        .as_array()
        .ok_or("No Codex catalogue.")?
        .as_slice()
    else {
        return Err("Expected one Codex workspace.".into());
    };
    if row["errors"]
        .as_array()
        .is_none_or(|errors| !errors.is_empty())
    {
        return Err("Codex could not list its skills.".into());
    }
    let root = home.join("skills/.system");
    let mut catalog = BTreeSet::new();
    for skill in row["skills"].as_array().ok_or("Missing Codex skills.")? {
        let name = skill["name"].as_str().ok_or("Unnamed Codex skill.")?;
        let path = skill["path"].as_str().ok_or("Missing Codex skill path.")?;
        if skill["scope"] != "system"
            || skill["enabled"] != true
            || !skill["pluginId"].is_null()
            || name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || Path::new(path).canonicalize()?
                != root.join(name).join("SKILL.md").canonicalize()?
            || !catalog.insert(name.to_owned())
        {
            return Err("Unexpected skill in the Codex build profile.".into());
        }
    }
    if catalog.is_empty() {
        return Err("No system skills advertised by Codex.".into());
    }
    Ok(catalog)
}

async fn system_skills(
    output: &Path,
    staging: &Path,
    app_version: &str,
    version: &str,
) -> Result<()> {
    // Codex refuses helper aliases under the system temp directory on Windows.
    // Keep the profile beside the output, and discovery outside the checkout.
    let home = staging.join("home");
    let workspace = tempdir()?;
    fs::create_dir(&home)?;
    let command = || {
        let mut cmd =
            Command::new(output.join(format!("codex{}", env::consts::EXE_SUFFIX)));
        cmd.current_dir(workspace.path())
            .env_clear()
            .env("HOME", &home)
            .env("CODEX_HOME", &home)
            .env("USERPROFILE", &home)
            .kill_on_drop(true);
        for key in ["PATH", "SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR"] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd
    };
    let check =
        timeout(Duration::from_secs(30), command().arg("--version").output()).await??;
    if !check.status.success()
        || std::str::from_utf8(&check.stdout)?.trim() != format!("codex-cli {version}")
    {
        return Err("Packaged Codex version does not match package.json.".into());
    }
    let mut server = command()
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = server
        .stdin
        .take()
        .ok_or("Missing Codex app-server input.")?;
    let mut stdout = BufReader::new(
        server
            .stdout
            .take()
            .ok_or("Missing Codex app-server output.")?
            .take(1_000_001),
    );
    let handshake = async {
        let message = json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"homelab_build","version":app_version},"capabilities":{"experimentalApi":true}}});
        stdin.write_all(format!("{message}\n").as_bytes()).await?;
        reply(&mut stdout, 1).await?;
        stdin.write_all(b"{\"method\":\"initialized\"}\n").await?;
        let list = json!({"id":2,"method":"skills/list","params":{"cwds":[workspace.path()],"forceReload":true}});
        stdin.write_all(format!("{list}\n").as_bytes()).await?;
        let catalog = system_catalog(&reply(&mut stdout, 2).await?, &home)?;
        drop(stdin);
        tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await?;
        if stdout.into_inner().limit() == 0 || !server.wait().await?.success() {
            return Err("Codex did not exit cleanly.".into());
        }
        Ok::<_, Box<dyn std::error::Error>>(catalog)
    };
    let catalog = timeout(Duration::from_secs(120), handshake).await??;
    let mut entries = BTreeMap::new();
    fingerprints(&home.join("skills/.system"), "", &mut entries)?;
    if !entries.keys().any(|s| s.ends_with("/SKILL.md")) {
        return Err("No packaged system skills.".into());
    }
    fs::write(
        output.join("system-skills.json"),
        serde_json::to_vec(
            &json!({"version":version,"entries":entries,"catalog":catalog}),
        )?,
    )?;
    Ok(())
}

fn fingerprints(
    dir: &Path,
    prefix: &str,
    entries: &mut BTreeMap<String, Option<String>>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Invalid system skill name.")?;
        if prefix.is_empty() && name == ".codex-system-skills.marker" {
            continue;
        }
        let key = format!("{prefix}{name}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            entries.insert(format!("{key}/"), None);
            fingerprints(&entry.path(), &format!("{key}/"), entries)?;
        } else if kind.is_file() {
            entries.insert(
                key,
                Some(hex::encode(Sha256::digest(fs::read(entry.path())?))),
            );
        } else {
            return Err("Unexpected special file in Codex system skills.".into());
        }
    }
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8], executable: bool) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if executable { 0o555 } else { 0o444 });
    }
    #[cfg(not(unix))]
    let _ = executable;
    options
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

async fn install_skills(output: &Path, packages: &[Package]) -> Result<()> {
    for skill in packages {
        let base = output.join("skills").join(&skill.id);
        for (path, body) in &skill.files {
            let executable = skill.id == "impeccable"
                && path == &format!("{}/impeccable", source::ENGINE_DIR);
            write_new(&base.join(path), body.as_bytes(), executable)?;
        }
        if skill.id == "impeccable" {
            let (path, digest, asset) = source::engine(&skill.files)?;
            let url = format!(
                "https://github.com/pbakaus/impeccable/releases/download/{asset}"
            );
            let bytes = download(&url).await?;
            if bytes.is_empty() || hex::encode(Sha256::digest(&bytes)) != digest {
                return Err(
                    "Impeccable download does not match its published SHA-256.".into()
                );
            }
            write_new(&base.join(path), &bytes, true)?;
        }
    }
    Ok(())
}

async fn download(url: &str) -> Result<Vec<u8>> {
    // reqwest has no built-in crypto provider here and panics unless one is installed.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(60))
        .build()?;
    for attempt in 1..=3 {
        let mut response = match client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
        {
            Ok(r) => r,
            Err(err)
                if attempt < 3
                    && (err.is_connect()
                        || err.is_timeout()
                        || err.status().is_some_and(|s| {
                            s.is_server_error() || s.as_u16() == 429
                        })) =>
            {
                tokio::time::sleep(Duration::from_secs(attempt)).await;
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if (bytes.len() + chunk.len()) as u64 > source::ENGINE_MAX {
                return Err("Native skill engine exceeds size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok(bytes);
    }
    unreachable!()
}
