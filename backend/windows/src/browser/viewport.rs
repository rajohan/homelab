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
    /// Gives a tab that is not on show the session's responsive view, so Mira works in the
    /// same layout the operator chose. Nothing of it is presented.
    pub fn emulate(self, page: &Page, native: bool) -> Result<()> {
        let effective = if native && self.follows() {
            Self::default()
        } else {
            self
        };
        let mobile = effective.mode == Mode::Mobile;
        let core = &page.view.core;
        if effective.mode == Mode::Auto {
            devtools(core, "Emulation.clearDeviceMetricsOverride", json!({}))?;
        } else {
            devtools(
                core,
                "Emulation.setDeviceMetricsOverride",
                json!({"width":effective.width,"height":effective.height,"screenWidth":effective.width,"screenHeight":effective.height,"deviceScaleFactor":1,"mobile":mobile,"scale":1,"dontSetVisibleSize":true}),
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
            json!({"enabled":false,"configuration":"desktop"}),
        )?;
        page.presentation.set((1., mobile));
        page.emulated_size.set(
            (effective.mode != Mode::Auto).then_some((effective.width, effective.height)),
        );
        Ok(())
    }
    pub fn layout(
        self,
        page: &Page,
        area: RECT,
        native: bool,
        presented: bool,
        stage: Option<&super::composition::Stage>,
        previous: &mut Option<(Viewport, RECT, bool)>,
    ) -> Result<()> {
        let effective = if native && self.follows() {
            Self::default()
        } else {
            self
        };
        if *previous == Some((effective, area, presented)) {
            return Ok(());
        }
        // A native drag only changes the controller rectangle. Reapplying
        // device emulation on every mouse move blocks paint and resets zoom.
        if effective.mode == Mode::Auto
            && previous
                .is_some_and(|(old, _, visible)| old == effective && visible == presented)
        {
            page.view.set_bounds(area)?;
            if let Some(stage) = stage {
                stage.present(&page.view, area, None, 1.)?;
            }
            *previous = Some((effective, area, presented));
            return Ok(());
        }
        let mobile = effective.mode == Mode::Mobile;
        let mut rect = area;
        let scale = if presented && effective.mode != Mode::Auto {
            1f64.min(f64::from(area.right) / f64::from(effective.width))
                .min(f64::from(area.bottom) / f64::from(effective.height))
        } else {
            1.
        };
        if effective.mode != Mode::Auto {
            let w = (f64::from(effective.width) * scale).round().max(1.) as i32;
            let h = (f64::from(effective.height) * scale).round().max(1.) as i32;
            rect.left = ((area.right - w) / 2).max(0);
            rect.top = ((area.bottom - h) / 2).max(0);
            rect.right = rect.left + w;
            rect.bottom = rect.top + h;
        }
        let full = (effective.mode != Mode::Auto).then_some(RECT {
            left: 0,
            top: 0,
            right: effective.width,
            bottom: effective.height,
        });
        let transition = stage
            .filter(|_| presented)
            .and_then(|stage| stage.transition(page, full).ok().flatten());
        let scale = if let Some(stage) = stage {
            page.view.set_bounds(full.unwrap_or(area))?;
            stage.present(&page.view, rect, full, scale)?;
            1.
        } else {
            page.view.set_bounds(rect)?;
            scale
        };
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
            json!({"enabled":presented && mobile,"configuration":if presented && mobile{"mobile"}else{"desktop"}}),
        )?;
        if transition.is_some() {
            let _ = super::preview::Reader::default()
                .collect(page, std::time::Duration::from_millis(60));
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }
        page.presentation.set((scale, mobile));
        page.emulated_size.set(
            (effective.mode != Mode::Auto).then_some((effective.width, effective.height)),
        );
        *previous = Some((effective, area, presented));
        Ok(())
    }
}
