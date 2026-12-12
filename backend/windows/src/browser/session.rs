use super::{
    DesktopSession,
    authenticator::Authenticator,
    chrome::Chrome,
    download::Downloads,
    embed::Embed,
    page::{self, Page, Result},
    preview::Preview,
    ready_desktop,
    runtime::{self, Profile, guid},
    verification::Verification,
    viewport::Viewport,
    window::{self, Window},
};
use crate::view::{Surface, string, wide};
use homelab_browser::{files, page::Observation, wire::viewer::Clipboard};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{self, Write},
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::{
    Foundation::RECT,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow},
    },
};

type KeyEvent = (Option<Uuid>, super::shortcuts::Key);
const UNAVAILABLE: &str = "Browser action unavailable.";
type Popup = page::WindowRequest;
struct Navigation {
    request: Uuid,
    epoch: Uuid,
    until: Instant,
}
pub struct Session {
    pages: Vec<Page>,
    chrome: Option<Chrome>,
    verification: Option<Verification>,
    embed: Option<Embed>,
    environment: Option<ICoreWebView2Environment>,
    _profile: Option<Profile>,
    pub(super) window: Window,
    operator: super::operator::Operator,
    files_blocked: Option<Instant>,
    menu: super::menu::Menu,
    saves: Downloads,
    files: super::upload::Uploads,
    gestures: files::Gestures,
    transfers: files::Transfers,
    /// When the file controls of the tab on show were last kept alive.
    armed: Option<Instant>,
    changes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub stopped: Rc<Cell<bool>>,
    graphics_reset: Rc<Cell<bool>>,
    desktop: DesktopSession,
    checked: Instant,
    prompt: Option<Authenticator>,
    writable: bool,
    human: bool,
    operator_epoch: Option<Uuid>,
    foreground: Option<Uuid>,
    downloads: bool,
    uploads: bool,
    selected: usize,
    viewport: Viewport,
    layout: Option<(Viewport, RECT, bool)>,
    /// The tab Mira works in behind the one on show, and the view it was given.
    staged: Cell<Option<(Uuid, Viewport)>>,
    native: bool,
    toolbar: bool,
    preview: Preview,
    /// The tab and point of the model's last action, with a number that tells two apart.
    pointed: Option<(Uuid, f64, f64, u64)>,
    /// The tab Mira works in, which need not be the one on show.
    model: Option<Uuid>,
    /// What Mira last observed, spent by her next action.
    seen: Option<Observation>,
    /// The size and zoom her tab was drawn at when she observed it.
    seen_size: Option<(i32, i32, i64)>,
    /// What the operator last observed or chose a file in, spent by its transfer.
    chosen: Option<Observation>,
    /// The page the last protocol call went to, for calls that name a frame of it.
    called: Option<Uuid>,
    /// When the operator last gave input, and when a view of the browser was last asked for.
    touched: Option<Instant>,
    /// When the view last moved to another tab for Mira.
    moved: Option<Instant>,
    watched: Option<Instant>,
    keys: (mpsc::Sender<KeyEvent>, mpsc::Receiver<KeyEvent>),
    inspector: super::inspector::Inspector,
    popups: (mpsc::Sender<Popup>, mpsc::Receiver<Popup>),
    navigation: Option<Navigation>,
    warning: Option<String>,
    focus: u32,
}
impl Session {
    pub fn new(
        desktop: DesktopSession,
        changes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    ) -> Result<Self> {
        let window = Window::new()?;
        let saves = Downloads::new(window.pages, changes.clone());
        Ok(Self {
            pages: Vec::new(),
            chrome: None,
            verification: None,
            embed: None,
            environment: None,
            _profile: None,
            window,
            operator: Default::default(),
            files_blocked: None,
            menu: super::menu::Menu::new(),
            saves,
            files: Default::default(),
            gestures: Default::default(),
            transfers: Default::default(),
            armed: None,
            changes,
            stopped: Rc::new(Cell::new(false)),
            graphics_reset: Rc::new(Cell::new(false)),
            desktop,
            checked: Instant::now(),
            prompt: None,
            writable: false,
            human: false,
            operator_epoch: None,
            foreground: None,
            downloads: false,
            uploads: false,
            selected: 0,
            viewport: Viewport::default(),
            layout: None,
            staged: Cell::new(None),
            native: false,
            toolbar: false,
            preview: Preview::default(),
            pointed: None,
            model: None,
            seen: None,
            seen_size: None,
            chosen: None,
            called: None,
            touched: None,
            moved: None,
            watched: None,
            keys: mpsc::channel(),
            inspector: Default::default(),
            popups: mpsc::channel(),
            navigation: None,
            warning: None,
            focus: 0,
        })
    }
    fn selected(&self) -> Result<&Page> {
        self.pages
            .get(self.selected)
            .ok_or_else(|| UNAVAILABLE.into())
    }
    /// Lets go of every file the operator chose and of the one on its way.
    fn release_files(&mut self) {
        self.gestures.reset();
        self.chosen = None;
        self.transfers.cancel();
    }
    /// The operator has a file choice under way in a tab.
    fn picking(&self) -> bool {
        self.gestures.held(self.chosen.as_ref()).is_some()
    }
    /// The operator may use the browser, with Mira or alone.
    fn granted(&self) -> Result<()> {
        if self.operator_epoch.is_some()
            && self.writable
            && self.verification.is_none()
            && ready_desktop()? == self.desktop
        {
            Ok(())
        } else {
            Err(UNAVAILABLE.into())
        }
    }
    fn same(&self, data: &Value) -> Result<()> {
        self.granted()?;
        let page = self.selected()?;
        if guid(&data["tabId"])? != page.id
            || guid(&data["documentId"])? != page.document.get()
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }
    fn epoch(&self) -> Option<Uuid> {
        self.foreground
            .or_else(|| self.embed.as_ref().filter(|e| e.active()).map(|e| e.epoch))
    }
    // Streamed commands are bound to the server's operator grant. A local presentation
    // is required only for older hosts that did not send the grant's epoch.
    fn input_epoch(&self) -> Option<Uuid> {
        self.operator_epoch
            .or_else(|| self.epoch().filter(|_| self.window.visible_page()))
    }
    fn auth_pending(&mut self) -> bool {
        self.prompt.as_mut().is_some_and(Authenticator::pending)
    }
    fn new_page(&mut self) -> Result<Page> {
        if self.pages.len() >= 8 {
            return Err(UNAVAILABLE.into());
        }
        let env = self.environment.as_ref().ok_or(UNAVAILABLE)?;
        let view = match &self.window.stage {
            Some(stage) => match stage.create(env) {
                Ok(view) => view,
                Err(_) if self.pages.is_empty() => {
                    self.window.stage = None;
                    Surface::new(self.window.sites, env, None)?
                }
                Err(e) => return Err(e),
            },
            None => Surface::new(self.window.sites, env, None)?,
        };
        let page = Page::new(
            view,
            self.stopped.clone(),
            self.graphics_reset.clone(),
            self.popups.0.clone(),
        )?;
        // No document opens a file picker of this PC: the browser holds a chooser back
        // only while it reports on the page.
        page::devtools(&page.view.core, "Page.enable", json!({}))?;
        page::devtools(
            &page.view.core,
            "Page.setInterceptFileChooserDialog",
            json!({"enabled":true}),
        )?;
        page::devtools(
            &page.view.core,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source":page::INPUTS,"worldName":"mira-input"}),
        )?;
        page::devtools(
            &page.view.core,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source":homelab_browser::page::WATCH,"worldName":"mira-input"}),
        )?;
        super::shortcuts::listen(&page.view, Some(page.id), self.keys.0.clone())?;
        self.menu.listen(&page, self.window.pages)?;
        self.saves.listen(&page)?;
        self.files.listen(&page)?;
        super::problems::listen(&page)?;
        if self.prompt.is_none() {
            let mut pid = 0;
            unsafe { page.view.core.BrowserProcessId(&mut pid) }?;
            self.prompt = Authenticator::subscribe(pid).ok();
        }
        Ok(page)
    }
    fn add(&mut self, url: &str) -> Result<()> {
        if url != "about:blank" && !runtime::website(url) {
            return Err(UNAVAILABLE.into());
        }
        let page = self.new_page()?;
        if url != "about:blank" {
            unsafe { page.view.core.Navigate(&wide(url)) }?;
        }
        self.pages.push(page);
        self.select(self.pages.len() - 1)
    }
    fn fence(&mut self) {
        for p in &self.pages {
            p.document.set(Uuid::new_v4());
        }
        self.release_files();
        self.preview = Preview::default();
        self.layout = None;
        self.staged.set(None);
        // The page is laid out anew: the points of Mira's last look no longer hold.
        self.seen = None;
    }
    fn select(&mut self, n: usize) -> Result<()> {
        if n >= self.pages.len() {
            return Err(UNAVAILABLE.into());
        }
        self.operator.cancel()?;
        self.release_files();
        self.selected = n;
        self.layout = None;
        self.staged.set(None);
        self.preview = Preview::default();
        let model = self.pages.get(self.model_index()).map(|p| p.id);
        for (i, p) in self.pages.iter().enumerate() {
            unsafe {
                p.view
                    .controller
                    .SetIsVisible(i == n || Some(p.id) == model)
            }?;
        }
        self.resize()?;
        Ok(())
    }
    /// The size and zoom Mira's tab is drawn at. Either one places the page's content
    /// anew when it changes.
    fn model_size(&self) -> Option<(i32, i32, i64)> {
        let page = self.pages.get(self.model_index())?;
        let mut bounds = Default::default();
        let mut zoom = 1.0;
        unsafe {
            page.view.controller.Bounds(&mut bounds).ok()?;
            page.view.controller.ZoomFactor(&mut zoom).ok()?;
        }
        Some((
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            (zoom * 1000.0).round() as i64,
        ))
    }
    /// Keeps Mira's tab drawn at the size of the one on show, without showing it.
    fn stage_model(&self) -> Result<()> {
        let (Some(page), Some(shown)) = (
            self.pages.get(self.model_index()),
            self.pages.get(self.selected),
        ) else {
            return Ok(());
        };
        if page.id != shown.id {
            let mut bounds = Default::default();
            unsafe {
                shown.view.controller.Bounds(&mut bounds)?;
                page.view.controller.SetBounds(bounds)?;
                page.view.controller.SetIsVisible(true)?;
            }
            if self.staged.get() != Some((page.id, self.viewport)) {
                self.viewport
                    .emulate(page, self.epoch().is_some() && self.native)?;
                self.staged.set(Some((page.id, self.viewport)));
            }
        } else {
            self.staged.set(None);
        }
        Ok(())
    }
    /// Mira takes a tab as hers. The view follows only when nobody watches, or when it
    /// was on her tab and the operator has left the browser alone for ten seconds.
    fn work(&mut self, id: Uuid) -> Result<()> {
        let index = self
            .pages
            .iter()
            .position(|p| p.id == id)
            .ok_or(UNAVAILABLE)?;
        let followed = self.model_index() == self.selected;
        // Keys in the window on the PC are counted when asked for: ask before judging
        // whether the operator is at work in the tab on show.
        if let Ok(shown) = self.selected().map(|shown| shown.id.to_string()) {
            homelab_browser::page::Workspace::generation(self, &shown);
        }
        let recent = |at: Option<Instant>, time| {
            at.is_some_and(|at: Instant| at.elapsed() < Duration::from_secs(time))
        };
        let watching = self.epoch().is_some() || recent(self.watched, 5);
        // A tab the operator typed in last stays on show: they may still be typing there.
        let typing = self.selected().is_ok_and(|shown| shown.human.get());
        self.model = Some(id);
        if self.window.stage.is_none()
            || !watching
            || followed && !typing && !recent(self.touched, 10)
        {
            if index != self.selected {
                self.moved = Some(Instant::now());
            }
            self.select(index)
        } else {
            self.stage_model()
        }
    }
    fn initialize(&mut self, data: &Value) -> Result<Value> {
        if self.environment.is_some() || data["origins"] != json!(["connected-web"]) {
            return Err(UNAVAILABLE.into());
        }
        self.writable = match data["mode"].as_str() {
            Some("control") => true,
            Some("view") => false,
            _ => return Err(UNAVAILABLE.into()),
        };
        self.uploads = self.writable
            && data
                .get("uploads")
                .map(|v| v.as_bool().ok_or(UNAVAILABLE))
                .transpose()?
                .unwrap_or(false);
        self.downloads = self.writable
            && data
                .get("downloads")
                .map(|v| v.as_bool().ok_or(UNAVAILABLE))
                .transpose()?
                .unwrap_or(false);
        let first = data["initialUrl"].as_str().ok_or(UNAVAILABLE)?;
        if first != "about:blank" && !runtime::website(first) {
            return Err(UNAVAILABLE.into());
        }
        let mut urls = vec![first];
        let mut selected = 0;
        if let Some(saved) = data.get("restoredTabs") {
            let tabs = saved["urls"]
                .as_array()
                .filter(|v| (1..=8).contains(&v.len()))
                .ok_or(UNAVAILABLE)?;
            selected = saved["selected"]
                .as_u64()
                .filter(|v| *v < (tabs.len() as u64))
                .ok_or(UNAVAILABLE)? as usize;
            urls.clear();
            for v in tabs {
                if v.is_null() {
                    urls.push("about:blank");
                } else {
                    urls.push(
                        v.as_str()
                            .filter(|s| runtime::website(s))
                            .ok_or(UNAVAILABLE)?,
                    );
                }
            }
        }
        super::upload::recover()?;
        let profile = Profile::open(data)?;
        self.environment = Some(runtime::environment(&profile.path)?);
        self._profile = Some(profile);
        for url in urls {
            self.add(url)?;
        }
        self.select(selected)?;
        // Mira has a tab of her own from the start.
        self.model = self.pages.get(selected).map(|p| p.id);
        Ok(json!({"version":1,"driver":"chromium-live-3"}))
    }
    fn resize(&mut self) -> Result<()> {
        if self.pages.is_empty() {
            return Ok(());
        }
        let detached = self.foreground.is_some();
        let embedded = self.embed.as_ref().is_some_and(Embed::active);
        let height = self
            .chrome
            .as_ref()
            .filter(|_| detached)
            .map(|chrome| {
                (chrome.height.get()
                    * unsafe { GetDpiForWindow(self.window.host) } as i32
                    + 95)
                    / 96
            })
            .unwrap_or(0);
        let area = self.window.layout(detached, height, embedded)?;
        if let Some(chrome) = &self.chrome {
            let mut visible = Default::default();
            unsafe {
                chrome.view.controller.IsVisible(&mut visible)?;
                if visible.as_bool() != detached {
                    chrome.view.controller.SetIsVisible(detached)?;
                }
            }
            if detached {
                let bounds = window::bounds(self.window.controls)?;
                let mut current = Default::default();
                unsafe { chrome.view.controller.Bounds(&mut current)? };
                if (current.left, current.top, current.right, current.bottom)
                    != (bounds.left, bounds.top, bounds.right, bounds.bottom)
                {
                    chrome.view.set_bounds(bounds)?;
                }
            }
        }
        if area.right <= 0 || area.bottom <= 0 {
            return Ok(());
        }
        let direct = self.epoch().is_some() && self.native;
        if direct && self.viewport.follows() {
            let mut zoom = 1.;
            unsafe {
                self.pages[self.selected]
                    .view
                    .controller
                    .ZoomFactor(&mut zoom)
            }?;
            self.viewport = Viewport::matched(
                area,
                unsafe { GetDpiForWindow(self.window.pages) },
                zoom,
            );
        }
        self.viewport.layout(
            &self.pages[self.selected],
            area,
            direct,
            detached || embedded,
            self.window.stage.as_ref(),
            &mut self.layout,
        )?;
        self.stage_model()
    }
    fn workspace(&self) -> Result<Value> {
        Ok(json!(self.workspace_tabs(self.selected)?))
    }
    /// The tab strip, with the tab at this place as the selected one.
    fn workspace_tabs(&self, at: usize) -> Result<homelab_browser::wire::tabs::Tabs> {
        use homelab_browser::wire::tabs::{Tab, Tabs};
        let page = self.pages.get(at).ok_or(UNAVAILABLE)?;
        let (mut back, mut forward) = (Default::default(), Default::default());
        unsafe {
            page.view.core.CanGoBack(&mut back)?;
            page.view.core.CanGoForward(&mut forward)?;
        }
        let items = self
            .pages
            .iter()
            .map(|p| {
                let url = p.source()?;
                let allowed = runtime::website(&url);
                let title = if allowed {
                    homelab_browser::page::bounded(
                        &string(|s| unsafe { p.view.core.DocumentTitle(s) })?,
                        2048,
                    )
                    .to_owned()
                } else {
                    String::new()
                };
                Ok(Tab {
                    id: p.id,
                    url: allowed.then_some(url),
                    title,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Tabs {
            detached: Some(self.foreground.is_some()),
            selected_id: page.id,
            viewport: Some(serde_json::from_value(self.viewport.value())?),
            can_go_back: Some(back.as_bool()),
            can_go_forward: Some(forward.as_bool()),
            items,
            // Told where the server's view shows its notice: Mira found the tab closed to her.
            warning: page.shield.get().then(|| {
                "Mira cannot see this tab while you enter a password or code.".into()
            }),
        })
    }
    fn checked_command(&self, cmd: &Value) -> Result<Value> {
        let action = cmd["action"].as_str().ok_or(UNAVAILABLE)?;
        let mut result = json!({"action":action});
        if action == "open" {
            if self.pages.len() >= 8 {
                return Err(UNAVAILABLE.into());
            }
        } else {
            let id = guid(&cmd["tabId"])?;
            if !self.pages.iter().any(|p| p.id == id)
                || !matches!(action, "select" | "close") && self.selected()?.id != id
            {
                return Err(UNAVAILABLE.into());
            }
            result["tabId"] = id.to_string().into();
        }
        if action == "navigate" || action == "open" && cmd.get("url").is_some() {
            result["url"] = cmd["url"]
                .as_str()
                .filter(|u| runtime::website(u))
                .ok_or(UNAVAILABLE)?
                .into();
        }
        if !matches!(
            action,
            "open"
                | "close"
                | "select"
                | "back"
                | "forward"
                | "navigate"
                | "reload"
                | "refresh"
                | "cookies"
                | "cache"
        ) {
            return Err(UNAVAILABLE.into());
        }
        Ok(result)
    }
    fn select_or_close(&mut self, id: Uuid, close: bool) -> Result<()> {
        let index = self
            .pages
            .iter()
            .position(|p| p.id == id)
            .ok_or(UNAVAILABLE)?;
        if !close {
            return self.select(index);
        }
        if self.pages.len() > 1 {
            let previous = self.selected()?.id;
            self.pages.remove(index);
            let next = self
                .pages
                .iter()
                .position(|p| p.id == previous)
                .unwrap_or(self.pages.len() - 1);
            // Mira takes the tab on show when hers is gone.
            if !self.pages.iter().any(|p| Some(p.id) == self.model) {
                self.model = self.pages.get(next).map(|p| p.id);
            }
            self.select(next)?;
        }
        Ok(())
    }
    fn command(&mut self, cmd: &Value) -> Result<()> {
        self.granted()?;
        if self.auth_pending() {
            return Err(UNAVAILABLE.into());
        }
        if cmd == &json!({"action":"list"}) {
            return Ok(());
        }
        let cmd = self.checked_command(cmd)?;
        self.operator.cancel()?;
        self.touched = Some(Instant::now());
        if !matches!(cmd["action"].as_str(), Some("open" | "select" | "close")) {
            self.selected()?.touch();
        }
        match cmd["action"].as_str().ok_or(UNAVAILABLE)? {
            "open" => self.add(cmd["url"].as_str().unwrap_or("about:blank")),
            "select" | "close" => {
                self.select_or_close(guid(&cmd["tabId"])?, cmd["action"] == "close")
            }
            action @ ("refresh" | "cookies" | "cache") => {
                let tab = self.selected()?.id.to_string();
                match action {
                    "cookies" => homelab_browser::page::clear_cookies(self, &tab)?,
                    "cache" => homelab_browser::page::clear_cache(self, &tab)?,
                    _ => homelab_browser::page::refresh(self, &tab)?,
                }
                Ok(())
            }
            action => {
                let core = &self.selected()?.view.core;
                unsafe {
                    match action {
                        "navigate" => {
                            core.Navigate(&wide(cmd["url"].as_str().ok_or(UNAVAILABLE)?))?
                        }
                        "reload" => core.Reload()?,
                        "back" => core.GoBack()?,
                        "forward" => core.GoForward()?,
                        _ => return Err(UNAVAILABLE.into()),
                    }
                }
                Ok(())
            }
        }
    }
    fn detach(&mut self) -> Result<()> {
        if let Some(e) = self.embed.take() {
            e.detach(&self.window)?;
        }
        self.native = false;
        self.layout = None;
        self.staged.set(None);
        Ok(())
    }
    fn reset_local(&mut self) -> Result<()> {
        self.operator.cancel()?;
        self.files_blocked = None;
        self.detach()?;
        self.release_files();
        self.inspector.close()?;
        for p in &self.pages {
            use webview2_windows::core::Interface;
            unsafe {
                let core = p.view.core.cast::<ICoreWebView2_9>()?;
                let mut open = Default::default();
                core.IsDefaultDownloadDialogOpen(&mut open)?;
                if open.as_bool() {
                    core.CloseDefaultDownloadDialog()?;
                }
            }
        }
        self.menu.current.set(None);
        self.saves.present(Uuid::nil(), None);
        self.verification = None;
        self.navigation = None;
        self.foreground = None;
        self.preview = Preview::default();
        self.window.hide();
        self.resize()
    }
    fn verify(&mut self, id: Uuid) -> Result<()> {
        if self.foreground.is_none() || self.operator_epoch.is_none() || !self.writable {
            return Err(UNAVAILABLE.into());
        }
        if self.verification.as_ref().is_some_and(|v| v.id == id) {
            return Ok(());
        }
        self.release_files();
        self.verification = None;
        match Verification::open(&self.window, id) {
            Ok(verification) => self.verification = Some(verification),
            Err(_) => {
                self.warning =
                    Some("Open the verification dialog in the chat to continue.".into())
            }
        }
        Ok(())
    }
    /// What the operator's own tools read of the tab on show.
    fn read_page(
        &mut self,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        if data != &json!({"operator":true})
            || self.granted().is_err()
            || self.transfers.busy()
            || self.auth_pending()
        {
            return Err(UNAVAILABLE.into());
        }
        let deadline = queued + Duration::from_secs(10);
        let page = self.pages.get(self.selected).ok_or(UNAVAILABLE)?;
        let (id, doc, source) = (page.id, page.document.get(), page.source()?);
        let website = runtime::website(&source);
        if !page.loaded.get() || !website && source != "about:blank" {
            return Err(UNAVAILABLE.into());
        }
        let current = |session: &Self| {
            !session.stopped.get()
                && session.changes.load(std::sync::atomic::Ordering::Acquire) == version
                && Instant::now() < deadline
                && ready_desktop().ok() == Some(session.desktop)
        };
        if !current(self) {
            return Err(UNAVAILABLE.into());
        }
        self.chosen = None;
        let (result, seen) = homelab_browser::page::observe(self, true)?;
        let page = self.pages.get(self.selected).ok_or(UNAVAILABLE)?;
        if page.id != id
            || page.document.get() != doc
            || page.source()? != source
            || !current(self)
            || self.auth_pending()
        {
            return Err(UNAVAILABLE.into());
        }
        self.chosen = seen;
        Ok(result)
    }
    /// What Mira is shown of her tab: its picture, outline and element references.
    fn model_observe(
        &mut self,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        if data != &json!({}) && data != &json!({"operator":false}) {
            return Err(UNAVAILABLE.into());
        }
        self.seen = None;
        self.model_reading(queued, version)?;
        let (result, seen) = homelab_browser::page::observe(self, false)?;
        self.model_reading(queued, version)?;
        self.seen = seen;
        self.seen_size = self.model_size();
        Ok(result)
    }
    fn page_of(&self, session: &str) -> std::io::Result<&Page> {
        self.pages
            .iter()
            .find(|p| p.id.to_string() == session)
            .ok_or_else(homelab_browser::page::invalid)
    }
    /// Mira's tab, or the one on show while she has none of her own.
    fn model_index(&self) -> usize {
        // Without a composition surface a tab cannot be drawn out of sight.
        self.pages
            .iter()
            .position(|p| Some(p.id) == self.model)
            .filter(|_| self.window.stage.is_some())
            .unwrap_or(self.selected)
    }
    fn model_control(&mut self, queued: Instant, version: u64) -> Result<()> {
        if !self.writable {
            return Err(UNAVAILABLE.into());
        }
        self.model_reading(queued, version)
    }
    /// What Mira needs to look at a page, also in a session she may only view.
    fn model_reading(&mut self, queued: Instant, version: u64) -> Result<()> {
        if self.transfers.busy() {
            return Err(UNAVAILABLE.into());
        }
        self.model_session(queued, version)
    }
    fn model_session(&mut self, queued: Instant, version: u64) -> Result<()> {
        if self.human
            || self.stopped.get()
            || self.changes.load(std::sync::atomic::Ordering::Acquire) != version
            || Instant::now() >= queued + Duration::from_secs(10)
            || self.verification.is_some()
            || self.auth_pending()
            || ready_desktop()? != self.desktop
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }
    /// An address Mira may open: any website, as in the server browser.
    fn model_address(&self, value: &Value) -> Result<url::Url> {
        let raw = value
            .as_str()
            .filter(|s| runtime::website(s))
            .ok_or(UNAVAILABLE)?;
        Ok(url::Url::parse(raw)?)
    }
    fn model_navigate(
        &mut self,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        if data != &json!({"url":data["url"]}) {
            return Err(UNAVAILABLE.into());
        }
        self.seen = None;
        self.model_control(queued, version)?;
        let mut target = self.model_address(&data["url"])?;
        let page = self.pages.get(self.model_index()).ok_or(UNAVAILABLE)?;
        // Mira does not take a tab away from an operator who enters a secret there. The
        // tab stays where it is, and its address tells her so.
        let tab = homelab_browser::page::Tab {
            id: page.id,
            session: page.id.to_string(),
        };
        if homelab_browser::page::shielded(self, &tab) {
            let page = self.pages.get(self.model_index()).ok_or(UNAVAILABLE)?;
            return Ok(json!({"url":page.source()?}));
        }
        let page = self.pages.get(self.model_index()).ok_or(UNAVAILABLE)?;
        page.go_to(&target)?;
        self.preview = Preview::default();
        self.model_control(queued, version)?;
        target.set_query(None);
        target.set_fragment(None);
        Ok(json!({"url":target.as_str()}))
    }
    fn model_tabs(
        &mut self,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        let input = &data["input"];
        self.seen = None;
        if input == &json!({"action":"list"}) {
            return self.model_observe(&json!({}), queued, version);
        }
        if data != &json!({"operator":false,"input":input})
            && data != &json!({"input":input})
        {
            return Err(UNAVAILABLE.into());
        }
        self.model_control(queued, version)?;
        let action = input["action"].as_str().ok_or(UNAVAILABLE)?;
        if action == "open" && input == &json!({"action":"open","url":input["url"]}) {
            self.model_address(&input["url"])?;
            let page = self.new_page()?;
            // Controller construction pumps its owning thread. Recheck both the
            // target and the grant before the new WebView makes a request.
            let target = self.model_address(&input["url"])?;
            self.model_control(queued, version)?;
            page.go_to(&target)?;
            let id = page.id;
            self.pages.push(page);
            self.work(id)?;
        } else if matches!(action, "select" | "close")
            && input == &json!({"action":action,"tabId":input["tabId"]})
        {
            let id = guid(&input["tabId"])?;
            if action == "select" {
                self.work(id)?;
            } else {
                // Mira does not close a tab under an operator who enters a secret there.
                // The tab stays, and her next look at it says why.
                let tab = homelab_browser::page::Tab {
                    id,
                    session: id.to_string(),
                };
                if !homelab_browser::page::shielded(self, &tab) {
                    self.select_or_close(id, true)?;
                }
            }
        } else {
            return Err(UNAVAILABLE.into());
        }
        self.model_observe(&json!({}), queued, version)
    }
    pub fn dispatch(
        &mut self,
        method: &str,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        if method == "initialize" {
            let result = self.initialize(data);
            if result.is_err() {
                self.stopped.set(true);
            }
            return result;
        }
        self.selected()?;
        if self.transfers.busy()
            && !matches!(
                method,
                "preview"
                    | "control"
                    | "fileGesture"
                    | "uploadPart"
                    | "uploadFinish"
                    | "downloadPart"
                    | "downloadFinish"
                    | "verificationChanged"
            )
            && !(method == "workspace" && data.get("input").is_none())
        {
            // Nothing of Mira's reaches a page while a file is on its way.
            if method == "act" {
                self.seen = None;
                return Ok(json!({"effect":"stale"}));
            }
            return Err(UNAVAILABLE.into());
        }
        match method {
            "observe" if data["operator"] == true => {
                self.read_page(data, queued, version)
            }
            "observe" => self.model_observe(data, queued, version),
            "act" => {
                self.model_control(queued, version)?;
                let id = self.pages.get(self.model_index()).ok_or(UNAVAILABLE)?.id;
                // Her presses in the tab on show are not the operator's: no file
                // control of the PC answers them.
                if id == self.selected()?.id {
                    self.saves.present(id, None);
                    self.files_blocked =
                        Some(Instant::now() + Duration::from_millis(1800));
                }
                let held = self.gestures.held(self.chosen.as_ref());
                // A window or browser area that changed size or zoom since she looked lays
                // the page out anew: what she saw is not where things are.
                if self.model_size() != self.seen_size {
                    self.seen = None;
                }
                match self.seen.take() {
                    Some(seen) => {
                        let before = person_input();
                        let done = seen.act(self, data.clone(), held)?;
                        // Her own keys and presses are not the operator's. The page
                        // counts both alike, but only a person's reach the PC itself:
                        // if it saw any while this window was in front, the operator
                        // used the tab during her action, and it stays theirs.
                        let front = unsafe { GetForegroundWindow() };
                        let operator = id == self.selected()?.id
                            && person_input() != before
                            && [self.window.pages, self.window.host]
                                .iter()
                                .any(|w| unsafe { GetAncestor(*w, GA_ROOT) } == front);
                        if let Some(page) = self.pages.iter().find(|p| p.id == id) {
                            page.inputs.set(page.received().map(|r| r.0));
                            if operator {
                                page.touch();
                            }
                        }
                        if operator {
                            self.touched = Some(Instant::now());
                        }
                        Ok(done)
                    }
                    // The operator's own work replaced it: the model observes again.
                    None => Ok(json!({"effect":"stale"})),
                }
            }
            "tabs" => self.model_tabs(data, queued, version),
            "navigate" => self.model_navigate(data, queued, version),
            "control" => {
                let next = data["human"].as_bool().ok_or(UNAVAILABLE)?;
                if next && !self.writable {
                    return Err(UNAVAILABLE.into());
                }
                // The operator's grant holds whether Mira works beside them or is paused.
                let next_epoch = data
                    .get("epoch")
                    .map(guid)
                    .transpose()?
                    .filter(|_| self.writable);
                let reply = json!({"ok":true});
                if self.human != next || self.operator_epoch != next_epoch {
                    self.operator.cancel()?;
                    self.release_files();
                }
                if self.human != next {
                    self.seen = None;
                }
                // What a page reported while its operator typed may hold what they typed.
                // None of it is kept for the model.
                if self.human && !next {
                    for page in &self.pages {
                        page.problems.borrow_mut().take();
                    }
                }
                self.human = next;
                self.operator_epoch = next_epoch;
                Ok(reply)
            }
            "fileGesture" => {
                if self
                    .files_blocked
                    .is_some_and(|until| Instant::now() < until)
                {
                    return Ok(Value::Null);
                }
                if self.granted().is_err() || self.auth_pending() || self.transfers.busy()
                {
                    return Ok(Value::Null);
                }
                // No grant lets the choices of a viewer who left go.
                let epoch = data.get("epoch").filter(|e| !e.is_null());
                let epoch = epoch.map(guid).transpose()?;
                if epoch.is_some()
                    && epoch != self.operator_epoch
                    && epoch != self.epoch()
                {
                    return Ok(Value::Null);
                }
                let mut gestures = std::mem::take(&mut self.gestures);
                let mut chosen = self.chosen.take();
                let sampled = gestures.sample(self, epoch, &mut chosen);
                self.gestures = gestures;
                self.chosen = chosen;
                let Ok(result) = sampled else {
                    // Navigation can replace the document during sampling. Discard
                    // the old file references and arm again on the next sample.
                    self.gestures.reset();
                    self.chosen = None;
                    return Ok(Value::Null);
                };
                if result.pointer("/fileRequest/destination") == Some(&json!("chat")) {
                    self.warning =
                        Some("Confirm the selected file in your Homelab chat.".into());
                }
                Ok(result)
            }
            "uploadBegin" | "uploadPart" | "uploadFinish" | "downloadBegin"
            | "downloadPart" | "downloadFinish" => {
                let download = method.starts_with("download");
                // Mira saves a link she observed, the operator one they chose.
                let model = method == "downloadBegin" && data.get("chatOrigin").is_some();
                let begins = matches!(method, "uploadBegin" | "downloadBegin");
                let live = |session: &mut Self| {
                    !session.stopped.get()
                        && session.writable
                        && session.verification.is_none()
                        && !session.auth_pending()
                        && ready_desktop().ok() == Some(session.desktop)
                        && session.changes.load(std::sync::atomic::Ordering::Acquire)
                            == version
                };
                let allowed = if model {
                    self.model_session(queued, version).is_ok()
                } else {
                    !begins || self.granted().is_ok()
                };
                if !allowed
                    || !live(self)
                    || (if download {
                        !self.downloads
                    } else {
                        !self.uploads
                    })
                {
                    self.transfers.cancel();
                    return Err(UNAVAILABLE.into());
                }
                let mut transfers = std::mem::take(&mut self.transfers);
                let result =
                    (|| -> io::Result<Value> {
                        let input = data.clone();
                        match method {
                            "uploadBegin" => transfers
                                .start_upload(&*self, serde_json::from_value(input)?),
                            "uploadPart" => transfers
                                .upload_part(&*self, serde_json::from_value(input)?),
                            "uploadFinish" if input == json!({}) => {
                                let seen = self.chosen.take();
                                // A file given to the page can change it without a
                                // navigation: what Mira saw before no longer holds.
                                self.seen = None;
                                transfers.finish_upload(
                                    self,
                                    seen.ok_or_else(homelab_browser::page::invalid)?,
                                )
                            }
                            "downloadBegin" => {
                                let seen = if model {
                                    self.seen.take()
                                } else {
                                    self.chosen.take()
                                };
                                transfers.start_download(
                                    self,
                                    seen.ok_or_else(homelab_browser::page::invalid)?,
                                    serde_json::from_value(input)?,
                                )
                            }
                            "downloadPart" => transfers
                                .download_part(&*self, serde_json::from_value(input)?),
                            "downloadFinish" if input == json!({}) => {
                                transfers.finish_download()
                            }
                            _ => Err(homelab_browser::page::invalid()),
                        }
                    })();
                self.transfers = transfers;
                if result.is_err() || !live(self) {
                    self.transfers.cancel();
                    return Err(UNAVAILABLE.into());
                }
                Ok(result?)
            }
            "workspace" => {
                if let Some(cmd) = data.get("input") {
                    self.command(cmd)?;
                    if self.foreground.is_some() && self.window.visible_page() {
                        if cmd["action"] == "open" && cmd.get("url").is_none() {
                            if let Some(chrome) = &self.chrome {
                                unsafe {
                                    chrome.view.controller.MoveFocus(
                                        COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                                    )
                                }?;
                                self.focus = self.focus.wrapping_add(1);
                            }
                        } else {
                            unsafe {
                                self.selected()?.view.controller.MoveFocus(
                                    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                                )
                            }?;
                        }
                    }
                }
                self.workspace()
            }
            "preview" => {
                if ready_desktop()? != self.desktop {
                    return Err(UNAVAILABLE.into());
                }
                self.watched = Some(Instant::now());
                let prompting = self.human && self.auth_pending();
                let mut frame =
                    self.preview
                        .poll(&self.pages[self.selected], data, prompting)?;
                if let Some((tab, x, y, serial)) = self.pointed
                    && tab == self.pages[self.selected].id
                {
                    frame["agent"] = json!({"x":x,"y":y,"serial":serial});
                }
                if self.changes.load(std::sync::atomic::Ordering::Acquire) != version
                    || ready_desktop()? != self.desktop
                {
                    return Err(UNAVAILABLE.into());
                }
                Ok(frame)
            }
            "operatorForeground" => {
                self.same(data)?;
                if self.auth_pending() {
                    return Err(UNAVAILABLE.into());
                }
                let epoch = guid(&data["epoch"])?;
                let opener = unsafe {
                    if self.embed.as_ref().is_some_and(Embed::active) {
                        GetAncestor(self.window.pages, GA_ROOT)
                    } else {
                        GetForegroundWindow()
                    }
                };
                self.detach()?;
                // Use the operator's foreground grant before the first chrome WebView
                // starts. Never move focus back if they switch windows while it loads.
                self.foreground = Some(epoch);
                self.native = true;
                let prepared = (|| -> Result<bool> {
                    let activated = self.window.foreground(opener)?;
                    if self.chrome.is_none() {
                        let height = (92
                            * unsafe { GetDpiForWindow(self.window.host) } as i32
                            + 95)
                            / 96;
                        self.window.layout(true, height, false)?;
                        let chrome = Chrome::new(
                            self.window.controls,
                            self.environment.as_ref().ok_or(UNAVAILABLE)?,
                        )?;
                        super::shortcuts::listen(
                            &chrome.view,
                            None,
                            self.keys.0.clone(),
                        )?;
                        self.chrome = Some(chrome);
                    }
                    self.same(data)?;
                    self.fence();
                    self.resize()?;
                    Ok(activated && self.window.visible_page())
                })();
                let focused = match prepared {
                    Ok(focused) => focused,
                    Err(error) => {
                        self.reset_local()?;
                        return Err(error);
                    }
                };
                if focused {
                    unsafe {
                        self.selected()?
                            .view
                            .controller
                            .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                    }?;
                }
                Ok(json!({"ok":true,"focused":focused}))
            }
            "operatorEmbed" => {
                self.granted()?;
                let epoch = guid(&data["epoch"])?;
                let ticket = data.get("ticket").map(guid).transpose()?;
                let takeover = data
                    .get("takeover")
                    .map(|b| b.as_bool().ok_or(UNAVAILABLE))
                    .transpose()?
                    .unwrap_or(false);
                if ticket.is_some() && takeover {
                    return Err(UNAVAILABLE.into());
                }
                if ticket.is_none() {
                    self.same(data)?;
                }
                let p = self.selected()?;
                let (id, doc) = (p.id, p.document.get());
                if self.foreground.is_some() && !takeover {
                    return Ok(
                        json!({"ticket":ticket.unwrap_or(Uuid::nil()),"presentation":"detached","tabId":id,"documentId":doc}),
                    );
                }
                if self
                    .embed
                    .as_ref()
                    .is_some_and(|e| e.expired() || e.epoch != epoch && ticket.is_none())
                {
                    self.detach()?;
                }
                if let Some(prior) = ticket {
                    self.embed
                        .as_mut()
                        .ok_or(UNAVAILABLE)?
                        .renew(prior, epoch)?;
                } else if self.embed.is_none() {
                    if self.auth_pending() {
                        return Err(UNAVAILABLE.into());
                    }
                    self.embed = Some(Embed::offer(epoch)?);
                } else {
                    return Err(UNAVAILABLE.into());
                }
                Ok(self.embed.as_ref().ok_or(UNAVAILABLE)?.response(id, doc))
            }
            "operatorInput" => {
                self.same(data)?;
                let epoch = guid(&data["epoch"])?;
                if self.input_epoch() != Some(epoch)
                    || self.auth_pending()
                    || self.picking()
                {
                    return Err(UNAVAILABLE.into());
                }
                self.chosen = None;
                let idx = self.selected;
                let page = &self.pages[idx];
                page.touch();
                self.touched = Some(Instant::now());
                let size = self.preview.size(page)?;
                let display = page.presentation.get();
                let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
                let doc = page.document.get();
                self.saves.present(page.id, None);
                let current = || {
                    page.document.get() == doc
                        && self.changes.load(std::sync::atomic::Ordering::Acquire)
                            == version
                        && (self.operator_epoch == Some(epoch)
                            || self.window.visible_page()
                                && self.embed.as_ref().is_none_or(|e| !e.expired()))
                        && ready_desktop().ok() == Some(self.desktop)
                };
                let mut result = self.operator.input(
                    page,
                    &data["input"],
                    size,
                    display,
                    epoch,
                    current,
                )?;
                if let Some(args) = data.get("preview")
                    && current()
                    && let Ok(frame) = self.preview.poll(page, args, false)
                    && current()
                {
                    result["preview"] = frame;
                }
                Ok(result)
            }
            "clipboard" | "operatorClipboard" => {
                let command = if method == "operatorClipboard" {
                    self.same(data)?;
                    &data["command"]
                } else {
                    self.granted()?;
                    data
                };
                // What was copied or pasted at the old picture is not for a tab the view
                // just moved to for Mira.
                if self.picking()
                    || self.auth_pending()
                    || self
                        .moved
                        .is_some_and(|at| at.elapsed() < Duration::from_millis(1500))
                {
                    return Err(UNAVAILABLE.into());
                }
                let page = self.selected()?;
                let doc = page.document.get();
                let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
                // Selecting all and reading an image need no window on this PC.
                if matches!(command["kind"].as_str(), Some("select" | "image")) {
                    let command = Clipboard::deserialize(command)
                        .ok()
                        .filter(Clipboard::valid)
                        .ok_or("Invalid clipboard action")?;
                    let tab = page.id.to_string();
                    page.touch();
                    let reply = homelab_browser::page::clipboard(self, &tab, command);
                    if self.granted().is_err()
                        || self.selected()?.document.get() != doc
                        || self.changes.load(std::sync::atomic::Ordering::Acquire)
                            != version
                    {
                        return Err(UNAVAILABLE.into());
                    }
                    return Ok(reply);
                }
                let current = || {
                    self.granted().is_ok()
                        && self.window.visible_page()
                        && self.epoch().is_some()
                        && page.document.get() == doc
                        && self.changes.load(std::sync::atomic::Ordering::Acquire)
                            == version
                };
                if !current() {
                    return Ok(json!({"ok":false}));
                }
                // A pasted code is the operator's typing: it arms the shield for secrets.
                page.touch();
                let response = super::clipboard::command(page, command, current)?;
                if !current() {
                    return Err(UNAVAILABLE.into());
                }
                Ok(response)
            }
            "operatorContext" => {
                self.same(data)?;
                if self.auth_pending() {
                    return Err(UNAVAILABLE.into());
                }
                let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
                let p = self.selected()?;
                let (x, y) = super::context::point(p, data, self.preview.size(p)?)?;
                let tab = p.id.to_string();
                let at = homelab_browser::page::target_at(self, &tab, x, y);
                self.same(data)?;
                if self.changes.load(std::sync::atomic::Ordering::Acquire) != version
                    || self.auth_pending()
                {
                    return Err(UNAVAILABLE.into());
                }
                let allowed = |url: Option<String>| url.filter(|u| runtime::website(u));
                Ok(json!({"link":allowed(at.link),"image":allowed(at.image)}))
            }
            "operatorConsole" => {
                let page = self.selected()?;
                let after = data["after"].as_u64().ok_or(UNAVAILABLE)?;
                Ok(
                    json!({"tabId":page.id,"entries":page.problems.borrow().console(after)}),
                )
            }
            "operatorDevTools" => {
                self.same(data)?;
                if self.auth_pending() {
                    return Err(UNAVAILABLE.into());
                }
                self.inspector.toggle(&self.pages[self.selected])?;
                Ok(json!({"ok":true}))
            }
            "operatorViewport" => {
                self.same(data)?;
                if self.auth_pending() {
                    return Err(UNAVAILABLE.into());
                }
                let native = match data.get("presentation").and_then(Value::as_str) {
                    Some("native") if self.epoch().is_some() => true,
                    Some("stream") | None => false,
                    _ => return Err(UNAVAILABLE.into()),
                };
                let choice = Viewport::read(&data["viewport"])?;
                if self.native != native || self.viewport != choice {
                    self.fence();
                }
                self.native = native;
                self.viewport = choice;
                self.resize()?;
                Ok(json!({"ok":true,"viewport":self.viewport.value()}))
            }
            "verificationChanged" => {
                if data["challenge"].is_null() {
                    self.verification = None;
                } else if self.foreground == Some(guid(&data["challenge"]["epoch"])?) {
                    self.verify(guid(&data["challenge"]["id"])?)?;
                }
                Ok(json!({"ok":true}))
            }
            _ => Err(UNAVAILABLE.into()),
        }
    }
    pub fn reply(&mut self, data: &Value) -> Result<()> {
        let Some(pending) = &self.navigation else {
            return Ok(());
        };
        if self.epoch() != Some(pending.epoch)
            || data["id"].as_str() != Some(&pending.request.to_string())
        {
            return Ok(());
        }
        self.navigation = None;
        match data["result"]["status"].as_str() {
            Some("verify") => self.verify(guid(&data["result"]["challengeId"])?)?,
            Some("accepted") => {}
            _ => {
                self.warning = Some(
                    "Could not confirm navigation. Check the tabs in the dashboard."
                        .to_owned(),
                )
            }
        }
        Ok(())
    }
    fn local_command(&mut self, command: &Value) -> Result<()> {
        self.granted()?;
        if self.navigation.is_some() || self.transfers.busy() || self.auth_pending() {
            return Err(UNAVAILABLE.into());
        }
        let epoch = self.epoch().ok_or(UNAVAILABLE)?;
        match command["action"].as_str() {
            Some("saveToChat")
                if self.downloads
                    && self.foreground.is_some()
                    && self.window.visible_page() =>
            {
                if guid(&command["tabId"])? != self.selected()?.id {
                    return Err(UNAVAILABLE.into());
                }
                let mut gestures = std::mem::take(&mut self.gestures);
                let picked = gestures.pick(self, epoch);
                self.gestures = gestures;
                picked?;
                self.warning=Some("Choose a download link on the page within 30 seconds. Confirm it in the chat.".into());
                return Ok(());
            }
            Some("devtools") => {
                if guid(&command["tabId"])? != self.selected()?.id {
                    return Err(UNAVAILABLE.into());
                }
                return self.inspector.toggle(&self.pages[self.selected]);
            }
            Some("downloads") if self.downloads => {
                use webview2_windows::core::Interface;
                if guid(&command["tabId"])? != self.selected()?.id {
                    return Err(UNAVAILABLE.into());
                }
                unsafe {
                    let c = self.selected()?.view.core.cast::<ICoreWebView2_9>()?;
                    let mut opened = Default::default();
                    c.IsDefaultDownloadDialogOpen(&mut opened)?;
                    if opened.as_bool() {
                        c.CloseDefaultDownloadDialog()?;
                    } else {
                        c.OpenDefaultDownloadDialog()?;
                    }
                }
                return Ok(());
            }
            Some("deviceToolbar") if self.foreground.is_some() => {
                self.toolbar = !self.toolbar;
                return Ok(());
            }
            Some("setViewport" | "matchViewport") if self.foreground.is_some() => {
                self.same(command)?;
                let p = self.selected()?;
                let mut zoom = 1.;
                unsafe { p.view.controller.ZoomFactor(&mut zoom) }?;
                self.viewport = if command["action"] == "matchViewport" {
                    Viewport::matched(
                        window::bounds(self.window.pages)?,
                        unsafe { GetDpiForWindow(self.window.pages) },
                        zoom,
                    )
                } else {
                    Viewport::read(&command["viewport"])?
                };
                self.native = true;
                return self.resize();
            }
            _ => {}
        }
        let cmd = self.checked_command(command)?;
        let id = Uuid::new_v4();
        self.warning = None;
        write(
            &json!({"id":id,"method":"operatorNavigation","params":{"epoch":epoch,"commandId":id,"command":cmd}}),
        )?;
        self.navigation = Some(Navigation {
            request: id,
            epoch,
            until: Instant::now() + Duration::from_secs(6),
        });
        Ok(())
    }
    pub fn tick(&mut self) -> Result<()> {
        if self.checked.elapsed() >= Duration::from_millis(500) {
            if ready_desktop()? != self.desktop {
                return Err(UNAVAILABLE.into());
            }
            self.checked = Instant::now();
            if self
                .window
                .stage
                .as_ref()
                .is_some_and(super::composition::Stage::lost)
            {
                self.graphics_reset.set(true);
            }
        }
        if self.graphics_reset.replace(false) && !self.pages.is_empty() {
            self.fence();
            // Release the old HWND target before creating another one. Never
            // recreate the WebViews or navigate to recover a graphics device.
            if self.window.stage.take().is_some() {
                self.window.stage =
                    Some(super::composition::Stage::new(self.window.sites)?);
            }
            unsafe {
                let controller = &self.selected()?.view.controller;
                controller.SetIsVisible(false)?;
                controller.SetIsVisible(true)?;
            }
        }
        let requested = self.window.take_claim() && self.foreground.is_some();
        if requested
            && self.operator_epoch.is_some()
            && !self.native
            && !self.transfers.busy()
            && self.verification.is_none()
            && !self.auth_pending()
        {
            self.native = true;
            self.fence();
        }
        if self.window.close_requested() {
            self.reset_local()?;
        }
        if self.pages.is_empty() {
            return Ok(());
        }
        if self.verification.as_mut().is_some_and(Verification::exited) {
            self.verification = None;
        }
        if self
            .navigation
            .as_ref()
            .is_some_and(|n| Instant::now() >= n.until)
        {
            self.navigation = None;
            self.warning = Some(
                "Could not confirm navigation. Check the tabs in the dashboard.".into(),
            );
        }
        if self.embed.is_some() {
            let can = self.operator_epoch.is_some()
                && self.writable
                && self.verification.is_none()
                && !self.auth_pending();
            let embed = self.embed.as_mut().ok_or(UNAVAILABLE)?;
            let attached = embed.active();
            match embed.update(&self.window, can) {
                Ok(Some(change)) => {
                    if !attached {
                        self.foreground = None;
                        self.window.hide();
                    }
                    if matches!(change, super::embed::Change::Claim)
                        && (!attached || !self.native)
                    {
                        self.fence();
                        self.native = true;
                    }
                    if let super::embed::Change::Layout(zoom) = change
                        && zoom != 0
                    {
                        unsafe {
                            self.selected()?
                                .view
                                .controller
                                .SetZoomFactor(f64::from(zoom) / 100.)
                        }?;
                    }
                }
                Ok(None) => {}
                Err(_) => self.detach()?,
            }
        }
        let files_free = self
            .files_blocked
            .is_none_or(|until| Instant::now() >= until);
        let scope = self.input_epoch().filter(|_| {
            self.granted().is_ok() && !self.auth_pending() && !self.picking()
        });
        self.operator.revalidate(scope.map(|epoch| {
            (
                self.pages[self.selected].id,
                self.pages[self.selected].document.get(),
                epoch,
            )
        }))?;
        self.resize()?;
        let files = files_free && self.granted().is_ok() && !self.auth_pending();
        if files
            && (self.uploads || self.downloads)
            && self
                .armed
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(700))
            && let Some(epoch) = self.epoch()
        {
            self.armed = Some(Instant::now());
            let session = self.selected()?.id.to_string();
            // Counts the operator's presses in the window, which tell theirs from Mira's.
            homelab_browser::page::Workspace::generation(self, &session);
            let mut gestures = std::mem::take(&mut self.gestures);
            let _ = gestures.arm(self, epoch);
            self.gestures = gestures;
        }
        let enable = files && self.downloads;
        self.saves.present(
            self.selected()?.id,
            if enable { self.epoch() } else { None },
        );
        if self.saves.waiting() {
            let session = self.selected()?.id.to_string();
            homelab_browser::page::Workspace::generation(self, &session);
        }
        // A download is saved to the PC only in a tab the operator used last.
        let _ = self.saves.choose(self.selected()?, || {
            self.selected().is_ok_and(|page| page.human.get())
                && self.granted().is_ok()
                && self.epoch().is_some()
        });
        let busy = self.transfers.busy();
        let active = self.epoch().filter(|_| {
            self.operator_epoch.is_some()
                && self.writable
                && self.verification.is_none()
                && !busy
                && !self.auth_pending()
        });
        let current = active.map(|epoch| super::menu::Grant {
            epoch,
            tab: self.pages[self.selected].id,
            document: self.pages[self.selected].document.get(),
        });
        self.menu.current.set(current);
        while let Ok(invocation) = self.menu.rx.try_recv() {
            if Some(invocation.grant) == current {
                let _ = self.local_command(&invocation.command);
            }
        }
        while let Ok(req) = self.popups.1.try_recv() {
            match req {
                page::WindowRequest::Popup {
                    tab,
                    doc,
                    event,
                    ready,
                } => {
                    // A new window asked for from Mira's tab, with nothing of the
                    // operator's in it since, is hers: it opens beside the tab on show.
                    let source = self
                        .pages
                        .iter()
                        .position(|p| p.id == tab && p.document.get() == doc);
                    if let Some(page) = source.map(|i| self.pages[i].id.to_string()) {
                        homelab_browser::page::Workspace::generation(self, &page);
                    }
                    let mira = source.is_some_and(|i| {
                        i == self.model_index()
                            && !self.pages[i].human.get()
                            && !self.human
                            && self.writable
                            && self.verification.is_none()
                            && !busy
                            && !self.auth_pending()
                    });
                    let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
                    if let Some(source) = source
                        && (mira || source == self.selected && active.is_some())
                        && let Ok(page) = self.new_page()
                    {
                        // Making the view pumps this thread: look again before it is used.
                        if self
                            .pages
                            .get(source)
                            .is_some_and(|p| p.id == tab && p.document.get() == doc)
                            && self.changes.load(std::sync::atomic::Ordering::Acquire)
                                == version
                            && self.granted().is_ok()
                        {
                            unsafe { event.SetNewWindow(&page.view.core) }?;
                            let id = page.id;
                            self.pages.push(page);
                            if mira {
                                self.work(id)?;
                            } else {
                                self.select(self.pages.len() - 1)?;
                            }
                        }
                    }
                    drop(ready);
                }
                page::WindowRequest::Close(id) => {
                    if self.pages.len() > 1
                        && !busy
                        && let Some(i) = self.pages.iter().position(|p| p.id == id)
                    {
                        let selected = self.pages[self.selected].id;
                        self.operator.cancel()?;
                        self.pages.remove(i);
                        let next = self
                            .pages
                            .iter()
                            .position(|p| p.id == selected)
                            .unwrap_or(self.pages.len() - 1);
                        self.select(next)?;
                    }
                }
            }
        }
        while let Ok((target, key)) = self.keys.1.try_recv() {
            if self.epoch().is_none()
                || self.granted().is_err()
                || self.auth_pending()
                || target.is_some_and(|id| id != self.pages[self.selected].id)
                || unsafe { GetForegroundWindow() }
                    != unsafe { GetAncestor(self.window.pages, GA_ROOT) }
            {
                continue;
            }
            use super::shortcuts::Key;
            let current = self.pages[self.selected].id;
            match key {
                Key::Address => {
                    if let Some(e) = self.embed.as_mut().filter(|e| e.active()) {
                        e.focus_address()?;
                    } else if let Some(chrome) = &self.chrome {
                        unsafe {
                            chrome
                                .view
                                .controller
                                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                        }?;
                        self.focus = self.focus.wrapping_add(1);
                    }
                }
                Key::Zoom(step) => {
                    let c = &self.pages[self.selected].view.controller;
                    let mut zoom = 1.;
                    unsafe {
                        c.ZoomFactor(&mut zoom)?;
                        c.SetZoomFactor(if step == 0. {
                            1.
                        } else {
                            (zoom * step).clamp(0.5, 3.)
                        })?;
                    }
                    self.fence();
                }
                Key::Action("close") if self.pages.len() == 1 => {
                    if self.foreground.is_some() {
                        self.reset_local()?;
                    }
                }
                Key::Action(action) => {
                    let _ = self.local_command(&json!({"action":action,"tabId":current}));
                }
                Key::Cycle(dir) => {
                    let n = (self.selected as isize + dir)
                        .rem_euclid(self.pages.len() as isize)
                        as usize;
                    let _ = self.local_command(
                        &json!({"action":"select","tabId":self.pages[n].id}),
                    );
                }
                Key::Number(n) => {
                    let n = if n == 8 { self.pages.len() - 1 } else { n };
                    if let Some(p) = self.pages.get(n) {
                        let _ =
                            self.local_command(&json!({"action":"select","tabId":p.id}));
                    }
                }
            }
        }
        if self.foreground.is_some() {
            self.window.set_title(&self.selected()?.source()?)?;
            let state = homelab_browser::wire::packaged::ChromeState {
                tabs: self.workspace_tabs(self.selected)?,
                document_id: self.selected()?.document.get(),
                device_toolbar: self.toolbar,
                busy: self.navigation.is_some() || self.verification.is_some() || busy,
                downloads: self.downloads,
                warning: self.warning.clone(),
                focus_address: self.focus.into(),
            };
            if let Some(chrome) = &mut self.chrome {
                chrome.render(&state)?;
            }
            while let Some(command) = self
                .chrome
                .as_ref()
                .and_then(|c| c.commands.try_recv().ok())
            {
                if unsafe { GetForegroundWindow() }
                    == unsafe { GetAncestor(self.window.host, GA_ROOT) }
                    && self.local_command(&command).is_err()
                {
                    self.warning = Some("Browser action unavailable.".into());
                }
            }
        }
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.verification = None;
        let _ = self.detach();
        let _ = self.inspector.close();
        self.window.hide();
        self.preview = Preview::default();
        self.chrome = None;
        self.prompt = None;
        self.pages.clear();
        self.environment = None;
    }
}
pub fn write(data: &Value) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, data)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn failed(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(error.to_string())
}
/// The session as the shared page code drives it. A session name is the id of a tab.
/// When the PC last saw a key, a press or a pointer move of a person, in its own ticks.
/// What Mira sends through the page is not among them.
fn person_input() -> u32 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // A failed reading leaves zero, which compares equal before and after.
    let _ = unsafe { GetLastInputInfo(&mut last) };
    last.dwTime
}
impl homelab_browser::page::Engine for Session {
    fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> std::io::Result<Value> {
        let named =
            session.and_then(|s| self.pages.iter().find(|p| p.id.to_string() == s));
        if let Some(page) = named {
            self.called = Some(page.id);
            return page::devtools(&page.view.core, method, params).map_err(failed);
        }
        // A call for the whole browser, or for a frame the last page attached.
        let page = self
            .pages
            .iter()
            .find(|p| Some(p.id) == self.called)
            .ok_or_else(homelab_browser::page::invalid)?;
        match session {
            None => page::devtools(&page.view.core, method, params).map_err(failed),
            Some(frame) => {
                page::devtools_in(&page.view.core, frame, method, params).map_err(failed)
            }
        }
    }
    fn post(&mut self, session: Option<&str>, method: &str, params: Value) {
        let _ = self.call(session, method, params);
    }
}
impl homelab_browser::page::Scene for Session {
    fn pointed(&mut self, session: &str, x: f64, y: f64) {
        if let Ok(page) = self.page_of(session) {
            let (width, height) = page.seen_size.get();
            self.pointed = Some((
                page.id,
                (x / width).clamp(0., 1.),
                (y / height).clamp(0., 1.),
                self.pointed.map_or(1, |p| p.3 + 1),
            ));
        }
    }
    // WebView2 answers script dialogs itself here, so no page waits in one.
    fn dialog(&mut self, _session: &str) -> Option<String> {
        None
    }
}
impl homelab_browser::page::Workspace for Session {
    fn tab_for(&mut self, operator: bool) -> std::io::Result<homelab_browser::page::Tab> {
        let index = if operator {
            self.selected
        } else {
            self.model_index()
        };
        let page = self
            .pages
            .get(index)
            .ok_or_else(homelab_browser::page::invalid)?;
        Ok(homelab_browser::page::Tab {
            id: page.id,
            session: page.id.to_string(),
        })
    }
    fn held(&mut self, operator: bool) -> std::io::Result<homelab_browser::page::Tab> {
        self.tab_for(operator)
    }
    fn listing(&mut self, operator: bool) -> std::io::Result<Value> {
        let index = if operator {
            self.selected
        } else {
            self.model_index()
        };
        Ok(json!(self.workspace_tabs(index).map_err(failed)?))
    }
    fn scope(&self) -> &str {
        "connected-web"
    }
    fn control(&self) -> bool {
        self.writable
    }
    fn uploads(&self) -> bool {
        self.uploads
    }
    fn generation(&mut self, session: &str) -> u64 {
        let Ok(page) = self.page_of(session) else {
            return 0;
        };
        // Keys and presses in the window on the PC reach the page without passing here.
        if let Some((count, framed)) = page.received() {
            // A count that differs is input since the last look. A new document starts at
            // zero, and a tab that was never looked at has no earlier count to compare.
            let known = page.inputs.replace(Some(count));
            // Keys in a frame are not counted. Focus that enters one is a change; while
            // it stays there the tab is the operator's, but it is not a change each time.
            let framed = framed && page.focused.get();
            let entered = !page.framed.replace(framed) && framed;
            if count > 0 && known != Some(count) || entered {
                page.touch();
                self.touched = Some(Instant::now());
            } else if framed {
                page.human.set(true);
            }
        }
        self.page_of(session).map_or(0, |p| p.generation.get())
    }
    fn human(&mut self, session: &str) -> bool {
        // Taking the picture lets the window on the PC receive keys: count them first.
        self.generation(session);
        self.page_of(session).is_ok_and(|p| p.human.get())
    }
    fn taken(&mut self, session: &str, generation: u64) -> bool {
        let current = self.generation(session);
        match self.page_of(session) {
            Ok(page) if current == generation => {
                page.human.set(false);
                true
            }
            _ => false,
        }
    }
    /// Every command of this browser runs on one thread, so nothing waits for her.
    fn released(&mut self) {}
    fn sealed(&mut self, session: &str) -> Option<(String, bool)> {
        self.page_of(session).ok()?.sealed.borrow().clone()
    }
    fn seal(&mut self, session: &str, document: &str, opaque: bool) {
        if let Ok(page) = self.page_of(session) {
            let kept = page
                .sealed
                .borrow()
                .as_ref()
                .is_some_and(|(sealed, opaque)| sealed == document && *opaque);
            page.sealed
                .replace(Some((document.to_owned(), opaque || kept)));
        }
    }
    fn shield(&mut self, session: &str, on: bool) {
        if let Ok(page) = self.page_of(session) {
            page.shield.set(on);
        }
    }
    fn dialog_text(&mut self, _session: &str) -> Option<(String, String)> {
        None
    }
    fn snapshot(&mut self, session: &str) -> std::io::Result<Value> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let page = self.page_of(session)?;
        // A page that is still loading has no picture yet. Give it a moment first.
        let loading = Instant::now() + Duration::from_secs(4);
        while !page.loaded.get() && Instant::now() < loading && super::pump() {
            std::thread::sleep(Duration::from_millis(8));
        }
        let picture = super::preview::Reader::default()
            .collect(page, Duration::from_millis(1800))
            .map_err(failed)?
            .ok_or_else(|| failed("The tab gave no picture."))?;
        let pixels = picture.pixels();
        let (across, down) = page.frame_ratios(pixels).map_err(failed)?;
        let width = (f64::from(pixels.0) * across).round().clamp(1., 8192.);
        let height = (f64::from(pixels.1) * down).round().clamp(1., 8192.);
        let bytes = picture.sized(width as u32, height as u32).map_err(failed)?;
        page.seen_size.set((width, height));
        Ok(
            json!({"mediaType":"image/jpeg","data":STANDARD.encode(bytes),"width":width as u32,"height":height as u32}),
        )
    }
    fn problems(&mut self, session: &str) -> Value {
        self.page_of(session)
            .map_or(Value::Null, |p| json!(p.problems.borrow_mut().take()))
    }
}
impl files::Files for Session {
    fn downloads(&self) -> bool {
        self.downloads
    }
    // WebView2 saves a download to the PC's disk itself.
    fn offers(&self) -> bool {
        false
    }
    fn announced(&mut self, session: &str) -> Vec<files::Announced> {
        match self.page_of(session).map(|p| p.id) {
            Ok(tab) => self.files.announced(tab),
            Err(_) => Vec::new(),
        }
    }
    fn stage(&mut self, name: &str, bytes: &[u8]) -> io::Result<std::path::PathBuf> {
        self.files.stage(name, bytes).map_err(failed)
    }
    // The call to a WebView waits for as long as its page takes.
    fn fetch(&mut self, session: &str, params: Value) -> io::Result<Value> {
        homelab_browser::page::Engine::call(
            self,
            Some(session),
            "Runtime.callFunctionOn",
            params,
        )
    }
    fn chunk(&self) -> usize {
        192 * 1024
    }
}
