//! The server worker's side of the shared page code: its tabs as a workspace.
use super::tabs::Tabs;
use homelab_browser::{
    files::{Announced, Files},
    page::{Engine, Scene, Tab, Workspace},
};
use serde_json::{Value, json};
use std::{
    fs::{OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
};

impl Engine for Tabs {
    fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        self.browser.call(session, method, params)
    }
    fn post(&mut self, session: Option<&str>, method: &str, params: Value) {
        Engine::post(&mut self.browser, session, method, params);
    }
}
impl Scene for Tabs {
    fn pointed(&mut self, session: &str, x: f64, y: f64) {
        self.browser.pointed(session, x, y);
    }
    fn dialog(&mut self, session: &str) -> Option<String> {
        Scene::dialog(&mut self.browser, session)
    }
}
impl From<super::tabs::Tab> for Tab {
    fn from(tab: super::tabs::Tab) -> Self {
        Self {
            id: tab.id,
            session: tab.session,
        }
    }
}
impl Workspace for Tabs {
    fn tab_for(&mut self, operator: bool) -> io::Result<Tab> {
        Tabs::tab_for(self, operator).map(Into::into)
    }
    fn held(&mut self, operator: bool) -> io::Result<Tab> {
        Tabs::held(self, operator).map(Into::into)
    }
    fn listing(&mut self, operator: bool) -> io::Result<Value> {
        Tabs::listing(self, operator)
    }
    fn scope(&self) -> &str {
        &self.scope
    }
    fn control(&self) -> bool {
        self.control
    }
    fn uploads(&self) -> bool {
        self.uploads
    }
    fn generation(&mut self, session: &str) -> u64 {
        self.browser.hub().generation(session)
    }
    fn human(&mut self, session: &str) -> bool {
        self.browser.hub().human(session)
    }
    fn taken(&mut self, session: &str, generation: u64) -> bool {
        self.browser.hub().taken(session, generation)
    }
    fn released(&mut self) {
        self.browser.hub().released();
    }
    fn sealed(&mut self, session: &str) -> Option<(String, bool)> {
        self.browser.hub().sealed(session)
    }
    fn seal(&mut self, session: &str, document: &str, opaque: bool) {
        self.browser.hub().seal(session, document, opaque);
    }
    fn shield(&mut self, session: &str, on: bool) {
        self.browser.hub().shield(session, on);
    }
    fn dialog_text(&mut self, session: &str) -> Option<(String, String)> {
        self.browser
            .hub()
            .dialog_of(session)
            .map(|dialog| (dialog.kind, dialog.message))
    }
    fn snapshot(&mut self, session: &str) -> io::Result<Value> {
        super::stream::snapshot(&mut self.browser, session)
    }
    fn problems(&mut self, session: &str) -> Value {
        json!(self.browser.hub().problems(session))
    }
}
impl Files for Tabs {
    fn downloads(&self) -> bool {
        self.downloads
    }
    // Chromium saves nothing here, so a download goes to the chat or to nobody.
    fn offers(&self) -> bool {
        true
    }
    fn announced(&mut self, session: &str) -> Vec<Announced> {
        self.browser.announced(session)
    }
    fn stage(&mut self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let root = tempfile::Builder::new()
            .prefix("mira-file-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let path = root.path().join(name);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?
            .write_all(bytes)?;
        self.staged.push(root);
        Ok(path)
    }
    fn fetch(&mut self, session: &str, params: Value) -> io::Result<Value> {
        self.browser.file_data(session, params)
    }
    fn chunk(&self) -> usize {
        24 << 10
    }
}
