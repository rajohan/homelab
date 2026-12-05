use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct Tab {
    pub id: Uuid,
    pub url: Option<String>,
    pub title: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub struct Tabs {
    pub selected_id: Uuid,
    #[schemars(length(min = 1, max = 8))]
    pub items: Vec<Tab>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub detached: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub can_go_back: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    pub can_go_forward: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Viewport")]
    pub viewport: Option<Viewport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    #[schemars(length(max = 256))]
    pub warning: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "lowercase")]
#[schemars(deny_unknown_fields)]
pub enum Viewport {
    Auto,
    Panel { width: u32, height: u32 },
    Desktop { width: u32, height: u32 },
    Mobile { width: u32, height: u32 },
}
