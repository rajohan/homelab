//! Run a fixed argument vector with a clean environment, finite deadline and bounded pipe buffers.
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::Instant,
};

pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub truncated: bool,
    pub expired: bool,
}
struct Group(Option<i32>);
impl Group {
    fn stop(&mut self) {
        if let Some(pid) = self.0.take() {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        self.stop();
    }
}
async fn tail<R: AsyncRead + Unpin>(
    reader: &mut R,
    cap: usize,
) -> io::Result<(Vec<u8>, bool)> {
    let mut data = VecDeque::with_capacity(cap.min(8192));
    let mut buf = [0; 8192];
    let mut truncated = false;
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let drop = (data.len() + n).saturating_sub(cap);
        truncated |= drop > 0;
        let previous = drop.min(data.len());
        data.drain(..previous);
        data.extend(&buf[drop - previous..n]);
    }
    Ok((data.into(), truncated))
}
#[derive(Clone)]
pub struct Commands {
    vars: BTreeMap<&'static str, String>,
    until: Instant,
}
impl Commands {
    pub fn new(work: &Path) -> io::Result<Self> {
        let mut vars = BTreeMap::from([
            (
                "PATH",
                "/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin".into(),
            ),
            ("HOME", work.join("home").display().to_string()),
            ("TMPDIR", work.join("tmp").display().to_string()),
            ("CI", "true".into()),
            ("CARGO_INCREMENTAL", "0".into()),
            ("CARGO_PROFILE_DEV_DEBUG", "0".into()),
            ("LANG", "C.UTF-8".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_TERMINAL_PROMPT", "0".into()),
            ("CARGO_HOME", work.join("home/.cargo").display().to_string()),
            ("RUSTUP_HOME", "/usr/local/rustup".into()),
        ]);
        if let Some(mode) = std::env::var_os("HOMELAB_MIRA_LOCAL_EGRESS") {
            if mode != "public" {
                return Err(io::Error::other("Invalid local egress mode."));
            }
            for key in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
                vars.insert(key, "http://mira-egress:3128".into());
            }
            for key in ["NO_PROXY", "no_proxy"] {
                vars.insert(key, "127.0.0.1,localhost,::1".into());
            }
        }
        Ok(Self {
            vars,
            until: Instant::now() + Duration::from_secs(600),
        })
    }
    pub fn prefer_bin(&mut self, path: &Path) {
        self.vars
            .insert("PATH", format!("{}:{}", path.display(), self.vars["PATH"]));
    }
    pub fn select_rust(&mut self, toolchain: &str, home: Option<&Path>) {
        self.vars.insert("RUSTUP_TOOLCHAIN", toolchain.to_owned());
        self.vars.insert("RUSTUP_AUTO_INSTALL", "0".into());
        if let Some(home) = home {
            self.vars.insert("RUSTUP_HOME", home.display().to_string());
            self.vars
                .insert("RUSTUP_DIST_SERVER", "https://static.rust-lang.org".into());
        }
    }
    pub async fn run(
        &self,
        repo: &Path,
        program: &str,
        args: &[&str],
        input: &[u8],
        cap: usize,
    ) -> io::Result<Output> {
        if Instant::now() >= self.until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Check deadline reached.",
            ));
        }
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .envs(&self.vars)
            .current_dir(repo)
            .args(args)
            .kill_on_drop(true)
            .stdin(if input.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.as_std_mut().process_group(0);
        let mut child = cmd.spawn()?;
        let mut group = Group(Some(
            child
                .id()
                .ok_or_else(|| io::Error::other("Missing check process."))?
                as i32,
        ));
        let mut pipe = child.stdin.take();
        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let write = async move {
            if let Some(mut pipe) = pipe.take() {
                pipe.write_all(input).await?;
                pipe.shutdown().await?;
            }
            Ok::<_, io::Error>(())
        };
        let wait = async {
            let status = child.wait().await?;
            group.stop();
            Ok::<_, io::Error>(status.code().unwrap_or(137))
        };
        let deadline = self.until.min(Instant::now() + Duration::from_secs(300));
        let work = async {
            tokio::try_join!(
                wait,
                write,
                tail(&mut stdout, cap),
                tail(&mut stderr, cap.min(65536))
            )
        };
        match tokio::time::timeout_at(deadline, work).await {
            Ok(Ok((code, (), (stdout, out_cut), (stderr, err_cut)))) => Ok(Output {
                code,
                stdout,
                stderr,
                truncated: out_cut || err_cut,
                expired: false,
            }),
            Ok(Err(err)) => {
                group.stop();
                let _ = child.wait().await;
                Err(err)
            }
            Err(_) => {
                group.stop();
                let _ = child.wait().await;
                Ok(Output {
                    code: 137,
                    stdout: vec![],
                    stderr: vec![],
                    truncated: false,
                    expired: true,
                })
            }
        }
    }
}
