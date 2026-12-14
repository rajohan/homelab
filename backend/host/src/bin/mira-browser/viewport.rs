//! The size every tab lays its page out for, which is also the size of the live picture.
use super::{
    pipe::Browser,
    tabs::{Tab, invalid},
};
pub(super) use homelab_browser::wire::viewer::Viewport;
use serde_json::json;
use std::io;

fn dimensions(mode: &Viewport) -> (u32, u32) {
    mode.dimensions().unwrap_or((1280, 800))
}

#[derive(Default)]
pub(super) struct Setting {
    pub(super) current: Viewport,
    /// Tabs that waited in a dialog when the size changed, and get it once they answer.
    waiting: Vec<String>,
}
impl Setting {
    pub(super) fn dimensions(&self) -> (u32, u32) {
        dimensions(&self.current)
    }
    /// A tab without a window has no size of its own, so each one is given the size outright.
    fn apply(browser: &mut Browser, tab: &Tab, mode: &Viewport) -> io::Result<()> {
        let (width, height) = dimensions(mode);
        let mobile = mode.mobile();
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
        if !next.valid() {
            return Err(invalid());
        }
        let mut waiting = Vec::new();
        for (i, tab) in tabs.iter().enumerate() {
            match Self::apply(browser, tab, &next) {
                Ok(()) => (),
                // A page that waits in a dialog answers nothing. It is resized afterwards.
                Err(error) if homelab_browser::page::waits(&error) => {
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
                        .is_err_and(|error| homelab_browser::page::waits(&error))
                })
        });
    }
}
