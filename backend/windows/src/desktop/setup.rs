//! Only the foreground dashboard can ask. Native confirmation is independent
//! of the page. No action accepts a path, command or credential.
mod nas;
mod ssh;

use super::wire;
use crate::browser::{DesktopSession, ready_desktop};
use std::time::{Duration, Instant};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetForegroundWindow, IDNO, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO,
        MessageBoxW,
    },
};

pub(super) type Outcome = Result<&'static str, &'static str>;

#[derive(Default)]
pub(super) struct Inspection {
    checking: bool,
    checked: Option<Instant>,
    next_probe: Option<Instant>,
    report: Option<wire::SetupReport>,
}

impl Inspection {
    pub fn busy(&self) -> bool {
        self.checking
    }

    fn can_refresh(&self, computer: Option<Uuid>) -> bool {
        !self.checking
            && (self.report.as_ref().is_none_or(|r| r.computer != computer)
                || self
                    .checked
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(10)))
    }

    pub fn snapshot(&self, computer: Option<Uuid>) -> wire::SetupCheck {
        wire::SetupCheck {
            checking: self.checking,
            can_refresh: self.can_refresh(computer),
            report: self
                .report
                .as_ref()
                .filter(|r| r.computer == computer)
                .cloned(),
        }
    }

    pub fn start(
        &mut self,
        events: super::Events,
        computer: Option<Uuid>,
        refresh: bool,
        selection: Option<(String, Vec<String>)>,
    ) -> Result<(), &'static str> {
        let mut probe_at = Instant::now();
        let mut next_probe = self.next_probe;
        if let Some((id, hosts)) = &selection {
            if !self.report.as_ref().is_some_and(|r| {
                computer.is_some()
                    && r.computer == computer
                    && r.fingerprint.as_ref() == Some(id)
            }) {
                return Err("Check this PC again before verifying access.");
            }
            // Save every confirmed change. Only the actual sign-in attempts
            // need spacing when the operator changes access twice in a row.
            if !hosts.is_empty() {
                probe_at = self.next_probe.map_or(probe_at, |t| t.max(probe_at));
                next_probe = Some(probe_at + Duration::from_secs(10));
            }
        }
        if self.checking || (!refresh && !self.can_refresh(computer)) {
            return Ok(());
        }
        std::thread::Builder::new()
            .name("windows-setup-check".to_owned())
            .spawn(move || {
                let drive = nas::mapped();
                let mut report = wire::SetupReport {
                    computer,
                    mapped: drive == Ok(true),
                    drive_error: drive.err().map(str::to_owned),
                    ssh: wire::LocalSsh::Disconnected,
                    ssh_error: None,
                    fingerprint: None,
                    offer: None,
                    checked_hosts: None,
                    accessible: Vec::new(),
                };
                if let Some(id) = computer {
                    report.ssh = ssh::inspect(id, &mut report, selection, probe_at)
                        .unwrap_or_else(|error| {
                            report.ssh_error = Some(error.to_owned());
                            wire::LocalSsh::Unavailable
                        });
                }
                events.push(super::Event::SetupChecked(report));
            })
            .map_err(|_| "Windows could not check this PC.")?;
        self.checking = true;
        self.next_probe = next_probe;
        self.report = None;
        Ok(())
    }

    pub fn finish(&mut self, report: wire::SetupReport) {
        self.report = Some(report);
        self.checked = Some(Instant::now());
        self.checking = false;
    }
}

pub(super) enum Status {
    Idle,
    Running(&'static str),
    Finished(Outcome),
}

impl Status {
    pub fn running(&self) -> bool {
        matches!(self, Self::Running(_))
    }

    pub fn snapshot(&self, available: bool) -> wire::Setup {
        let message = match self {
            Self::Idle => "",
            Self::Running(s) | Self::Finished(Ok(s) | Err(s)) => s,
        };
        wire::Setup {
            available,
            running: self.running(),
            failed: matches!(self, Self::Finished(Err(_))),
            message: message.to_owned(),
        }
    }
}

pub(super) fn run(
    handle: usize,
    desktop: DesktopSession,
    computer: Option<Uuid>,
) -> Outcome {
    let _com =
        super::Com::initialize().map_err(|_| "Windows could not start local setup.")?;
    let prompt = Prompt {
        owner: handle as HWND,
        desktop,
    };
    if let Some(id) = computer {
        ssh::install(&prompt, id)
    } else {
        nas::connect(&prompt)
    }
}

struct Prompt {
    owner: HWND,
    desktop: DesktopSession,
}

impl Prompt {
    fn check_session(&self) -> Result<(), &'static str> {
        if ready_desktop().ok() != Some(self.desktop) {
            return Err("The Windows session changed. Open Homelab and try again.");
        }
        Ok(())
    }

    fn confirm(&self, prompt: &str) -> Result<bool, &'static str> {
        // A receiver request or drive lookup can outlast the foreground window.
        self.check_session()?;
        if unsafe { GetForegroundWindow() } != self.owner {
            return Err("Keep Homelab in the foreground to confirm setup.");
        }
        let message: Vec<u16> = prompt.encode_utf16().chain([0]).collect();
        let answer = unsafe {
            MessageBoxW(
                self.owner,
                message.as_ptr(),
                windows_sys::w!("Homelab · Windows setup"),
                MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
            )
        };
        match answer {
            IDYES => self.check_session().map(|()| true),
            IDNO => Ok(false),
            _ => Err("Windows could not confirm setup."),
        }
    }
}
