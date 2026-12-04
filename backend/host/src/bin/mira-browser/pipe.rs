//! Chromium's private, NUL-delimited debugging pipe. Only the guest owns these descriptors.
use serde_json::{Value, json};
use std::{
    fs::Permissions,
    io::{self, BufRead, BufReader, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::PermissionsExt, net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Child, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn inherited(stream: UnixStream) -> io::Result<OwnedFd> {
    // dup2 below writes descriptors 3 and 4. Keep both source descriptors above them.
    let copy = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 5) };
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

pub(super) struct Browser {
    child: Child,
    output: BufReader<UnixStream>,
    input: UnixStream,
    next: u64,
    pub(super) events: Option<super::gestures::Events>,
    _temporary: Option<tempfile::TempDir>,
}

impl Browser {
    pub(super) fn open(scope: &str, saved: bool) -> io::Result<Self> {
        let temporary = if saved {
            None
        } else {
            Some(
                tempfile::Builder::new()
                    .prefix("mira-chromium-")
                    .permissions(Permissions::from_mode(0o700))
                    .tempdir_in("/tmp")?,
            )
        };
        let profile = temporary
            .as_ref()
            .map_or(Path::new("/var/lib/mira-browser-profile/saved"), |d| {
                d.path()
            });
        let mut command = super::chromium::command(scope, profile)?;
        let (input, read_commands) = UnixStream::pair()?;
        let (output, write_responses) = UnixStream::pair()?;
        let read_commands = inherited(read_commands)?;
        let write_responses = inherited(write_responses)?;
        input.set_write_timeout(Some(TIMEOUT))?;
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        // Only async-signal-safe descriptor operations are used between fork and exec.
        #[cfg(target_os = "linux")]
        let parent = std::process::id() as libc::pid_t;
        unsafe {
            command.pre_exec(move || {
                #[cfg(target_os = "linux")]
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0
                    || libc::getppid() != parent
                {
                    return Err(io::Error::last_os_error());
                }
                if libc::dup2(read_commands.as_raw_fd(), 3) < 0
                    || libc::dup2(write_responses.as_raw_fd(), 4) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut browser = Self {
            child: command.spawn()?,
            input,
            output: BufReader::new(output),
            next: 0,
            events: None,
            _temporary: temporary,
        };
        browser.call(
            None,
            "Browser.setDownloadBehavior",
            json!({"behavior":"deny"}),
        )?;
        Ok(browser)
    }

    fn send(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<u64> {
        self.next += 1;
        let mut message = json!({"id":self.next,"method":method,"params":params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(0);
        self.input.write_all(&bytes)?;
        Ok(self.next)
    }

    fn receive(&mut self, until: Instant, limit: usize) -> io::Result<Value> {
        let mut frame = Vec::new();
        loop {
            super::owner::check()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.output
                .get_ref()
                .set_read_timeout(Some(left.min(Duration::from_millis(200))))?;
            let available = match self.output.fill_buf() {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                result => result?,
            };
            if available.is_empty() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let end = available.iter().position(|&b| b == 0);
            let size = end.unwrap_or(available.len());
            if frame.len() + size > limit {
                return Err(io::Error::other("Browser response is too large."));
            }
            frame.extend_from_slice(&available[..size]);
            self.output.consume(size + usize::from(end.is_some()));
            if end.is_some() {
                return Ok(serde_json::from_slice(&frame)?);
            }
        }
    }

    pub(super) fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        self.exchange(session, method, params, TIMEOUT, 16 * 1024 * 1024)
    }

    pub(super) fn file_data(
        &mut self,
        session: &str,
        params: Value,
    ) -> io::Result<Value> {
        // A bounded 25 MiB attachment is returned as base64 inside one CDP response.
        self.exchange(
            Some(session),
            "Runtime.callFunctionOn",
            params,
            Duration::from_secs(30),
            (25usize << 20).div_ceil(3) * 4 + 4096,
        )
    }
    fn exchange(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
        limit: usize,
    ) -> io::Result<Value> {
        super::owner::check()?;
        let id = self.send(session, method, params)?;
        let until = Instant::now() + timeout;
        loop {
            let mut response = self.receive(until, limit)?;
            if response["id"].as_u64() != Some(id) {
                if let Some(events) = self.events.as_mut() {
                    events.record(&response);
                }
                continue;
            }
            if response.get("error").is_some() {
                return Err(io::Error::other(
                    "Chromium could not complete the browser operation.",
                ));
            }
            return Ok(response
                .get_mut("result")
                .ok_or_else(|| io::Error::other("Missing browser result."))?
                .take());
        }
    }

    pub(super) fn running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }

    pub(super) fn close(&mut self) -> io::Result<()> {
        self.send(None, "Browser.close", json!({}))?;
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            if let Some(status) = self.child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("Chromium did not close cleanly."))
                };
            }
            if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(15));
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // This process group was created solely for this guest's Chromium.
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGKILL);
            }
            let _ = self.child.wait();
        }
    }
}
