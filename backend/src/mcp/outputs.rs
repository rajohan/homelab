use serde_json::{Map, Value, json};

pub(super) fn schema(op: &str) -> Option<Value> {
    if op.starts_with("system_") {
        return crate::system::output_schema(op);
    }
    if op.starts_with("automation_") {
        return crate::automation::output_schema(op);
    }
    if op.starts_with("browser_") || op.starts_with("mira_browser_") {
        return crate::browser::output_schema(op);
    }
    if op.starts_with("computers_")
        || op.starts_with("mira_computer_")
        || op == "mira_live_assistance_finish"
    {
        return crate::companion::output_schema(op);
    }
    if op.starts_with("calendar.") {
        return Some(crate::calendar::output_schema(op));
    }
    if op.starts_with("tasks.") {
        return Some(crate::tasks::output_schema(op));
    }
    if op.starts_with("ops_") {
        let full = crate::ops::output_schema(op)?;
        return Some(if crate::ops::read_only(op) {
            json!({
                "$defs":{"Unpaged":full,"Projected":crate::ops::projection::output_schema()},
                "anyOf":[{"$ref":"#/$defs/Unpaged"},{"$ref":"#/$defs/Projected"}]
            })
        } else {
            full
        });
    }
    match op {
        "mira_agents_delete"
        | "mira_automations_delete"
        | "mira_channels_delete"
        | "mira_folders_delete"
        | "mira_conversations_file"
        | "mira_chatgpt_cancel"
        | "mira_code_cancel"
        | "mira_code_inspect"
        | "mira_controls_set"
        | "mira_conversations_change"
        | "mira_conversations_rename"
        | "mira_improvements_resolve"
        | "mira_mail_cancel"
        | "mira_memory_delete"
        | "mira_publications_cancel"
        | "mira_reports_change"
        | "mira_runs_cancel"
        | "mira_runtime_settings"
        | "mira_runtime_default"
        | "mira_social_cancel" => Some(json!({"type":"null"})),
        _ => crate::mira::output::schema(op),
    }
}

/// MCP describes the structured response object. References in its payload schema
/// still resolve from the root of that object.
pub(super) fn envelope(mut payload: Value) -> Map<String, Value> {
    let mut root = Map::new();
    if let Some(object) = payload.as_object_mut() {
        for key in ["$schema", "$defs", "definitions"] {
            if let Some(value) = object.remove(key) {
                root.insert(key.to_owned(), value);
            }
        }
    }
    root.insert("type".into(), json!("object"));
    root.insert("properties".into(), json!({"result":payload}));
    root.insert("required".into(), json!(["result"]));
    root.insert("additionalProperties".into(), false.into());
    root
}
