//! Keep operator-visible tab IDs independent of Chromium's targets and attached sessions.
use super::{pipe::Browser, stream::Page};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io, thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn invalid() -> io::Error {
    io::Error::other("Invalid browser session or tab.")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SavedTabs {
    urls: Vec<Option<String>>,
    selected: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Grant {
    origins: [String; 1],
    initial_url: String,
    restored_tabs: Option<SavedTabs>,
    mode: Mode,
    uploads: Option<bool>,
    downloads: Option<bool>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    View,
    Control,
}

#[derive(Clone, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Command {
    List,
    Open {
        url: Option<String>,
    },
    Select {
        tab_id: Uuid,
    },
    Close {
        tab_id: Uuid,
    },
    Navigate {
        tab_id: Uuid,
        url: String,
    },
    Reload {
        tab_id: Uuid,
    },
    Back {
        tab_id: Uuid,
    },
    Forward {
        tab_id: Uuid,
    },
    Devtools {
        tab_id: Uuid,
    },
    Viewport {
        tab_id: Uuid,
        viewport: super::viewport::Viewport,
    },
}

#[derive(Clone)]
pub(super) struct Tab {
    pub(super) id: Uuid,
    pub(super) target: String,
    pub(super) session: String,
}
pub(super) struct Tabs {
    pub(super) browser: Browser,
    pub(super) scope: String,
    pub(super) control: bool,
    pub(super) uploads: bool,
    pub(super) downloads: bool,
    tabs: Vec<Tab>,
    selected: Option<Uuid>,
    viewport: super::viewport::Setting,
}

fn text(value: &Value, key: &str) -> io::Result<String> {
    value[key].as_str().map(str::to_owned).ok_or_else(invalid)
}
impl Tab {
    pub(super) fn call(
        &self,
        browser: &mut Browser,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        browser.call(Some(&self.session), method, params)
    }
    pub(super) fn frame(&self, browser: &mut Browser) -> io::Result<Value> {
        Ok(
            self.call(browser, "Page.getFrameTree", json!({}))?["frameTree"]["frame"]
                .take(),
        )
    }
    pub(super) fn document_state(
        &self,
        browser: &mut Browser,
        frame: &Value,
    ) -> io::Result<Value> {
        let world = self.call(
            browser,
            "Page.createIsolatedWorld",
            json!({"frameId":frame["id"],"worldName":"mira-browser-state"}),
        )?;
        let state=self.call(browser,"Runtime.evaluate",json!({"contextId":world["executionContextId"],"returnByValue":true,
            "expression":"({focus:document.hasFocus(),visible:document.visibilityState==='visible',ready:document.readyState})"}))?;
        Ok(state["result"]["value"].clone())
    }
}
impl Tabs {
    pub(super) fn open(grant: Grant, saved: bool) -> io::Result<Self> {
        let scope = &grant.origins[0];
        let network = match scope.as_str() {
            "public-web" => "public",
            "internet-web" => "internet",
            "connected-web" => "connected",
            _ => return Err(invalid()),
        };
        if [grant.uploads, grant.downloads]
            .into_iter()
            .flatten()
            .any(|v| !v || grant.mode != Mode::Control)
        {
            return Err(invalid());
        }
        if grant.initial_url != "about:blank"
            && homelab_browser::website(&grant.initial_url, scope).is_none()
        {
            return Err(invalid());
        }
        let restoring = grant.restored_tabs.is_some();
        let (urls, selected) = if let Some(restored) = grant.restored_tabs {
            if restored.urls.is_empty()
                || restored.urls.len() > 8
                || restored.selected >= restored.urls.len()
            {
                return Err(invalid());
            }
            (restored.urls, restored.selected)
        } else {
            (
                vec![(grant.initial_url != "about:blank").then_some(grant.initial_url)],
                0,
            )
        };
        for url in urls.iter().flatten() {
            if homelab_browser::website(url, scope).is_none() {
                return Err(invalid());
            }
        }
        let mut this = Self {
            browser: Browser::open(network, saved, grant.mode == Mode::Control)?,
            scope: scope.clone(),
            control: grant.mode == Mode::Control,
            uploads: grant.uploads == Some(true),
            downloads: grant.downloads == Some(true),
            tabs: Vec::new(),
            selected: None,
            viewport: Default::default(),
        };
        let initial = this.targets()?;
        for url in urls {
            this.add(url.as_deref(), !restoring)?;
        }
        for page in initial {
            this.browser.call(
                None,
                "Target.closeTarget",
                json!({"targetId":page["targetId"]}),
            )?;
        }
        let tab = this.tabs[selected].clone();
        this.activate(&tab)?;
        Ok(this)
    }

    fn targets(&mut self) -> io::Result<Vec<Value>> {
        let result = self.browser.call(
            None,
            "Target.getTargets",
            json!({"filter":[{"type":"page"},{"exclude":true}]}),
        )?;
        result["targetInfos"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter(|v| v["type"] == "page")
                    .cloned()
                    .collect()
            })
            .ok_or_else(invalid)
    }
    /// Shows the selected tab to the viewers and sends the operator's input to it.
    fn publish(&self) {
        if let (Ok(tab), Ok((width, height))) =
            (self.current(), self.viewport.current.dimensions())
        {
            self.browser.hub().select(Page {
                session: tab.session,
                width,
                height,
            });
        }
    }
    /// Opens the page again in a tab whose process ended, under the same tab ID.
    fn revive(&mut self, session: &str) -> io::Result<()> {
        let Some(index) = self.tabs.iter().position(|t| t.session == session) else {
            return Ok(());
        };
        let old = self.tabs.remove(index);
        let url = self
            .targets()?
            .iter()
            .find(|p| p["targetId"] == old.target)
            .and_then(|p| p["url"].as_str())
            .and_then(|u| homelab_browser::website(u, &self.scope));
        let _ =
            self.browser
                .call(None, "Target.closeTarget", json!({"targetId":old.target}));
        let result = self.browser.call(
            None,
            "Target.createTarget",
            json!({"url":"about:blank"}),
        )?;
        let mut tab = self.attach(text(&result, "targetId")?)?;
        // attach added it last under a new ID.
        self.tabs.pop();
        tab.id = old.id;
        self.tabs.insert(index, tab.clone());
        if self.selected == Some(tab.id) {
            self.activate(&tab)?;
        }
        if let Some(url) = url {
            self.navigate(&tab, url.as_str(), false)?;
        }
        Ok(())
    }
    fn attach(&mut self, target: String) -> io::Result<Tab> {
        let result = self.browser.call(
            None,
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
        )?;
        let tab = Tab {
            id: Uuid::new_v4(),
            target,
            session: text(&result, "sessionId")?,
        };
        // Page events carry a page's dialogs, which nothing else would answer.
        tab.call(&mut self.browser, "Page.enable", json!({}))?;
        tab.call(
            &mut self.browser,
            "Page.setInterceptFileChooserDialog",
            json!({"enabled":true}),
        )?;
        self.viewport.inherit(&mut self.browser, &tab)?;
        self.tabs.push(tab.clone());
        Ok(tab)
    }
    fn activate(&mut self, tab: &Tab) -> io::Result<()> {
        self.browser.call(
            None,
            "Target.activateTarget",
            json!({"targetId":tab.target}),
        )?;
        self.selected = Some(tab.id);
        self.publish();
        Ok(())
    }
    fn add(&mut self, url: Option<&str>, wait: bool) -> io::Result<Tab> {
        let allowed = url
            .map(|s| homelab_browser::website(s, &self.scope).ok_or_else(invalid))
            .transpose()?;
        let result = self.browser.call(
            None,
            "Target.createTarget",
            json!({"url":"about:blank"}),
        )?;
        let tab = self.attach(text(&result, "targetId")?)?;
        self.activate(&tab)?;
        if let Some(url) = allowed {
            self.navigate(&tab, url.as_str(), wait)?;
        }
        Ok(tab)
    }
    fn navigate(&mut self, tab: &Tab, url: &str, wait: bool) -> io::Result<()> {
        let result = tab.call(&mut self.browser, "Page.navigate", json!({"url":url}))?;
        if result.get("errorText").is_some() {
            if !wait {
                return Ok(());
            }
            return Err(io::Error::other("Could not load the selected website."));
        }
        if wait {
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                super::owner::check()?;
                if let Ok(frame) = tab.frame(&mut self.browser)
                    && (result.get("loaderId").is_none()
                        || result["loaderId"] == frame["loaderId"])
                    && let Ok(state) = tab.document_state(&mut self.browser, &frame)
                    && matches!(state["ready"].as_str(), Some("interactive" | "complete"))
                {
                    let url = text(&frame, "url")?;
                    homelab_browser::website(&url, &self.scope).ok_or_else(invalid)?;
                    break;
                }
                if Instant::now() >= until {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
        Ok(())
    }
    pub(super) fn current(&self) -> io::Result<Tab> {
        self.tabs
            .iter()
            .find(|t| Some(t.id) == self.selected)
            .cloned()
            .ok_or_else(invalid)
    }
    fn sync(&mut self, allow_empty: bool) -> io::Result<Vec<Value>> {
        for session in self.browser.hub().crashed() {
            self.revive(&session)?;
        }
        let targets = self.survey(allow_empty)?;
        self.publish();
        Ok(targets)
    }
    fn survey(&mut self, allow_empty: bool) -> io::Result<Vec<Value>> {
        let mut targets = self.targets()?;
        self.tabs
            .retain(|t| targets.iter().any(|p| p["targetId"] == t.target));
        for page in &targets {
            let target = text(page, "targetId")?;
            if !self.tabs.iter().any(|tab| tab.target == target) {
                self.attach(target)?;
            }
        }
        if self.tabs.is_empty() && !allow_empty {
            self.add(None, false)?;
            targets = self.targets()?;
        }
        if let [tab] = self.tabs.as_slice() {
            self.selected = Some(tab.id);
            return Ok(targets);
        }
        // A page that waits in a dialog answers no question, and it is the one in front.
        if let Some(dialog) = self.browser.hub().dialog()
            && let Some(tab) = self.tabs.iter().find(|t| t.session == dialog.session)
        {
            self.selected = Some(tab.id);
            return Ok(targets);
        }
        let mut visible = Vec::new();
        for tab in &self.tabs {
            if let Ok(frame) = tab.frame(&mut self.browser)
                && let Ok(state) = tab.document_state(&mut self.browser, &frame)
            {
                if state["focus"] == true {
                    self.selected = Some(tab.id);
                    return Ok(targets);
                }
                if state["visible"] == true {
                    visible.push(tab.id);
                }
            }
        }
        if !visible.is_empty() && !self.selected.is_some_and(|id| visible.contains(&id)) {
            self.selected = visible.last().copied();
        }
        if !self.tabs.iter().any(|t| Some(t.id) == self.selected) {
            self.selected = self.tabs.first().map(|t| t.id);
        }
        Ok(targets)
    }
    fn entry(&self, history: &Value, step: i64) -> Option<i64> {
        let index = history["currentIndex"].as_i64()?.checked_add(step)?;
        let e = history["entries"].get(usize::try_from(index).ok()?)?;
        let url = e["url"].as_str()?;
        if url != "about:blank" && homelab_browser::website(url, &self.scope).is_none() {
            return None;
        }
        e["id"].as_i64()
    }
    fn command(
        &mut self,
        cmd: Command,
        operator: bool,
    ) -> io::Result<Option<&'static str>> {
        use Command::*;
        const CHANGED: &str =
            "The selected tab changed. Choose the current tab and try again.";
        if matches!(cmd, List) {
            return Ok(None);
        }
        if operator && !self.control {
            return Err(io::Error::other("The browser is view-only."));
        }
        self.sync(matches!(cmd, Open { .. }))?;
        match cmd {
            List => (),
            Open { url } => {
                if self.tabs.len() >= 8 {
                    return Ok(Some("Close a tab before opening another one."));
                }
                self.add(url.as_deref(), !operator)?;
            }
            Select { tab_id } | Close { tab_id } => {
                let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else {
                    return Ok(Some(CHANGED));
                };
                let tab = self.tabs[index].clone();
                if matches!(cmd, Select { .. }) {
                    self.activate(&tab)?;
                } else {
                    if self.tabs.len() == 1 {
                        return Ok(Some("Keep one browser tab open."));
                    }
                    self.browser.call(
                        None,
                        "Target.closeTarget",
                        json!({"targetId":tab.target}),
                    )?;
                    self.tabs.remove(index);
                    if self.selected == Some(tab.id) {
                        let next = self.tabs[0].clone();
                        self.activate(&next)?;
                    }
                }
            }
            _ => {
                let tab = self.current()?;
                let expected = match &cmd {
                    Navigate { tab_id, .. }
                    | Reload { tab_id }
                    | Back { tab_id }
                    | Forward { tab_id }
                    | Devtools { tab_id }
                    | Viewport { tab_id, .. } => *tab_id,
                    _ => unreachable!(),
                };
                if expected != tab.id {
                    return Ok(Some(CHANGED));
                }
                match cmd {
                    Navigate { url, .. } => {
                        let url = homelab_browser::website(&url, &self.scope)
                            .ok_or_else(invalid)?;
                        if self.navigate(&tab, url.as_str(), false).is_err() {
                            return Ok(Some(
                                "Chromium could not open that address. Check the website and its connection.",
                            ));
                        }
                    }
                    Reload { .. } => {
                        let frame = tab.frame(&mut self.browser)?;
                        if text(&frame, "url").ok().is_some_and(|u| {
                            homelab_browser::website(&u, &self.scope).is_some()
                        }) {
                            tab.call(&mut self.browser, "Page.reload", json!({}))?;
                        }
                    }
                    Back { .. } | Forward { .. } => {
                        let h = tab.call(
                            &mut self.browser,
                            "Page.getNavigationHistory",
                            json!({}),
                        )?;
                        let Some(id) = self
                            .entry(&h, if matches!(cmd, Back { .. }) { -1 } else { 1 })
                        else {
                            return Ok(Some(
                                "There is no permitted history entry in that direction.",
                            ));
                        };
                        tab.call(
                            &mut self.browser,
                            "Page.navigateToHistoryEntry",
                            json!({"entryId":id}),
                        )?;
                    }
                    Devtools { .. } => {
                        return Ok(Some(
                            "Developer tools are available in a browser on the Windows PC.",
                        ));
                    }
                    Viewport { viewport, .. } => {
                        self.viewport.set(&mut self.browser, &self.tabs, viewport)?;
                        self.publish();
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(None)
    }
    pub(super) fn selected_tab(&mut self) -> io::Result<Tab> {
        self.sync(false)?;
        self.current()
    }
    pub(super) fn tab_command(
        &mut self,
        input: Command,
        operator: bool,
    ) -> io::Result<()> {
        if !operator
            && !matches!(
                &input,
                Command::List
                    | Command::Open { url: Some(_) }
                    | Command::Select { .. }
                    | Command::Close { .. }
            )
        {
            return Err(invalid());
        }
        if self.command(input, operator)?.is_some() && !operator {
            return Err(invalid());
        }
        Ok(())
    }
    pub(super) fn workspace(&mut self, input: Option<Command>) -> io::Result<Value> {
        let warning = if let Some(command) = input {
            self.command(command, true)?
        } else {
            None
        };
        // A site may close or replace a tab between enumeration and inspection.
        // The live panel polls again on an empty observation.
        self.strip(warning).or_else(|error| {
            super::owner::check()?;
            if self.browser.running()? {
                Ok(Value::Null)
            } else {
                Err(error)
            }
        })
    }
    fn strip(&mut self, warning: Option<&str>) -> io::Result<Value> {
        let pages = self.sync(false)?;
        let selected = self.current()?;
        let h =
            selected.call(&mut self.browser, "Page.getNavigationHistory", json!({}))?;
        let mut visible = self.tabs.iter().take(8).collect::<Vec<_>>();
        if visible.len() == 8 && !visible.iter().any(|t| t.id == selected.id) {
            visible[7] = &selected;
        }
        let mut items = Vec::new();
        for tab in visible {
            let p = pages
                .iter()
                .find(|p| p["targetId"] == tab.target)
                .ok_or_else(invalid)?;
            let url = p["url"]
                .as_str()
                .and_then(|u| homelab_browser::website(u, &self.scope));
            let title = if url.is_some() {
                p["title"].as_str().unwrap_or("")
            } else {
                ""
            };
            items.push(
                json!({"id":tab.id,"url":url.as_ref().map(|u|u.as_str()),"title":super::page::bounded(title,2048)}),
            );
        }
        let mut value = json!({"selectedId":selected.id,"viewport":self.viewport.current,"items":items,
            "canGoBack":self.entry(&h,-1).is_some(),"canGoForward":self.entry(&h,1).is_some()});
        if let Some(warning) = warning {
            value["warning"] = json!(warning);
        }
        Ok(value)
    }
    pub(super) fn navigate_current(&mut self, input: &str) -> io::Result<Value> {
        let url = homelab_browser::website(input, &self.scope).ok_or_else(invalid)?;
        self.sync(false)?;
        let tab = self.current()?;
        self.navigate(&tab, url.as_str(), true)?;
        let frame = tab.frame(&mut self.browser)?;
        let url = text(&frame, "url")? + frame["urlFragment"].as_str().unwrap_or("");
        let url = homelab_browser::website(&url, &self.scope).ok_or_else(invalid)?;
        Ok(json!({"url":url.as_str()}))
    }
}
