use super::*;
use crate::mcp::serialized_schema;

pub(super) fn skill_id(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    match super::ids() {
        Ok(ids) => {
            schemars::json_schema!({"type":"string","enum":ids.collect::<Vec<_>>()})
        }
        Err(_) => schemars::json_schema!({"type":"string"}),
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RunSkill<'a> {
    #[schemars(schema_with = "skill_id")]
    pub id: &'a str,
    pub description: &'a str,
    pub entrypoint: &'a str,
    pub package_hash: &'a str,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
    #[serde(skip)]
    pub index: crate::mira::text_page::Index,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Compatibility {
    Offline,
    Available,
    UpdateRequired,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Control {
    pub key: String,
    pub enabled: bool,
    pub reason: Option<String>,
    pub until: Option<String>,
    pub version: i32,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct OperatorSkill<'a> {
    #[serde(flatten)]
    pub metadata: &'a Metadata,
    pub package_hash: &'a str,
    pub files: &'a [File],
    pub compatibility: Compatibility,
    pub control: Control,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Document<'a> {
    #[schemars(schema_with = "skill_id")]
    pub id: &'a str,
    pub version: &'a str,
    pub package_hash: &'a str,
    pub path: &'a str,
    pub sha256: &'a str,
    pub content: &'a str,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub total_characters: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub integration: Option<&'a str>,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_skills_list" => {
            json!({"$defs":{"Operator":serialized_schema::<Vec<OperatorSkill>>(),"Run":serialized_schema::<Vec<RunSkill>>()},
            "anyOf":[{"$ref":"#/$defs/Operator"},{"$ref":"#/$defs/Run"}]})
        }
        "mira_skills_read" => serialized_schema::<Document>(),
        _ => return None,
    })
}
