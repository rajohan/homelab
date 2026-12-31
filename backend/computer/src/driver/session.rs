use super::BoundedDriver;
use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;
mod capture;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    View,
    Control,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Window {
    scope: Option<String>,
    executable: PathBuf,
    pid: u32,
    window_id: String,
    started_at: String,
    delivery: String,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Desktop {
    scope: String,
    display_id: String,
    delivery: String,
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Grant {
    Window(Window),
    Desktop(Desktop),
}
fn decimal(text: &str) -> Result<u64> {
    if text.starts_with('0')
        || text.len() > 20
        || !text.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("Invalid native window identity.");
    }
    text.parse().map_err(|_| "Invalid native window identity.")
}
fn canonical(path: &Path) -> bool {
    let Ok(actual) = path.canonicalize() else {
        return false;
    };
    let actual = actual.to_string_lossy();
    let path = path.to_string_lossy();
    path.len() <= 4096
        && actual
            .strip_prefix(r"\\?\")
            .unwrap_or(&actual)
            .eq_ignore_ascii_case(path.strip_prefix(r"\\?\").unwrap_or(&path))
}
struct Observation {
    snapshot: String,
    size: (usize, usize),
    elements: Vec<Value>,
    data: String,
    mime: &'static str,
}
struct Admitted {
    size: (usize, usize),
    at: Instant,
    tokens: HashSet<String>,
}
pub(super) struct Session {
    driver: BoundedDriver,
    grant: Grant,
    target: Value,
    observed: Option<Admitted>,
    capture: Option<capture::Helper>,
}
impl Session {
    pub(super) fn open(params: Value) -> Result<Self> {
        let grant: Grant =
            serde_json::from_value(params).map_err(|_| "Invalid scoped grant.")?;
        let (state_tool, resource, target) = match &grant {
            Grant::Window(w)
                if w.scope.as_deref().unwrap_or("window") == "window"
                    && w.delivery == "foreground"
                    && (1..=i32::MAX as u32).contains(&w.pid)
                    && w.executable.is_absolute()
                    && canonical(&w.executable)
                    && decimal(&w.started_at)? > 0
                    && decimal(&w.window_id)? <= 9_007_199_254_740_991 =>
            {
                (
                    "get_window_state",
                    json!({"apps":[{"executable":w.executable,"windows":"all"}],"desktop":{"display":false}}),
                    json!({"kind":"window","pid":w.pid,"window_id":decimal(&w.window_id)?}),
                )
            }
            Grant::Desktop(d)
                if d.scope == "desktop"
                    && d.display_id == "primary"
                    && d.delivery == "foreground" =>
            {
                (
                    "get_desktop_state",
                    json!({"apps":[],"desktop":{"display":true}}),
                    json!({"kind":"desktop","display_id":"primary"}),
                )
            }
            _ => return Err("Invalid local device target."),
        };
        let mut tools = vec![state_tool];
        if grant.control() {
            tools.extend(["click", "type_text"]);
        }
        let manifest = json!({"version":3,"expires_after":"5m","idle_timeout":"1m","allow":{"tools":tools},"resources":resource});
        Ok(Self {
            driver: BoundedDriver::open(&manifest, 300)?,
            grant,
            target,
            observed: None,
            capture: None,
        })
    }
    pub(super) fn close(&mut self) -> Result<()> {
        self.capture = None;
        self.driver.native.shutdown()
    }
    pub(super) fn execute(
        &mut self,
        method: &str,
        params: Value,
        stop: &Arc<AtomicBool>,
    ) -> Result<Value> {
        let observation = self.observed.take();
        if method == "observe" && params == json!({}) {
            let o = match &self.grant {
                Grant::Desktop(_) => self.desktop(stop)?,
                Grant::Window(w) => {
                    // Put back only after success; any failure drops and ends it.
                    let mut helper = self.capture.take();
                    let o = self.window(w, &mut helper, stop)?;
                    self.capture = helper;
                    o
                }
            };
            let desktop = matches!(self.grant, Grant::Desktop(_));
            self.observed = Some(Admitted {
                at: Instant::now(),
                size: o.size,
                tokens: o
                    .elements
                    .iter()
                    .filter_map(|e| e["token"].as_str().map(str::to_owned))
                    .collect(),
            });
            return Ok(
                json!({"snapshot":o.snapshot,"width":o.size.0,"height":o.size.1,"elements":o.elements,"coordinateInput":desktop,"content":{"content":[{"type":"image","mediaType":o.mime,"data":o.data}]}}),
            );
        }
        let Some(o) = observation.filter(|o| {
            self.grant.control() && o.at.elapsed() <= Duration::from_secs(60)
        }) else {
            return Ok(json!({"effect":"refused"}));
        };
        let fields = params.as_object().ok_or("Invalid device arguments.")?;
        let (name, mut args) = match method {
            "click" if matches!(self.grant, Grant::Desktop(_)) && fields.len() == 2 => {
                let Some((x, y)) = params["x"]
                    .as_u64()
                    .zip(params["y"].as_u64())
                    .filter(|(x, y)| *x < o.size.0 as u64 && *y < o.size.1 as u64)
                else {
                    return Ok(json!({"effect":"refused"}));
                };
                ("click", json!({"x":x,"y":y}))
            }
            "click_element"
                if fields.len() == 1
                    && params["elementToken"]
                        .as_str()
                        .is_some_and(|token| o.tokens.contains(token)) =>
            {
                ("click", json!({"element_token":params["elementToken"]}))
            }
            "type"
                if fields.len() == 1
                    && params["text"].as_str().is_some_and(|s| {
                        !s.is_empty() && s.encode_utf16().count() <= 4096
                    }) =>
            {
                ("type_text", json!({"text":params["text"]}))
            }
            _ => return Ok(json!({"effect":"refused"})),
        };
        args["target"] = self.target.clone();
        args["delivery_mode"] = json!("foreground");
        let v = self.driver.native.invoke(name, &args, stop)?;
        let action = &v["structuredContent"];
        let effect = if v["isError"] == true {
            "unknown"
        } else {
            match action["effect"].as_str() {
                Some("refused")
                    if action["delivery"].is_null() && action["evidence"].is_null() =>
                {
                    "refused"
                }
                _ if !action["error"].is_null() => "unknown",
                Some("confirmed")
                    if action["evidence"].as_array().is_some_and(|a| !a.is_empty()) =>
                {
                    "confirmed"
                }
                Some("partial")
                    if action["delivery"]["delivered_count"]
                        .as_u64()
                        .is_some_and(|count| count > 0) =>
                {
                    "partial"
                }
                Some("unverifiable" | "suspected_noop") => "unverified",
                None if name == "type_text" => "unverified",
                _ => "unknown",
            }
        };
        Ok(json!({"effect":effect}))
    }
    fn desktop(&self, stop: &Arc<AtomicBool>) -> Result<Observation> {
        let invalid = "Invalid primary desktop frame.";
        for bound in [1600, 1024, 640] {
            let frame = self.driver.native.invoke(
                "get_desktop_state",
                &json!({"max_image_dimension":bound}),
                stop,
            )?;
            if frame["isError"] == true {
                return Err(invalid);
            }
            let mut images = frame["content"]
                .as_array()
                .ok_or(invalid)?
                .iter()
                .filter(|i| i["type"] == "image");
            let image = images.next().ok_or(invalid)?;
            if images.next().is_some() {
                return Err(invalid);
            }
            let (mime, magic): (&'static str, &[u8]) = match image["mimeType"].as_str() {
                Some("image/png") => ("image/png", b"\x89PNG\r\n\x1a\n"),
                Some("image/jpeg") => ("image/jpeg", b"\xff\xd8\xff"),
                _ => return Err(invalid),
            };
            let data = image["data"].as_str().ok_or(invalid)?;
            if data.len() > 2_796_204 {
                continue;
            }
            let bytes = STANDARD.decode(data).map_err(|_| invalid)?;
            if bytes.len() > 2 * 1024 * 1024 {
                continue;
            }
            let dims = imagesize::blob_size(&bytes).map_err(|_| invalid)?;
            if !bytes.starts_with(magic)
                || dims.width == 0
                || dims.height == 0
                || dims.width.max(dims.height) > bound
            {
                return Err(invalid);
            }
            return Ok(Observation {
                snapshot: Uuid::new_v4().to_string(),
                size: (dims.width, dims.height),
                elements: Vec::new(),
                data: data.into(),
                mime,
            });
        }
        Err(invalid)
    }
    fn window(
        &self,
        w: &Window,
        helper: &mut Option<capture::Helper>,
        stop: &Arc<AtomicBool>,
    ) -> Result<Observation> {
        let invalid = "Invalid selected window frame.";
        // Starts before the accessibility read so both initialize in parallel.
        let helper = capture::Helper::ensure(helper, w)?;
        let mut snapshot = Uuid::new_v4().to_string();
        let mut elements = Vec::new();
        if self.grant.control() {
            let id = decimal(&w.window_id)?;
            let frame=self.driver.native.invoke("get_window_state",&json!({"pid":w.pid,"window_id":id,"include_screenshot":false,"include_accessibility_tree":true,"max_image_dimension":0,"max_elements":200,"max_depth":12,"timeout_ms":1000,"tree_format":"elements"}),stop)?;
            let tree = &frame["structuredContent"];
            if frame["isError"] == true
                || !frame["content"]
                    .as_array()
                    .is_some_and(|c| c.iter().all(|i| i["type"] != "image"))
                || tree["pid"] != w.pid
                || tree["window_id"] != id
            {
                return Err(invalid);
            }
            snapshot = tree["snapshot_id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 4096)
                .ok_or(invalid)?
                .into();
            if tree["degraded"] != true
                && let Some(items) = tree["elements"].as_array()
            {
                let prefix = format!("{snapshot}:");
                for item in items.iter().take(200) {
                    let Some(token) = item["element_token"]
                        .as_str()
                        .filter(|s| s.starts_with(&prefix))
                    else {
                        continue;
                    };
                    if item["enabled"] == true {
                        elements.push(json!({"token":token,"role":short(&item["role"],64),"label":short(&item["label"],128)}));
                    }
                }
            }
        }
        if stop.load(Ordering::Acquire) {
            return Err("Window selection ended.");
        }
        let (data, size) = helper.read(stop)?;
        Ok(Observation {
            snapshot,
            size,
            elements,
            data,
            mime: "image/png",
        })
    }
}
fn short(v: &Value, limit: usize) -> String {
    let mut units = 0;
    v.as_str()
        .unwrap_or_default()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= limit
        })
        .collect()
}
impl Grant {
    fn control(&self) -> bool {
        matches!(
            match self {
                Self::Window(w) => &w.mode,
                Self::Desktop(d) => &d.mode,
            },
            Mode::Control
        )
    }
}
