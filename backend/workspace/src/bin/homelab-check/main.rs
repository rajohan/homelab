//! Entry point for the fixed verifier inside an isolated Main or Daytona container.
#[cfg(unix)]
mod platform;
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
    use homelab_workspace::check::{ARTIFACT_BYTES, Input, Request};
    use std::{
        fs::{self, File, OpenOptions},
        io::{Read, Write},
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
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
    fn read_input(path: &Path) -> Result<String> {
        let file = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > ARTIFACT_BYTES as u64 {
            return Err("Invalid check input file.".into());
        }
        let mut data = Vec::new();
        file.take((ARTIFACT_BYTES + 1) as u64)
            .read_to_end(&mut data)?;
        if data.len() as u64 != meta.len() {
            return Err("The input file changed.".into());
        }
        Ok(String::from_utf8(data)?)
    }
    pub(super) async fn run() -> Result<i32> {
        if unsafe { libc::geteuid() } == 0
            || std::env::var("HOMELAB_MIRA_SANDBOX_PROFILE").as_deref()
                != Ok("homelab-check-v3")
        {
            return Err("This check requires the qualified non-root sandbox.".into());
        }
        let args: Vec<_> = std::env::args().skip(1).collect();
        let local = args.as_slice() == ["--stdio"];
        let mut input = if local {
            let mut buf = Vec::new();
            let mut stdin = BufReader::new(
                tokio::io::stdin().take((6 * ARTIFACT_BYTES + 16385) as u64),
            );
            tokio::time::timeout(
                Duration::from_secs(40),
                stdin.read_until(b'\n', &mut buf),
            )
            .await??;
            if buf.len() > 6 * ARTIFACT_BYTES + 16384 {
                return Err("Oversized check request.".into());
            }
            serde_json::from_slice::<Input>(&buf)?
        } else {
            Input {
                request: Request::from_argv(
                    &args.iter().map(String::as_str).collect::<Vec<_>>(),
                )?,
                input: None,
            }
        };
        input.request.validate()?;
        directory(Path::new(ROOT), true)?;
        let attempt = Path::new(ROOT).join(input.request.id().to_string());
        directory(&attempt, !local)?;
        if !local && let Some((name, _)) = input.request.input() {
            let inputs = attempt.join("inputs");
            if fs::canonicalize(&inputs)? != inputs {
                return Err("The input directory changed.".into());
            }
            input.input = Some(read_input(&inputs.join(name))?);
        }
        input
            .request
            .validate_input(input.input.as_deref().map(str::as_bytes))?;
        let work = attempt.join("work");
        directory(&work, false)?;
        for sub in ["repo", "home", "tmp"] {
            directory(&work.join(sub), false)?;
        }
        let outputs = attempt.join("outputs");
        if !local {
            directory(&outputs, false)?;
        }
        let result = workflow::run(&input, &work, !local).await?;
        if local {
            let out = std::io::stdout();
            let mut stream = out.lock();
            serde_json::to_writer(&mut stream, &result)?;
            writeln!(stream)?;
        } else {
            for artifact in &result.files {
                if !input.request.outputs().contains(&artifact.name.as_str())
                    || artifact.text.len() > ARTIFACT_BYTES
                {
                    return Err("Invalid result artifact.".into());
                }
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(outputs.join(&artifact.name))?;
                f.write_all(artifact.text.as_bytes())?;
            }
            println!(
                "Homelab check finished with exit code {}.",
                result.exit_code
            );
        }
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
