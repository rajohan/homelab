//! Record Home Assistant's own restart condition from inside its Core container.
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process::{self, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

fn publish(required: bool) -> io::Result<()> {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let boot = boot.trim();
    if boot.len() != 36 || !boot.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()) {
        return Err(io::Error::other("Invalid kernel boot identifier"));
    }
    // Field 2 (comm) may contain spaces and closing parentheses. Field 22 is the start tick.
    let stat = fs::read_to_string("/proc/1/stat")?;
    let start: u64 = stat
        .rsplit_once(')')
        .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other("Invalid Core process start time"))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let directory = Path::new("/run");
    let temporary = directory.join(format!(
        ".homelab-core-restart-{}-{}",
        process::id(),
        now.as_nanos()
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    let result = writeln!(
        file,
        r#"{{"required":{required},"observedAt":{},"instance":"{boot}:{start}"}}"#,
        now.as_secs_f64()
    )
    .and_then(|()| fs::rename(&temporary, directory.join("homelab-core-restart.json")));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let required = match (args.next().as_deref(), args.next()) {
        (Some("required"), None) => true,
        (Some("clear"), None) => false,
        _ => {
            eprintln!("Use required or clear.");
            return ExitCode::FAILURE;
        }
    };
    match publish(required) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Could not record the Core restart condition: {e}");
            ExitCode::FAILURE
        }
    }
}
