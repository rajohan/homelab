//! Homelab payloads carried by the MCP Events extension and the positions resource.
//! The MCP SDK continues to own the surrounding JSON-RPC and resource envelopes.
use super::{POSITIONS_URI, Poll, STREAMS, webhooks};
use crate::mcp::serialized_schema;
use chrono::{DateTime, Utc};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub(super) const LIST: &str = "events/list";
pub(super) const POLL: &str = "events/poll";
pub(super) const SUBSCRIBE: &str = "events/subscribe";
pub(super) const UNSUBSCRIBE: &str = "events/unsubscribe";
pub(crate) const EXTENSION: &str = "io.modelcontextprotocol/events";

pub(super) fn stream_name(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"string","enum":stream_names()})
}
fn stream_names() -> Vec<&'static str> {
    STREAMS.iter().map(|item| item.0).collect()
}
pub(super) fn empty_arguments() -> Schema {
    json_schema!({"type":"object","properties":{},"additionalProperties":false})
}
pub(super) fn arguments(_: &mut SchemaGenerator) -> Schema {
    empty_arguments()
}
pub(super) fn nonnegative(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":["integer","null"],"minimum":0,"maximum":u64::MAX})
}
pub(super) fn positive_ttl(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":["integer","null"],"minimum":1,"maximum":u64::MAX})
}
pub(super) fn positive_count(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":["integer","null"],"minimum":1,"maximum":u32::MAX})
}
pub(super) fn webhook_mode(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"string","const":"webhook"})
}

#[derive(Serialize, JsonSchema)]
pub(super) struct EventData {
    pub(super) kind: String,
    pub(super) subject: String,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    pub(super) event_id: Uuid,
    #[schemars(schema_with = "stream_name")]
    pub(super) name: String,
    pub(super) timestamp: DateTime<Utc>,
    pub(super) data: EventData,
    pub(super) cursor: String,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct PollResult {
    pub(super) events: Vec<Event>,
    pub(super) cursor: String,
    pub(super) truncated: bool,
    pub(super) has_more: bool,
    #[schemars(schema_with = "interval")]
    pub(super) next_poll_ms: u16,
}
fn interval(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"integer","enum":[0,15000]})
}
#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Delivery {
    Poll,
    Webhook,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Definition<'a> {
    #[schemars(schema_with = "stream_name")]
    pub(super) name: &'a str,
    pub(super) description: &'a str,
    pub(super) delivery: &'a [Delivery],
    #[schemars(with = "Map<String, Value>")]
    pub(super) input_schema: &'a Value,
    #[schemars(with = "Map<String, Value>")]
    pub(super) payload_schema: &'a Value,
}
#[derive(Serialize, JsonSchema)]
pub(super) struct Definitions<'a> {
    pub(super) events: Vec<Definition<'a>>,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Subscription {
    pub(super) id: String,
    pub(super) refresh_before: DateTime<Utc>,
    pub(super) cursor: String,
    pub(super) truncated: bool,
}
#[derive(Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum ControlMessage {
    Gap { cursor: String },
    Terminated { error: Revoked },
}
#[derive(Serialize, JsonSchema)]
pub(super) struct Revoked {
    #[schemars(schema_with = "revoked_code")]
    pub(super) code: i32,
    pub(super) message: &'static str,
}
fn revoked_code(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"integer","const":-32024})
}

pub(super) fn payload_schema() -> Value {
    let mut shape = serialized_schema::<EventData>();
    shape.as_object_mut().unwrap().remove("title");
    shape
}
fn input<T: JsonSchema>() -> Value {
    let mut settings =
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}
fn extension(name: &str, method: &str, input: Value, mut output: Value) -> Value {
    // rmcp adds this discriminator starting with MCP 2026-07-28.
    output["properties"]["resultType"] = json!({"type":"string","const":"complete"});
    json!({"name":name,"transport":"mcp-extension","extension":EXTENSION,"method":method,
           "inputSchema":input,"outputSchema":output})
}

pub(crate) fn transports() -> Vec<Value> {
    let position = json!({"type":"string","pattern":"^[0-9]+$"});
    let positions: Map<_, _> = stream_names()
        .into_iter()
        .map(|name| (name.to_string(), position.clone()))
        .collect();
    let empty = empty_arguments().to_value();
    vec![
        json!({"name":"eventPositions","transport":"mcp-resource","method":"resources/read",
               "resourceUri":POSITIONS_URI,"streams":stream_names(),
               "outputSchema":{"type":"object","properties":positions,"additionalProperties":position}}),
        extension(
            "eventList",
            LIST,
            json!({"type":"object","properties":{"cursor":{"type":"null"}}}),
            serialized_schema::<Definitions>(),
        ),
        extension(
            "eventPoll",
            POLL,
            input::<Poll>(),
            serialized_schema::<PollResult>(),
        ),
        extension(
            "eventSubscribe",
            SUBSCRIBE,
            input::<webhooks::Subscribe>(),
            serialized_schema::<Subscription>(),
        ),
        extension(
            "eventUnsubscribe",
            UNSUBSCRIBE,
            input::<webhooks::Unsubscribe>(),
            empty,
        ),
        json!({"name":"eventDelivery","transport":"webhook","method":"POST","extension":EXTENSION,
               "inputSchema":{"oneOf":[serialized_schema::<Event>(),serialized_schema::<ControlMessage>()]}}),
    ]
}
