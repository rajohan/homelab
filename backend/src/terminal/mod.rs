//! Interactive operator shells on configured hosts.
//!
//! The dashboard relays an authenticated WebSocket to the separate terminal host over
//! a private Unix socket. Only the terminal host holds the SSH identities; it verifies
//! recent MFA and the operator allowlist with Auth itself before starting or resuming
//! a shell, and ends shells when the dashboard sign-in ends.
#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod host;
#[cfg(target_os = "linux")]
mod pty;
mod relay;
mod wire;

#[cfg(target_os = "linux")]
pub(crate) use host::serve;
pub(crate) use relay::router;

use serde_json::{Value, json};

pub(crate) const TARGETS: &str = "/api/terminal/targets";
pub(crate) const END: &str = "/api/terminal/end";
pub(crate) const SESSION: &str = "/api/terminal/session";

fn input<T: schemars::JsonSchema>() -> Value {
    let mut settings =
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    json!(settings.into_generator().into_root_schema_for::<T>())
}

pub(crate) fn transports() -> Vec<Value> {
    vec![
        json!({"name":"terminalTargets","method":"POST","path":TARGETS,"transport":"http","outputSchema":crate::mcp::serialized_schema::<wire::Catalog>()}),
        json!({"name":"terminalEnd","method":"POST","path":END,"transport":"http","inputSchema":input::<wire::EndRequest>()}),
        json!({"name":"terminalSession","method":"GET","path":SESSION,"transport":"websocket","subprotocol":wire::PROTOCOL,"payloadProtocol":"terminal","clientSchema":input::<wire::ClientMessage>(),"serverSchema":crate::mcp::serialized_schema::<wire::ServerMessage>()}),
    ]
}
