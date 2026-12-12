//! Each viewer is a fixed, unprivileged stream process inside the selected browser container.
use super::{ContainerKind, Duplex, Engine, OwnedContainer, invalid};
use hyper::{Method, StatusCode};
use serde_json::json;
use std::{io, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};

pub enum Mode {
    View,
    Input,
    Control,
}
pub struct Display {
    engine: Engine,
    container: String,
    exec: String,
}
impl OwnedContainer<'_> {
    pub async fn display(&self, container: &str, mode: Mode) -> io::Result<Display> {
        if !matches!(self.kind, ContainerKind::Browser)
            || self.inspect(Some(container)).await?.is_none()
        {
            return Err(invalid());
        }
        let mode = match mode {
            Mode::View => "view",
            Mode::Input => "input",
            Mode::Control => "control",
        };
        let (status, value) = self.engine.json(Method::POST, &format!("/containers/{container}/exec"), Some(json!({
            "User":"1000:1000","AttachStdin":true,"AttachStdout":true,"AttachStderr":false,
            "Tty":false,"Cmd":["/usr/local/bin/mira-browser","stream",mode]
        }))).await?;
        let exec = value["Id"]
            .as_str()
            .filter(|s| crate::valid_hash(s))
            .ok_or_else(invalid)?;
        if status != StatusCode::CREATED {
            return Err(invalid());
        }
        Ok(Display {
            engine: self.engine.clone(),
            container: container.into(),
            exec: exec.into(),
        })
    }
}
impl Display {
    async fn running(&self) -> io::Result<Option<bool>> {
        let (status, value) = self
            .engine
            .json(Method::GET, &format!("/exec/{}/json", self.exec), None)
            .await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status != StatusCode::OK
            || value["ID"] != self.exec
            || value["ContainerID"] != self.container
        {
            return Err(invalid());
        }
        Ok(Some(value["Running"].as_bool().ok_or_else(invalid)?))
    }
    pub async fn start(&self) -> io::Result<Duplex> {
        if self.running().await? != Some(false) {
            return Err(invalid());
        }
        self.engine
            .attached(
                &format!("/exec/{}/start", self.exec),
                Some(json!({"Detach":false,"Tty":false})),
            )
            .await
    }
    /// The caller first supplies stdin EOF and drains output, also after a viewer disconnects.
    pub async fn stopped(&self) -> io::Result<()> {
        timeout(Duration::from_secs(10), async {
            while self.running().await? == Some(true) {
                sleep(Duration::from_millis(100)).await;
            }
            Ok(())
        })
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
    }
}

/// Strip Docker's eight-byte stdout headers while forwarding arbitrarily split stream bytes with backpressure.
pub async fn output(
    source: &mut (impl AsyncRead + Unpin),
    target: &mut (impl AsyncWrite + Unpin),
) -> io::Result<()> {
    let mut header = [0; 8];
    let mut bytes = [0; 16384];
    loop {
        if source.read(&mut header[..1]).await? == 0 {
            return Ok(());
        }
        source.read_exact(&mut header[1..]).await?;
        if header[..4] != [1, 0, 0, 0] {
            return Err(invalid());
        }
        let mut remaining =
            u32::from_be_bytes(header[4..].try_into().expect("frame length")) as usize;
        if remaining > 4 << 20 {
            return Err(invalid());
        }
        while remaining > 0 {
            let size = remaining.min(bytes.len());
            source.read_exact(&mut bytes[..size]).await?;
            target.write_all(&bytes[..size]).await?;
            remaining -= size;
        }
    }
}
