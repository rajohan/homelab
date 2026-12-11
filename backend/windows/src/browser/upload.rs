//! What only this PC knows of a file transfer: the file choosers its pages open, and
//! the private place an upload waits in.
use super::{
    page::{Page, Result},
    runtime,
};
use crate::installation;
use homelab_browser::files::Announced;
use serde_json::{Value, json};
use std::{cell::RefCell, fs::File, io::Write, path::PathBuf, rc::Rc};
use uuid::Uuid;
use webview2_com::DevToolsProtocolEventReceivedEventHandler;

/// The file choosers kept until the session asks for them.
const KEPT: usize = 64;

struct Staging {
    path: PathBuf,
    _lock: File,
}
impl Staging {
    fn root() -> Result<PathBuf> {
        let root = installation::data_directory()?.join("BrowserTransfers");
        installation::local_path(&root, true)?;
        Ok(root)
    }
    fn new() -> Result<Self> {
        let root = Self::root()?;
        let id = Uuid::new_v4();
        let hold = runtime::lock(&root, id, true)?;
        let path = root.join(id.to_string());
        std::fs::create_dir(&path)?;
        Ok(Self { path, _lock: hold })
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        if installation::local_path(&self.path, true).is_ok() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
pub fn recover() -> Result<()> {
    let root = Staging::root()?;
    if !root.try_exists()? {
        return Ok(());
    }
    for item in std::fs::read_dir(&root)? {
        let item = item?;
        let p = item.path();
        let name = item.file_name();
        let Ok(id) = runtime::guid(&json!(name.to_str())) else {
            continue;
        };
        if !item.file_type()?.is_dir() || installation::local_path(&p, true).is_err() {
            continue;
        }
        if let Ok(_lease) = runtime::lock(&root, id, true) {
            std::fs::remove_dir_all(p)?;
        }
    }
    Ok(())
}
#[derive(Default)]
pub struct Uploads {
    /// The file choosers the pages opened, each with its tab.
    choosers: Rc<RefCell<Vec<(Uuid, Announced)>>>,
    staging: Option<Staging>,
}
fn checked_name(name: &str) -> bool {
    if name.is_empty()
        || name.trim().is_empty()
        || name.len() > 200
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) && !["COM", "LPT"].iter().any(|s| {
        stem.strip_prefix(s).is_some_and(|n| {
            n.chars().count() == 1
                && n.chars().all(|v| v.is_ascii_digit() || "¹²³".contains(v))
        })
    })
}
impl Uploads {
    pub fn listen(&self, p: &Page) -> Result<()> {
        let sink = self.choosers.clone();
        let tab = p.id;
        let mut t = 0;
        unsafe {
            let receiver =
                p.view
                    .core
                    .GetDevToolsProtocolEventReceiver(&crate::view::wide(
                        "Page.fileChooserOpened",
                    ))?;
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                    move |_, e| {
                        let Some(e) = e else { return Ok(()) };
                        let raw = crate::view::string(|v| e.ParameterObjectAsJson(v))?;
                        if raw.len() > 8192 {
                            return Ok(());
                        }
                        if let Ok(data) = serde_json::from_str::<Value>(&raw)
                            && let Some(event) =
                                Announced::read("Page.fileChooserOpened", &data)
                        {
                            let mut kept = sink.borrow_mut();
                            if kept.len() < KEPT {
                                kept.push((tab, event));
                            }
                        }
                        Ok(())
                    },
                )),
                &mut t,
            )?;
        }
        Ok(())
    }
    /// The file choosers this tab opened since the last call. Those of other tabs are
    /// dropped: only the tab on show is followed.
    pub fn announced(&mut self, tab: Uuid) -> Vec<Announced> {
        self.choosers
            .take()
            .into_iter()
            .filter(|(owner, _)| *owner == tab)
            .map(|(_, event)| event)
            .collect()
    }
    /// Writes an upload under a name Windows takes, in a directory of its own.
    pub fn stage(&mut self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
        if !checked_name(name) {
            return Err("Invalid file name".into());
        }
        let staging = match &self.staging {
            Some(staging) => staging,
            None => self.staging.insert(Staging::new()?),
        };
        let dir = staging.path.join(Uuid::new_v4().to_string());
        std::fs::create_dir(&dir)?;
        let filename = dir.join(name);
        installation::local_path(&filename, true)?;
        File::options()
            .write(true)
            .create_new(true)
            .open(&filename)?
            .write_all(bytes)?;
        Ok(filename)
    }
}
