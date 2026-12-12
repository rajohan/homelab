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
    /// Tabs that waited in a dialog when the size changed, and get it once they answer.
    waiting: Vec<String>,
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
        let mut waiting = Vec::new();
        for (i, tab) in tabs.iter().enumerate() {
            match Self::apply(browser, tab, &next) {
                Ok(()) => (),
                // A page that waits in a dialog answers nothing. It is resized afterwards.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    waiting.push(tab.session.clone())
                }
                Err(error) => {
                    for tab in &tabs[..=i] {
                        let _ = Self::apply(browser, tab, &self.current);
                    }
                    return Err(error);
                }
            }
        }
        self.current = next;
        self.waiting = waiting;
        Ok(())
    }
    /// Gives the current size to the tabs that could not take it while they waited.
    pub(super) fn settle(&mut self, browser: &mut Browser, tabs: &[Tab]) {
        let current = &self.current;
        self.waiting.retain(|session| {
            tabs.iter()
                .find(|tab| &tab.session == session)
                .is_some_and(|tab| {
                    Self::apply(browser, tab, current)
                        .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
                })
        });
    }
}
