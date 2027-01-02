use super::{
    Device, Failure, Result,
    actions::{self, ComputerTarget, Input, Operation},
    rpc::{Event, Rpc},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path, time::Duration};
use tempfile::TempDir;
use tokio::{sync::mpsc, time::Instant};
use uuid::Uuid;

pub(super) fn visible(device: &Device) -> Result<Rpc> {
    Rpc::start(
        device.child("mira-computer-consent.exe", true)?,
        64 * 1024,
        Duration::from_secs(2),
        false,
    )
}
pub(super) async fn ready(surface: &Rpc) -> Result<()> {
    if surface.request("check", &json!({})).await? != json!({"ready":true}) {
        return Err(Failure::Rejected);
    }
    Ok(())
}
pub(super) async fn select(
    surface: &Rpc,
    events: &mut mpsc::Receiver<Event>,
    mut request: Value,
    origin: &str,
) -> Result<Option<Value>> {
    let object = request.as_object_mut().ok_or(Failure::InvalidReceipt)?;
    if object.remove("automatic").is_some_and(|v| v == true) {
        let id = object.remove("computerId").ok_or(Failure::InvalidReceipt)?;
        object.insert("chatComputer".into(), id);
    } else {
        object.remove("computerId");
    }
    object.remove("state");
    object.insert("origin".into(), json!(origin.trim_end_matches('/')));
    let scope = request["scope"].as_str().ok_or(Failure::InvalidReceipt)?;
    if surface.request("initialize", &request).await? != json!({"protocol":1}) {
        return Err(Failure::InvalidReceipt);
    }
    let event = events.recv().await.ok_or(Failure::Rejected)?;
    if event.id.is_some() {
        return Err(Failure::Rejected);
    }
    if event.method == "consent/stopped" && event.params == json!({}) {
        return Ok(None);
    }
    if event.method != "consent/selected"
        || event.params.as_object().is_none_or(|p| p.len() != 1)
    {
        return Err(Failure::Rejected);
    }
    let selected = target(
        event.params["target"].clone(),
        scope,
        request["mode"].as_str().ok_or(Failure::InvalidReceipt)?,
    )?;
    ready(surface).await?;
    Ok(Some(selected))
}
fn target(mut t: Value, scope: &str, mode: &str) -> Result<Value> {
    let target = t.as_object().ok_or(Failure::InvalidReceipt)?;
    if target.contains_key("mode")
        || !(t["delivery"] == "foreground"
            || scope == "window" && mode == "control" && t["delivery"] == "background")
        || t["scope"].as_str().unwrap_or("window") != scope
    {
        return Err(Failure::Rejected);
    }
    let allowed: &[&str] = match scope {
        "window" => {
            let numeric = |key: &str| {
                t[key].as_str().is_some_and(|s| {
                    !s.is_empty()
                        && s.len() <= 20
                        && !s.starts_with('0')
                        && s.bytes().all(|b| b.is_ascii_digit())
                })
            };
            if !t["executable"]
                .as_str()
                .is_some_and(|s| s.len() <= 4096 && Path::new(s).is_absolute())
                || !t["pid"]
                    .as_u64()
                    .is_some_and(|v| (1..=i32::MAX as u64).contains(&v))
                || !numeric("windowId")
                || t["windowId"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_none_or(|v| v > 9_007_199_254_740_991)
                || !numeric("startedAt")
            {
                return Err(Failure::Rejected);
            }
            &[
                "scope",
                "executable",
                "pid",
                "windowId",
                "startedAt",
                "delivery",
            ]
        }
        "desktop" if t["displayId"] == "primary" => &["scope", "displayId", "delivery"],
        "displays"
            if t["layout"].as_str().is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            }) =>
        {
            &["scope", "layout", "delivery"]
        }
        _ => return Err(Failure::Rejected),
    };
    if target.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(Failure::Rejected);
    }
    t["mode"] = json!(mode);
    Ok(t)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Element {
    token: String,
    role: String,
    label: String,
    /// Local UI hint only. Never expose global coordinates in the server receipt.
    #[serde(skip_serializing)]
    pointer: Option<[i32; 2]>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frame {
    snapshot: String,
    width: Option<usize>,
    height: Option<usize>,
    content: Option<FrameContent>,
    elements: Option<Vec<Element>>,
    coordinate_input: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameContent {
    content: Vec<Value>,
}
struct Observation {
    id: Uuid,
    time: Instant,
    width: usize,
    height: usize,
    elements: HashMap<String, Option<[i32; 2]>>,
    coordinates: bool,
    from_tree: bool,
}

impl Observation {
    /// Build the local guide's object-only RPC payload. A control's physical
    /// center never travels with the public observation.
    fn feedback(&self, params: &Value) -> Option<Value> {
        let params = if let Some(steps) = params["steps"].as_array() {
            steps.iter().rev().find(|s| s["action"] == "click")?
        } else {
            params
        };
        if let Some(token) = params["elementToken"].as_str() {
            let center = self.elements.get(token).copied().flatten()?;
            return Some(json!({"control":center}));
        }
        let x = params.get("toX").or_else(|| params.get("x"))?;
        let y = params.get("toY").or_else(|| params.get("y"))?;
        Some(json!({"x":x,"y":y,"frameWidth":self.width,"frameHeight":self.height}))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Read {
    Requested { elements_only: bool },
    WindowWatch,
    Compact,
    AfterInput { confirmed: bool },
}

pub(super) struct Reply {
    pub result: Value,
    pub read_at: Option<Instant>,
}

impl Reply {
    pub fn single(result: Value) -> Self {
        Self {
            result,
            read_at: None,
        }
    }

    // Only an actual input reply from the selected worker can request a
    // readback. A stale ID, a guide or a refusal before dispatch cannot.
    fn after_input(result: Value, selection: &Value) -> Self {
        let direct_window = selection["windowId"].is_string()
            && (selection["visualWindow"] == true || selection["editFields"] == true);
        let now = Instant::now();
        let read_at = match result["effect"].as_str() {
            Some("confirmed") => Some(now),
            Some("refused") if direct_window => Some(now),
            Some("unverified") => Some(now + Duration::from_millis(32)),
            Some("partial") if direct_window => Some(now + Duration::from_millis(32)),
            _ => None,
        };
        Self { result, read_at }
    }
}

/// Kept in this grant only. Snapshot IDs and accessibility tokens change on
/// every read, so compare the visible data rather than their wire encoding.
struct Baseline {
    id: Uuid,
    read: Read,
    image: bool,
    digest: [u8; 32],
}

fn digest(frame: &Value) -> [u8; 32] {
    let mut hash = Sha256::new();
    let mut field = |s: &str| {
        hash.update((s.len() as u64).to_le_bytes());
        hash.update(s.as_bytes());
    };
    field(&frame["width"].to_string());
    field(&frame["height"].to_string());
    field(frame["content"][0]["data"].as_str().unwrap_or_default());
    for element in frame["elements"].as_array().into_iter().flatten() {
        field(element["role"].as_str().unwrap_or_default());
        field(element["label"].as_str().unwrap_or_default());
    }
    hash.finalize().into()
}

pub(super) struct Driver {
    worker: Option<(Rpc, TempDir)>,
    observation: Option<Observation>,
    baseline: Option<Baseline>,
    opened: Instant,
    last_use: Instant,
}
impl Driver {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            worker: None,
            observation: None,
            baseline: None,
            opened: now,
            last_use: now,
        }
    }
    pub fn rotate_due(&self) -> bool {
        // Leave room for the observation, its input and a final check
        // before the worker's five minute lifetime runs out.
        self.worker.is_none()
            || self.opened.elapsed() >= Duration::from_secs(225)
            || self.last_use.elapsed() >= Duration::from_secs(45)
    }
    pub async fn open(&mut self, device: &Device, target: &Value) -> Result<()> {
        let mut cmd = device.child("mira-computer-worker-host.exe", false)?;
        let driver = if target["scope"] == "displays" {
            cmd.arg("--displays");
            "windows-displays-v1".to_owned()
        } else if target["visualWindow"] == true {
            cmd.arg("--window");
            "windows-window-v1".to_owned()
        } else {
            crate::driver::version().map_err(|_| Failure::InvalidReceipt)?
        };
        let temp = tempfile::tempdir().map_err(|_| Failure::InvalidReceipt)?;
        for key in ["TEMP", "TMP", "TMPDIR"] {
            cmd.env(key, temp.path());
        }
        self.worker = Some((
            Rpc::start(cmd, 4 * 1024 * 1024, Duration::from_secs(10), true)?,
            temp,
        ));
        let (worker, _) = self.worker.as_ref().unwrap();
        if worker.request("initialize", target).await?
            != json!({"version":1,"driver":driver})
        {
            return Err(Failure::InvalidReceipt);
        }
        self.opened = Instant::now();
        self.last_use = self.opened;
        Ok(())
    }
    pub async fn close(&mut self) -> Result<()> {
        self.baseline = None;
        self.close_worker().await
    }
    /// Resolve only locally issued choices. A failed selection must never
    /// silently direct a later observation or input back to the desktop.
    pub async fn select_target(
        &mut self,
        surface: &Rpc,
        selection: &mut Value,
        choice: Option<ComputerTarget>,
    ) -> Result<Option<Value>> {
        if let Some(choice) = choice {
            self.observation = None;
            self.baseline = None;
            let resolved = surface.request("target", &json!(choice)).await?;
            let next = match choice {
                ComputerTarget::Windows
                    if resolved["windows"].is_array()
                        && resolved.as_object().is_some_and(|v| v.len() == 1) =>
                {
                    return Ok(Some(resolved));
                }
                ComputerTarget::Desktop => target(resolved, "displays", "control")?,
                ComputerTarget::Window { .. } | ComputerTarget::Foreground { .. }
                    if resolved == json!(actions::Unavailable::Window) =>
                {
                    Value::Null
                }
                ComputerTarget::Foreground { .. }
                    if resolved["delivery"] == "foreground" =>
                {
                    let mut window = target(resolved, "window", "control")?;
                    window["scope"] = json!("window");
                    window["visualWindow"] = json!(true);
                    window
                }
                ComputerTarget::Window { .. } if resolved["delivery"] == "background" => {
                    let mut window = target(resolved, "window", "control")?;
                    window["editFields"] = json!(true);
                    window
                }
                _ => return Err(Failure::InvalidReceipt),
            };
            if *selection != next {
                self.close().await?;
                *selection = next;
            }
        }
        Ok(selection
            .is_null()
            .then(|| json!(actions::Unavailable::Window)))
    }
    /// Rotation keeps only the digest for this same grant. Native observation
    /// handles must never cross the worker boundary.
    pub(super) async fn close_worker(&mut self) -> Result<()> {
        self.observation = None;
        if let Some((mut worker, temp)) = self.worker.take() {
            if let Err(error) = worker.close().await {
                // A process with unconfirmed exit might still own files under this directory.
                let _ = temp.keep();
                return Err(error);
            }
            temp.close().map_err(|_| Failure::InvalidReceipt)?;
        }
        Ok(())
    }
    pub async fn observe(&mut self, selection: &Value, read: Read) -> Result<Value> {
        // A confirmed click normally needs only a control tree. Keep the
        // pixels in a requested visual watch when rebasing on that click.
        let read = if matches!(read, Read::AfterInput { .. })
            && matches!(
                self.baseline.as_ref().map(|b| b.read),
                Some(Read::WindowWatch)
            ) {
            Read::WindowWatch
        } else {
            read
        };
        let direct_background = selection["editFields"] == true;
        let elements_only = selection["windowId"].is_string()
            && selection["visualWindow"] != true
            && match read {
                Read::Requested { elements_only } => elements_only,
                Read::Compact | Read::WindowWatch => false,
                // An unverified background action sets review in the window
                // worker. It still returns an image along with fresh controls.
                Read::AfterInput { confirmed } => confirmed || direct_background,
            };
        let (worker, _) = self.worker.as_ref().ok_or(Failure::InvalidReceipt)?;
        let started = Instant::now();
        self.observation = None;
        self.baseline = None;
        let args = if elements_only {
            json!({"elementsOnly":true})
        } else if matches!(read, Read::Compact | Read::AfterInput { .. })
            && (selection["scope"] == "displays"
                || selection["visualWindow"] == true
                || direct_background)
        {
            json!({"compact":true})
        } else {
            json!({})
        };
        let result = worker.request("observe", &args).await?;
        if selection["windowId"].is_string()
            && result == json!(actions::Unavailable::Window)
        {
            return Ok(result);
        }
        let frame: Frame =
            serde_json::from_value(result).map_err(|_| Failure::InvalidReceipt)?;
        self.last_use = started;
        let background = selection["delivery"] == "background";
        let (mut public, observation) = observed(frame, elements_only, background)?;
        if background {
            if observation.coordinates {
                return Err(Failure::InvalidReceipt);
            }
            public["background"] = json!(true);
        }
        self.baseline = Some(Baseline {
            id: observation.id,
            read,
            image: public["content"].is_array(),
            digest: digest(&public),
        });
        self.observation = Some(observation);
        Ok(public)
    }

    async fn compare(&mut self, selection: &Value, id: Uuid) -> Result<Value> {
        use actions::Comparison;
        self.observation = None;
        let Some(previous) = self.baseline.take().filter(|b| b.id == id) else {
            return Ok(json!(Comparison::Expired));
        };
        // Use the same resolution and read mode. Neither these pixels nor
        // the fresh control handles are disclosed or available for input.
        let read = self.observe(selection, previous.read).await?;
        self.observation = None;
        if read.get("unavailable").is_some() {
            return Ok(json!(Comparison::Expired));
        }
        let current = self.baseline.take().ok_or(Failure::InvalidReceipt)?;
        // A verification read can include pixels even when later reads
        // need only a control tree. Those samples are not comparable.
        if current.image != previous.image {
            return Ok(json!(Comparison::Expired));
        }
        Ok(if current.digest == previous.digest {
            self.baseline = Some(previous);
            json!(Comparison::Unchanged)
        } else {
            json!(Comparison::Changed)
        })
    }

    pub async fn perform(
        &mut self,
        operation: &Operation,
        surface: &Rpc,
        selection: &Value,
    ) -> Result<Reply> {
        let background = selection["delivery"] == "background";
        let input = match operation {
            Operation::Observe(options) => {
                if let Some(id) = options.changes_since {
                    return self.compare(selection, id).await.map(Reply::single);
                }
                let read = if options.compact {
                    Read::Compact
                } else if options.watch_seconds.is_some()
                    && !options.elements_only
                    && selection["windowId"].is_string()
                {
                    Read::WindowWatch
                } else {
                    Read::Requested {
                        elements_only: options.elements_only,
                    }
                };
                return self.observe(selection, read).await.map(Reply::single);
            }
            Operation::Input(input) => input,
        };
        let failed = |effect: &str| {
            if matches!(input, Input::Sequence { .. }) {
                json!({"effect":effect,"sentSteps":0})
            } else {
                json!({"effect":effect})
            }
        };
        let Some(o) = self.observation.take().filter(|v| {
            self.last_use.elapsed() < Duration::from_secs(55)
                && v.time.elapsed() <= Duration::from_secs(60)
                && v.id == input.observation()
                && input.fits(v.width, v.height)
        }) else {
            return Ok(Reply::single(failed("refused")));
        };
        let ok = match input {
            Input::Sequence { .. } => {
                o.coordinates
                    && selection["visualWindow"] == true
                    && selection["delivery"] == "foreground"
            }
            Input::ClickElement { element_token, .. } => {
                o.elements.contains_key(element_token)
            }
            Input::Type {
                element_token: Some(token),
                ..
            } => {
                background
                    && selection["editFields"] == true
                    && o.elements.contains_key(token)
            }
            Input::Type { .. } | Input::Press { .. } => !background,
            _ if input.guide() => !o.from_tree,
            _ => o.coordinates && !background,
        };
        if !ok {
            return Ok(Reply::single(failed("refused")));
        }
        let method = operation.action();
        let mut params = json!(input);
        let fields = params.as_object_mut().ok_or(Failure::InvalidReceipt)?;
        fields.remove("action");
        fields.remove("observationId");
        let response = if input.guide() {
            fields.insert("frameWidth".into(), json!(o.width));
            fields.insert("frameHeight".into(), json!(o.height));
            surface.request(method, &params).await
        } else {
            self.last_use = Instant::now();
            self.worker
                .as_ref()
                .ok_or(Failure::InvalidReceipt)?
                .0
                .request(method, &params)
                .await
        };
        match response {
            Ok(v) if input.guide() && valid_response(input, &v) => Ok(Reply::single(v)),
            Ok(v) if valid_response(input, &v) => {
                let reply = Reply::after_input(v, selection);
                if matches!(
                    reply.result["effect"].as_str(),
                    Some("confirmed" | "unverified")
                ) && let Some(marker) = o.feedback(&params)
                {
                    // A visual acknowledgement only. Never replay an action
                    // because the pointer could not be drawn.
                    surface.request("feedback", &marker).await?;
                }
                Ok(reply)
            }
            _ => Ok(Reply::single(failed("unknown"))),
        }
    }
}
fn valid_response(input: &Input, v: &Value) -> bool {
    let (Some(fields), Some(effect)) = (v.as_object(), v["effect"].as_str()) else {
        return false;
    };
    if let Input::Sequence { steps, .. } = input {
        return fields.len() == 2
            && v["sentSteps"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .is_some_and(|n| actions::sequence_result(effect, n, steps.len()));
    }
    fields.len() == 1
        && matches!(
            effect,
            "confirmed" | "partial" | "unverified" | "refused" | "unknown"
        )
}
fn observed(
    frame: Frame,
    allow_tree: bool,
    background: bool,
) -> Result<(Value, Observation)> {
    let invalid = Failure::InvalidReceipt;
    if frame.snapshot.is_empty() || frame.snapshot.len() > 4096 {
        return Err(invalid);
    }
    let (width, height, parts) = match (frame.width, frame.height, frame.content) {
        (Some(w), Some(h), Some(parts))
            if (1..=8192).contains(&w)
                && (1..=8192).contains(&h)
                && w * h <= 16_777_216
                && (1..=8).contains(&parts.content.len()) =>
        {
            (w, h, parts.content)
        }
        (None, None, None)
            if allow_tree
                && frame.coordinate_input == Some(false)
                && frame.elements.as_ref().is_some_and(|e| !e.is_empty()) =>
        {
            (0, 0, vec![])
        }
        _ => return Err(invalid),
    };
    let mut bytes = 0;
    let mut image = None;
    for item in parts {
        match item["type"].as_str() {
            Some("text") if item.as_object().is_some_and(|o| o.len() == 2) => {
                bytes += item["text"].as_str().ok_or(invalid)?.len();
                if bytes > 256 * 1024 {
                    return Err(invalid);
                }
            }
            Some("image")
                if image.is_none() && item.as_object().is_some_and(|o| o.len() == 3) =>
            {
                let data = item["data"]
                    .as_str()
                    .filter(|s| s.len() <= 2_796_204)
                    .ok_or(invalid)?;
                let binary = STANDARD.decode(data).map_err(|_| invalid)?;
                let signature: &[u8] = match item["mediaType"].as_str() {
                    Some("image/png") => b"\x89PNG\r\n\x1a\n",
                    Some("image/jpeg") => b"\xff\xd8\xff",
                    _ => return Err(invalid),
                };
                if binary.len() > 2 << 20 || !binary.starts_with(signature) {
                    return Err(invalid);
                }
                let dimensions = imagesize::blob_size(&binary).map_err(|_| invalid)?;
                if (dimensions.width, dimensions.height) != (width, height) {
                    return Err(invalid);
                }
                image = Some(item);
            }
            _ => return Err(invalid),
        }
    }
    let elements = frame.elements.as_deref().unwrap_or_default();
    if elements.len() > 200 {
        return Err(invalid);
    }
    let mut tokens = HashMap::new();
    for e in elements {
        if tokens.insert(e.token.clone(), e.pointer).is_some()
            || e.token.len() > 32
            || e.role.encode_utf16().count() > 64
            || e.label.encode_utf16().count() > 128
            || !actions::control(&e.token, &e.role, background)
        {
            return Err(invalid);
        }
    }
    let o = Observation {
        id: Uuid::new_v4(),
        time: Instant::now(),
        width,
        height,
        from_tree: width == 0,
        elements: tokens,
        coordinates: frame.coordinate_input.unwrap_or(true),
    };
    let mut result = json!({"observationId":o.id});
    if !o.from_tree {
        result["width"] = json!(width);
        result["height"] = json!(height);
        result["content"] = Value::Array(vec![image.ok_or(invalid)?]);
    }
    if let Some(elements) = frame.elements {
        result["elements"] = json!(elements);
    }
    if let Some(coordinates) = frame.coordinate_input {
        result["coordinateInput"] = json!(coordinates);
    }
    Ok((result, o))
}
