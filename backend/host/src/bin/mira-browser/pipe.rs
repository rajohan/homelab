//! Chromium's private, NUL-delimited debugging pipe. Only the guest owns these descriptors.
//!
//! The worker's requests, the live picture and the operator's input all use this one pipe,
//! so a reader thread hands each reply to the call that waits for it and each event to the
//! part that follows it.
use super::stream::Hub;
use homelab_browser::files::Announced;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::Permissions,
    io::{self, BufRead, BufReader, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::PermissionsExt, net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Child, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
/// A bounded 25 MiB attachment arrives as base64 inside one reply.
const MESSAGE: usize = (25usize << 20).div_ceil(3) * 4 + (1 << 20);
/// The file announcements kept until the worker asks for them.
const KEPT: usize = 64;

/// What still reaches a page that waits in a dialog: its answer, and what Chromium does
/// without asking the page.
const UNBLOCKED: [&str; 5] = [
    "Page.handleJavaScriptDialog",
    "Page.getNavigationHistory",
    "Page.startScreencast",
    "Page.stopScreencast",
    "Page.screencastFrameAck",
];

/// Whether a call ended because its page waits in a dialog, and not because it failed.
pub(super) fn waits(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
}

fn gone() -> io::Error {
    io::Error::other("Browser pipe is unavailable.")
}

fn inherited(stream: UnixStream) -> io::Result<OwnedFd> {
    // dup2 below writes descriptors 3 and 4. Keep both source descriptors above them.
    let copy = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 5) };
    if copy < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

/// A call that waits for its reply, with the session a dialog there would end it for.
type Waiter = (Option<String>, mpsc::SyncSender<Value>);

/// The pipe as every thread of the worker shares it.
pub(super) struct Cdp {
    input: Mutex<UnixStream>,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, Waiter>>,
    /// Sessions whose page waits in a dialog. Such a page answers nothing until the dialog
    /// is answered, so a call to it ends at once instead of at its timeout.
    blocked: Mutex<HashSet<String>>,
    /// What pages announced about files, each with its session.
    kept: Mutex<Vec<(String, Announced)>>,
    closed: AtomicBool,
}
impl Cdp {
    fn write(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<u64> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let mut message = json!({"id":id,"method":method,"params":params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(0);
        self.input.lock().map_err(|_| gone())?.write_all(&bytes)?;
        Ok(id)
    }
    /// Sends without waiting. The reader drops the reply, so this is safe from any thread,
    /// the reader included.
    pub(super) fn post(&self, session: Option<&str>, method: &str, params: Value) {
        let _ = self.write(session, method, params);
    }
    fn blocks(&self, session: Option<&str>) -> bool {
        session.is_some_and(|session| {
            self.blocked
                .lock()
                .is_ok_and(|blocked| blocked.contains(session))
        })
    }
    /// A dialog opened in this session: end the calls that wait for its page.
    pub(super) fn block(&self, session: &str) {
        if let Ok(mut blocked) = self.blocked.lock() {
            blocked.insert(session.to_owned());
        }
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.retain(|_, (owner, _)| owner.as_deref() != Some(session));
        }
    }
    pub(super) fn unblock(&self, session: &str) {
        if let Ok(mut blocked) = self.blocked.lock() {
            blocked.remove(session);
        }
    }
    pub(super) fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> io::Result<Value> {
        super::owner::check()?;
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let exempt = UNBLOCKED.contains(&method);
        let (reply, result) = mpsc::sync_channel(1);
        let id = {
            // Registered under the same lock as the write, so the reader cannot meet the
            // reply before its waiter exists.
            let mut waiting = self.waiting.lock().map_err(|_| gone())?;
            // Checked under that lock too. A dialog marks its session before it ends the
            // waiters, so one that opens now either shows here or ends this call.
            if !exempt && self.blocks(session) {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let id = self.write(session, method, params)?;
            // An exempt call is not ended by a dialog, so it is not listed under its session.
            waiting.insert(id, (session.filter(|_| !exempt).map(str::to_owned), reply));
            id
        };
        let until = Instant::now() + timeout;
        let mut response = loop {
            let left = until.saturating_duration_since(Instant::now());
            match result.recv_timeout(left.min(Duration::from_millis(200))) {
                Ok(response) => break response,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(if self.blocks(session) {
                        io::ErrorKind::WouldBlock
                    } else {
                        io::ErrorKind::UnexpectedEof
                    }
                    .into());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let revoked = super::owner::check();
                    if left.is_zero() || revoked.is_err() {
                        if let Ok(mut waiting) = self.waiting.lock() {
                            waiting.remove(&id);
                        }
                        revoked?;
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
            }
        };
        if response.get("error").is_some() {
            return Err(io::Error::other(
                "Chromium could not complete the browser operation.",
            ));
        }
        Ok(response
            .get_mut("result")
            .ok_or_else(|| io::Error::other("Missing browser result."))?
            .take())
    }
    fn read(&self, output: UnixStream, hub: &Hub) -> io::Result<()> {
        let mut output = BufReader::with_capacity(1 << 16, output);
        let mut frame = Vec::new();
        loop {
            frame.clear();
            // A message beyond the limit is read to its end and dropped, so a page that
            // writes one to its console does not end the browser for everyone.
            let mut oversized = false;
            loop {
                let available = match output.fill_buf() {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => result?,
                };
                if available.is_empty() {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let end = available.iter().position(|&b| b == 0);
                let size = end.unwrap_or(available.len());
                if frame.len() + size > MESSAGE {
                    oversized = true;
                    frame.clear();
                }
                if !oversized {
                    frame.extend_from_slice(&available[..size]);
                }
                output.consume(size + usize::from(end.is_some()));
                if end.is_some() {
                    break;
                }
            }
            if oversized {
                continue;
            }
            let message: Value = serde_json::from_slice(&frame)?;
            if let Some(id) = message["id"].as_u64() {
                let waiter = self.waiting.lock().map_err(|_| gone())?.remove(&id);
                if let Some((_, waiter)) = waiter {
                    let _ = waiter.try_send(message);
                }
                continue;
            }
            match message["method"].as_str() {
                Some(method @ ("Page.fileChooserOpened" | "Page.downloadWillBegin")) => {
                    if let Some(session) = message["sessionId"].as_str()
                        && let Some(event) = Announced::read(method, &message["params"])
                        && let Ok(mut kept) = self.kept.lock()
                        && kept.len() < KEPT
                    {
                        kept.push((session.to_owned(), event));
                    }
                }
                Some(_) => hub.event(self, &message),
                None => (),
            }
        }
    }
}

pub(super) struct Browser {
    child: Child,
    cdp: Arc<Cdp>,
    hub: Arc<Hub>,
    _temporary: Option<tempfile::TempDir>,
}

impl Browser {
    pub(super) fn open(scope: &str, saved: bool, control: bool) -> io::Result<Self> {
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
        let child = command.spawn()?;
        let cdp = Arc::new(Cdp {
            input: Mutex::new(input),
            next: AtomicU64::new(0),
            waiting: Mutex::default(),
            kept: Mutex::default(),
            blocked: Mutex::default(),
            closed: AtomicBool::new(false),
        });
        let hub = Hub::start(cdp.clone(), control)?;
        let (reader, events) = (cdp.clone(), hub.clone());
        thread::spawn(move || {
            let _ = reader.read(output, &events);
            reader.closed.store(true, Ordering::Release);
            // Dropping the senders ends every call that still waits.
            if let Ok(mut waiting) = reader.waiting.lock() {
                waiting.clear();
            }
            events.close();
        });
        let mut browser = Self {
            child,
            cdp,
            hub,
            _temporary: temporary,
        };
        browser.call(
            None,
            "Browser.setDownloadBehavior",
            json!({"behavior":"deny"}),
        )?;
        Ok(browser)
    }

    pub(super) fn hub(&self) -> &Arc<Hub> {
        &self.hub
    }

    pub(super) fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        self.cdp.call(session, method, params, TIMEOUT)
    }

    /// What this page announced about files since the last call. The rest is dropped:
    /// only the tab on show is followed.
    pub(super) fn announced(&mut self, session: &str) -> Vec<Announced> {
        let kept = self
            .cdp
            .kept
            .lock()
            .map(|mut kept| std::mem::take(&mut *kept))
            .unwrap_or_default();
        kept.into_iter()
            .filter(|(owner, _)| owner == session)
            .map(|(_, event)| event)
            .collect()
    }

    pub(super) fn file_data(
        &mut self,
        session: &str,
        params: Value,
    ) -> io::Result<Value> {
        self.cdp.call(
            Some(session),
            "Runtime.callFunctionOn",
            params,
            Duration::from_secs(30),
        )
    }

    pub(super) fn running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }

    pub(super) fn close(&mut self) -> io::Result<()> {
        self.hub.close();
        self.cdp.post(None, "Browser.close", json!({}));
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
        self.hub.close();
        if matches!(self.child.try_wait(), Ok(None)) {
            // This process group was created solely for this guest's Chromium.
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGKILL);
            }
            let _ = self.child.wait();
        }
    }
}

/// The pipe as the shared page code uses it, with the worker's usual patience.
impl homelab_browser::page::Engine for &Cdp {
    fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        Cdp::call(self, session, method, params, TIMEOUT)
    }
    fn post(&mut self, session: Option<&str>, method: &str, params: Value) {
        Cdp::post(self, session, method, params);
    }
}
impl homelab_browser::page::Engine for Browser {
    fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        Browser::call(self, session, method, params)
    }
    fn post(&mut self, session: Option<&str>, method: &str, params: Value) {
        self.cdp.post(session, method, params);
    }
}
impl homelab_browser::page::Scene for Browser {
    fn pointed(&mut self, session: &str, x: f64, y: f64) {
        self.hub.agent(session, x, y);
    }
    fn dialog(&mut self, session: &str) -> Option<String> {
        self.hub.dialog_of(session).map(|dialog| dialog.session)
    }
}
