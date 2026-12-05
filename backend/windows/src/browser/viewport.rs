use super::page::{Page, Result, devtools};
use serde_json::{Value, json};
use windows::Win32::Foundation::RECT;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    mode: Mode,
    width: i32,
    height: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Auto,
    Desktop,
    Mobile,
    Panel,
}
impl Viewport {
    pub fn read(value: &Value) -> Result<Self> {
        let obj = value.as_object().ok_or("Invalid viewport")?;
        let mode = match value["mode"].as_str() {
            Some("auto") if obj.len() == 1 => return Ok(Self::default()),
            Some("mobile") => Mode::Mobile,
            Some("desktop") => Mode::Desktop,
            Some("panel") => Mode::Panel,
            _ => return Err("Invalid viewport".into()),
        };
        let width = value["width"]
            .as_i64()
            .filter(|n| (240..=2560).contains(n))
            .ok_or("Invalid viewport")? as i32;
        let height = value["height"]
            .as_i64()
            .filter(|n| (200..=2160).contains(n))
            .ok_or("Invalid viewport")? as i32;
        if obj.len() != 3 || width * height > 4194304 {
            return Err("Invalid viewport".into());
        }
        Ok(Self {
            mode,
            width,
            height,
        })
    }
    pub fn matched(area: RECT, dpi: u32, zoom: f64) -> Self {
        let factor = f64::from(dpi) * zoom / 96.;
        let width = ((f64::from(area.right) / factor).round() as i32).clamp(240, 2560);
        let height = ((f64::from(area.bottom) / factor).round() as i32)
            .clamp(200, 2160.min(4194304 / width));
        Self {
            mode: Mode::Panel,
            width,
            height,
        }
    }
    pub fn exceeds(self, area: RECT) -> bool {
        self.mode != Mode::Auto && (self.width > area.right || self.height > area.bottom)
    }
    pub fn display(self, area: RECT, native: bool) -> (f64, bool) {
        let scale = if native && !matches!(self.mode, Mode::Auto | Mode::Panel) {
            1f64.min(f64::from(area.right) / f64::from(self.width))
                .min(f64::from(area.bottom) / f64::from(self.height))
        } else {
            1.
        };
        (scale, self.mode == Mode::Mobile)
    }
    pub fn follows(self) -> bool {
        self.mode == Mode::Panel
    }
    pub fn value(self) -> Value {
        match self.mode {
            Mode::Auto => json!({"mode":"auto"}),
            mode => {
                json!({"mode":match mode{Mode::Mobile=>"mobile",Mode::Panel=>"panel",_=>"desktop"},"width":self.width,"height":self.height})
            }
        }
    }
    pub fn layout(
        self,
        page: &Page,
        area: RECT,
        native: bool,
        previous: &mut Option<(Viewport, RECT, bool)>,
    ) -> Result<()> {
        if *previous == Some((self, area, native)) {
            return Ok(());
        }
        let effective = if native && self.follows() {
            Self::default()
        } else {
            self
        };
        let mobile = effective.mode == Mode::Mobile;
        let mut rect = area;
        let (scale, _) = effective.display(area, native);
        if effective.mode != Mode::Auto {
            let w = (f64::from(effective.width) * scale).round().max(1.) as i32;
            let h = (f64::from(effective.height) * scale).round().max(1.) as i32;
            rect.left = ((area.right - w) / 2).max(0);
            rect.top = ((area.bottom - h) / 2).max(0);
            rect.right = rect.left + w;
            rect.bottom = rect.top + h;
        }
        unsafe { page.view.controller.SetBounds(rect) }?;
        let core = &page.view.core;
        if effective.mode == Mode::Auto {
            devtools(core, "Emulation.clearDeviceMetricsOverride", json!({}))?;
        } else {
            devtools(
                core,
                "Emulation.setDeviceMetricsOverride",
                json!({"width":effective.width,"height":effective.height,"screenWidth":effective.width,"screenHeight":effective.height,"deviceScaleFactor":1,"mobile":mobile,"scale":scale,"dontSetVisibleSize":true}),
            )?;
        }
        let mut touch = json!({"enabled":mobile});
        if mobile {
            touch["maxTouchPoints"] = 1.into();
        }
        devtools(core, "Emulation.setTouchEmulationEnabled", touch)?;
        devtools(
            core,
            "Emulation.setEmitTouchEventsForMouse",
            json!({"enabled":native && mobile,"configuration":if native && mobile{"mobile"}else{"desktop"}}),
        )?;
        *previous = Some((self, area, native));
        Ok(())
    }
}
