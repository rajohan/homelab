//! JSON exchanged with the sign-in page while completing an OIDC interaction.
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub(crate) const PATH: &str = "/sign-in/complete";
pub(super) const INTERACTION_ID_LIMIT: usize = 512;

fn text<const MAX: usize>(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"string","minLength":1,"maxLength":MAX,"x-maxUtf16Length":MAX})
}

fn origin(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = text::<512>(generator);
    schema.insert("format".into(), "whatwg-url".into());
    schema
}

fn scopes(generator: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"array","maxItems":32,"items":text::<100>(generator)})
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub(super) enum Completion {
    Inspect(Inspect),
    Decide(Decision),
}

// A flattened field requires a JSON object at the HTTP boundary. Serde also accepts
// positional arrays for ordinary structs when they are deserialized directly.
#[derive(Deserialize)]
pub(super) struct CompletionBody {
    #[serde(flatten)]
    pub action: Completion,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Decision {
    #[schemars(schema_with = "text::<INTERACTION_ID_LIMIT>")]
    pub interaction_id: String,
    pub account_id: Uuid,
    pub decision: Choice,
}

#[derive(Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Choice {
    Approve,
    Deny,
}

#[derive(Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Reply<'a> {
    Consent {
        consent: Consent<'a>,
    },
    Redirect {
        #[schemars(schema_with = "text::<4096>")]
        redirect: String,
    },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Consent<'a> {
    #[schemars(schema_with = "text::<INTERACTION_ID_LIMIT>")]
    pub interaction_id: &'a str,
    pub account_id: Uuid,
    #[schemars(schema_with = "text::<512>")]
    pub client_id: &'a str,
    #[schemars(schema_with = "text::<200>")]
    pub client_name: &'a str,
    #[schemars(schema_with = "text::<100>")]
    pub username: &'a str,
    #[schemars(schema_with = "origin")]
    pub redirect_origin: String,
    #[schemars(schema_with = "scopes")]
    pub scopes: Vec<&'a str>,
}

pub(crate) fn operation() -> Value {
    crate::http::contracts::endpoint::<Completion, Reply>("oidcInteraction", "POST", PATH)
}
