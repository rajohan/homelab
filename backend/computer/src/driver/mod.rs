//! Private, single-target driver worker. Only the paired consent supervisor launches it.
mod abi;
mod session;
use crate::{Result, installation::package_file};
use abi::Driver;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub(crate) fn version() -> Result<String> {
    serde_json::from_str::<Value>(include_str!("../../../../package.json"))
        .ok()
        .and_then(|v| {
            v["dependencies"]["@trycua/cua-driver"]
                .as_str()
                .map(str::to_owned)
        })
        .ok_or("Missing computer driver version.")
}
struct BoundedDriver {
    native: Driver,
    _files: TempDir,
}
impl BoundedDriver {
    fn open(manifest: &Value, ttl: u64) -> Result<Self> {
        let files =
            tempfile::tempdir().map_err(|_| "Cannot create private driver session.")?;
        let path = files.path().join("capabilities.json");
        std::fs::write(
            &path,
            serde_json::to_vec(manifest).map_err(|_| "Invalid capability manifest.")?,
        )
        .map_err(|_| "Cannot create driver capability manifest.")?;
        let native = Driver::create(
            &package_file("cua_driver_sdk.dll")?,
            &json!({
                "authorization":{
                    "allowed_modes":["bounded"], "compatibility_mode":"bounded",
                    "compatibility_capability_manifest_path":path,"unrestricted_acknowledged":false,
                    "max_session_ttl_seconds":ttl,"max_idle_ttl_seconds":60
                }
            }),
        )?;
        let mut driver = Self {
            native,
            _files: files,
        };
        let metadata = driver.native.metadata();
        let expected = version()?;
        if !metadata
            .is_ok_and(|v| v["driver_version"] == expected && v["embedded"] == true)
        {
            driver.native.shutdown()?;
            return Err("Unexpected packaged computer driver.");
        }
        Ok(driver)
    }
}
fn check() -> Result<()> {
    let manifest = json!({"version":3,"expires_after":"1m","idle_timeout":"1m","allow":{"tools":["get_session"]},"resources":{"apps":[],"desktop":{"display":false}}});
    let mut driver = BoundedDriver::open(&manifest, 60)?;
    let session = driver.native.invoke(
        "get_session",
        &json!({}),
        &Arc::new(AtomicBool::new(false)),
    );
    driver.native.shutdown()?;
    let session = session?;
    // Qualification must not start a desktop session or observe any windows.
    if session["isError"] != true
        || session["structuredContent"]["code"] != "session_not_started"
    {
        return Err("The packaged driver did not confirm an unopened session.");
    }
    println!(
        "{}",
        json!({"driverVersion":version()?,"embedded":true,"abi":1})
    );
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: u64,
    method: String,
    params: Value,
}
fn read_requests(
    send: mpsc::SyncSender<Request>,
    stopped: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
) {
    let mut input = io::BufReader::new(io::stdin().lock());
    loop {
        let mut line = Vec::new();
        if (&mut input)
            .take(32 * 1024 + 1)
            .read_until(b'\n', &mut line)
            .is_err()
            || line.len() > 32 * 1024
            || !line.ends_with(b"\n")
            || !input.buffer().is_empty()
        {
            break;
        }
        let Ok(message) = serde_json::from_slice(&line) else {
            break;
        };
        if busy.swap(true, Ordering::AcqRel) || send.try_send(message).is_err() {
            break;
        }
    }
    stopped.store(true, Ordering::Release);
}
fn serve() -> Result<()> {
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err("This worker requires its private parent pipes.");
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let stopped = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicBool::new(false));
    let (s, b) = (stopped.clone(), busy.clone());
    std::thread::spawn(move || read_requests(tx, s, b));
    let mut session: Option<session::Session> = None;
    let expires = Instant::now() + Duration::from_secs(300);
    let mut last = 0;
    let result = (|| {
        while !stopped.load(Ordering::Acquire) {
            let remaining = expires
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(60));
            if remaining.is_zero() {
                break;
            }
            let Ok(req) = rx.recv_timeout(remaining) else {
                break;
            };
            if stopped.load(Ordering::Acquire) {
                break;
            }
            if req.id <= last || req.id > 9_007_199_254_740_991 {
                return Err("Invalid private request sequence.");
            }
            last = req.id;
            let output = match session.as_mut() {
                None if req.method == "initialize" => {
                    session = Some(session::Session::open(req.params)?);
                    json!({"version":1,"driver":version()?})
                }
                Some(port) => port.execute(&req.method, req.params, &stopped)?,
                None => return Err("Missing local target."),
            };
            if stopped.load(Ordering::Acquire) {
                break;
            }
            let mut reply = json!({"id":req.id});
            reply["result"] = output;
            let payload =
                serde_json::to_vec(&reply).map_err(|_| "Invalid driver output.")?;
            if payload.len() >= 4 * 1024 * 1024 {
                return Err("Driver response is too large.");
            }
            let mut stdout = io::stdout().lock();
            busy.store(false, Ordering::Release);
            stdout
                .write_all(&payload)
                .and_then(|()| stdout.write_all(b"\n"))
                .and_then(|()| stdout.flush())
                .map_err(|_| "Parent unavailable.")?;
        }
        Ok(())
    })();
    stopped.store(true, Ordering::Release);
    if let Some(mut port) = session {
        port.close()?;
    }
    result
}
pub(crate) fn main(args: &[String]) -> Result<()> {
    match args {
        [] => serve(),
        [flag] if flag == "--check-runtime" => check(),
        _ => Err("Unsupported private driver arguments."),
    }
}
