//! One server connection owns one generation of Windows device work.
use crate::{
    Result,
    client::{self, Failure},
    pairing,
};
use reqwest_mcp::{Client, Url};
use serde::Deserialize;
use serde_json::json;
use std::{
    future::pending,
    io::{self, IsTerminal, Read},
    time::Duration,
};
use tokio::{process::Child, time::sleep};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Connection {
    connection_id: Uuid,
    heartbeat_seconds: u32,
    lease_seconds: u32,
    control_allowed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lease {
    lease_seconds: u32,
    control_allowed: bool,
}

async fn connect(
    http: &Client,
    origin: &Url,
    token: &str,
) -> std::result::Result<Uuid, Failure> {
    let url = origin
        .join("/api/mira/computers/connect")
        .map_err(|_| Failure::InvalidReceipt)?;
    let receipt: Connection = client::post(
        http,
        url,
        token,
        &json!({"version":env!("CARGO_PKG_VERSION")}),
        false,
    )
    .await?;
    if receipt.control_allowed
        || receipt.heartbeat_seconds != 15
        || receipt.lease_seconds != 45
    {
        return Err(Failure::InvalidReceipt);
    }
    Ok(receipt.connection_id)
}
async fn heartbeat(
    http: &Client,
    origin: &Url,
    token: &str,
    id: Uuid,
) -> std::result::Result<(), Failure> {
    let url = origin
        .join("/api/mira/computers/heartbeat")
        .map_err(|_| Failure::InvalidReceipt)?;
    for sequence in 1..=i32::MAX {
        sleep(Duration::from_secs(15)).await;
        let receipt: Lease = client::post(
            http,
            url.clone(),
            token,
            &json!({"connectionId":id,"sequence":sequence}),
            false,
        )
        .await?;
        if receipt.control_allowed || receipt.lease_seconds != 45 {
            return Err(Failure::InvalidReceipt);
        }
    }
    Err(Failure::Unavailable)
}

struct DeviceWork {
    child: Option<Child>,
    input: Option<tokio::process::ChildStdin>,
}

impl DeviceWork {
    #[cfg(windows)]
    async fn start(
        origin: &Url,
        id: Uuid,
        desktop: bool,
        credential: &str,
    ) -> Result<Self> {
        use std::{os::windows::fs::MetadataExt, process::Stdio};
        use tokio::{io::AsyncWriteExt, process::Command};
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        let error = "Could not start the installed device worker.";
        let dir = std::env::current_exe()
            .map_err(|_| error)?
            .parent()
            .ok_or(error)?
            .to_path_buf();
        let exe = dir.join("mira-device-work.exe");
        let meta = std::fs::symlink_metadata(&exe).map_err(|_| error)?;
        if !meta.file_type().is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(error);
        }
        let mut child = Command::new(exe)
            .arg("device-work")
            .arg(origin.origin().ascii_serialization())
            .env_clear()
            // The device worker connects to the same HTTPS receiver as the native client.
            .env("NODE_USE_SYSTEM_CA", "1")
            .envs(
                [
                    "PATH",
                    "USERPROFILE",
                    "HOME",
                    "LOCALAPPDATA",
                    "APPDATA",
                    "ProgramData",
                    "SystemDrive",
                    "SystemRoot",
                    "WINDIR",
                    "TEMP",
                    "TMP",
                    "TMPDIR",
                    "LANG",
                ]
                .into_iter()
                .filter_map(|key| std::env::var_os(key).map(|value| (key, value))),
            )
            .current_dir(dir)
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| error)?;
        // A private parent pipe binds all local SDK work to this one generation. Closing it retires the grant.
        let mut first = serde_json::to_vec(
            &json!({"connectionId":id,"desktop":desktop,"credential":credential}),
        )
        .map_err(|_| error)?;
        first.push(b'\n');
        let mut input = child.stdin.take().ok_or(error)?;
        input.write_all(&first).await.map_err(|_| error)?;
        Ok(Self {
            child: Some(child),
            input: Some(input),
        })
    }
    #[cfg(not(windows))]
    async fn start(_: &Url, _: Uuid, _: bool, _: &str) -> Result<Self> {
        Ok(Self {
            child: None,
            input: None,
        })
    }

    async fn unexpectedly_finished(&mut self) -> Failure {
        if let Some(child) = &mut self.child {
            if child.wait().await.ok().and_then(|s| s.code()) == Some(75) {
                Failure::Unavailable
            } else {
                Failure::InvalidReceipt
            }
        } else {
            pending::<Failure>().await
        }
    }
    async fn retire(mut self) -> Result<()> {
        let Some(mut child) = self.child.take() else {
            return Ok(());
        };
        drop(self.input.take());
        let result = tokio::time::timeout(Duration::from_secs(7), child.wait()).await;
        if matches!(result,Ok(Ok(status)) if status.success() || status.code()==Some(75))
        {
            return Ok(());
        }
        let _ = child.kill().await;
        Err("Local device cleanup was not confirmed. Reconnect the computer.")
    }
}
async fn stopping(supervised: bool) {
    let parent = async {
        if !supervised {
            pending::<()>().await;
        }
        let (send, receive) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = std::io::stdin().read(&mut [0]);
            let _ = send.send(());
        });
        let _ = receive.await;
    };
    let terminate = async {
        #[cfg(unix)]
        if let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            term.recv().await;
            return;
        }
        pending::<()>().await;
    };
    tokio::select! { _=parent=>{}, _=terminate=>{}, _=tokio::signal::ctrl_c()=>{} }
}

pub(crate) async fn run(origin: &Url, supervised: bool) -> Result<()> {
    if supervised && io::stdin().is_terminal() {
        return Err("Start the connection from Homelab.");
    }
    let (id, token) = match pairing::credential(origin).await {
        Err("Pair this computer in Settings.") => {
            println!("Pairing required.");
            return Err("Pair this computer in Settings.");
        }
        result => result?,
    };
    if supervised {
        println!("Paired: {id}");
    }
    let http = client::http()?;
    let stopped = stopping(supervised);
    tokio::pin!(stopped);
    loop {
        let reply = tokio::select! {biased;_= &mut stopped=>break, result=connect(&http,origin,&token)=>result};
        let retry = match reply {
            Ok(generation) => {
                let mut work =
                    DeviceWork::start(origin, generation, supervised, &token).await?;
                println!("Connected. Press Ctrl+C to stop.");
                let result = tokio::select! {biased;
                    _=&mut stopped=>None,
                    error=work.unexpectedly_finished()=>Some(Err(error)),
                    value=heartbeat(&http,origin,&token,generation)=>Some(value),
                };
                work.retire().await?;
                let Some(result) = result else { break };
                result == Err(Failure::Unavailable)
            }
            Err(error) => error == Failure::Unavailable,
        };
        if !retry {
            return Err(
                "The computer connection was rejected. Check the server and pairing in Settings.",
            );
        }
        println!("Connection interrupted. Retrying in 30 seconds.");
        tokio::select! {biased;_=&mut stopped=>break,_=sleep(Duration::from_secs(30))=>{}}
    }
    println!("Computer connection stopped.");
    Ok(())
}
