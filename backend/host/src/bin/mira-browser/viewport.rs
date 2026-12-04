use super::{
    display,
    pipe::Browser,
    tabs::{Tab, invalid},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, io};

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
    fn dimensions(&self) -> io::Result<(u32, u32)> {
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
    fn screen(&self) -> io::Result<()> {
        let (w, h) = self.dimensions()?;
        display::resize(&w.to_string(), &h.to_string())
    }
}
#[derive(Default)]
pub(super) struct Setting {
    pub(super) current: Viewport,
    previous: HashMap<i64, String>,
}
pub(super) fn inspectors(browser: &mut Browser) -> io::Result<Vec<Value>> {
    let targets = browser.call(
        None,
        "Target.getTargets",
        json!({"filter":[{"type":"page"},{"exclude":true}]}),
    )?;
    Ok(targets["targetInfos"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|v| {
            v["url"]
                .as_str()
                .is_some_and(|s| s.starts_with("devtools:"))
        })
        .cloned()
        .collect())
}
impl Setting {
    fn apply(
        &mut self,
        browser: &mut Browser,
        tab: &Tab,
        mode: &Viewport,
    ) -> io::Result<()> {
        if matches!(mode, Viewport::Auto) {
            tab.call(browser, "Emulation.clearDeviceMetricsOverride", json!({}))?;
        } else {
            let (width, height) = mode.dimensions()?;
            let window = tab.call(browser, "Browser.getWindowForTarget", json!({}))?;
            let id = window["windowId"].as_i64().ok_or_else(invalid)?;
            let from = window["bounds"]["windowState"].as_str().unwrap_or("normal");
            if from != "fullscreen" {
                self.previous.entry(id).or_insert_with(|| from.to_owned());
                browser.call(
                    None,
                    "Browser.setWindowBounds",
                    json!({"windowId":id,"bounds":{"windowState":"fullscreen"}}),
                )?;
            }
            tab.call(browser,"Emulation.setDeviceMetricsOverride",json!({"width":width,"height":height,"screenWidth":width,"screenHeight":height,"deviceScaleFactor":1,"mobile":matches!(mode,Viewport::Mobile{..}),"scale":1}))?;
        }
        Ok(())
    }
    fn restore(&mut self, browser: &mut Browser) {
        for (id, state) in self.previous.drain() {
            // Closing the final tab in a window may already have destroyed that window.
            let _ = browser.call(
                None,
                "Browser.setWindowBounds",
                json!({"windowId":id,"bounds":{"windowState":state}}),
            );
        }
    }
    pub(super) fn inherit(&mut self, browser: &mut Browser, tab: &Tab) -> io::Result<()> {
        if !matches!(self.current, Viewport::Auto) {
            self.apply(browser, tab, &self.current.clone())?;
        }
        Ok(())
    }
    pub(super) fn set(
        &mut self,
        browser: &mut Browser,
        tabs: &[Tab],
        next: Viewport,
    ) -> io::Result<Option<&'static str>> {
        if !matches!(next, Viewport::Auto) && !inspectors(browser)?.is_empty() {
            return Ok(Some("Close developer tools before resizing the browser."));
        }
        next.screen()?;
        for (i, tab) in tabs.iter().enumerate() {
            if let Err(error) = self.apply(browser, tab, &next) {
                let old = self.current.clone();
                let _ = old.screen();
                for tab in &tabs[..=i] {
                    let _ = self.apply(browser, tab, &old);
                }
                if matches!(old, Viewport::Auto) {
                    self.restore(browser);
                }
                return Err(error);
            }
        }
        if matches!(next, Viewport::Auto) {
            self.restore(browser);
        }
        self.current = next;
        Ok(None)
    }
    pub(super) fn devtools(
        &mut self,
        browser: &mut Browser,
        tabs: &[Tab],
        tab: &Tab,
    ) -> io::Result<Option<&'static str>> {
        let result = (|| -> io::Result<()> {
            let info = browser.call(
                None,
                "Target.getDevToolsTarget",
                json!({"targetId":tab.target}),
            )?;
            if let Some(existing) = info["targetId"].as_str().filter(|s| !s.is_empty()) {
                browser.call(None, "Target.closeTarget", json!({"targetId":existing}))?;
            } else {
                if !matches!(self.current, Viewport::Auto) {
                    self.set(browser, tabs, Viewport::Auto)?;
                }
                browser.call(
                    None,
                    "Target.openDevTools",
                    json!({"targetId":tab.target,"panelId":"elements"}),
                )?;
            }
            Ok(())
        })();
        Ok(result
            .err()
            .map(|_| "This browser could not open developer tools for the selected tab."))
    }
}
