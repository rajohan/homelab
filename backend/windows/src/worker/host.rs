use super::{
    Job, display,
    protocol::{Result, piped},
};
use std::{
    io::{self, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
fn pump(
    mut reader: impl Read + Send + 'static,
    mut writer: impl Write + Send + 'static,
    limit: usize,
    closed: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        // A visual reply can span megabytes. Read larger chunks without
        // changing the per-frame limit or waiting for the buffer to fill.
        let mut buffer = vec![0; limit.min(64 * 1024)];
        let mut frame = 0;
        while let Ok(n) = reader.read(&mut buffer) {
            if n == 0 || closed.load(Ordering::Acquire) {
                break;
            }
            if buffer[..n].iter().any(|b| {
                frame += 1;
                let large = frame > limit;
                if *b == b'\n' {
                    frame = 0
                }
                large
            }) {
                break;
            }
            if writer
                .write_all(&buffer[..n])
                .and_then(|()| writer.flush())
                .is_err()
            {
                break;
            }
        }
        // Let the window driver see EOF before the host starts its bounded
        // shutdown. It releases any held keys as soon as its input closes.
        drop(writer);
        closed.store(true, Ordering::Release);
    });
}
pub fn run() -> Result<i32> {
    if !cfg!(target_arch = "x86_64") || !piped() {
        return Ok(1);
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (name, arguments) = match args.as_slice() {
        [] => ("mira-computer-worker.exe", Vec::new()),
        [v] if v == "--displays" => (
            "mira-computer-worker-host.exe",
            vec!["--display-driver".to_owned()],
        ),
        [v] if v == "--window" => (
            "mira-computer-worker-host.exe",
            vec!["--window-driver".to_owned()],
        ),
        [v] if v == "--display-driver" => return display::run(false),
        [v] if v == "--window-driver" => return display::run(true),
        _ => return Ok(1),
    };
    let exe = crate::installation::package_file(name)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(301));
        std::process::exit(2)
    });
    let mut job = Job::spawn(&exe, &arguments, true)?;
    let closed = Arc::new(AtomicBool::new(false));
    pump(
        io::stdin(),
        job.input.take().ok_or("Missing worker input")?,
        32768,
        closed.clone(),
    );
    pump(
        job.output.take().ok_or("Missing worker output")?,
        io::stdout(),
        4 * 1024 * 1024,
        closed.clone(),
    );
    pump(
        job.error.take().ok_or("Missing worker error")?,
        io::sink(),
        65536,
        closed.clone(),
    );
    while !closed.load(Ordering::Acquire) && !job.exited()? && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20))
    }
    let mut clean = true;
    if arguments
        .first()
        .is_some_and(|arg| arg == "--window-driver")
    {
        // Capturing or encoding a frame may still be in progress. Leave
        // time for the job kill and confirmation within the RPC close budget.
        let release_by = Instant::now() + Duration::from_secs(1);
        while !job.exited()? && Instant::now() < release_by {
            thread::sleep(Duration::from_millis(5));
        }
        clean = job.exited()? && job.exit_code()? == 0;
    }
    Ok(if job.stop_and_confirm().unwrap_or(false) && clean {
        0
    } else {
        2
    })
}
