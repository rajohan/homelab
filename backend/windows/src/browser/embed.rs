use super::{page::Result, surface, window};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetParent, SetParent},
};
pub enum Change {
    Claim,
    Layout(u16),
}
pub struct Embed {
    ticket: Uuid,
    pub epoch: Uuid,
    lease: Instant,
    listener: surface::Listener,
    slot: Option<(HWND, u32)>,
}
impl Embed {
    pub fn active(&self) -> bool {
        self.slot.is_some()
    }
    pub fn expired(&self) -> bool {
        self.lease.elapsed() >= Duration::from_secs(if self.active() { 9 } else { 5 })
    }
    pub fn offer(epoch: Uuid) -> Result<Self> {
        let ticket = Uuid::new_v4();
        Ok(Self {
            ticket,
            epoch,
            lease: Instant::now(),
            listener: surface::Listener::new(ticket)?,
            slot: None,
        })
    }
    pub fn renew(&mut self, ticket: Uuid, epoch: Uuid) -> Result<()> {
        if self.expired()
            || !self.active()
            || self.ticket != ticket
            || self.epoch != epoch
        {
            return Err("Browser presentation expired".into());
        }
        self.lease = Instant::now();
        Ok(())
    }
    pub fn response(&self, tab: Uuid, doc: Uuid) -> Value {
        json!({"ticket":self.ticket,"tabId":tab,"documentId":doc,"presentation":if self.active(){"embedded"}else{"available"}})
    }
    pub fn update(
        &mut self,
        window: &window::Window,
        can_claim: bool,
    ) -> Result<Option<Change>> {
        if self.expired() {
            return Err("Browser presentation expired".into());
        }
        let Some((slot, pid)) = self.slot else {
            let Some((slot, pid)) = self.listener.handshake(self.ticket)? else {
                return Ok(None);
            };
            if !can_claim {
                return Err("Browser presentation changed".into());
            }
            let (w, h) = surface::check_panel(slot, window.pages, self.ticket, pid)?;
            if unsafe { GetParent(window.pages) }? != window.host {
                return Err("Page host changed".into());
            }
            self.slot = Some((slot, pid));
            if unsafe { SetParent(window.pages, Some(slot)) }? != window.host
                || unsafe { GetParent(window.pages) }? != slot
            {
                return Err("Panel mount failed".into());
            }
            window::place(window.pages, 0, 0, w, h)?;
            self.lease = Instant::now();
            self.listener.send(surface::ATTACHED)?;
            return Ok(Some(Change::Claim));
        };
        match self.listener.command()? {
            None => Ok(None),
            Some((surface::LAYOUT, zoom)) => {
                let (w, h) = surface::check_panel(slot, window.pages, self.ticket, pid)?;
                window::place(window.pages, 0, 0, w, h)?;
                Ok(Some(Change::Layout(zoom)))
            }
            Some((surface::CLAIM_PANEL, _)) if can_claim => Ok(Some(Change::Claim)),
            _ => Err("Browser presentation changed".into()),
        }
    }
    pub fn focus_address(&mut self) -> Result<()> {
        if !self.active() {
            return Err("No active panel".into());
        }
        self.listener.send(surface::FOCUS_ADDRESS)?;
        Ok(())
    }
    pub fn detach(self, window: &window::Window) -> Result<()> {
        if self.slot.is_some() && unsafe { GetParent(window.pages) }? != window.host {
            unsafe { SetParent(window.pages, Some(window.host)) }?;
            if unsafe { GetParent(window.pages) }? != window.host {
                return Err("Cannot restore browser panel".into());
            }
        }
        Ok(())
    }
}
