mod client;
#[cfg(windows)]
mod device;
#[cfg(windows)]
mod driver;
#[cfg(windows)]
#[path = "../../versions/src/editor.rs"]
pub mod editor;
#[cfg(windows)]
mod editor_sync;
#[cfg(windows)]
mod installation;
mod pairing;
mod presence;
mod presence_status;
#[path = "../../versions/src/product.rs"]
pub mod product;
#[cfg(windows)]
#[path = "../../browser/src/wire/ssh.rs"]
pub mod ssh;
mod update;

use std::io::{IsTerminal, Read};
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, &'static str>;

async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let installed = env!("CARGO_PKG_VERSION");
    if args.as_slice() == ["--version"] {
        println!("{installed}");
        return Ok(());
    }
    if args.is_empty() || args.as_slice() == ["--help"] {
        println!("Usage: mira-computer <pair|run|forget> https://dashboard.example.com");
        return Ok(());
    }
    let [action, server, options @ ..] = args.as_slice() else {
        return Err("Use --help for supported companion commands.");
    };
    let (supervised, include_prereleases) = match options {
        [] => (false, false),
        [flag] if flag == "--supervised" => (true, false),
        [flag, previews]
            if flag == "--supervised"
                && previews == "--include-prereleases"
                && matches!(action.as_str(), "check-update" | "download-update") =>
        {
            (true, true)
        }
        _ => return Err("Use --help for supported companion commands."),
    };
    let origin = client::origin(server)?;
    let supported = match action.as_str() {
        "pair" | "forget" => !supervised,
        "run" => !supervised || !std::io::stdin().is_terminal(),
        "check-update" | "download-update" | "ssh-hosts" => {
            cfg!(windows)
                && supervised
                && !std::io::stdin().is_terminal()
                && !std::io::stdout().is_terminal()
        }
        _ => false,
    };
    if !supported {
        return Err("Use a supported Homelab companion command.");
    }
    if action == "ssh-hosts"
        && origin.origin().ascii_serialization() != "https://computer.home.rajohan.no"
    {
        return Err("Unknown setup server.");
    }
    #[cfg(windows)]
    let _lease = installation::open()?;
    let download = match action.as_str() {
        "pair" => return pairing::enroll(&origin).await,
        "forget" => return pairing::forget(&origin).await,
        "run" => return presence::run(&origin, supervised).await,
        "download-update" => true,
        _ => false,
    };
    let (_, token) = pairing::credential(&origin).await?;
    let client = client::http()?;
    #[cfg(windows)]
    if action == "ssh-hosts" {
        let invalid = "Invalid SSH setup request.";
        let mut bytes = Vec::new();
        std::io::stdin()
            .take(257)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid)?;
        let input: ssh::Request = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
        if bytes.len() > 256
            || input
                .public_key
                .as_deref()
                .is_some_and(|k| !ssh::ed25519(k))
        {
            return Err(invalid);
        }
        let url = origin
            .join("/api/mira/computers/ssh-hosts")
            .map_err(|_| "Unknown setup server.")?;
        let reply: serde_json::Value = client::post(
            &client,
            url,
            &token,
            &serde_json::to_value(input).map_err(|_| invalid)?,
            false,
        )
        .await
        .map_err(|_| "SSH host keys unavailable.")?;
        println!("{reply}");
        return Ok(());
    }
    let (stop, closed) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0u8]);
        let _ = stop.send(());
    });
    let mut out = tokio::io::stdout();
    tokio::select! {
        biased;
        _ = closed => Err("The desktop session ended."),
        result = update::run(&client, origin, &token, installed, download, include_prereleases, &mut out) => result,
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    if let Some(binary) = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name()?.to_str().map(str::to_ascii_lowercase))
    {
        let args: Vec<_> = std::env::args().skip(1).collect();
        if binary == "mira-computer-worker.exe" {
            return match driver::main(&args) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("{message}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        if binary == "mira-device-work.exe" {
            return match args.as_slice() {
                [command, origin] if command == "device-work" => {
                    device::main(origin).await
                }
                _ => std::process::ExitCode::FAILURE,
            };
        }
    }
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            if message == presence::RESTART_SUPERVISED {
                std::process::ExitCode::from(presence_status::TEMPORARY_FAILURE)
            } else {
                std::process::ExitCode::FAILURE
            }
        }
    }
}
