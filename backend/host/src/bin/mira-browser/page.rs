//! The server worker's side of the shared page code: its tabs as a workspace.
use super::tabs::Tabs;
use homelab_browser::page::{Engine, Scene, Tab, Workspace};
use serde_json::{Value, json};
use std::io;

pub(super) use homelab_browser::page::{Document, Handle, bounded, document, observe};
/// An observation, bound to a file control when the operator asked for one.
pub(super) type Observation =
    homelab_browser::page::Observation<super::gestures::Binding>;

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
impl Workspace for Tabs {
    fn tab_for(&mut self, operator: bool) -> io::Result<Tab> {
        let tab = Tabs::tab_for(self, operator)?;
        Ok(Tab {
            id: tab.id,
            session: tab.session,
        })
    }
    fn held(&mut self, operator: bool) -> io::Result<Tab> {
        let tab = Tabs::held(self, operator)?;
        Ok(Tab {
            id: tab.id,
            session: tab.session,
        })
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
    fn typed(&mut self, session: &str, human: bool) {
        self.browser.hub().typed(session, human);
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
    fn blank(&mut self) -> io::Result<Value> {
        super::stream::blank()
    }
    fn problems(&mut self, session: &str) -> Value {
        json!(self.browser.hub().problems(session))
    }
}
