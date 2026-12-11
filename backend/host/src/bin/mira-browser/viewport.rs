//! The size every tab lays its page out for, which is also the size of the live picture.
use super::{
    pipe::Browser,
    tabs::{Tab, invalid},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Viewport {
    #[default]
    Auto,
    Panel {
        width: u32,
        height: u32,
    },
    Desktop {
        width: u32,
        height: u32,
    },
    Mobile {
        width: u32,
        height: u32,
    },
}
impl Viewport {
    pub(super) fn dimensions(&self) -> io::Result<(u32, u32)> {
        let (w, h) = match *self {
            Self::Auto => (1280, 800),
            Self::Panel { width, height }
            | Self::Desktop { width, height }
            | Self::Mobile { width, height } => (width, height),
        };
        if !(240..=2560).contains(&w) || !(200..=2160).contains(&h) || w * h > 4_194_304 {
            return Err(invalid());
        }
        Ok((w, h))
    }
}
#[derive(Default)]
pub(super) struct Setting {
    pub(super) current: Viewport,
}
impl Setting {
    /// A tab without a window has no size of its own, so each one is given the size outright.
    fn apply(browser: &mut Browser, tab: &Tab, mode: &Viewport) -> io::Result<()> {
        let (width, height) = mode.dimensions()?;
        let mobile = matches!(mode, Viewport::Mobile { .. });
        tab.call(browser,"Emulation.setDeviceMetricsOverride",json!({"width":width,"height":height,"screenWidth":width,"screenHeight":height,"deviceScaleFactor":1,"mobile":mobile,"scale":1}))?;
        tab.call(
            browser,
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":mobile,"maxTouchPoints":1}),
        )?;
        tab.call(
            browser,
            "Emulation.setEmitTouchEventsForMouse",
            json!({"enabled":mobile,"configuration":"mobile"}),
        )?;
        Ok(())
    }
    pub(super) fn inherit(&self, browser: &mut Browser, tab: &Tab) -> io::Result<()> {
        Self::apply(browser, tab, &self.current)
    }
    pub(super) fn set(
        &mut self,
        browser: &mut Browser,
        tabs: &[Tab],
        next: Viewport,
    ) -> io::Result<()> {
        next.dimensions()?;
        for (i, tab) in tabs.iter().enumerate() {
            if let Err(error) = Self::apply(browser, tab, &next) {
                for tab in &tabs[..=i] {
                    let _ = Self::apply(browser, tab, &self.current);
                }
                return Err(error);
            }
        }
        self.current = next;
        Ok(())
    }
}
