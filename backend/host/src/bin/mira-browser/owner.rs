//! Private stdin is the lifetime of the browser grant, including while Chromium is busy.
use super::{tabs::invalid, worker::Request};
use std::{
    io::{self, BufRead, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

static REVOKED: AtomicBool = AtomicBool::new(false);

pub(super) fn check() -> io::Result<()> {
    if REVOKED.load(Ordering::Acquire) {
        Err(io::ErrorKind::ConnectionAborted.into())
    } else {
        Ok(())
    }
}

pub(super) struct Owner {
    messages: Receiver<io::Result<Request>>,
    busy: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    startup: Instant,
}
impl Owner {
    pub(super) fn listen(saved: bool) -> Self {
        let (tx, messages) = mpsc::sync_channel(1);
        let busy = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let reading = busy.clone();
        let closed = finished.clone();
        thread::spawn(move || {
            let stream = (|| -> io::Result<()> {
                let mut input = io::stdin().lock();
                let mut bytes = Vec::new();
                let mut last = 0;
                loop {
                    bytes.clear();
                    let n = (&mut input).take(65537).read_until(b'\n', &mut bytes)?;
                    if n == 0 {
                        return Ok(());
                    }
                    if n > 65536
                        || bytes.last() != Some(&b'\n')
                        || reading.swap(true, Ordering::AcqRel)
                    {
                        return Err(invalid());
                    }
                    let req: Request = serde_json::from_slice(&bytes)?;
                    if req.id <= last || req.id > 9_007_199_254_740_991 {
                        return Err(invalid());
                    }
                    last = req.id;
                    if tx.send(Ok(req)).is_err() {
                        return Ok(());
                    }
                }
            })();
            REVOKED.store(true, Ordering::Release);
            if let Err(error) = stream {
                let _ = tx.try_send(Err(error));
            }
            drop(tx);
            // Even an unresponsive native display tool must lose authority when its host leaves.
            thread::sleep(Duration::from_secs(if saved { 4 } else { 2 }));
            if !closed.load(Ordering::Acquire) {
                std::process::exit(1);
            }
        });
        Self {
            messages,
            busy,
            finished,
            startup: Instant::now() + Duration::from_secs(60),
        }
    }
    pub(super) fn receive(&self, ready: bool) -> io::Result<Option<Request>> {
        if ready {
            self.messages.recv().ok().transpose()
        } else {
            match self
                .messages
                .recv_timeout(self.startup.saturating_duration_since(Instant::now()))
            {
                Ok(item) => item.map(Some),
                Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    Err(io::ErrorKind::TimedOut.into())
                }
            }
        }
    }
    pub(super) fn replied(&self) {
        self.busy.store(false, Ordering::Release);
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::Release);
    }
}
