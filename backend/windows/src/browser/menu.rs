use super::{
    page::{Page, Result},
    runtime,
};
use crate::view::{string, wide};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
};
use uuid::Uuid;
use webview2_com::{
    ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use webview2_windows::{
    Win32::{Foundation::E_POINTER, System::Com::IStream},
    core::Interface,
};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow},
};
#[derive(Clone, Copy, PartialEq)]
pub struct Grant {
    pub epoch: Uuid,
    pub tab: Uuid,
    pub document: Uuid,
}
pub struct Invocation {
    pub grant: Grant,
    pub command: Value,
}
pub struct Menu {
    pub current: Rc<Cell<Option<Grant>>>,
    pub rx: mpsc::Receiver<Invocation>,
    tx: mpsc::Sender<Invocation>,
}
impl Menu {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            current: Default::default(),
            tx,
            rx,
        }
    }
    pub fn listen(&self, page: &Page, container: HWND) -> Result<()> {
        let core = &page.view.core;
        let state = self.current.clone();
        let selected = Rc::new(RefCell::new(None::<(Grant, Option<String>)>));
        let id = page.id;
        let generation = page.document.clone();
        let mut t = 0;
        unsafe {
            let settings = core.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(true)?;
            let env = page.view.environment.cast::<ICoreWebView2Environment9>()?;
            let mut entries = Vec::new();
            for (name, label) in [
                ("open", "Open link in new tab"),
                ("before", ""),
                ("back", "Back"),
                ("forward", "Forward"),
                ("reload", "Reload"),
                ("refresh", "Hard reload"),
                ("clear", "Clear data for this site"),
                ("tools", ""),
                ("devtools", "Developer tools"),
            ] {
                let kind = if label.is_empty() {
                    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR
                } else {
                    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND
                };
                let item =
                    env.CreateContextMenuItem(&wide(label), None::<&IStream>, kind)?;
                let saved = selected.clone();
                let state = state.clone();
                let doc = generation.clone();
                let tx = self.tx.clone();
                if !label.is_empty() {
                    item.add_CustomItemSelected(
                        &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                            let Some((grant, link)) = saved.borrow().clone() else {
                                return Ok(());
                            };
                            if state.get() != Some(grant)
                                || doc.get() != grant.document
                                || GetForegroundWindow()
                                    != GetAncestor(container, GA_ROOT)
                            {
                                return Ok(());
                            }
                            let command = if name == "open" {
                                let Some(url) = link else { return Ok(()) };
                                json!({"action":"open","url":url})
                            } else {
                                json!({"action":name,"tabId":grant.tab})
                            };
                            let _ = tx.send(Invocation { grant, command });
                            Ok(())
                        })),
                        &mut t,
                    )?;
                }
                entries.push((name, item));
            }
            core.cast::<ICoreWebView2_11>()?.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(
                    move |sender, args| {
                        let e = args.ok_or(E_POINTER)?;
                        e.SetHandled(true)?;
                        *selected.borrow_mut() = None;
                        let Some(grant) = state.get() else {
                            return Ok(());
                        };
                        if grant.tab != id
                            || grant.document != generation.get()
                            || GetForegroundWindow() != GetAncestor(container, GA_ROOT)
                        {
                            return Ok(());
                        }
                        let target = e.ContextMenuTarget()?;
                        let mut linked = Default::default();
                        target.HasLinkUri(&mut linked)?;
                        let link = if linked.as_bool() {
                            Some(string(|p| target.LinkUri(p))?)
                                .filter(|s| runtime::website(s))
                        } else {
                            None
                        };
                        let items = e.MenuItems()?;
                        let mut count = 0;
                        items.Count(&mut count)?;
                        for i in (0..count).rev() {
                            let item = items.GetValueAtIndex(i)?;
                            let mut kind = Default::default();
                            item.Kind(&mut kind)?;
                            let name = string(|p| item.Name(p))?;
                            if kind != COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND
                                || !matches!(
                                    name.as_str(),
                                    "undo"
                                        | "redo"
                                        | "cut"
                                        | "copy"
                                        | "paste"
                                        | "pasteAsPlainText"
                                        | "selectAll"
                                        | "copyLinkLocation"
                                        | "copyLinkAddress"
                                        | "copyImage"
                                        | "copyImageLocation"
                                )
                            {
                                items.RemoveValueAtIndex(i)?;
                            }
                        }
                        let c = sender.ok_or(E_POINTER)?;
                        for (key, item) in &entries {
                            items.Count(&mut count)?;
                            match *key {
                                "open" => {
                                    if link.is_some() {
                                        items.InsertValueAtIndex(0, item)?;
                                    }
                                    continue;
                                }
                                "before" if count == 0 => continue,
                                "forward" | "back" => {
                                    let mut enabled = Default::default();
                                    if *key == "back" {
                                        c.CanGoBack(&mut enabled)?;
                                    } else {
                                        c.CanGoForward(&mut enabled)?;
                                    }
                                    item.SetIsEnabled(enabled.as_bool())?;
                                }
                                _ => {}
                            }
                            items.InsertValueAtIndex(count, item)?;
                        }
                        *selected.borrow_mut() = Some((grant, link));
                        e.SetHandled(false)
                    },
                )),
                &mut t,
            )?;
        }
        Ok(())
    }
}
