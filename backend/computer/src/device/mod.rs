//! One private parent pipe owns each device generation and its local grants.
#[path = "../actions.rs"]
mod actions;
mod browser;
mod consent;
mod host;
mod rpc;

use crate::{
    client::{self, Failure},
    pairing,
};
use reqwest_mcp::{Client, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    io::{BufRead, IsTerminal, Read},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};
use tokio::{process::Command, sync::watch};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Failure>;
const BROWSER_MAX: usize = 3 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Generation {
    connection_id: Uuid,
    desktop: bool,
    credential: String,
}

struct Device {
    connection: Uuid,
    id: Uuid,
    desktop: bool,
    directory: PathBuf,
    origin: Url,
    client: Client,
    credential: String,
}
impl Device {
    fn chat_control(&self) -> bool {
        self.desktop
            && self.origin.as_str() == "https://computer.home.rajohan.no/"
            && crate::installation::chat_computer(self.id)
    }
    async fn post<T: DeserializeOwned>(&self, route: &str, body: &Value) -> Result<T> {
        let (request, response) = match route {
            "browser/poll" => (BROWSER_MAX, BROWSER_MAX),
            "browser/navigation" => (16 * 1024, 4096),
            "commands/finish" => (BROWSER_MAX, 4096),
            "commands/claim" => (2048, 48 * 1024),
            "access/pending" | "access/accept" | "access/stop" | "access/permit" => {
                (2048, 4096)
            }
            _ => return Err(Failure::Rejected),
        };
        let url = self
            .origin
            .join(&format!("/api/mira/computers/{route}"))
            .map_err(|_| Failure::Rejected)?;
        let poll_id = (route == "browser/poll").then(Uuid::new_v4);
        let send = || {
            client::post_bounded(
                &self.client,
                url.clone(),
                &self.credential,
                body,
                false,
                (request, response),
                poll_id,
            )
        };
        if poll_id.is_none() {
            return send().await;
        }
        // Retry this exchange within the host's 15-second delivery window.
        // Its dispatch stays bound to this poll even if an acknowledgement was lost.
        use tokio::time::{Duration, sleep, timeout};
        timeout(Duration::from_secs(14), async {
            let mut delay = Duration::from_millis(250);
            loop {
                match send().await {
                    Err(Failure::Unavailable) => sleep(delay).await,
                    result => return result,
                }
                delay = (delay * 2).min(Duration::from_secs(2));
            }
        })
        .await
        .unwrap_or(Err(Failure::Unavailable))
    }
    fn child(&self, name: &str, visible: bool) -> Result<Command> {
        if !matches!(
            name,
            "mira-browser.exe"
                | "mira-computer-consent.exe"
                | "mira-computer-worker-host.exe"
        ) {
            return Err(Failure::Rejected);
        }
        let path =
            crate::installation::package_file(name).map_err(|_| Failure::Rejected)?;
        let mut cmd = Command::new(path);
        cmd.current_dir(&self.directory)
            .env_clear()
            .kill_on_drop(true);
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "ProgramData",
            "SystemDrive",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
        ] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        #[cfg(windows)]
        if !visible {
            cmd.creation_flags(0x08000000);
        }
        #[cfg(not(windows))]
        let _ = visible;
        Ok(cmd)
    }
}
async fn cancelled(stop: &mut watch::Receiver<bool>) {
    if !*stop.borrow() {
        let _ = stop.wait_for(|v| *v).await;
    }
}
pub(super) async fn main(origin: &str) -> ExitCode {
    match run(origin).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(WorkerFailure::Device(Failure::Unavailable)) => {
            ExitCode::from(crate::presence_status::TEMPORARY_FAILURE)
        }
        Err(WorkerFailure::RetireProcessTree) => ExitCode::from(76),
        Err(WorkerFailure::Device(_)) => ExitCode::FAILURE,
    }
}
enum WorkerFailure {
    Device(Failure),
    RetireProcessTree,
}
impl From<Failure> for WorkerFailure {
    fn from(value: Failure) -> Self {
        Self::Device(value)
    }
}
async fn run(origin: &str) -> std::result::Result<(), WorkerFailure> {
    if std::io::stdin().is_terminal() {
        return Err(Failure::Rejected.into());
    }
    let origin = client::origin(origin).map_err(|_| Failure::Rejected)?;
    let exe = std::env::current_exe().map_err(|_| Failure::Rejected)?;
    if !exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("mira-device-work.exe"))
    {
        return Err(Failure::Rejected.into());
    }
    let directory = exe.parent().ok_or(Failure::Rejected)?.to_owned();
    #[cfg(windows)]
    let _lease = crate::installation::open().map_err(|_| Failure::Rejected)?;
    for name in [
        "mira-computer-desktop.exe",
        "mira-computer.exe",
        "mira-device-work.exe",
        "mira-computer-consent.exe",
        "mira-computer-worker-host.exe",
        "mira-computer-worker.exe",
        "mira-window-capture.exe",
    ] {
        crate::installation::package_file(name).map_err(|_| Failure::Rejected)?;
    }
    let (send, header) = tokio::sync::oneshot::channel();
    let (stopped, stop) = watch::channel(false);
    let parent = stopped.clone();
    std::thread::spawn(move || {
        let mut input = std::io::BufReader::new(std::io::stdin().lock());
        let mut bytes = Vec::new();
        let result = (&mut input).take(257).read_until(b'\n', &mut bytes);
        let binding = if matches!(result,Ok(n) if n<=256 && n>0)
            && bytes.last() == Some(&b'\n')
            && input.buffer().is_empty()
        {
            serde_json::from_slice::<Generation>(&bytes).ok()
        } else {
            None
        };
        if send.send(binding).is_ok() {
            let _ = input.read(&mut [0]);
        }
        let _ = parent.send(true);
    });
    let binding = header.await.ok().flatten().ok_or(Failure::Rejected)?;
    let id = pairing::selector(&binding.credential, "mira_device_")
        .ok_or(Failure::Rejected)?;
    let device = Arc::new(Device {
        connection: binding.connection_id,
        id,
        desktop: binding.desktop,
        directory,
        origin,
        client: client::http().map_err(|_| Failure::Unavailable)?,
        credential: binding.credential,
    });
    let consent = consent::run(device.clone(), stop.clone());
    let browser = async {
        if binding.desktop {
            browser::run(device, stop.clone()).await
        } else {
            Ok(())
        }
    };
    tokio::pin!(consent, browser);
    let (consent, browser) = tokio::select! {
        result = &mut consent => {
            stopped.send_replace(true);
            (result, browser.await)
        }
        result = &mut browser => {
            if result.is_err() { stopped.send_replace(true); }
            (consent.await, result)
        }
    };
    if browser.is_err() {
        // The desktop must fence the whole Windows job before starting another generation.
        return Err(WorkerFailure::RetireProcessTree);
    }
    consent.map_err(Into::into)
}
