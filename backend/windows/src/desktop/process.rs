//! Companion processes never share handles or output streams with the dashboard.
use super::{
    protocol::COMPUTER,
    update::{self, OfferResult},
};
use crate::{installation, worker::Job};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Write},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[path = "../../../computer/src/presence_status.rs"]
mod presence_status;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Operation {
    Run,
    Pair(bool),
    Forget,
    Discover(bool),
    Download(bool),
}
impl Operation {
    fn command(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Pair(_) => "pair",
            Self::Forget => "forget",
            Self::Discover(_) => "check-update",
            Self::Download(_) => "download-update",
        }
    }
}
pub(super) enum Output {
    Presence,
    RestartPresence,
    Release(OfferResult),
}
pub(super) enum Notice {
    Connected,
    Reconnecting,
    Paired(Uuid),
    Unpaired,
    Downloading(String, u8),
    Finished { clean: bool, result: Option<Output> },
}
pub(super) fn start(
    op: Operation,
    ticket: Option<String>,
    notify: impl Fn(Notice) + Clone + Send + 'static,
) -> Sender<()> {
    let (send, stop) = mpsc::channel();
    thread::spawn(move || {
        let mut ticket = ticket;
        let mut delay = Duration::from_secs(1);
        let result = loop {
            if stop.try_recv() != Err(mpsc::TryRecvError::Empty) {
                break Ok((true, None));
            }
            let attempt = run(op, ticket.take(), &stop, notify.clone());
            if !matches!(attempt, Ok((true, Some(Output::RestartPresence)))) {
                break attempt;
            }
            notify(Notice::Reconnecting);
            if stop.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
                break Ok((true, None));
            }
            delay = (delay * 2).min(Duration::from_secs(30));
        };
        let (clean, result) = result.unwrap_or((false, None));
        notify(Notice::Finished { clean, result });
    });
    send
}
fn run(
    op: Operation,
    ticket: Option<String>,
    stop: &Receiver<()>,
    notify: impl Fn(Notice) + Clone + Send + 'static,
) -> io::Result<(bool, Option<Output>)> {
    let exe =
        installation::package_file("mira-computer.exe").map_err(io::Error::other)?;
    let mut args = vec![op.command().into(), COMPUTER.into()];
    if matches!(
        op,
        Operation::Run | Operation::Download(_) | Operation::Discover(_)
    ) {
        args.push("--supervised".into());
    }
    if matches!(op, Operation::Discover(true) | Operation::Download(true)) {
        args.push("--include-prereleases".into());
    }
    let mut job = match Job::spawn(&exe, &args, true) {
        Ok(job) => job,
        Err(_) => return Ok((true, None)),
    };
    let stdout = job
        .output
        .take()
        .ok_or_else(|| io::Error::other("Missing output pipe"))?;
    let mut stderr = job
        .error
        .take()
        .ok_or_else(|| io::Error::other("Missing error pipe"))?;
    let started = Instant::now();
    let (out_tx, out_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();
    thread::spawn(move || {
        let result = read_output(op, stdout, notify);
        let _ = out_tx.send(result);
    });
    thread::spawn(move || {
        let _ = err_tx.send(io::copy(&mut stderr, &mut io::sink()));
    });
    let sent = if let Some(t) = ticket {
        job.input
            .as_mut()
            .is_some_and(|w| writeln!(w, "{t}").and_then(|()| w.flush()).is_ok())
    } else {
        true
    };
    let timeout = match op {
        Operation::Discover(_) => Some(Duration::from_secs(30)),
        Operation::Download(_) => Some(Duration::from_secs(300)),
        _ => None,
    };
    let mut result = None;
    let mut interrupted = !sent;
    while !interrupted {
        match out_rx.try_recv() {
            Ok(out) => {
                result = Some(out);
                break;
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
            Err(mpsc::TryRecvError::Empty) => (),
        }
        // The local reader may still be flushing and verifying the installer
        // after the downloader exits. Its operation deadline and cancellation
        // remain in effect until the verified artifact is ready.
        if job.exited()?
            && (!matches!(op, Operation::Download(_)) || job.exit_code()? != 0)
        {
            break;
        }
        if timeout.is_some_and(|dur| started.elapsed() >= dur) {
            interrupted = true;
            break;
        }
        interrupted = !matches!(
            stop.recv_timeout(Duration::from_millis(35)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }
    job.input.take();
    let grace = Instant::now() + Duration::from_secs(3);
    while !job.exited()? && Instant::now() < grace {
        thread::sleep(Duration::from_millis(25));
    }
    let exit_code = job.exited()?.then(|| job.exit_code()).transpose()?;
    let success = exit_code == Some(0) && !interrupted;
    let clean = job.stop_and_confirm()?;
    let interval = Duration::from_millis(1500);
    let result = result.or_else(|| out_rx.recv_timeout(interval).ok());
    let err = err_rx.recv_timeout(interval);
    // An explicit temporary exit or a Windows crash is recoverable only once
    // *all* children have stopped. A new connection verifies pairing anew.
    if clean
        && !interrupted
        && op == Operation::Run
        && exit_code.is_some_and(|code| {
            code == u32::from(presence_status::TEMPORARY_FAILURE) || code >= 0xc000_0000
        })
    {
        return Ok((true, Some(Output::RestartPresence)));
    }
    let ok = clean && success && err.is_ok_and(|read| read.is_ok());
    Ok((
        clean,
        if ok {
            result.and_then(Result::ok)
        } else {
            None
        },
    ))
}
fn read_output(
    op: Operation,
    stdout: File,
    notify: impl Fn(Notice),
) -> io::Result<Output> {
    let mut stream = BufReader::new(stdout);
    if let Operation::Discover(previews) | Operation::Download(previews) = op {
        let base = installation::data_directory().map_err(io::Error::other)?;
        return update::offer(
            stream,
            matches!(op, Operation::Download(_)),
            previews,
            &base,
            |version, percent| notify(Notice::Downloading(version.to_owned(), percent)),
        )
        .map(Output::Release);
    }
    use io::Read;
    loop {
        let mut bytes = Vec::new();
        let n = (&mut stream).take(1026).read_until(b'\n', &mut bytes)?;
        if n == 0 {
            return Ok(Output::Presence);
        }
        if n > 1025 || bytes.last() != Some(&b'\n') {
            return Err(io::Error::other("Invalid companion status"));
        }
        let line = std::str::from_utf8(&bytes)
            .map_err(io::Error::other)?
            .trim_end_matches(['\r', '\n']);
        match line {
            presence_status::CONNECTED => notify(Notice::Connected),
            presence_status::RECONNECTING => notify(Notice::Reconnecting),
            presence_status::UNPAIRED => notify(Notice::Unpaired),
            _ => {
                if let Some(uuid) = line.strip_prefix("Paired: ").and_then(|s| {
                    Uuid::parse_str(s).ok().filter(|id| id.to_string() == s)
                }) {
                    notify(Notice::Paired(uuid));
                }
            }
        }
    }
}
