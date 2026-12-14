//! Sequential private worker protocol used by the server browser host.
use super::{
    profile,
    tabs::{self, Grant, Tabs, invalid},
};
use homelab_browser::{files, page::Observation};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub(super) id: u64,
    body: Operation,
}
#[derive(Deserialize)]
#[serde(
    tag = "method",
    content = "params",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    Profile(Part),
    Initialize(Grant),
    Workspace(Workspace),
    Navigate(Address),
    Observe(Observe),
    Tabs(TabAction),
    Act(Value),
    Clipboard(homelab_browser::wire::viewer::Clipboard),
    FileGesture(Epoch),
    UploadBegin(files::Header),
    UploadPart(files::Part),
    UploadFinish(Empty),
    DownloadBegin(files::Element),
    DownloadPart(files::Offset),
    DownloadFinish(Empty),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observe {
    #[serde(default)]
    operator: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TabAction {
    input: tabs::Command,
    #[serde(default)]
    operator: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Workspace {
    input: Option<tabs::Command>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Epoch {
    epoch: Option<uuid::Uuid>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Address {
    url: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    data: String,
    last: bool,
}
const PART: usize = 32 * 1024;

struct State {
    browser: Option<Tabs>,
    /// What Mira last observed, spent by her next action.
    seen: Option<Observation>,
    /// What the operator last observed or chose a file in, spent by its transfer.
    chosen: Option<Observation>,
    gestures: files::Gestures,
    transfers: files::Transfers,
    saved: bool,
    restore: Option<String>,
}
impl State {
    fn observe(&mut self, operator: bool) -> io::Result<Value> {
        let slot = if operator {
            &mut self.chosen
        } else {
            &mut self.seen
        };
        *slot = None;
        let (frame, state) = homelab_browser::page::observe(
            self.browser.as_mut().ok_or_else(invalid)?,
            operator,
        )?;
        *slot = state;
        Ok(frame)
    }
    fn dispatch(&mut self, op: Operation) -> io::Result<Value> {
        if (self.transfers.uploading()
            && !matches!(op, Operation::UploadPart(_) | Operation::UploadFinish(_)))
            || (self.transfers.downloading()
                && !matches!(
                    op,
                    Operation::DownloadPart(_) | Operation::DownloadFinish(_)
                ))
        {
            // Nothing of Mira's reaches a page while a file is on its way.
            if matches!(op, Operation::Act(_)) {
                self.seen = None;
                return Ok(json!({"effect":"stale"}));
            }
            return Err(invalid());
        }
        match op {
            Operation::FileGesture(p) => self.gestures.sample(
                self.browser.as_mut().ok_or_else(invalid)?,
                p.epoch,
                &mut self.chosen,
            ),
            Operation::UploadBegin(p) => self
                .transfers
                .start_upload(self.browser.as_ref().ok_or_else(invalid)?, p),
            Operation::UploadPart(p) => self
                .transfers
                .upload_part(self.browser.as_ref().ok_or_else(invalid)?, p),
            Operation::UploadFinish(_) => {
                let done = self.transfers.finish_upload(
                    self.browser.as_mut().ok_or_else(invalid)?,
                    self.chosen.take().ok_or_else(invalid)?,
                );
                // A file given to the page can change it without a navigation: what
                // Mira saw before no longer holds, and she observes again.
                self.seen = None;
                done
            }
            Operation::DownloadBegin(p) => {
                // Mira saves a link she observed, the operator one they chose.
                let seen = if p.approved() {
                    self.seen.take()
                } else {
                    self.chosen.take()
                };
                self.transfers.start_download(
                    self.browser.as_mut().ok_or_else(invalid)?,
                    seen.ok_or_else(invalid)?,
                    p,
                )
            }
            Operation::DownloadPart(p) => self
                .transfers
                .download_part(self.browser.as_ref().ok_or_else(invalid)?, p),
            Operation::DownloadFinish(_) => self.transfers.finish_download(),
            Operation::Profile(part) => {
                let buf = self.restore.as_mut().ok_or_else(invalid)?;
                if part.data.len() > PART
                    || (!part.last && part.data.is_empty())
                    || buf.len() + part.data.len() > profile::ENCODED
                    || !part.data.bytes().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')
                    })
                {
                    return Err(invalid());
                }
                buf.push_str(&part.data);
                if part.last {
                    profile::restore(buf.as_bytes())?;
                    self.restore = None;
                }
                Ok(json!({"accepted":true}))
            }
            Operation::Initialize(grant) => {
                if self.browser.is_some() || self.restore.is_some() {
                    return Err(invalid());
                }
                self.browser = Some(Tabs::open(grant, self.saved)?);
                Ok(json!({"version":1,"driver":"chromium-live-3"}))
            }
            Operation::Workspace(p) => {
                // What Mira saw of her own tab stays: a change to it is counted per tab.
                if p.input.is_some() {
                    self.chosen = None;
                }
                self.browser
                    .as_mut()
                    .ok_or_else(invalid)?
                    .workspace(p.input)
            }
            Operation::Navigate(p) => {
                self.seen = None;
                self.browser
                    .as_mut()
                    .ok_or_else(invalid)?
                    .navigate_current(&p.url)
            }
            Operation::Observe(Observe { operator }) => self.observe(operator),
            Operation::Tabs(p) => {
                if p.operator {
                    self.chosen = None;
                } else {
                    self.seen = None;
                }
                self.browser
                    .as_mut()
                    .ok_or_else(invalid)?
                    .tab_command(p.input, p.operator)?;
                self.observe(p.operator)
            }
            Operation::Act(p) => match self.seen.take() {
                Some(seen) => seen.act(
                    self.browser.as_mut().ok_or_else(invalid)?,
                    p,
                    self.gestures.held(self.chosen.as_ref()),
                ),
                // The operator's own work replaced it: the model observes again.
                None => Ok(json!({"effect":"stale"})),
            },
            Operation::Clipboard(command) => {
                self.chosen = None;
                let tabs = self.browser.as_mut().ok_or_else(invalid)?;
                if !tabs.control {
                    return Err(invalid());
                }
                // The view just moved to another tab for Mira. What the operator copied or
                // pasted at the old picture is not for the new tab.
                if tabs.browser.hub().moved() {
                    return Ok(json!({"ok":false}));
                }
                let tab = tabs.selected_tab()?;
                // A pasted code is the operator's typing: it arms the shield for secrets.
                tabs.browser.hub().touched(&tab.session, true);
                Ok(homelab_browser::page::clipboard(
                    &mut tabs.browser,
                    &tab.session,
                    command,
                ))
            }
        }
    }
}
fn write(output: &mut impl Write, value: &Value) -> io::Result<()> {
    let buf = serde_json::to_vec(value)?;
    if buf.len() > 4 * 1024 * 1024 {
        return Err(invalid());
    }
    output.write_all(&buf)?;
    output.write_all(b"\n")?;
    output.flush()
}
pub(super) fn run() -> io::Result<()> {
    let saved = match std::env::var_os("MIRA_BROWSER_PROFILE") {
        None => false,
        Some(v) if v == "saved" => true,
        _ => return Err(invalid()),
    };
    if saved {
        profile::prepare()?;
    }
    let mut state = State {
        browser: None,
        seen: None,
        chosen: None,
        gestures: Default::default(),
        transfers: Default::default(),
        saved,
        restore: saved.then(String::new),
    };
    let owner = super::owner::Owner::listen(saved);
    let mut output = io::stdout().lock();
    let result = (|| -> io::Result<()> {
        while let Some(req) = owner.receive(state.browser.is_some())? {
            super::owner::check()?;
            let value = state.dispatch(req.body)?;
            super::owner::check()?;
            owner.replied();
            let mut reply = json!({"id":req.id});
            reply["result"] = value;
            write(&mut output, &reply)?;
        }
        Ok(())
    })();
    if let Some(mut tabs) = state.browser {
        tabs.browser.close()?;
        if saved {
            let snapshot = profile::capture()?;
            let mut chunks = snapshot.as_bytes().chunks(PART).peekable();
            while let Some(bytes) = chunks.next() {
                let data = std::str::from_utf8(bytes).map_err(io::Error::other)?;
                write(
                    &mut output,
                    &json!({"checkpoint":{"data":data,"last":chunks.peek().is_none()}}),
                )?;
            }
        }
    }
    match result {
        Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => Ok(()),
        other => other,
    }
}
