//! Interactive operator shells on configured hosts.
//!
//! The dashboard relays an authenticated WebSocket to the separate terminal host over
//! a private Unix socket. Only the terminal host holds the SSH identities; it verifies
//! recent MFA and the operator allowlist with Auth itself before starting or resuming
//! a shell, and ends shells when the dashboard sign-in ends.
mod access;
#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod host;
#[cfg(target_os = "linux")]
pub(crate) mod pty;
mod relay;
mod wire;

#[cfg(target_os = "linux")]
pub(crate) use host::serve;
pub(crate) use relay::router;

use crate::mcp::input_schema;
use serde_json::{Value, json};

pub(crate) const TARGETS: &str = "/api/terminal/targets";
const SSH_ACCESS: &str = "/api/terminal/ssh-access";
pub(crate) const END: &str = "/api/terminal/end";
pub(crate) const SESSION: &str = "/api/terminal/session";

/// Only the deployment chooses the socket. The browser never supplies a path.
fn socket() -> Option<std::path::PathBuf> {
    if !cfg!(unix) {
        return None;
    }
    std::env::var_os("HOMELAB_TERMINAL_SOCKET")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
}

pub(crate) fn transports() -> Vec<Value> {
    vec![
        json!({"name":"terminalTargets","method":"POST","path":TARGETS,"transport":"http","outputSchema":crate::mcp::serialized_schema::<wire::Catalog>()}),
        json!({"name":"terminalSshAccess","method":"POST","path":SSH_ACCESS,"transport":"http","inputSchema":input_schema::<access::Request>(), "outputSchema":crate::mcp::serialized_schema::<access::Report>()}),
        json!({"name":"terminalEnd","method":"POST","path":END,"transport":"http","inputSchema":input_schema::<wire::EndRequest>()}),
        json!({"name":"terminalSession","method":"GET","path":SESSION,"transport":"websocket","subprotocol":wire::PROTOCOL,"payloadProtocol":"terminal","clientSchema":input_schema::<wire::ClientMessage>(),"serverSchema":crate::mcp::serialized_schema::<wire::ServerMessage>()}),
    ]
}
