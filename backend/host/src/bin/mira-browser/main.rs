//! Process entrypoint inside the disposable Linux browser guest.
#[cfg(unix)]
mod chromium;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod gestures;
#[cfg(unix)]
mod input;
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
            tracing::error!(error = %error, "Browser worker stopped with an error");
            std::process::ExitCode::FAILURE
        }
    }
    #[cfg(not(unix))]
    {
        eprintln!("The private browser requires Linux.");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(unix)]
fn run() -> std::io::Result<()> {
    use std::io;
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
            if matches!(
                std::env::var("MIRA_BROWSER_NETWORK").as_deref(),
                Ok("public" | "connected" | "internet")
            ) {
                std::fs::copy(
                    "/opt/mira-browser/proxy-policy.json",
                    "/etc/chromium/policies/managed/mira.json",
                )?;
            }
            worker::run()
        }
        [op, scope, flags @ ..] if op == "chromium" => chromium::start(scope, flags),
        [op, action] if op == "profile" => profile::run(action),
        [op, mode] if op == "stream" => stream::relay(mode),
        _ => Err(io::Error::other("unknown browser operation")),
    }
}
