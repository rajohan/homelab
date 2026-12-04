//! Runs inside the disposable, unprivileged coding container.
#[cfg(unix)]
mod workspace;
fn main() -> std::process::ExitCode {
    #[cfg(unix)]
    match workspace::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Workspace: {error}");
            std::process::ExitCode::FAILURE
        }
    }
    #[cfg(not(unix))]
    {
        eprintln!("Workspace requires Linux.");
        std::process::ExitCode::FAILURE
    }
}
