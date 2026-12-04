use super::{Result, configure_git};
use homelab_workspace::{FileEdit, Plan, commit_id, repo_path, text_ok};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    ffi::CString,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::PermissionsExt,
    },
    path::Path,
    process::Stdio,
};

const FILE: usize = 16 << 20;
#[derive(Debug, Serialize)]
struct Issue {
    reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}
impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason)
    }
}
impl std::error::Error for Issue {}
fn issue(reason: &'static str, path: Option<&str>) -> Issue {
    Issue {
        reason,
        path: path.map(str::to_owned),
    }
}
fn output(root: &Path, args: &[&str], limit: usize) -> Result<Option<Vec<u8>>> {
    let mut command = std::process::Command::new("/usr/bin/timeout");
    command.args(["--signal=KILL", "15s", "/usr/bin/git"]);
    configure_git(&mut command, root);
    let mut child = command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fileMode=true"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut buf = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or("missing git output")?
        .take((limit + 1) as u64)
        .read_to_end(&mut buf);
    if read.is_err() || buf.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    if buf.len() > limit {
        return Err("Git response exceeds its budget".into());
    }
    Ok(status.success().then_some(buf))
}
fn records(data: &[u8]) -> Result<Vec<&str>> {
    if data.is_empty() {
        return Ok(vec![]);
    }
    let text = std::str::from_utf8(data).map_err(|_| issue("path", None))?;
    Ok(text
        .strip_suffix('\0')
        .ok_or("incomplete Git paths")?
        .split('\0')
        .collect())
}
fn decode(data: Vec<u8>, name: &str) -> Result<String> {
    String::from_utf8(data)
        .ok()
        .filter(|s| text_ok(s))
        .ok_or_else(|| issue("binary", Some(name)).into())
}
fn current(root: &Path, name: &str) -> Result<Option<(String, bool)>> {
    let mut dir = File::open(root)?;
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        let flags = libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | libc::O_NONBLOCK
            | if last { 0 } else { libc::O_DIRECTORY };
        let part = CString::new(part)?;
        let fd = unsafe { libc::openat(dir.as_raw_fd(), part.as_ptr(), flags) };
        if fd < 0 {
            let err = io::Error::last_os_error();
            return match err.raw_os_error() {
                Some(libc::ENOENT) => Ok(None),
                Some(libc::ELOOP | libc::ENOTDIR) => {
                    Err(issue("type", Some(name)).into())
                }
                _ => Err(err.into()),
            };
        }
        dir = unsafe { File::from_raw_fd(fd) };
    }
    let m = dir.metadata()?;
    if !m.is_file() {
        return Err(issue("type", Some(name)).into());
    }
    if m.len() > FILE as u64 {
        return Err(issue("size", Some(name)).into());
    }
    let mut data = Vec::with_capacity(m.len() as usize);
    dir.take((FILE + 1) as u64).read_to_end(&mut data)?;
    if data.len() as u64 != m.len() {
        return Err("file changed while reading".into());
    }
    Ok(Some((
        decode(data, name)?,
        m.permissions().mode() & 0o100 != 0,
    )))
}
fn snapshot(root: &Path, commit: &str) -> Result<Vec<u8>> {
    if !commit_id(commit)
        || output(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{commit}^{{commit}}"),
            ],
            128,
        )?
        .as_deref()
            != Some(format!("{commit}\n").as_bytes())
    {
        return Err(issue("base", None).into());
    }
    let mut paths = BTreeSet::new();
    for args in [
        vec![
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "-z",
            commit,
            "--",
        ],
        vec!["ls-files", "--others", "--exclude-standard", "-z"],
    ] {
        let data =
            output(root, &args, 65536)?.ok_or("could not enumerate changed paths")?;
        for name in records(&data)? {
            if !repo_path(name) {
                return Err(issue("path", None).into());
            }
            paths.insert(name.to_owned());
            if paths.len() > 20 {
                return Err(issue("count", None).into());
            }
        }
    }
    let mut files = Vec::new();
    let mut total = 0;
    for path in paths {
        let data = output(root, &["ls-tree", "-lz", commit, "--", &path], 65536)?
            .ok_or("could not read Git tree")?;
        let mut original = None;
        let mut executable = false;
        match records(&data)?.as_slice() {
            [] => (),
            [one] => {
                let (meta, name) =
                    one.split_once('\t').ok_or("invalid Git tree record")?;
                let parts: Vec<_> = meta.split_whitespace().collect();
                if name != path
                    || !matches!(&parts[..],["100644"|"100755","blob",hash,_] if commit_id(hash))
                {
                    return Err(issue("type", Some(&path)).into());
                }
                if parts[3].parse::<usize>()? > FILE {
                    return Err(issue("size", Some(&path)).into());
                }
                let data = output(root, &["cat-file", "blob", parts[2]], FILE)?
                    .ok_or("missing Git blob")?;
                original = Some(decode(data, &path)?);
                executable = parts[0] == "100755";
            }
            _ => return Err(issue("type", Some(&path)).into()),
        }
        let file = current(root, &path)?;
        if file.as_ref().is_some_and(|(_, x)| *x != executable) {
            return Err(issue("mode", Some(&path)).into());
        }
        let after = file.map(|(s, _)| s);
        if original == after {
            continue;
        }
        total += original
            .as_ref()
            .map_or(0, String::len)
            .max(after.as_ref().map_or(0, String::len));
        if total > 32 << 20 {
            return Err(issue("tree", None).into());
        }
        let edit = FileEdit::between(path, original.as_deref(), after.as_deref());
        if edit.resolve(original.as_deref())? != after {
            return Err("edit cannot reproduce the worktree".into());
        }
        files.push(edit);
    }
    if files.is_empty() {
        return Err(issue("empty", None).into());
    }
    Plan::document(commit, files).map_err(|_| issue("plan", None).into())
}
pub(super) fn print(root: &Path, commit: &str) -> Result<()> {
    let mut stdout = io::stdout().lock();
    match snapshot(root, commit) {
        Ok(bytes) => stdout.write_all(&bytes)?,
        Err(error) => match error.downcast_ref::<Issue>() {
            Some(issue) => serde_json::to_writer(
                stdout,
                &serde_json::json!({"snapshotIssue":issue}),
            )?,
            None => return Err("could not capture the workspace change".into()),
        },
    }
    Ok(())
}
