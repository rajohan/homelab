use super::{
    DesktopSession,
    authenticator::Authenticator,
    chrome::Chrome,
    download::Downloads,
    embed::Embed,
    fields::Fields,
    links::Links,
    page::{self, Page, Result},
    preview::Preview,
    ready_desktop,
    runtime::{self, Profile, guid},
    verification::Verification,
    viewport::Viewport,
    window::{self, Window},
};
use crate::view::{Surface, string, wide};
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
    remote_files_blocked: Option<Instant>,
    menu: super::menu::Menu,
    saves: Downloads,
    files: super::upload::Uploads,
    changes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub stopped: Rc<Cell<bool>>,
    graphics_reset: Rc<Cell<bool>>,
    desktop: DesktopSession,
    checked: Instant,
    prompt: Option<Authenticator>,
    writable: bool,
    initial_url: Option<url::Url>,
    page_input: bool,
    granted_page: Option<(Uuid, String)>,
    controls: Option<super::controls::Controls>,
    form_fields: Option<Fields>,
    page_links: Option<Links>,
    page_scroll: Option<super::scroll::Scroll>,
    form_generation: u64,
    human: bool,
    operator_epoch: Option<Uuid>,
    operator_files: Option<Uuid>,
    foreground: Option<Uuid>,
    downloads: bool,
    uploads: bool,
    selected: usize,
    viewport: Viewport,
    layout: Option<(Viewport, RECT, bool)>,
    native: bool,
    toolbar: bool,
    preview: Preview,
    /// The tab and point of the model's last action, with a number that tells two apart.
    pointed: Option<(Uuid, f64, f64, u64)>,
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
            remote_files_blocked: None,
            menu: super::menu::Menu::new(),
            saves,
            files: Default::default(),
            changes,
            stopped: Rc::new(Cell::new(false)),
            graphics_reset: Rc::new(Cell::new(false)),
            desktop,
            checked: Instant::now(),
            prompt: None,
            writable: false,
            initial_url: None,
            page_input: false,
            granted_page: None,
            controls: None,
            form_fields: None,
            page_links: None,
            page_scroll: None,
            form_generation: 0,
            human: false,
            operator_epoch: None,
            operator_files: None,
            foreground: None,
            downloads: false,
            uploads: false,
            selected: 0,
            viewport: Viewport::default(),
            layout: None,
            native: false,
            toolbar: false,
            preview: Preview::default(),
            pointed: None,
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
    fn granted(&self) -> Result<()> {
        if self.human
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
        // No document can invoke a native file picker before a matching local grant.
        page::devtools(
            &page.view.core,
            "Page.setInterceptFileChooserDialog",
            json!({"enabled":true}),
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
        self.controls = None;
        self.page_scroll = None;
        self.page_links = None;
        self.form_fields = None;
        for p in &self.pages {
            p.document.set(Uuid::new_v4());
        }
        self.files.reset();
        self.preview = Preview::default();
        self.layout = None;
    }
    fn select(&mut self, n: usize) -> Result<()> {
        self.controls = None;
        self.page_scroll = None;
        self.page_links = None;
        if n >= self.pages.len() {
            return Err(UNAVAILABLE.into());
        }
        self.operator.cancel()?;
        self.files.reset();
        self.form_fields = None;
        self.selected = n;
        self.layout = None;
        self.preview = Preview::default();
        for (i, p) in self.pages.iter().enumerate() {
            unsafe { p.view.controller.SetIsVisible(i == n) }?;
        }
        self.resize()?;
        Ok(())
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
        if first != "about:blank" {
            if !runtime::website(first) {
                return Err(UNAVAILABLE.into());
            }
            self.initial_url = Some(url::Url::parse(first)?);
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
        self.page_input =
            self.writable && data.get("pageInput") == Some(&Value::Bool(true));
        let mut ready = json!({"version":1,"driver":"chromium-live-3"});
        if self.page_input {
            ready["pageInput"] = true.into();
        }
        Ok(ready)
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
        )
    }
    fn workspace(&self) -> Result<Value> {
        Ok(json!(self.workspace_tabs()?))
    }
    fn workspace_tabs(&self) -> Result<homelab_browser::wire::tabs::Tabs> {
        use homelab_browser::wire::tabs::{Tab, Tabs};
        let page = self.selected()?;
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
                    super::readable::bounded(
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
            warning: None,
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
            "open" | "close" | "select" | "back" | "forward" | "navigate" | "reload"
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
        match cmd["action"].as_str().ok_or(UNAVAILABLE)? {
            "open" => self.add(cmd["url"].as_str().unwrap_or("about:blank")),
            "select" | "close" => {
                self.select_or_close(guid(&cmd["tabId"])?, cmd["action"] == "close")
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
        Ok(())
    }
    fn reset_local(&mut self) -> Result<()> {
        self.operator.cancel()?;
        self.remote_files_blocked = None;
        self.detach()?;
        self.files.reset();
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
        if self.foreground.is_none() || !self.human || !self.writable {
            return Err(UNAVAILABLE.into());
        }
        if self.verification.as_ref().is_some_and(|v| v.id == id) {
            return Ok(());
        }
        self.files.reset();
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
    fn read_page(
        &mut self,
        method: &str,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        self.controls = None;
        self.form_fields = None;
        self.page_scroll = None;
        let params = data.as_object().ok_or(UNAVAILABLE)?;
        self.page_links = None;
        let by_operator = params
            .get("operator")
            .map(|v| v.as_bool().ok_or(UNAVAILABLE))
            .transpose()?
            .unwrap_or(false);
        let listing = method == "tabs";
        if by_operator != self.human
            || !params.keys().all(|key| {
                key == "operator"
                    || listing && key == "input"
                    || !listing
                        && !by_operator
                        && self.page_input
                        && data["pageInput"] == true
                        && data["pageOrigin"].is_string()
                        && matches!(key.as_str(), "pageInput" | "pageOrigin")
                    || !listing
                        && !by_operator
                        && self.writable
                        && matches!(key.as_str(), "formFill" | "pageLinks" | "pageScroll")
                        && data[key] == true
                    || !listing
                        && !by_operator
                        && self.downloads
                        && self.writable
                        && key == "chatDownload"
            })
            || listing && data["input"] != json!({"action":"list"})
            || self.verification.is_some()
            || self.files.busy()
            || self.auth_pending()
        {
            return Err(UNAVAILABLE.into());
        }
        let deadline = queued + Duration::from_secs(10);
        let page = self.pages.get(self.selected).ok_or(UNAVAILABLE)?;
        let reported = page.problems.clone();
        let doc = page.document.get();
        let current = || {
            !self.stopped.get()
                && page.document.get() == doc
                && self.changes.load(std::sync::atomic::Ordering::Acquire) == version
                && Instant::now() < deadline
        };
        if !current() || ready_desktop()? != self.desktop {
            return Err(UNAVAILABLE.into());
        }
        let source = page.source()?;
        let website = runtime::website(&source);
        if by_operator && (!page.loaded.get() || !website && source != "about:blank") {
            return Err(UNAVAILABLE.into());
        }
        let tabs = self.workspace()?;
        let mut result = if by_operator {
            super::readable::metadata(tabs, String::new())?
        } else {
            super::readable::response(tabs, String::new())?
        };
        let (page_scroll, passages) =
            if data["pageScroll"] == true && website && !self.files.picking() {
                super::scroll::Scroll::observe(
                    page,
                    &mut result,
                    version,
                    deadline,
                    &current,
                )?
            } else {
                (None, None)
            };
        if !listing && website {
            if !page.loaded.get() {
                return Err(UNAVAILABLE.into());
            }
            result["outline"] = super::readable::read(
                page,
                &source,
                passages.as_ref(),
                deadline.min(Instant::now() + Duration::from_millis(1800)),
                &current,
            )?
            .into();
        }
        let mut next_fields = None;
        let mut page_links = None;
        let mut controls = None;
        if by_operator {
            let (width, height, image) =
                super::preview::Reader::observation(page, &current)?;
            result["width"] = width.into();
            result["height"] = height.into();
            result["content"] = image;
            if website && (self.uploads || self.downloads) {
                let epoch = self.epoch().or(self.operator_files).ok_or(UNAVAILABLE)?;
                self.files.human_menu(
                    page,
                    epoch,
                    &mut result,
                    self.uploads,
                    self.downloads,
                )?;
            }
        } else {
            self.files
                .document_menu(page, &mut result, data.get("chatDownload"))?;
            if data["pageLinks"] == true && website && !self.files.picking() {
                page_links =
                    Links::observe(page, &mut result, version, deadline, &current)?;
            }
            if data["formFill"] == true && !self.files.picking() && website {
                self.form_generation =
                    self.form_generation.checked_add(1).ok_or(UNAVAILABLE)?;
                next_fields = Fields::observe(
                    page,
                    &mut result,
                    version,
                    self.form_generation,
                    deadline,
                    &current,
                )
                .unwrap_or(None);
            }
        }
        if !listing
            && !by_operator
            && data["pageInput"] == true
            && !self.files.picking()
            && let Some((tab, origin)) = &self.granted_page
            && *tab == page.id
            && data["pageOrigin"].as_str() == Some(origin.as_str())
        {
            self.form_generation =
                self.form_generation.checked_add(1).ok_or(UNAVAILABLE)?;
            let prompt = std::cell::RefCell::new(self.prompt.as_mut());
            controls = super::controls::Controls::observe(
                page,
                &mut result,
                origin,
                version,
                self.form_generation,
                deadline,
                &|| {
                    current()
                        && ready_desktop().ok() == Some(self.desktop)
                        && !prompt.borrow_mut().as_mut().is_some_and(|p| p.pending())
                },
            )
            .ok();
        }
        if page.source()? != source
            || !current()
            || ready_desktop()? != self.desktop
            || self.auth_pending()
        {
            return Err(UNAVAILABLE.into());
        }
        self.controls = controls;
        self.page_scroll = page_scroll;
        self.form_fields = next_fields;
        self.page_links = page_links;
        // The operator's own readings and a tab listing leave them for the model.
        if !listing && !by_operator {
            let problems = reported.borrow_mut().take();
            if !problems.is_empty() {
                result["diagnostics"] = json!(problems);
            }
        }
        Ok(result)
    }
    fn model_input(
        &mut self,
        data: &Value,
        queued: Instant,
        version: u64,
    ) -> Result<Value> {
        let control = self.controls.take();
        let fields = self.form_fields.take();
        let scroll = self.page_scroll.take();
        self.model_control(queued, version)?;
        if self.files.picking() {
            return Err(UNAVAILABLE.into());
        }
        self.files.forget_document_links();
        let page = self.pages.get(self.selected).ok_or(UNAVAILABLE)?;
        if control.is_some() {
            self.files.disarm_input(page)?;
            self.saves.present(page.id, None);
            self.remote_files_blocked =
                Some(Instant::now() + Duration::from_millis(1800));
        }
        let prompt = std::cell::RefCell::new(self.prompt.as_mut());
        let current = || {
            !self.stopped.get()
                && self.changes.load(std::sync::atomic::Ordering::Acquire) == version
                && Instant::now() < queued + Duration::from_secs(10)
                && ready_desktop().ok() == Some(self.desktop)
                && !prompt.borrow_mut().as_mut().is_some_and(|p| p.pending())
        };
        let allow_key = control.is_some();
        if let Some(control) = control {
            if data["action"] != "type"
                && data["action"] != "key"
                && !(data["action"] == "scroll" && data.get("direction").is_some())
            {
                let tab = page.id;
                let (effect, aimed) = control.apply(page, data, version, &current)?;
                if let Some((x, y)) = aimed {
                    self.pointed = Some((tab, x, y, self.pointed.map_or(1, |p| p.3 + 1)));
                }
                if let super::controls::Applied::Follow { target, new_tab } = effect {
                    self.model_control(queued, version)?;
                    if new_tab {
                        self.add("about:blank")?;
                    }
                    self.model_control(queued, version)?;
                    self.selected()?.follow_link(
                        &target,
                        self.changes.clone(),
                        version,
                    )?;
                }
                return Ok(json!({"effect":"unverified"}));
            }
            control.check(page, data, version, &current)?;
        }
        if data["action"] == "scroll" {
            scroll
                .ok_or(UNAVAILABLE)?
                .apply(page, data, version, &current)
        } else {
            fields
                .ok_or(UNAVAILABLE)?
                .apply(page, data, version, allow_key, current)
        }
    }
    fn model_control(&mut self, queued: Instant, version: u64) -> Result<()> {
        if self.files.busy() {
            return Err(UNAVAILABLE.into());
        }
        self.model_session(queued, version)
    }
    fn model_session(&mut self, queued: Instant, version: u64) -> Result<()> {
        if self.human
            || !self.writable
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
    // The grant's initial address remains available after redirects or tab closure.
    fn model_address(&self, value: &Value) -> Result<url::Url> {
        let raw = value
            .as_str()
            .filter(|s| runtime::website(s))
            .ok_or(UNAVAILABLE)?;
        let target = url::Url::parse(raw)?;
        if self.initial_url.as_ref() == Some(&target) {
            return Ok(target);
        }
        for page in &self.pages {
            if !page.loaded.get() {
                continue;
            }
            let source = page.source()?;
            if runtime::website(&source) && url::Url::parse(&source)? == target {
                return Ok(target);
            }
        }
        Err(UNAVAILABLE.into())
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
        self.model_control(queued, version)?;
        let links = self.page_links.take();
        let known = self.model_address(&data["url"]);
        let (mut target, scoped) = match known {
            Ok(url) => (url, false),
            Err(e) => {
                let links = links.ok_or(e)?;
                if self.files.picking() {
                    return Err(UNAVAILABLE.into());
                }
                let raw = data["url"].as_str().ok_or(UNAVAILABLE)?;
                let url = links.confirm(self.selected()?, raw, version, || {
                    !self.stopped.get()
                        && self.changes.load(std::sync::atomic::Ordering::Acquire)
                            == version
                })?;
                (url, true)
            }
        };
        self.model_control(queued, version)?;
        let page = self.selected()?;
        if scoped {
            page.follow_link(&target, self.changes.clone(), version)?;
        } else {
            page.go_to(&target)?;
        }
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
        if input == &json!({"action":"list"}) {
            return self.read_page("tabs", data, queued, version);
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
            self.pages.push(page);
            self.select(self.pages.len() - 1)?;
        } else if matches!(action, "select" | "close")
            && input == &json!({"action":action,"tabId":input["tabId"]})
        {
            self.select_or_close(guid(&input["tabId"])?, action == "close")?;
        } else {
            return Err(UNAVAILABLE.into());
        }
        // The document can still be loading after a tab change. Only return text
        // if the same document and lease survive the read.
        self.read_page("observe", &json!({}), queued, version)
            .or_else(|_| {
                self.read_page(
                    "tabs",
                    &json!({"input":{"action":"list"}}),
                    queued,
                    version,
                )
            })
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
        if !matches!(method, "navigate" | "observe" | "preview" | "fileGesture")
            && !(method == "workspace" && data.get("input").is_none())
        {
            self.page_links = None;
        }
        if !matches!(method, "act" | "observe" | "preview" | "fileGesture")
            && !(method == "workspace" && data.get("input").is_none())
        {
            self.controls = None;
            self.form_fields = None;
            self.page_scroll = None;
        }
        self.files.expire();
        if self.files.busy()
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
            return Err(UNAVAILABLE.into());
        }
        match method {
            "observe" => self.read_page(method, data, queued, version),
            "act" => self.model_input(data, queued, version),
            "tabs" => self.model_tabs(data, queued, version),
            "navigate" => self.model_navigate(data, queued, version),
            "control" => {
                let next = data["human"].as_bool().ok_or(UNAVAILABLE)?;
                if next && !self.writable {
                    return Err(UNAVAILABLE.into());
                }
                let next_epoch = data.get("epoch").map(guid).transpose()?;
                if !next && next_epoch.is_some() {
                    return Err(UNAVAILABLE.into());
                }
                let mut reply = json!({"ok":true});
                self.granted_page = None;
                if self.page_input
                    && self.human
                    && !next
                    && data["pageInput"] == true
                    && self.verification.is_none()
                    && !self.files.picking()
                    && !self.auth_pending()
                    && ready_desktop()? == self.desktop
                    && let Some(origin) = super::controls::site(self.selected()?)
                {
                    reply["pageOrigin"] = json!(origin);
                    self.granted_page = Some((self.selected()?.id, origin));
                }
                if self.human != next || self.operator_epoch != next_epoch {
                    self.operator.cancel()?;
                    self.files.reset();
                    self.operator_files = next.then(Uuid::new_v4);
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
                if !next {
                    self.reset_local()?;
                }
                Ok(reply)
            }
            "fileGesture" => {
                if self
                    .remote_files_blocked
                    .is_some_and(|until| Instant::now() < until)
                {
                    return Ok(Value::Null);
                }
                if !(self.uploads || self.downloads)
                    || self.granted().is_err()
                    || self.auth_pending()
                {
                    return Ok(Value::Null);
                }
                let Some(epoch) = self.epoch() else {
                    return Ok(Value::Null);
                };
                if data["epoch"].is_null() || guid(&data["epoch"])? != epoch {
                    return Ok(Value::Null);
                }
                let result = match self.files.sample(
                    &self.pages[self.selected],
                    epoch,
                    self.uploads,
                ) {
                    Ok(result) => result,
                    Err(_) => {
                        // Navigation can replace the document during sampling. Discard
                        // the old file references and re-arm on the next observation.
                        self.files.reset();
                        return Ok(Value::Null);
                    }
                };
                if result.pointer("/fileRequest/destination") == Some(&json!("chat")) {
                    self.warning =
                        Some("Confirm the selected file in your Homelab chat.".into());
                }
                Ok(result)
            }
            "uploadBegin" | "uploadPart" | "uploadFinish" | "downloadBegin"
            | "downloadPart" | "downloadFinish" => {
                let approval = if !self.human && method.starts_with("download") {
                    self.model_session(queued, version)?;
                    let origin = data["chatOrigin"].as_str().ok_or(UNAVAILABLE)?;
                    let url = url::Url::parse(&self.selected()?.source()?)?;
                    if url.scheme() != "https"
                        || url.origin().ascii_serialization() != origin
                    {
                        self.files.reset();
                        return Err(UNAVAILABLE.into());
                    }
                    Some(guid(&data["chatApproval"])?)
                } else {
                    if data.get("chatOrigin").is_some()
                        || data.get("chatApproval").is_some()
                    {
                        return Err(UNAVAILABLE.into());
                    }
                    self.granted()?;
                    None
                };
                if (if method.starts_with("download") {
                    !self.downloads
                } else {
                    !self.uploads
                }) || self.auth_pending()
                {
                    self.files.reset();
                    return Err(UNAVAILABLE.into());
                }
                let epoch = approval
                    .or(self.epoch())
                    .or(self.operator_files)
                    .ok_or(UNAVAILABLE)?;
                let desktop = self.desktop;
                let changes = self.changes.clone();
                self.files.transfer(
                    &self.pages[self.selected],
                    epoch,
                    method,
                    data,
                    || {
                        !self.stopped.get()
                            && ready_desktop().ok() == Some(desktop)
                            && changes.load(std::sync::atomic::Ordering::Acquire)
                                == version
                    },
                )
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
                    || self.files.picking()
                {
                    return Err(UNAVAILABLE.into());
                }
                let idx = self.selected;
                let page = &self.pages[idx];
                let size = self.preview.size(page)?;
                let display = page.presentation.get();
                let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
                let doc = page.document.get();
                self.files.disarm_input(page)?;
                self.remote_files_blocked =
                    Some(Instant::now() + Duration::from_millis(1800));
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
                if self.files.picking() || self.auth_pending() {
                    return Err(UNAVAILABLE.into());
                }
                let page = self.selected()?;
                let doc = page.document.get();
                let version = self.changes.load(std::sync::atomic::Ordering::Acquire);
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
                let link = super::context::link(p, data, self.preview.size(p)?)?;
                self.same(data)?;
                if self.changes.load(std::sync::atomic::Ordering::Acquire) != version
                    || self.auth_pending()
                {
                    return Err(UNAVAILABLE.into());
                }
                Ok(link)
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
        if self.navigation.is_some() || self.files.busy() || self.auth_pending() {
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
                self.files
                    .pick(&self.pages[self.selected], epoch, self.uploads)?;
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
            && self.human
            && !self.native
            && !self.files.busy()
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
            let can = self.human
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
        let local_files = self
            .remote_files_blocked
            .is_none_or(|until| Instant::now() >= until);
        let scope = self.input_epoch().filter(|_| {
            self.granted().is_ok() && !self.auth_pending() && !self.files.picking()
        });
        self.operator.revalidate(scope.map(|epoch| {
            (
                self.pages[self.selected].id,
                self.pages[self.selected].document.get(),
                epoch,
            )
        }))?;
        self.resize()?;
        let enable = local_files
            && self.downloads
            && self.human
            && self.writable
            && self.verification.is_none()
            && !self.auth_pending();
        self.saves.present(
            self.selected()?.id,
            if enable { self.epoch() } else { None },
        );
        if local_files
            && (self.uploads || self.downloads)
            && self.human
            && self.writable
            && self.verification.is_none()
            && let Some(epoch) = self.epoch()
        {
            let _ = self
                .files
                .arm(&self.pages[self.selected], epoch, self.uploads);
        }
        let _ = self.saves.choose(self.selected()?, || {
            self.granted().is_ok() && self.epoch().is_some()
        });
        let active = self.epoch().filter(|_| {
            self.human
                && self.writable
                && self.verification.is_none()
                && !self.files.busy()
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
                    if self.pages[self.selected].id == tab
                        && self.pages[self.selected].document.get() == doc
                        && active.is_some()
                        && self.pages.len() < 8
                    {
                        let original = self.selected;
                        let version =
                            self.changes.load(std::sync::atomic::Ordering::Acquire);
                        if self.add("about:blank").is_ok() {
                            if self.pages[original].document.get() == doc
                                && self.changes.load(std::sync::atomic::Ordering::Acquire)
                                    == version
                                && self.granted().is_ok()
                            {
                                unsafe {
                                    event.SetNewWindow(&self.selected()?.view.core)
                                }?;
                            } else {
                                self.pages.pop();
                                self.select(original)?;
                            }
                        }
                    }
                    drop(ready);
                }
                page::WindowRequest::Close(id) => {
                    if self.pages.len() > 1
                        && !self.files.busy()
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
                tabs: self.workspace_tabs()?,
                document_id: self.selected()?.document.get(),
                device_toolbar: self.toolbar,
                busy: self.navigation.is_some()
                    || self.verification.is_some()
                    || self.files.busy(),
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
