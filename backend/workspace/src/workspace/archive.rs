use super::{Result, check, git};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsStr,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Component, Path, PathBuf},
    process::Stdio,
};
const WORKSPACE_BYTES: u64 = 4 << 30;
fn relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
    {
        return Err("invalid checkpoint path".into());
    }
    Ok(())
}
fn add<W: io::Write>(
    tar: &mut tar::Builder<W>,
    root: &Path,
    path: &Path,
    recursive: bool,
) -> Result<()> {
    let full = root.join(path);
    let parent = full.parent().ok_or("invalid worktree entry")?;
    // Git may still list a deleted path or a child whose parent became a link.
    // Never follow that link when reading the old indexed path.
    match parent.canonicalize() {
        Ok(p) if p != parent => return Ok(()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(());
        }
        Err(e) => return Err(e.into()),
        _ => (),
    }
    let m = match full.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        v => v?,
    };
    if !m.is_file() && !m.is_symlink() && !m.is_dir() {
        return Err("unsupported workspace entry".into());
    }
    tar.append_path_with_name(&full, path)?;
    if recursive && m.is_dir() {
        for name in fs::read_dir(full)? {
            add(tar, root, &path.join(name?.file_name()), true)?
        }
    }
    Ok(())
}
pub(super) fn save(root: &Path) -> Result<()> {
    if root.canonicalize()? != root || !root.join(".git").symlink_metadata()?.is_dir() {
        return Err("invalid worktree".into());
    }
    let mut archive =
        tar::Builder::new(GzEncoder::new(io::stdout().lock(), Compression::fast()));
    archive.follow_symlinks(false);
    add(&mut archive, root, Path::new(".git"), true)?;
    let mut child = git(root)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
            "-z",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let source = child.stdout.take().ok_or("missing Git file list")?;
    let files = (|| -> Result<()> {
        let mut reader = BufReader::new(source);
        let mut buf = Vec::new();
        let mut seen = BTreeSet::new();
        loop {
            buf.clear();
            let n = reader.by_ref().take(4097).read_until(0, &mut buf)?;
            if n == 0 {
                break;
            }
            if buf.pop() != Some(0) || buf.is_empty() {
                return Err("invalid Git file list".into());
            }
            let path = Path::new(OsStr::from_bytes(&buf));
            relative(path)?;
            if path.starts_with(".git") {
                return Err("unexpected indexed history".into());
            }
            if seen.insert(path.to_owned()) {
                add(&mut archive, root, path, false)?
            }
        }
        Ok(())
    })();
    if files.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    files?;
    if !status.success() {
        return Err("Git file list failed".into());
    }
    archive.into_inner()?.finish()?.flush()?;
    Ok(())
}
fn safe_parent(root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut parent = root.to_path_buf();
    for part in rel.parent().ok_or("missing parent")?.components() {
        parent.push(part);
        match parent.symlink_metadata() {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&parent)?,
            _ => return Err("indirect checkpoint parent".into()),
        }
    }
    Ok(root.join(rel))
}
fn unlink_file(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() || m.is_file() => fs::remove_file(path)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err("conflicting checkpoint member".into()),
    }
    Ok(())
}
// Resolve even dangling relative links in the order the kernel follows them. A
// retained link cannot traverse out of this checkout through a second link.
fn validate_link(root: &Path, path: &Path) -> Result<()> {
    let mut here = root.to_path_buf();
    let mut todo: VecDeque<_> = path
        .components()
        .map(|c| c.as_os_str().to_owned())
        .collect();
    let mut followed = 0;
    while let Some(part) = todo.pop_front() {
        if part == OsStr::new(".") {
            continue;
        }
        if part == OsStr::new("..") {
            if here == root {
                return Err("checkpoint link leaves worktree".into());
            }
            here.pop();
            continue;
        }
        here.push(&part);
        match fs::read_link(&here) {
            Ok(target) => {
                followed += 1;
                if followed > 40 || target.is_absolute() {
                    return Err("invalid checkpoint link".into());
                }
                here.pop();
                for c in target.components().rev() {
                    todo.push_front(c.as_os_str().to_owned())
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::InvalidInput
                        | io::ErrorKind::NotFound
                        | io::ErrorKind::NotADirectory
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
pub(super) fn restore(root: &Path) -> Result<()> {
    if root.canonicalize()? != root || !root.join(".git").symlink_metadata()?.is_dir() {
        return Err("missing workspace bootstrap".into());
    }
    // This checkout is disposable. The broker destroys it on any error and keeps
    // the previous checkpoint. Ignored dependencies from bootstrap stay installed.
    check(git(root).args(["rm", "-q", "-rf", "--ignore-unmatch", "--", "."]))?;
    fs::remove_dir_all(root.join(".git"))?;
    let stream = GzDecoder::new(io::stdin().lock()).take(WORKSPACE_BYTES + 1);
    let mut archive = tar::Archive::new(stream);
    let mut hardlinks = Vec::new();
    let mut links = Vec::new();
    let mut names = BTreeSet::new();
    for member in archive.entries()? {
        let mut member = member?;
        let name = member.path()?.into_owned();
        relative(&name)?;
        if !names.insert(name.clone())
            || member
                .raw_file_position()
                .checked_add(member.size())
                .is_none_or(|n| n > WORKSPACE_BYTES)
        {
            return Err("invalid checkpoint member".into());
        }
        let dest = safe_parent(root, &name)?;
        let kind = member.header().entry_type();
        if kind.is_dir() {
            match fs::create_dir(&dest) {
                Ok(()) => (),
                Err(e)
                    if e.kind() == io::ErrorKind::AlreadyExists
                        && dest.symlink_metadata()?.is_dir() => {}
                Err(e) => return Err(e.into()),
            }
        } else if kind.is_file() {
            unlink_file(&dest)?;
            let mut file = File::create_new(dest)?;
            let size = member.size();
            if io::copy(&mut member, &mut file)? != size {
                return Err("incomplete checkpoint".into());
            }
            file.set_permissions(fs::Permissions::from_mode(
                member.header().mode()? & 0o777,
            ))?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            let target = member
                .link_name()?
                .ok_or("missing checkpoint link")?
                .into_owned();
            if target.is_absolute() || target.as_os_str().is_empty() {
                return Err("invalid checkpoint link".into());
            }
            if kind.is_hard_link() {
                relative(&target)?;
                hardlinks.push((name, target))
            } else {
                links.push((name, target))
            }
        } else {
            return Err("unsupported checkpoint member".into());
        }
    }
    // Drive the decoder through its trailer so a truncated or corrupt gzip cannot
    // be accepted simply because the final tar entry was readable.
    let mut stream = archive.into_inner();
    io::copy(&mut stream, &mut io::sink())?;
    if stream.limit() == 0 {
        return Err("checkpoint exceeds workspace capacity".into());
    }
    for (name, target) in hardlinks {
        let source = root.join(&target);
        if !names.contains(&target)
            || source.canonicalize()? != source
            || !source.symlink_metadata()?.is_file()
        {
            return Err("invalid checkpoint hard link".into());
        }
        let dest = safe_parent(root, &name)?;
        unlink_file(&dest)?;
        fs::hard_link(source, dest)?;
    }
    for (name, target) in &links {
        let dest = safe_parent(root, name)?;
        unlink_file(&dest)?;
        symlink(target, dest)?;
    }
    for (name, _) in &links {
        validate_link(root, name)?
    }
    if !root.join(".git").symlink_metadata()?.is_dir()
        || !root.join(".git/HEAD").is_file()
    {
        return Err("missing checkpoint history".into());
    }
    Ok(())
}
