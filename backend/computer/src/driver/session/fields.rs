//! Background input stays on one observed UI Automation control. The worker
//! never activates the window, moves focus, or falls back to the keyboard.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use uuid::Uuid;
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance,
                CoInitializeEx, CoUninitialize,
            },
            Variant::VARIANT,
        },
        UI::Accessibility::{
            CUIAutomation8, IUIAutomation2, IUIAutomationElement,
            IUIAutomationElementArray, IUIAutomationValuePattern, TreeScope_Descendants,
            UIA_ControlTypePropertyId, UIA_EditControlTypeId, UIA_ValuePatternId,
        },
    },
    core::BSTR,
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::IsWindowEnabled,
    WindowsAndMessaging::{
        ES_PASSWORD, ES_READONLY, GA_ROOT, GWL_STYLE, GetAncestor, GetClassNameW,
        GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible, SMTO_ABORTIFHUNG,
        SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_SETTEXT,
    },
};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Each successful initialization is balanced on the worker
        // thread after releasing the apartment's interface references.
        unsafe { CoUninitialize() };
    }
}

#[derive(PartialEq)]
struct State {
    handle: HWND,
    native_edit: bool,
    label: String,
    rect: [i32; 4],
    value: [u8; 32],
}

struct Field {
    token: String,
    element: IUIAutomationElement,
    state: State,
}

pub(super) struct Fields {
    window: HWND,
    pid: i32,
    items: Vec<Field>,
    client: IUIAutomation2,
    // Keep last so that the interface references drop first.
    _apartment: Apartment,
}

impl Fields {
    pub(super) fn observe(
        window: usize,
        pid: u32,
        controls: &mut Vec<Value>,
        stop: &AtomicBool,
    ) -> Option<Self> {
        if controls.len() >= 200 || stop.load(Ordering::Acquire) {
            return None;
        }
        let start = Instant::now();
        // SAFETY: This private worker handles synchronous calls on one thread.
        // UIA failure simply leaves background text entry unavailable.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = Apartment;
            let client: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            client.SetConnectionTimeout(300).ok()?;
            client.SetTransactionTimeout(300).ok()?;
            let mut fields = Self {
                window: HWND(window as *mut _),
                pid: pid as i32,
                items: vec![],
                client,
                _apartment: apartment,
            };
            let elements = fields.descendants()?;
            for i in 0..elements.Length().ok()?.min(12) {
                if controls.len() >= 200
                    || start.elapsed() > Duration::from_millis(800)
                    || stop.load(Ordering::Acquire)
                {
                    break;
                }
                let Ok(element) = elements.GetElement(i) else {
                    continue;
                };
                let Some((state, _)) = fields.state(&element) else {
                    continue;
                };
                let token = Uuid::new_v4().simple().to_string();
                let label = if state.label.is_empty() {
                    format!("Text field {}", fields.items.len() + 1)
                } else {
                    state.label.clone()
                };
                controls.push(
                    json!({"role":"text_field", "token":token, "label":label,
                      "pointer":[state.rect[0].midpoint(state.rect[2]),state.rect[1].midpoint(state.rect[3])]}),
                );
                fields.items.push(Field {
                    token,
                    element,
                    state,
                });
            }
            drop(elements);
            (!fields.items.is_empty()).then_some(fields)
        }
    }

    fn descendants(&self) -> Option<IUIAutomationElementArray> {
        // SAFETY: The client and property value live through these synchronous
        // calls. Search only descendants of the selected top-level window.
        unsafe {
            let root = self.client.ElementFromHandle(self.window).ok()?;
            if root.CurrentProcessId().ok()? != self.pid {
                return None;
            }
            let edit = self
                .client
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_EditControlTypeId.0),
                )
                .ok()?;
            root.FindAll(TreeScope_Descendants, &edit).ok()
        }
    }

    fn state(
        &self,
        element: &IUIAutomationElement,
    ) -> Option<(State, IUIAutomationValuePattern)> {
        // SAFETY: The element is a live interface from this apartment.
        unsafe {
            if element.CurrentProcessId().ok()? != self.pid
                || element.CurrentControlType().ok()? != UIA_EditControlTypeId
                || !element.CurrentIsEnabled().ok()?.as_bool()
                || element.CurrentIsOffscreen().ok()?.as_bool()
                || element.CurrentIsPassword().ok()?.as_bool()
            {
                return None;
            }
            let pattern: IUIAutomationValuePattern =
                element.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
            if pattern.CurrentIsReadOnly().ok()?.as_bool() {
                return None;
            }
            let r = element.CurrentBoundingRectangle().ok()?;
            let value = pattern.CurrentValue().ok()?;
            if r.left >= r.right || r.top >= r.bottom || value.len() > 4096 {
                return None;
            }
            let name = element.CurrentName().ok()?;
            let label = if name == value || name.is_empty() || name.len() > 128 {
                String::new()
            } else {
                String::from_utf16(&name)
                    .ok()?
                    .replace(char::is_control, " ")
            };
            let handle = element.CurrentNativeWindowHandle().ok()?;
            let native_edit = if handle.0.is_null() {
                false
            } else {
                let mut class = [0; 64];
                let len = GetClassNameW(handle.0, class.as_mut_ptr(), class.len() as i32);
                if len == 0 {
                    return None;
                }
                String::from_utf16_lossy(&class[..len as usize])
                    .eq_ignore_ascii_case("Edit")
            };
            if native_edit {
                let exact = self.client.ElementFromHandle(handle).ok()?;
                if !self.client.CompareElements(element, &exact).ok()?.as_bool() {
                    return None;
                }
            }
            let state = State {
                handle,
                native_edit,
                label,
                rect: [r.left, r.top, r.right, r.bottom],
                // Do not send field contents to the model or retain plaintext.
                value: Sha256::digest(String::from_utf16(&value).ok()?.as_bytes()).into(),
            };
            Some((state, pattern))
        }
    }

    // The standard Edit UIA provider can activate an inactive window on
    // SetValue. Address that exact child directly, without focusing it.
    fn set_value(
        &self,
        state: &State,
        pattern: &IUIAutomationValuePattern,
        value: &BSTR,
    ) -> Result<(), &'static str> {
        // SAFETY: The observed element and its native handle were revalidated.
        // WM_SETTEXT is a system message and Windows marshals the terminated
        // string for the recipient. Never retry with a different input method.
        unsafe {
            if !state.native_edit {
                return pattern.SetValue(value).map_err(|_| "unknown");
            }
            let handle = state.handle.0;
            let mut pid = 0;
            let style = GetWindowLongW(handle, GWL_STYLE);
            if GetWindowThreadProcessId(handle, &mut pid) == 0
                || pid != self.pid as u32
                || GetAncestor(handle, GA_ROOT) != self.window.0
                || state.handle == self.window
                || style == 0
                || style & (ES_PASSWORD | ES_READONLY) != 0
                || IsWindowEnabled(handle) == 0
                || IsWindowVisible(handle) == 0
            {
                return Err("refused");
            }
            let mut result = 0;
            let sent = SendMessageTimeoutW(
                handle,
                WM_SETTEXT,
                0,
                value.as_ptr() as isize,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                300,
                &mut result,
            );
            if sent == 0 || result == 0 {
                return Err("unknown");
            }
            Ok(())
        }
    }

    pub(super) fn replace(
        &self,
        token: &str,
        text: &str,
        ready: impl FnOnce() -> bool,
    ) -> &'static str {
        let Some(field) = self.items.iter().find(|f| f.token == token) else {
            return "refused";
        };
        let Some(current) = self.descendants() else {
            return "refused";
        };
        // SAFETY: Recheck membership and the original field immediately before
        // writing. Never substitute a new control by name, position or index.
        unsafe {
            let present = (0..current.Length().unwrap_or(0).min(12)).any(|i| {
                current.GetElement(i).is_ok_and(|e| {
                    self.client
                        .CompareElements(&e, &field.element)
                        .is_ok_and(|v| v.as_bool())
                })
            });
            if !present {
                return "refused";
            }
            let Some((state, pattern)) = self.state(&field.element) else {
                return "refused";
            };
            let value = BSTR::from(text);
            if state != field.state || !ready() {
                return "refused";
            }
            if let Err(effect) = self.set_value(&state, &pattern, &value) {
                return effect;
            }
            if pattern.CurrentValue().is_ok_and(|v| v == value) {
                "confirmed"
            } else {
                "unverified"
            }
        }
    }
}
