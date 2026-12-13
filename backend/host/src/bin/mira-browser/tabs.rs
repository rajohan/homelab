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
    /// Reload without what the browser kept of the page.
    Refresh {
        tab_id: Uuid,
    },
    /// Remove the site's cookies and stored data, then reload.
    Cookies {
        tab_id: Uuid,
    },
    /// Remove what the browser kept to load pages faster, then reload.
    Cache {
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
/// How long the operator must have left the browser alone before the view follows Mira.
const FOLLOW: Duration = Duration::from_secs(10);
pub(super) struct Tabs {
    pub(super) browser: Browser,
    pub(super) scope: String,
    pub(super) control: bool,
    pub(super) uploads: bool,
    pub(super) downloads: bool,
    /// The uploads given to pages, kept for as long as the browser runs.
    pub(super) staged: Vec<tempfile::TempDir>,
    tabs: Vec<Tab>,
    selected: Option<Uuid>,
    /// The tab Mira works in. It need not be the one on show: she works on while the
    /// operator looks at, or uses, another tab.
    model: Option<Uuid>,
    viewport: super::viewport::Setting,
}

fn text(value: &Value, key: &str) -> io::Result<String> {
    value[key].as_str().map(str::to_owned).ok_or_else(invalid)
}
impl Tab {
    fn shown(&self) -> homelab_browser::page::Tab {
        homelab_browser::page::Tab {
            id: self.id,
            session: self.session.clone(),
        }
    }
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
        let state = self.call(
            browser,
            "Runtime.evaluate",
            json!({"contextId":world["executionContextId"],"returnByValue":true,
            "expression":"({ready:document.readyState})"}),
        )?;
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
                || restored
                    .urls
                    .iter()
                    .flatten()
                    .any(|url| homelab_browser::website(url, scope).is_none())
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
        let mut this = Self {
            browser: Browser::open(network, saved, grant.mode == Mode::Control)?,
            scope: scope.clone(),
            control: grant.mode == Mode::Control,
            uploads: grant.uploads == Some(true),
            downloads: grant.downloads == Some(true),
            staged: Vec::new(),
            tabs: Vec::new(),
            selected: None,
            model: None,
            viewport: Default::default(),
        };
        let initial = this.targets()?;
        for url in urls {
            this.add(url.as_deref(), !restoring, true)?;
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
        let mut result = self.browser.call(
            None,
            "Target.getTargets",
            json!({"filter":[{"type":"page"},{"exclude":true}]}),
        )?;
        let Some(Value::Array(mut pages)) =
            result.get_mut("targetInfos").map(Value::take)
        else {
            return Err(invalid());
        };
        pages.retain(|v| v["type"] == "page");
        Ok(pages)
    }
    /// Shows the selected tab to the viewers and sends the operator's input to it.
    fn publish(&self) {
        if let Ok(tab) = self.current() {
            let (width, height) = self.viewport.dimensions();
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
        // Console and loading problems, which the model reads with its next observation.
        tab.call(&mut self.browser, "Runtime.enable", json!({}))?;
        tab.call(&mut self.browser, "Log.enable", json!({}))?;
        // Remembers focus in a frame of another site, which hides its fields.
        tab.call(
            &mut self.browser,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source":homelab_browser::page::WATCH,"worldName":"mira-input"}),
        )?;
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
    /// Makes a tab the one Mira works in. The view follows her only when that takes
    /// nothing from a person: nobody watches, or the tab on show was hers and the
    /// operator has left it alone for a while.
    fn work(&mut self, tab: &Tab) -> io::Result<()> {
        let hub = self.browser.hub().clone();
        let followed = self.model.is_none_or(|id| Some(id) == self.selected);
        // A tab the operator typed in last stays on show: they may still be typing there.
        let typing = self
            .tabs
            .iter()
            .find(|t| Some(t.id) == self.selected)
            .is_some_and(|shown| hub.human(&shown.session));
        self.model = Some(tab.id);
        if hub.watching() == 0 || (followed && !typing && hub.quiet(FOLLOW)) {
            if Some(tab.id) != self.selected {
                hub.moving();
            }
            self.activate(tab)?;
        }
        Ok(())
    }
    /// The tab an operation acts on: the one on show for the operator, Mira's own for her.
    pub(super) fn held(&self, operator: bool) -> io::Result<Tab> {
        if !operator
            && let Some(tab) = self.tabs.iter().find(|t| Some(t.id) == self.model)
        {
            return Ok(tab.clone());
        }
        self.current()
    }
    fn add(&mut self, url: Option<&str>, wait: bool, operator: bool) -> io::Result<Tab> {
        let allowed = url
            .map(|s| homelab_browser::website(s, &self.scope).ok_or_else(invalid))
            .transpose()?;
        let result = self.browser.call(
            None,
            "Target.createTarget",
            json!({"url":"about:blank"}),
        )?;
        let tab = self.attach(text(&result, "targetId")?)?;
        if operator {
            self.activate(&tab)?;
        } else {
            self.work(&tab)?;
        }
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
        self.viewport.settle(&mut self.browser, &self.tabs);
        for session in self.browser.hub().crashed() {
            self.revive(&session)?;
        }
        let targets = self.survey(allow_empty)?;
        self.browser
            .hub()
            .keep(|session| self.tabs.iter().any(|t| t.session == session));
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
                // A tab the page opened comes to the front, as it would in a window. One
                // that Mira's own tab opened behind the view becomes hers and stays there.
                let opener = page["openerId"].as_str();
                let hers = self
                    .held(false)
                    .ok()
                    .filter(|tab| Some(tab.target.as_str()) == opener);
                let tab = self.attach(target)?;
                match hers {
                    Some(mine) if Some(mine.id) != self.selected => {
                        self.model = Some(tab.id)
                    }
                    Some(_) => {
                        self.model = Some(tab.id);
                        self.activate(&tab)?;
                    }
                    None => self.activate(&tab)?,
                }
            }
        }
        if self.tabs.is_empty() && !allow_empty {
            self.add(None, false, true)?;
            targets = self.targets()?;
        }
        if !self.tabs.iter().any(|t| Some(t.id) == self.selected) {
            self.selected = self.tabs.first().map(|t| t.id);
        }
        // Mira has a tab of her own from the start, and takes the one on show when hers
        // is gone. The operator selecting another tab then leaves her where she was.
        if !self.tabs.iter().any(|t| Some(t.id) == self.model) {
            self.model = self.selected;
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
                self.add(url.as_deref(), !operator, operator)?;
            }
            Select { tab_id } | Close { tab_id } => {
                let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) else {
                    return Ok(Some(CHANGED));
                };
                let tab = self.tabs[index].clone();
                if matches!(cmd, Select { .. }) {
                    if operator {
                        self.browser.hub().present();
                        self.activate(&tab)?;
                    } else {
                        self.work(&tab)?;
                    }
                } else {
                    if self.tabs.len() == 1 {
                        return Ok(Some("Keep one browser tab open."));
                    }
                    if !operator {
                        // Mira does not close a tab under an operator who enters a
                        // secret there, and what they type next is not for its successor.
                        // The tab stays, and her next look at it says why.
                        if homelab_browser::page::shielded(self, &tab.shown()) {
                            return Ok(None);
                        }
                        if self.selected == Some(tab.id) {
                            self.browser.hub().moving();
                        }
                    }
                    self.browser.call(
                        None,
                        "Target.closeTarget",
                        json!({"targetId":tab.target}),
                    )?;
                    self.tabs.remove(index);
                    if self.model == Some(tab.id) {
                        self.model = None;
                    }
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
                    | Refresh { tab_id }
                    | Cookies { tab_id }
                    | Cache { tab_id }
                    | Back { tab_id }
                    | Forward { tab_id }
                    | Devtools { tab_id }
                    | Viewport { tab_id, .. } => *tab_id,
                    _ => unreachable!(),
                };
                if expected != tab.id {
                    return Ok(Some(CHANGED));
                }
                // Leaving or changing a page dismisses the dialog it waits in.
                self.browser.hub().dismiss(&tab.session);
                // What Mira saw of this tab no longer holds.
                if matches!(cmd, Viewport { .. }) {
                    for other in &self.tabs {
                        self.browser.hub().touch(&other.session);
                    }
                } else {
                    self.browser.hub().touch(&tab.session);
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
                    Reload { .. } | Refresh { .. } | Cookies { .. } | Cache { .. } => {
                        let frame = tab.frame(&mut self.browser)?;
                        if frame["url"]
                            .as_str()
                            .and_then(|url| homelab_browser::website(url, &self.scope))
                            .is_some()
                        {
                            use homelab_browser::page;
                            match cmd {
                                Cookies { .. } => {
                                    page::clear_cookies(&mut self.browser, &tab.session)?
                                }
                                Cache { .. } => {
                                    page::clear_cache(&mut self.browser, &tab.session)?
                                }
                                Refresh { .. } => {
                                    page::refresh(&mut self.browser, &tab.session)?
                                }
                                _ => {
                                    tab.call(
                                        &mut self.browser,
                                        "Page.reload",
                                        json!({}),
                                    )?;
                                }
                            }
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
        self.tab_for(true)
    }
    pub(super) fn tab_for(&mut self, operator: bool) -> io::Result<Tab> {
        self.sync(false)?;
        self.held(operator)
    }
    /// The tabs as the model is told of them: her own tab is the selected one.
    pub(super) fn listing(&mut self, operator: bool) -> io::Result<Value> {
        if operator {
            return self.workspace(None);
        }
        self.strip(None, false)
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
        self.strip(warning, true).or_else(|error| {
            super::owner::check()?;
            if self.browser.running()? {
                Ok(Value::Null)
            } else {
                Err(error)
            }
        })
    }
    fn strip(&mut self, warning: Option<&str>, operator: bool) -> io::Result<Value> {
        let pages = self.sync(false)?;
        let selected = self.held(operator)?;
        // A tab between two documents answers no question about its history. It has
        // none to step through until the new document is there, and the next look asks again.
        let h = selected
            .call(&mut self.browser, "Page.getNavigationHistory", json!({}))
            .unwrap_or_default();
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
                json!({"id":tab.id,"url":url.as_ref().map(|u|u.as_str()),"title":homelab_browser::page::bounded(title,2048)}),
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
        let pages = self.sync(false)?;
        let tab = self.held(false)?;
        // Mira does not take a tab away from an operator who enters a secret there. The
        // tab stays where it is, and its address tells her so. A page that waits in a
        // dialog answers no question about its frame: the browser's own list does.
        if homelab_browser::page::shielded(self, &tab.shown()) {
            let url = pages
                .iter()
                .find(|p| p["targetId"] == tab.target)
                .and_then(|p| p["url"].as_str())
                .and_then(|u| homelab_browser::website(u, &self.scope))
                .ok_or_else(invalid)?;
            return Ok(json!({"url":url.as_str()}));
        }
        self.browser.hub().dismiss(&tab.session);
        self.navigate(&tab, url.as_str(), true)?;
        let frame = tab.frame(&mut self.browser)?;
        let url = text(&frame, "url")? + frame["urlFragment"].as_str().unwrap_or("");
        let url = homelab_browser::website(&url, &self.scope).ok_or_else(invalid)?;
        Ok(json!({"url":url.as_str()}))
    }
}
