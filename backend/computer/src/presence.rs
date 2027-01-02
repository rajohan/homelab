//! One server connection owns one generation of Windows device work.
use crate::{
    Result,
    client::{self, Failure},
    pairing, presence_status,
};
use reqwest_mcp::{Client, Url};
use serde::Deserialize;
use serde_json::json;
use std::{
    future::pending,
    io::{self, IsTerminal, Read},
    time::Duration,
};
use tokio::{
    process::Child,
    time::{Instant, sleep, timeout_at},
};
use uuid::Uuid;

pub(crate) const RESTART_SUPERVISED: &str =
    "The local device worker stopped. End its process tree before reconnecting.";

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
    let mut delay = Duration::from_secs(15);
    let mut deadline = Instant::now() + Duration::from_secs(45);
    for sequence in 1..=i32::MAX {
        sleep(delay).await;
        let started = Instant::now();
        // An immediately ready HTTP failure can win a timeout even after
        // the lease has expired. Retire this generation before another try.
        if started >= deadline {
            return Err(Failure::Unavailable);
        }
        let receipt = timeout_at(
            deadline,
            client::post::<Lease>(
                http,
                url.clone(),
                token,
                &json!({"connectionId":id,"sequence":sequence}),
                false,
            ),
        )
        .await
        .map_err(|_| Failure::Unavailable)?;
        let receipt = match receipt {
            Ok(receipt) => receipt,
            Err(Failure::Unavailable) => {
                // Advance the sequence even if only the acknowledgement was lost.
                delay = Duration::from_secs(1);
                continue;
            }
            Err(failure) => return Err(failure),
        };
        if Instant::now() >= deadline {
            return Err(Failure::Unavailable);
        }
        if receipt.control_allowed || receipt.lease_seconds != 45 {
            return Err(Failure::InvalidReceipt);
        }
        deadline = started + Duration::from_secs(u64::from(receipt.lease_seconds));
        delay = Duration::from_secs(15);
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
        use std::process::Stdio;
        use tokio::{io::AsyncWriteExt, process::Command};
        let error = "Could not start the installed device worker.";
        let exe = crate::installation::package_file("mira-device-work.exe")?;
        let dir = exe.parent().ok_or(error)?;
        let mut child = Command::new(&exe)
            .arg("device-work")
            .arg(origin.origin().ascii_serialization())
            .env_clear()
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
            if child.wait().await.ok().and_then(|s| s.code())
                == Some(i32::from(presence_status::TEMPORARY_FAILURE))
            {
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
        if matches!(result,Ok(Ok(status)) if status.success() || status.code()==Some(i32::from(presence_status::TEMPORARY_FAILURE)))
        {
            return Ok(());
        }
        if matches!(result, Ok(Ok(status)) if status.code() == Some(1)) {
            return Err("Local device work was rejected. Check the computer pairing.");
        }
        let _ = child.kill().await;
        Err(RESTART_SUPERVISED)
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

// Optional editor work is independent of heartbeat and device supervision. Never
// start a second process or let a failed profile read stop this connection.
async fn editor_sync(
    http: &Client,
    origin: &Url,
    token: &str,
    computer: Uuid,
    generation: Uuid,
    supervised: bool,
) -> std::convert::Infallible {
    #[cfg(windows)]
    if supervised
        && origin.origin().ascii_serialization() == "https://computer.home.rajohan.no"
    {
        crate::editor_sync::run(http, origin, token, computer, generation).await;
    }
    #[cfg(not(windows))]
    let _ = (http, origin, token, computer, generation, supervised);
    pending().await
}

pub(crate) async fn run(origin: &Url, supervised: bool) -> Result<()> {
    if supervised && io::stdin().is_terminal() {
        return Err("Start the connection from Homelab.");
    }
    let (id, token) = match pairing::credential(origin).await {
        Err("Pair this computer in Settings.") => {
            println!("{}", presence_status::UNPAIRED);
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
                println!("{}", presence_status::CONNECTED);
                let result = tokio::select! {biased;
                    _=&mut stopped=>None,
                    error=work.unexpectedly_finished()=>Some(Err(error)),
                    value=heartbeat(&http,origin,&token,generation)=>Some(value),
                    never=editor_sync(&http,origin,&token,id,generation,supervised)=> match never {},
                };
                work.retire().await?;
                let Some(result) = result else { break };
                // An expired generation can no longer run work. A fresh connect
                // checks pairing again and rejects a revoked device.
                matches!(result, Err(Failure::Unavailable | Failure::Rejected))
                    .then_some(Duration::from_secs(1))
            }
            Err(error) => {
                (error == Failure::Unavailable).then_some(Duration::from_secs(30))
            }
        };
        let Some(retry) = retry else {
            return Err(
                "The computer connection was rejected. Check the server and pairing in Settings.",
            );
        };
        println!("{}", presence_status::RECONNECTING);
        tokio::select! {biased;_=&mut stopped=>break,_=sleep(retry)=>{}}
    }
    println!("Computer connection stopped.");
    Ok(())
}
