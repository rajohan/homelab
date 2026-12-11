//! Console and loading problems of a page, kept for the model's next observation.
use super::{
    Result,
    page::{Page, devtools},
};
use homelab_browser::diagnostics::EVENTS;
use serde_json::{Value, json};
use webview2_com::DevToolsProtocolEventReceivedEventHandler;

/// An event larger than this names no problem worth keeping.
const LARGEST: usize = 65_536;

/// Follows what the page reports from now on. The model has no developer tools window.
pub fn listen(p: &Page) -> Result<()> {
    for method in EVENTS {
        let sink = p.problems.clone();
        let mut token = 0;
        unsafe {
            let receiver = p
                .view
                .core
                .GetDevToolsProtocolEventReceiver(&crate::view::wide(method))?;
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                    move |_, e| {
                        let Some(e) = e else { return Ok(()) };
                        let raw = crate::view::string(|v| e.ParameterObjectAsJson(v))?;
                        if raw.len() <= LARGEST
                            && let Ok(data) = serde_json::from_str::<Value>(&raw)
                        {
                            sink.borrow_mut().event(method, &data);
                        }
                        Ok(())
                    },
                )),
                &mut token,
            )?;
        }
    }
    devtools(&p.view.core, "Runtime.enable", json!({}))?;
    devtools(&p.view.core, "Log.enable", json!({}))?;
    Ok(())
}
