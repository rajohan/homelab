//! Process entrypoint inside the disposable Linux browser guest.
#[cfg(unix)]
mod chromium;
#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod display;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod gestures;
#[cfg(unix)]
mod owner;
#[cfg(unix)]
mod page;
#[cfg(unix)]
mod pipe;
#[cfg(unix)]
mod profile;
#[cfg(unix)]
mod stream;
#[cfg(unix)]
mod tabs;
#[cfg(unix)]
mod viewport;
#[cfg(unix)]
mod worker;

fn main() -> std::process::ExitCode {
    #[cfg(unix)]
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            // Started only on failure: most operations answer on standard output and end.
            homelab_logging::init("mira-browser", env!("CARGO_CRATE_NAME"));
            tracing::error!(error = %error, "Browser display stopped with an error");
            std::process::ExitCode::FAILURE
        }
    }
    #[cfg(not(unix))]
    {
        eprintln!("The private browser display requires Linux.");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(unix)]
fn run() -> std::io::Result<()> {
    use std::{io, os::unix::process::CommandExt, process::Command};
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            let limit = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            // Chromium and its children can hold private page content in memory.
            if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Err(Command::new("/usr/bin/xvfb-run")
                .args([
                    "--server-num=99",
                    "--auth-file=/tmp/mira-browser.xauth",
                    "--server-args=-screen 0 2560x2160x24 -noreset -nolisten tcp",
                    "/usr/local/bin/mira-browser",
                    "start",
                ])
                .exec())
        }
        [op] if op == "start" => display::start(),
        [op] if op == "worker" => worker::run(),
        [op, scope, flags @ ..] if op == "chromium" => chromium::start(scope, flags),
        [op, action] if op == "profile" => profile::run(action),
        [op, w, h] if op == "resize" => display::resize(w, h),
        [op] if op == "frame" => stream::frame(),
        [op, format] if op == "capture" => stream::capture(format),
        [op] if op == "release-drag" => desktop::release_drag(),
        [op] if op == "input" || op == "clipboard" => desktop::serve(op),
        [op, mode] if op == "vnc" => stream::relay(mode),
        _ => Err(io::Error::other("unknown browser operation")),
    }
}
