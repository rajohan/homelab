use super::{Event, Events, page::Dashboard, protocol::Geometry};
use crate::{browser::surface, view::wide};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::Duration,
};
use uuid::Uuid;
use webview2_com::ExecuteScriptCompletedHandler;
use windows::{Win32::Foundation::HWND, core::w};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::*,
    System::Pipes::PeekNamedPipe,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

pub(super) struct Measurement {
    pub request: Uuid,
    pub ticket: Uuid,
    pub document: u64,
    pub serial: u64,
    pub embed: bool,
    pub rect: Geometry,
    pub dom: Option<[i32; 8]>,
}
enum Out {
    Layout(u16),
    Claim,
}
pub(super) struct Slot {
    window: HWND,
    events: Events,
    ticket: Option<Uuid>,
    generation: u64,
    layout: u64,
    commands: Option<mpsc::Sender<Out>>,
    pid: u32,
    visible: bool,
    applied: Option<(i32, i32, u16)>,
    zoom: u16,
    pending: Vec<(u64, Uuid)>,
}

impl Slot {
    pub fn new(parent: HWND, events: Events) -> io::Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC").as_ptr(),
                null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                parent.0,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            window: HWND(hwnd),
            events,
            ticket: None,
            generation: 0,
            layout: 0,
            commands: None,
            pid: 0,
            visible: false,
            applied: None,
            zoom: 0,
            pending: Vec::new(),
        })
    }
    pub fn attached(&self) -> bool {
        self.pid != 0
    }
    pub fn ticket(&self) -> Option<Uuid> {
        self.ticket
    }
    pub fn measure(
        &mut self,
        page: &Dashboard,
        document: u64,
        id: Uuid,
        ticket: Uuid,
        embed: bool,
        rect: Geometry,
    ) -> io::Result<()> {
        let events = self.events.clone();
        self.layout = self.layout.wrapping_add(1);
        if embed && self.ticket.is_some_and(|current| current != ticket) {
            self.close();
        }
        let serial = self.layout;
        if !embed && self.ticket != Some(ticket) {
            return Err(io::Error::other("No matching browser panel"));
        }
        let empty = rect.width == 0 || rect.height == 0;
        let mut m = Some(Measurement {
            request: id,
            ticket,
            document,
            serial,
            embed,
            rect,
            dom: None,
        });
        if empty {
            events.push(Event::Geometry(m.take().unwrap()));
            return Ok(());
        }
        unsafe {
            page.view.core.ExecuteScript(
                &wide(include_str!("slot.js")),
                &ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
                    if let Some(mut measurement) = m.take() {
                        if status.is_ok() {
                            measurement.dom = serde_json::from_str(&json).ok();
                        }
                        events.push(Event::Geometry(measurement));
                    }
                    Ok(())
                })),
            )?;
        }
        Ok(())
    }
    /// Returns whether the caller may acknowledge immediately. Initial attachment waits for the authenticated pipe.
    pub fn measured(
        &mut self,
        page: &Dashboard,
        m: Measurement,
        bounds: windows::Win32::Foundation::RECT,
    ) -> io::Result<bool> {
        let events = self.events.clone();
        if self.layout != m.serial || !page.current(m.document) {
            return Ok(true);
        }
        let mut zoom = 1.0;
        unsafe {
            page.view.controller.ZoomFactor(&mut zoom)?;
        }
        let scale = zoom * f64::from(unsafe { GetDpiForWindow(self.window.0) }) / 96.;
        let Some([x, y, r, b, tl, tr, br, bl]) = m.dom else {
            self.hide();
            return Ok(true);
        };
        let g = &m.rect;
        let l = ((g.x as i32).max(x) as f64 * scale).ceil() as i32;
        let t = ((g.y as i32).max(y) as f64 * scale).ceil() as i32;
        let right = (((g.x + g.width) as i32).min(r) as f64 * scale).floor() as i32;
        let bottom = (((g.y + g.height) as i32).min(b) as f64 * scale).floor() as i32;
        let w = right.min(bounds.right - bounds.left) - l;
        let h = bottom.min(bounds.bottom - bounds.top) - t;
        if w <= 0 || h <= 0 {
            self.hide();
            return Ok(true);
        }
        if unsafe {
            SetWindowPos(
                self.window.0,
                HWND_TOP,
                l + bounds.left,
                t + bounds.top,
                w,
                h,
                SWP_NOACTIVATE,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        clip(
            self.window,
            w,
            h,
            l,
            t,
            scale,
            [tl, tr, br, bl],
            g.menu_edges.as_deref(),
        )?;
        self.visible = true;
        self.zoom = g.zoom.map_or(0, |z| (z * 100.).round() as u16);
        if self.commands.is_some() {
            if self.attached() {
                self.publish(w, h)?;
                return Ok(true);
            }
            if m.embed {
                self.pending.push((m.document, m.request));
                return Ok(false);
            }
            return Ok(true);
        }
        if !m.embed {
            return Ok(true);
        }
        surface::mark_slot(self.window, m.ticket)?;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.ticket = Some(m.ticket);
        let (send, rx) = mpsc::channel();
        self.commands = Some(send);
        self.pending.push((m.document, m.request));
        let raw = self.window.0 as usize;
        thread::spawn(move || {
            if let Ok((file, pid)) = surface::connect(m.ticket, HWND(raw as _)) {
                events.push(Event::Attached(generation, pid));
                let _ = stream(file, rx, || events.push(Event::Address(generation)));
            }
            events.push(Event::Detached(generation));
        });
        Ok(false)
    }
    fn publish(&mut self, w: i32, h: i32) -> io::Result<()> {
        if self.applied != Some((w, h, self.zoom)) {
            self.commands
                .as_ref()
                .ok_or_else(|| io::Error::other("Browser disconnected"))?
                .send(Out::Layout(self.zoom))
                .map_err(io::Error::other)?;
            self.applied = Some((w, h, self.zoom));
        }
        unsafe {
            ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }
    pub fn acknowledge(&mut self, gen_id: u64, pid: u32) -> io::Result<Vec<(u64, Uuid)>> {
        if self.generation != gen_id {
            return Ok(vec![]);
        }
        self.pid = pid;
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.window.0, &mut r);
        }
        if self.visible {
            self.publish(r.right, r.bottom)?;
        }
        Ok(std::mem::take(&mut self.pending))
    }
    pub fn same(&self, gen_id: u64) -> bool {
        self.generation == gen_id
    }
    pub fn allow_foreground(&self, ticket: Uuid) {
        unsafe {
            if self.ticket == Some(ticket)
                && self.pid != 0
                && GetAncestor(self.window.0, GA_ROOT) == GetForegroundWindow()
            {
                AllowSetForegroundWindow(self.pid);
            }
        }
    }
    pub fn activate(&self) {
        unsafe {
            if self.visible
                && self.attached()
                && GetAncestor(self.window.0, GA_ROOT)
                    == windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow()
                && let Some(tx) = &self.commands
            {
                let _ = tx.send(Out::Claim);
            }
        }
    }
    fn hide(&mut self) {
        self.visible = false;
        unsafe {
            ShowWindow(self.window.0, SW_HIDE);
        }
    }
    pub fn close(&mut self) {
        self.hide();
        self.generation = self.generation.wrapping_add(1);
        self.layout = self.layout.wrapping_add(1);
        self.commands.take();
        self.pid = 0;
        self.applied = None;
        self.pending.clear();
        if let Some(id) = self.ticket.take() {
            surface::unmark_slot(self.window, id);
        }
    }
    pub fn outstanding(&mut self) -> Vec<(u64, Uuid)> {
        std::mem::take(&mut self.pending)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.close();
        unsafe {
            DestroyWindow(self.window.0);
        }
    }
}

fn stream(
    mut file: File,
    input: mpsc::Receiver<Out>,
    focus: impl Fn(),
) -> io::Result<()> {
    loop {
        match input.recv_timeout(Duration::from_millis(40)) {
            Ok(Out::Claim) => file.write_all(&[surface::CLAIM_PANEL])?,
            Ok(Out::Layout(z)) => {
                let [lo, hi] = z.to_le_bytes();
                file.write_all(&[surface::LAYOUT, lo, hi])?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        let mut count = 0;
        if unsafe {
            PeekNamedPipe(
                file.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut count,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if count != 0 {
            let mut b = [0];
            file.read_exact(&mut b)?;
            if b[0] != surface::FOCUS_ADDRESS {
                return Err(io::Error::other("Unexpected browser reply"));
            }
            focus();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn clip(
    hwnd: HWND,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    scale: f64,
    radii: [i32; 4],
    holes: Option<&[u32]>,
) -> io::Result<()> {
    struct Region(HRGN);
    impl Drop for Region {
        fn drop(&mut self) {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
    fn region(raw: HRGN) -> io::Result<Region> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Region(raw))
        }
    }
    unsafe {
        let whole = region(CreateRectRgn(0, 0, w, h))?;
        for (i, r) in radii.into_iter().enumerate() {
            let r = ((r as f64 * scale).round() as i32).clamp(0, w.min(h) / 2);
            if r == 0 {
                continue;
            }
            let left = i == 0 || i == 3;
            let top = i < 2;
            let x = if left { 0 } else { w - r };
            let y = if top { 0 } else { h - r };
            let piece = region(CreateRectRgn(x, y, x + r, y + r))?;
            let cx = if left { r } else { w - r };
            let cy = if top { r } else { h - r };
            let circle = region(CreateEllipticRgn(cx - r, cy - r, cx + r, cy + r))?;
            if CombineRgn(piece.0, piece.0, circle.0, RGN_DIFF) == 0
                || CombineRgn(whole.0, whole.0, piece.0, RGN_DIFF) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        for hole in holes.unwrap_or_default().as_chunks::<4>().0 {
            let [lx, ty, rx, by] =
                [hole[0], hole[1], hole[2], hole[3]].map(|v| v as f64 * scale);
            let part = region(CreateRectRgn(
                lx.floor() as i32 - x,
                ty.floor() as i32 - y,
                rx.ceil() as i32 - x,
                by.ceil() as i32 - y,
            ))?;
            if CombineRgn(whole.0, whole.0, part.0, RGN_DIFF) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        if SetWindowRgn(hwnd.0, whole.0, 1) == 0 {
            return Err(io::Error::last_os_error());
        }
        std::mem::forget(whole);
    }
    Ok(())
}
