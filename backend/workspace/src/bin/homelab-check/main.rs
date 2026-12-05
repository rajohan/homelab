//! Entry point for the fixed verifier inside an isolated Main container.
#[cfg(unix)]
mod process;
#[cfg(unix)]
mod repository;
#[cfg(unix)]
mod workflow;
#[cfg(unix)]
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[cfg(unix)]
mod entry {
    use super::*;
    use homelab_workspace::check::{ARTIFACT_BYTES, Input};
    use std::{
        fs::{self},
        io::Write,
        os::unix::fs::DirBuilderExt,
        path::Path,
        time::Duration,
    };
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    const ROOT: &str = "/tmp/homelab-mira";
    fn directory(path: &Path, existing: bool) -> Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(e) if existing && e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        if !path.is_dir() || fs::canonicalize(path)? != path {
            return Err("The sandbox directory is not canonical.".into());
        }
        Ok(())
    }
    pub(super) async fn run() -> Result<i32> {
        if unsafe { libc::geteuid() } == 0
            || std::env::var("HOMELAB_MIRA_SANDBOX_PROFILE").as_deref()
                != Ok("homelab-check-v3")
        {
            return Err("This check requires the qualified non-root sandbox.".into());
        }
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.as_slice() != ["--stdio"] {
            return Err("Use --stdio for the Main code host.".into());
        }
        let mut buf = Vec::new();
        let mut stdin =
            BufReader::new(tokio::io::stdin().take((6 * ARTIFACT_BYTES + 16385) as u64));
        tokio::time::timeout(Duration::from_secs(40), stdin.read_until(b'\n', &mut buf))
            .await??;
        if buf.len() > 6 * ARTIFACT_BYTES + 16384 {
            return Err("Oversized check request.".into());
        }
        let input: Input = serde_json::from_slice(&buf)?;
        input.request.validate()?;
        directory(Path::new(ROOT), true)?;
        let attempt = Path::new(ROOT).join(input.request.id().to_string());
        directory(&attempt, false)?;
        input
            .request
            .validate_input(input.input.as_deref().map(str::as_bytes))?;
        let work = attempt.join("work");
        directory(&work, false)?;
        for sub in ["repo", "home", "tmp"] {
            directory(&work.join(sub), false)?;
        }
        let result = workflow::run(&input, &work).await?;
        let mut stream = std::io::stdout().lock();
        serde_json::to_writer(&mut stream, &result)?;
        writeln!(stream)?;
        Ok(result.exit_code)
    }
}
#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    match entry::run().await {
        Ok(0) => std::process::ExitCode::SUCCESS,
        Ok(_) => std::process::ExitCode::FAILURE,
        Err(err) => {
            eprintln!("Check failed: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("The fixed Homelab check requires its Linux container.");
    std::process::ExitCode::FAILURE
}
