use super::Result;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub(super) type Environment = BTreeMap<String, String>;

fn supplied(name: &str) -> Result<Option<PathBuf>> {
    let variable = match name {
        "homelab-auth" => "HOMELAB_PREVIEW_AUTH_BINARY",
        "homelab-db" => "HOMELAB_PREVIEW_DB_BINARY",
        "homelab-backend" => "HOMELAB_PREVIEW_RUST_BINARY",
        _ => return Err("Unknown development program.".into()),
    };
    let requested = env::var_os(variable).map(PathBuf::from);
    if requested.as_ref().is_some_and(|p| !p.is_absolute()) {
        return Err(format!("{variable} requires an absolute path.").into());
    }
    Ok(requested)
}

pub(super) fn program(name: &str) -> Result<PathBuf> {
    Ok(supplied(name)?.unwrap_or(
        env::current_dir()?
            .join("target/debug")
            .join(format!("{name}{}", env::consts::EXE_SUFFIX)),
    ))
}

pub(super) fn build_programs(names: &[&str]) -> Result<()> {
    let mut command = Command::new("cargo");
    command.args(["build", "--locked", "--target-dir", "target"]);
    let mut needed = false;
    for name in names {
        if supplied(name)?.is_none() {
            command.args(["-p", name]);
            needed = true;
        }
    }
    if needed && !command.status()?.success() {
        return Err("The Rust development build failed.".into());
    }
    Ok(())
}

/// Keep Ctrl+C with the launcher so it can shut down children in order.
#[cfg(windows)]
pub(super) fn separate_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Run a native application with exactly the preview configuration. In particular,
/// never inherit real identity, database, provider or integration credentials.
pub(super) fn isolated(path: &Path, env: &Environment) -> Command {
    let mut command = Command::new(path);
    command.env_clear().envs(env);
    #[cfg(windows)]
    {
        separate_console(&mut command);
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
    }
    command
}

pub(super) fn private_output(mut command: Command, label: &str) -> Result<String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|_| format!("Could not run {label}."))?;
    if !output.status.success() {
        return Err(format!("{label} failed ({}).", output.status).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

pub(super) fn quiet(mut command: Command, label: &str) -> Result<()> {
    // pg_ctl leaves a server running. Never leave a captured pipe attached to it.
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| format!("Could not run {label}."))?;
    if !status.success() {
        return Err(format!("{label} failed ({status}).").into());
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn private_access(path: &Path, directory: bool) -> Result<()> {
    let mut who = Command::new("whoami");
    who.args(["/user", "/fo", "csv", "/nh"]);
    let csv = private_output(who, "Windows identity check")?;
    let sid = csv
        .trim()
        .split(',')
        .next_back()
        .unwrap_or("")
        .trim_matches('"');
    if !sid.starts_with("S-1-")
        || !sid[2..].bytes().all(|c| c == b'-' || c.is_ascii_digit())
    {
        return Err("Could not identify the current Windows account.".into());
    }
    let grant = if directory { "(OI)(CI)F" } else { "F" };
    let mut acl = Command::new("icacls");
    acl.arg(path).args([
        "/inheritance:r",
        "/grant:r",
        &format!("*{sid}:{grant}"),
        &format!("*S-1-5-18:{grant}"),
    ]);
    quiet(acl, "Private preview permissions")
}

pub(super) fn private_temp(prefix: &str) -> Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir()?;
    #[cfg(windows)]
    private_access(dir.path(), true)?;
    Ok(dir)
}

pub(super) struct Children(Vec<(String, Child)>);

impl Children {
    pub fn new() -> Self {
        Self(Vec::new())
    }
    pub fn start(&mut self, name: &str, mut command: Command) -> Result<()> {
        self.0.push((name.into(), command.spawn()?));
        Ok(())
    }
    pub fn exited(&mut self) -> Result<Option<(&str, ExitStatus)>> {
        for (name, child) in &mut self.0 {
            if let Some(status) = child.try_wait()? {
                return Ok(Some((name, status)));
            }
        }
        Ok(None)
    }
}
impl Drop for Children {
    fn drop(&mut self) {
        for (_, child) in &mut self.0 {
            if matches!(child.try_wait(), Ok(None)) {
                #[cfg(unix)]
                // Unreaped direct child, so its PID cannot have been recycled.
                unsafe {
                    libc::kill(child.id() as i32, libc::SIGTERM);
                }
                #[cfg(not(unix))]
                let _ = child.kill();
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        for (_, child) in &mut self.0 {
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(30));
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
    }
}

pub(super) fn staged(name: &str, _root: &Path) -> Result<PathBuf> {
    let src = program(name)?;
    #[cfg(windows)]
    {
        let output = _root.join(format!("{name}.exe"));
        fs::copy(src, &output)?;
        Ok(output)
    }
    #[cfg(not(windows))]
    Ok(src)
}
