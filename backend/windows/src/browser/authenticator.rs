//! Observe only the initiating WebView process's CTAP operation boundaries.
use std::{
    collections::HashMap,
    mem::size_of_val,
    os::windows::io::{FromRawHandle, OwnedHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT},
        System::{EventLog::*, Threading::CreateEventW},
    },
    core::{HSTRING, w},
};
struct Event(EVT_HANDLE);
impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}
pub struct Authenticator {
    events: Event,
    fields: Event,
    _signal: OwnedHandle,
    pid: u32,
    operations: HashMap<(u32, bool), Instant>,
}
impl Authenticator {
    pub fn subscribe(pid: u32) -> windows::core::Result<Self> {
        unsafe {
            let signal = CreateEventW(None, false, false, None)?;
            let owned = OwnedHandle::from_raw_handle(signal.0);
            let fields = Event(EvtCreateRenderContext(
                Some(&[
                    w!("Event/System/EventID"),
                    w!("Event/System/Execution/@ProcessID"),
                    w!("Event/System/Execution/@ThreadID"),
                ]),
                EvtRenderContextValues.0,
            )?);
            let query = HSTRING::from(format!(
                "*[System[Provider[@Name='Microsoft-Windows-WebAuthN'] and Execution[@ProcessID={pid}] and (EventID=1000 or EventID=1001 or EventID=1002 or EventID=1003 or EventID=1004 or EventID=1005)]]"
            ));
            let events = Event(EvtSubscribe(
                None,
                Some(signal),
                w!("Microsoft-Windows-WebAuthN/Operational"),
                &query,
                None,
                None,
                None,
                EvtSubscribeToFutureEvents.0,
            )?);
            Ok(Self {
                events,
                fields,
                _signal: owned,
                pid,
                operations: Default::default(),
            })
        }
    }
    pub fn pending(&mut self) -> bool {
        let now = Instant::now();
        self.operations.retain(|_, end| *end > now);
        for _ in 0..64 {
            let mut one = [0];
            let mut n = 0;
            let result = unsafe { EvtNext(self.events.0, &mut one, 0, 0, &mut n) };
            match result {
                Ok(()) if n == 1 => {}
                Err(e)
                    if [ERROR_NO_MORE_ITEMS.to_hresult(), ERROR_TIMEOUT.to_hresult()]
                        .contains(&e.code()) =>
                {
                    break;
                }
                _ => {
                    self.operations.clear();
                    break;
                }
            }
            let event = Event(EVT_HANDLE(one[0]));
            let (mut size, mut count) = (0, 0);
            let mut values = [EVT_VARIANT::default(); 3];
            let ok = unsafe {
                EvtRender(
                    Some(self.fields.0),
                    event.0,
                    EvtRenderEventValues.0,
                    size_of_val(&values) as u32,
                    Some(values.as_mut_ptr().cast()),
                    &mut size,
                    &mut count,
                )
            };
            if ok.is_err()
                || count != 3
                || values[0].Type != EvtVarTypeUInt16.0 as u32
                || values[1..]
                    .iter()
                    .any(|v| v.Type != EvtVarTypeUInt32.0 as u32)
            {
                continue;
            }
            let (id, pid, thread) = unsafe {
                (
                    values[0].Anonymous.UInt16Val,
                    values[1].Anonymous.UInt32Val,
                    values[2].Anonymous.UInt32Val,
                )
            };
            if pid != self.pid || !(1000..=1005).contains(&id) {
                continue;
            }
            let key = (thread, id >= 1003);
            if matches!(id, 1000 | 1003) {
                if self.operations.len() < 16 || self.operations.contains_key(&key) {
                    self.operations.insert(key, now + Duration::from_secs(600));
                }
            } else {
                self.operations.remove(&key);
            }
        }
        !self.operations.is_empty()
    }
}
