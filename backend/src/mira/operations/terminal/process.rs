//! One SSH child with standard streams or its own controlling terminal.
use super::State;
use crate::terminal::pty::Pty;
use std::{
    collections::VecDeque,
    io,
    pin::Pin,
    process::Stdio,
    sync::{Mutex, MutexGuard, PoisonError},
    task::Poll,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite},
    process::{Child, ChildStdin, Command},
    sync::Notify,
    time::{Instant, timeout, timeout_at},
};

const CAPACITY: usize = 24 * 1024;

struct Buffer {
    bytes: VecDeque<u8>,
    pending: [Vec<u8>; 2],
    truncated: bool,
    state: State,
    code: Option<i32>,
    stopping: bool,
}

enum Input {
    Terminal(Pty),
    Stream(Mutex<Option<ChildStdin>>),
}

impl Buffer {
    // stdout and stderr can split different characters across reads. Keep
    // incomplete suffixes separate until their own stream supplies the rest.
    fn append(&mut self, stream: usize, bytes: &[u8], end: bool) {
        let data = &mut self.pending[stream];
        data.extend_from_slice(bytes);
        let mut count = data.len();
        if !end {
            // At most three bytes of a UTF-8 character can be pending.
            for i in (count.saturating_sub(3)..count).rev() {
                if matches!(data[i], 0x80..=0xbf) {
                    continue;
                }
                if str::from_utf8(&data[i..]).is_err_and(|e| e.error_len().is_none()) {
                    count = i;
                }
                break;
            }
        }
        let lost = (self.bytes.len() + count).saturating_sub(CAPACITY);
        if lost != 0 {
            self.bytes.drain(..lost);
            while matches!(self.bytes.front(), Some(0x80..=0xbf)) {
                self.bytes.pop_front();
            }
            self.truncated = true;
        }
        self.bytes.extend(data.drain(..count));
    }
}

pub(super) struct Process {
    input: Input,
    inner: Mutex<Buffer>,
    ready: Notify,
    stop: Notify,
}
impl Process {
    pub(super) fn spawn(
        mut command: Command,
        dimensions: Option<(u16, u16)>,
    ) -> io::Result<(Self, Child)> {
        let (input, child) = if let Some((cols, rows)) = dimensions {
            let (pty, slave) = Pty::open(cols, rows)?;
            (Input::Terminal(pty), Pty::spawn(command, slave)?)
        } else {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            (Input::Stream(Mutex::new(child.stdin.take())), child)
        };
        Ok((
            Self {
                input,
                inner: Mutex::new(Buffer {
                    bytes: VecDeque::new(),
                    pending: Default::default(),
                    truncated: false,
                    state: State::Running,
                    code: None,
                    stopping: false,
                }),
                ready: Notify::new(),
                stop: Notify::new(),
            },
            child,
        ))
    }
    fn buffer(&self) -> MutexGuard<'_, Buffer> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn stream(
        &self,
        stream: usize,
        mut reader: impl AsyncRead + Unpin,
    ) -> io::Result<()> {
        let mut chunk = [0; 8192];
        loop {
            let n = reader.read(&mut chunk).await?;
            if n == 0 {
                return Ok(());
            }
            self.buffer().append(stream, &chunk[..n], false);
            self.ready.notify_one();
        }
    }

    // Drain continuously, including while waiting for a human decision. A chat
    // that stops polling cannot pin an unbounded log or stall the SSH process.
    async fn drain(&self, child: &mut Child) -> io::Result<(State, Option<i32>)> {
        match &self.input {
            Input::Terminal(pty) => {
                let mut chunk = [0; 8192];
                loop {
                    let n = pty.read(&mut chunk).await?;
                    if n == 0 {
                        break;
                    }
                    self.buffer().append(0, &chunk[..n], false);
                    self.ready.notify_one();
                    tokio::task::yield_now().await;
                }
            }
            Input::Stream(_) => {
                let out = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
                let err = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
                tokio::try_join!(self.stream(0, out), self.stream(1, err))?;
            }
        }
        // SSH uses 255 for connection errors. Never report that as a
        // confirmed remote process exit.
        let code = child.wait().await?.code().filter(|&n| n != 255);
        Ok((
            if code.is_some() {
                State::Exited
            } else {
                State::Disconnected
            },
            code,
        ))
    }

    pub(super) async fn supervise(
        &self,
        mut child: Child,
        revoked: impl Future<Output = ()>,
    ) {
        let (state, code) = tokio::select! {
            biased;
            ()=revoked => (State::Closed,None),
            ()=self.stop.notified() => (State::Closed,None),
            result=self.drain(&mut child) => result.unwrap_or((State::Disconnected,None)),
        };
        self.buffer().stopping = true;
        if child.id().is_some() {
            let _ = child.kill().await;
        }
        {
            let mut buf = self.buffer();
            for stream in 0..buf.pending.len() {
                buf.append(stream, &[], true);
            }
            buf.state = state;
            buf.code = code;
        }
        self.ready.notify_one();
    }

    pub(super) fn close(&self) {
        self.buffer().stopping = true;
        self.stop.notify_one();
    }

    pub(super) async fn finished(&self) {
        loop {
            let notified = self.ready.notified();
            if self.buffer().state != State::Running {
                return;
            }
            notified.await;
        }
    }

    pub(super) fn tty(&self) -> bool {
        matches!(self.input, Input::Terminal(_))
    }
    pub(super) fn input_open(&self) -> bool {
        match &self.input {
            Input::Terminal(_) => true,
            Input::Stream(pipe) => pipe
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some(),
        }
    }
    pub(super) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        match &self.input {
            Input::Terminal(pty) => pty.resize(cols, rows),
            Input::Stream(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    // The caller serializes requests on this session. If more output arrived
    // since the previous observation, the approved input could now answer a
    // different prompt. Check again under the lock immediately before writing.
    fn writable(&self) -> Option<MutexGuard<'_, Buffer>> {
        let buf = self.buffer();
        (!buf.stopping
            && buf.state == State::Running
            && buf.bytes.is_empty()
            && buf.pending.iter().all(Vec::is_empty))
        .then_some(buf)
    }
    pub(super) fn at_prompt(&self) -> bool {
        self.writable().is_some()
    }
    async fn write(&self, bytes: &[u8], finish: bool) -> io::Result<bool> {
        let mut started = false;
        let sent = match &self.input {
            Input::Terminal(pty) => {
                pty.write_while(bytes, || {
                    let guard = self.writable()?;
                    started = true;
                    Some(guard)
                })
                .await?
            }
            Input::Stream(pipe) => {
                // Never hold either lock while waiting for writable capacity.
                // The input limit fits in a single Linux pipe write (PIPE_BUF).
                std::future::poll_fn(|cx| {
                    let mut stream = pipe.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(writer) = stream.as_mut() else {
                        return Poll::Ready(Ok::<_, io::Error>(false));
                    };
                    let Some(_guard) = self.writable() else {
                        return Poll::Ready(Ok(false));
                    };
                    if !bytes.is_empty() {
                        let count =
                            std::task::ready!(Pin::new(writer).poll_write(cx, bytes))?;
                        if count != bytes.len() {
                            return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
                        }
                    }
                    if finish {
                        *stream = None;
                    }
                    Poll::Ready(Ok(true))
                })
                .await?
            }
        };
        if !sent && started {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(sent)
    }

    pub(super) async fn prime(&self, frame: &str) -> io::Result<()> {
        use tokio::io::AsyncWriteExt;
        let Input::Stream(pipe) = &self.input else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let mut input = pipe
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        timeout(Duration::from_secs(8), input.write_all(frame.as_bytes()))
            .await
            .map_err(|_| io::ErrorKind::TimedOut)??;
        *pipe.lock().unwrap_or_else(PoisonError::into_inner) = Some(input);
        Ok(())
    }

    pub(super) async fn send(&self, input: &str, finish: bool) -> io::Result<bool> {
        timeout(Duration::from_secs(2), self.write(input.as_bytes(), finish))
            .await
            .map_err(|_| io::ErrorKind::TimedOut)?
    }

    pub(super) async fn read(
        &self,
        wait: Duration,
    ) -> (State, Option<i32>, String, bool) {
        let until = Instant::now() + wait;
        loop {
            let notified = self.ready.notified();
            {
                let mut buf = self.buffer();
                if !buf.bytes.is_empty()
                    || buf.state != State::Running
                    || Instant::now() >= until
                {
                    let output = String::from_utf8_lossy(buf.bytes.make_contiguous())
                        .replace('\0', "\u{fffd}");
                    buf.bytes.clear();
                    return (
                        buf.state,
                        buf.code,
                        output,
                        std::mem::take(&mut buf.truncated),
                    );
                }
            }
            let _ = timeout_at(until, notified).await;
        }
    }
}
