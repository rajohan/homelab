use super::*;
use crate::files;
use std::{
    fs,
    io::{Read, Seek},
    path::{Component, PathBuf},
};

#[cfg(unix)]
fn symlink(target: &Path, path: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, path)?;
    Ok(())
}
#[cfg(not(unix))]
fn symlink(_: &Path, _: &Path) -> Result<()> {
    Err("runtime_install_requires_linux".into())
}

/// Decode into a private staging directory. Create vendor symlinks last, so no
/// archive member can write through another member's link.
fn unpack_node(mut package: File, stem: &str, to: &Path) -> Result<()> {
    package.rewind()?;
    let xz = lzma_rust2::XzReader::new_mem_limit(package, false, 128 * 1024);
    let mut tar = tar::Archive::new(xz.take((1 << 30) + 1));
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, e) in tar.entries()?.enumerate() {
        let mut e = e?;
        if i >= 20_000
            || e.raw_file_position()
                .checked_add(e.size())
                .is_none_or(|s| s > 1 << 30)
            || e.header().mode()? & 0o7000 != 0
        {
            return Err("invalid_runtime_archive".into());
        }
        let path = e.path()?.into_owned();
        let rel = path
            .strip_prefix(stem)
            .map_err(|_| "invalid_runtime_archive")?;
        if rel.as_os_str().is_empty() && e.header().entry_type().is_dir() {
            continue;
        }
        if rel.as_os_str().is_empty()
            || rel.components().any(|p| !matches!(p, Component::Normal(_)))
            || !seen.insert(rel.to_owned())
        {
            return Err("invalid_runtime_archive_path".into());
        }
        let path = to.join(rel);
        let parent = path.parent().ok_or("invalid_runtime_archive_path")?;
        fs::create_dir_all(parent)?;
        let kind = e.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&path)?;
            chmod(&path, 0o755)?;
        } else if kind.is_symlink() {
            let target = e.link_name()?.ok_or("invalid_runtime_link")?.into_owned();
            if target.is_absolute() || target.as_os_str().is_empty() {
                return Err("invalid_runtime_link".into());
            }
            let mut depth = rel.components().count() - 1;
            for part in target.components() {
                match part {
                    Component::ParentDir => {
                        depth = depth.checked_sub(1).ok_or("invalid_runtime_link")?
                    }
                    Component::Normal(_) => depth += 1,
                    Component::CurDir => (),
                    _ => return Err("invalid_runtime_link".into()),
                }
            }
            links.push((path, target));
        } else if kind.is_file() {
            let mode = if e.header().mode()? & 0o111 != 0 {
                0o755
            } else {
                0o644
            };
            let size = e.size();
            if size == 0 {
                File::create_new(&path)?;
            } else {
                archive::write(&mut e, size, 1 << 30, &path)?;
            }
            chmod(&path, mode)?;
        } else {
            return Err("invalid_runtime_archive_member".into());
        }
    }
    for (path, target) in &links {
        symlink(target, path)?;
    }
    for (path, _) in &links {
        if !path.canonicalize()?.starts_with(to) {
            return Err("invalid_runtime_link".into());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn publish(staged: &Path, destination: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(staged.as_os_str().as_bytes())?;
    let target = CString::new(destination.as_os_str().as_bytes())?;
    // The stage and version directory share a filesystem. Preserve any concurrent installation.
    // The static musl toolchain lacks the libc wrapper. Require the same atomic
    // Linux operation on both architectures, including on a recovery image.
    if unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn publish(_: &Path, _: &Path) -> Result<()> {
    Err("runtime_install_requires_linux".into())
}

struct Link {
    path: PathBuf,
    old: Option<PathBuf>,
    new: PathBuf,
}
fn read_link(path: &Path) -> Result<Option<PathBuf>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => Ok(Some(fs::read_link(path)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("runtime_link_changed".into()),
    }
}
fn select(path: &Path, old: Option<&Path>, new: Option<&Path>) -> Result<()> {
    let parent = path.parent().ok_or("invalid_runtime_path")?;
    files::directory(parent, false)?;
    if read_link(path)?.as_deref() != old {
        return Err("runtime_link_changed".into());
    }
    if let Some(new) = new {
        let tmp = tempfile::Builder::new()
            .prefix(".homelab-link-")
            .tempdir_in(parent)?;
        let link = tmp.path().join("link");
        symlink(new, &link)?;
        if read_link(path)?.as_deref() != old {
            return Err("runtime_link_changed".into());
        }
        fs::rename(link, path)?;
    } else {
        fs::remove_file(path)?;
    }
    File::open(parent)?.sync_all()?;
    Ok(())
}
async fn version(path: &Path) -> Result<String> {
    version_output(
        &software::run(
            path.to_str().ok_or("invalid_runtime_path")?,
            &["--version"],
            30,
        )
        .await?,
    )
}

pub(super) async fn install(
    recipe: &Value,
    app: &str,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
    health: &[String],
) -> Result<Active> {
    let dir = Path::new(text(recipe, "directory")?);
    files::directory(dir, false)?;
    let _lock = lock(dir)?;
    let manifest = Path::new(text(recipe, "inventory")?);
    let bytes = files::read(manifest, 65_536)?;
    let mut settings: Value = serde_json::from_slice(&bytes)?;
    let member = match app {
        "node" => "bin/node",
        "bun" => "bun",
        "github-cli" => "gh",
        _ => return Err("unsupported_runtime".into()),
    };
    let previous = dir.join(old).join(member);
    if settings["executables"][app] != previous.to_str().ok_or("invalid_runtime_path")?
        || previous.canonicalize()? != previous
        || version(&previous).await? != old
    {
        return Err("runtime_default_changed".into());
    }
    let dest = dir.join(new);
    let binary = dest.join(member);
    let mut links = Vec::new();
    for link in recipe["links"].as_array().ok_or("invalid_runtime_links")? {
        let path = Path::new(text(link, "path")?);
        let m = Path::new(text(link, "member")?);
        if m.as_os_str().is_empty()
            || m.components().any(|p| !matches!(p, Component::Normal(_)))
        {
            return Err("invalid_runtime_member".into());
        }
        files::directory(path.parent().ok_or("invalid_runtime_path")?, false)?;
        let prior = read_link(path)?;
        if prior.is_some()
            && path.canonicalize()? != dir.join(old).join(m).canonicalize()?
        {
            return Err("runtime_link_changed".into());
        }
        links.push(Link {
            path: path.into(),
            old: prior,
            new: dest.join(m),
        });
    }
    let wrapper = recipe["wrapper"].as_str().map(Path::new);
    let mut entrypoints = links
        .iter()
        .filter(|l| l.new == binary)
        .map(|l| l.path.as_path())
        .collect::<Vec<_>>();
    let text = wrapper
        .map(|p| -> Result<String> { Ok(String::from_utf8(files::read(p, 16384)?)?) })
        .transpose()?;
    let replacement = if let (Some(path), Some(doc)) = (wrapper, text.as_ref()) {
        let old = previous.to_str().ok_or("invalid_runtime_path")?;
        if doc.matches(old).count() != 1 {
            return Err("runtime_wrapper_changed".into());
        }
        entrypoints.push(path);
        Some(doc.replacen(old, binary.to_str().ok_or("invalid_runtime_path")?, 1))
    } else {
        None
    };
    if entrypoints.is_empty() {
        return Err("no_default_runtime_entrypoint".into());
    }
    let architecture = architecture().await?;
    let arch = architecture.as_str();
    let (stem, name, in_archive, url, sha) = match app {
        "node" => {
            let stem = format!(
                "node-v{new}-linux-{}",
                if arch == "amd64" { "x64" } else { "arm64" }
            );
            let name = format!("{stem}.tar.xz");
            let base = format!("https://nodejs.org/dist/v{new}");
            let hash = fetch.sums(&format!("{base}/SHASUMS256.txt"), &name).await?;
            let url = format!("{base}/{name}");
            (stem, name, None, url, hash)
        }
        _ => {
            let (stem, name, path, repo, tag) = if app == "bun" {
                let stem = format!(
                    "bun-linux-{}",
                    if arch == "amd64" {
                        "x64-baseline"
                    } else {
                        "aarch64"
                    }
                );
                (
                    stem.clone(),
                    format!("{stem}.zip"),
                    format!("{stem}/bun"),
                    "oven-sh/bun",
                    format!("bun-v{new}"),
                )
            } else {
                let stem = format!("gh_{new}_linux_{arch}");
                (
                    stem.clone(),
                    format!("{stem}.tar.gz"),
                    format!("{stem}/bin/gh"),
                    "cli/cli",
                    format!("v{new}"),
                )
            };
            let (url, hash) = fetch.github(repo, &tag, &name, None).await?;
            (stem, name, Some(path), url, hash)
        }
    };
    let identity = json!({"application":app,"version":new,"sha256":sha});
    if fs::symlink_metadata(&dest).is_ok() {
        files::directory(&dest, false)?;
        let old: Value = serde_json::from_slice(&files::read(
            &dest.join(".homelab-release.json"),
            4096,
        )?)?;
        if old != identity {
            return Err("unqualified_existing_runtime".into());
        }
    } else {
        let temp = tempfile::Builder::new()
            .prefix(".homelab-runtime-")
            .tempdir_in(dir)?;
        let staged = temp.path().join("release");
        fs::create_dir(&staged)?;
        let mut file = tempfile::tempfile_in(temp.path())?;
        if fetch.copy(&url, 256 << 20, &mut file).await? != sha {
            return Err("release_integrity_failed".into());
        }
        if let Some(m) = in_archive {
            archive::single(file, &name, &m, &staged.join(member), 256 << 20, 1 << 30)?;
            chmod(&staged.join(member), 0o755)?;
        } else {
            unpack_node(file, &stem, &staged)?;
        }
        archive::linux_binary(&staged.join(member))?;
        if version(&staged.join(member)).await? != new {
            return Err("runtime_version_changed".into());
        }
        files::replace(
            &staged.join(".homelab-release.json"),
            &serde_json::to_vec(&identity)?,
            None,
        )?;
        chmod(&staged, 0o755)?;
        publish(&staged, &dest)?;
        File::open(dir)?.sync_all()?;
    }
    if binary.canonicalize()? != binary
        || version(&binary).await? != new
        || files::read(manifest, 65_536)? != bytes
    {
        return Err("runtime_install_changed".into());
    }
    for link in &links {
        if !link.new.canonicalize()?.starts_with(&dest) {
            return Err("invalid_runtime_link".into());
        }
    }
    // Only the executables are kept here: what else the host reports is built into the tool.
    settings = json!({"executables": settings["executables"]});
    settings["executables"][app] = binary.to_str().ok_or("invalid_runtime_path")?.into();
    let mut updated = serde_json::to_vec_pretty(&settings)?;
    updated.push(b'\n');
    let mut selected = 0;
    let mut wrapped = false;
    let mut recorded = false;
    let result = async {
        if let (Some(w), Some(old), Some(new)) = (wrapper, &text, &replacement) {
            files::replace(w, new.as_bytes(), Some(old.as_bytes()))?;
            wrapped = true;
        }
        for l in &links {
            select(&l.path, l.old.as_deref(), Some(&l.new))?;
            selected += 1;
        }
        files::replace(manifest, &updated, Some(&bytes))?;
        recorded = true;
        for path in entrypoints {
            if version(path).await? != new {
                return Err("runtime_activation_failed".into());
            }
        }
        invoke(health, &[], 120).await?;
        Ok(Active::Verified)
    }
    .await;
    if result.is_err() {
        let mut complete = true;
        if recorded {
            complete &= files::replace(manifest, &bytes, Some(&updated)).is_ok();
        }
        for l in links[..selected].iter().rev() {
            complete &= select(&l.path, Some(&l.new), l.old.as_deref()).is_ok();
        }
        if wrapped && let (Some(w), Some(old), Some(new)) = (wrapper, &text, &replacement)
        {
            complete &= files::replace(w, old.as_bytes(), Some(new.as_bytes())).is_ok();
        }
        if !complete {
            return Err("runtime_recovery_required".into());
        }
    }
    result
}
