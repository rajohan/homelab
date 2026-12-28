//! Fixed SSH entry point. Only gh, DNS and the CA bundle enter the sandbox.
//! Never give a checkout, model or command line the credential.
use crate::{Result, command, inventory, short_hostname};
use homelab_versions::github::{
    cli::{Invocation, LIMIT},
    is_mira,
};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};
use tokio::process::Command;

const TOKEN: &str = "/run/homelab-secrets/github-token";

fn trusted(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        let st = fs::symlink_metadata(part)?;
        if st.uid() != 0
            || st.mode() & 0o022 != 0
            || if part == path {
                !st.is_file()
            } else {
                !st.is_dir()
            }
        {
            return Err("Untrusted GitHub CLI installation".into());
        }
    }
    Ok(())
}

fn sandbox(exe: &str, token: &str) -> Result<Command> {
    let mut cmd = command::prepared(
        "/usr/bin/bwrap",
        [
            "--unshare-all",
            "--share-net",
            "--new-session",
            "--die-with-parent",
            "--ro-bind",
            exe,
            "/gh",
            "--ro-bind",
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/ssl/certs/ca-certificates.crt",
            "--ro-bind",
            "/etc/resolv.conf",
            "/etc/resolv.conf",
            "--dev-bind",
            "/dev/null",
            "/dev/null",
            "--size",
            "67108864",
            "--tmpfs",
            "/tmp",
            "--remount-ro",
            "/",
            "--chdir",
            "/tmp",
            "--",
            "/gh",
        ],
        true,
        None,
    )?;
    cmd.env_clear().envs([
        ("HOME", "/tmp"),
        ("PATH", "/nonexistent"),
        ("GH_HOST", "github.com"),
        ("GH_TOKEN", token),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1"),
        ("GH_NO_SUGGESTIONS", "1"),
        ("NO_COLOR", "1"),
        ("GOMAXPROCS", "2"),
        ("GOMEMLIMIT", "192MiB"),
    ]);
    Ok(cmd)
}

pub(crate) async fn run() -> Result<i32> {
    if short_hostname()? != "main" || unsafe { libc::geteuid() } == 0 {
        return Err("GitHub CLI requires Main's unprivileged account".into());
    }
    let mut data = Vec::new();
    io::stdin().take(LIMIT as u64 + 1).read_to_end(&mut data)?;
    if data.len() > LIMIT {
        return Err("GitHub input too large".into());
    }
    let mut request: Invocation = serde_json::from_slice(&data)?;
    request.validate()?;
    let exe = inventory::github_cli()?;
    let path = Path::new(&exe);
    if !path.starts_with("/srv/runtimes/gh")
        || !path.ends_with("gh")
        || path.canonicalize()? != path
    {
        return Err("Unexpected GitHub CLI path".into());
    }
    trusted(path)?;
    trusted(Path::new(TOKEN))?;
    let secret = fs::read_to_string(TOKEN)?;
    let token = secret.trim();
    if !(20..=512).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("Invalid credential".into());
    }
    // The identity probe and the reviewed invocation use the very same credentials.
    let mut probe = sandbox(&exe, token)?;
    probe.args(["api", "user"]);
    let (status, who, _, _) =
        command::capture_streams(probe, None, Duration::from_secs(9)).await?;
    if !status.success() || !is_mira(&serde_json::from_slice(&who)?) {
        return Err("Unexpected GitHub identity".into());
    }
    let mut gh = sandbox(&exe, token)?;
    if let Some(repo) = request.repository {
        // This subcommand looks for a local checkout even with GH_REPO set.
        if matches!(request.args.as_slice(),[group,sub,..] if group=="repo" && sub=="view")
            && request.args.get(2).is_none_or(|v| v.starts_with('-'))
        {
            request.args.insert(2, repo.clone());
        }
        gh.env("GH_REPO", repo);
    }
    gh.args(request.args);
    let (status, out, err, _) = command::capture_streams(
        gh,
        request.stdin.as_deref().map(str::as_bytes),
        Duration::from_secs(42),
    )
    .await?;
    let redact = |s: &[u8]| String::from_utf8_lossy(s).replace(token, "[redacted]");
    io::stdout().lock().write_all(redact(&out).as_bytes())?;
    io::stderr().lock().write_all(redact(&err).as_bytes())?;
    Ok(status.code().unwrap_or(125))
}
