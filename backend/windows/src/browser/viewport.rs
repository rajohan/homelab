use super::page::{Page, Result, devtools};
use homelab_browser::wire::viewer::{SizeMode, Viewport as Size};
use serde::Deserialize;
use serde_json::{Value, json};
use windows::Win32::Foundation::RECT;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport(Size);
impl Viewport {
    pub fn read(value: &Value) -> Result<Self> {
        let size = Size::deserialize(value).map_err(|_| "Invalid viewport")?;
        if !size.valid() {
            return Err("Invalid viewport".into());
        }
        Ok(Self(size))
    }
    pub fn matched(area: RECT, dpi: u32, zoom: f64) -> Self {
        let factor = f64::from(dpi) * zoom / 96.;
        Self(Size::panel(
            (f64::from(area.right) / factor).round() as i64,
            (f64::from(area.bottom) / factor).round() as i64,
        ))
    }
    pub fn follows(self) -> bool {
        matches!(
            self.0,
            Size::Sized {
                mode: SizeMode::Panel,
                ..
            }
        )
    }
    pub fn value(self) -> Value {
        json!(self.0)
    }
    fn effective(self, native: bool) -> Self {
        if native && self.follows() {
            Self::default()
        } else {
            self
        }
    }
    fn dimensions(self) -> Option<(i32, i32)> {
        self.0
            .dimensions()
            .map(|(width, height)| (width as i32, height as i32))
    }
    fn apply(self, page: &Page, scale: f64, presented: bool) -> Result<()> {
        let core = &page.view.core;
        let mobile = self.0.mobile();
        if let Some((width, height)) = self.dimensions() {
            devtools(
                core,
                "Emulation.setDeviceMetricsOverride",
                json!({"width":width,"height":height,"screenWidth":width,"screenHeight":height,"deviceScaleFactor":1,"mobile":mobile,"scale":scale,"dontSetVisibleSize":true}),
            )?;
        } else {
            devtools(core, "Emulation.clearDeviceMetricsOverride", json!({}))?;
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
        Ok(())
    }
    /// Gives a tab that is not on show the session's responsive view, so Mira works in the
    /// same layout the operator chose. Nothing of it is presented.
    pub fn emulate(self, page: &Page, native: bool) -> Result<()> {
        let effective = self.effective(native);
        effective.apply(page, 1., false)?;
        page.presentation.set((1., effective.0.mobile()));
        page.emulated_size.set(effective.dimensions());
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
        let effective = self.effective(native);
        let dimensions = effective.dimensions();
        if *previous == Some((effective, area, presented)) {
            return Ok(());
        }
        // A native drag only changes the controller rectangle. Reapplying
        // device emulation on every mouse move blocks paint and resets zoom.
        if dimensions.is_none()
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
        let mut rect = area;
        let mut scale = 1.;
        let full = dimensions.map(|(width, height)| {
            if presented {
                scale = 1f64
                    .min(f64::from(area.right) / f64::from(width))
                    .min(f64::from(area.bottom) / f64::from(height));
            }
            let w = (f64::from(width) * scale).round().max(1.) as i32;
            let h = (f64::from(height) * scale).round().max(1.) as i32;
            rect.left = ((area.right - w) / 2).max(0);
            rect.top = ((area.bottom - h) / 2).max(0);
            rect.right = rect.left + w;
            rect.bottom = rect.top + h;
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            }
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
        effective.apply(page, scale, presented)?;
        if transition.is_some() {
            let _ = super::preview::Reader::default()
                .collect(page, std::time::Duration::from_millis(60));
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }
        page.presentation.set((scale, effective.0.mobile()));
        page.emulated_size.set(dimensions);
        *previous = Some((effective, area, presented));
        Ok(())
    }
}
