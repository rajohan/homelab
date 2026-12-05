use super::model::*;
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Value, json};
use uuid::Uuid;

fn describe<T: JsonSchema>(mut settings: SchemaSettings) -> Value {
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    json!(settings.into_generator().into_root_schema_for::<T>())
}

/// Describe the object passed in MCP arguments for each task operation.
pub fn schema(op: &str) -> Value {
    let settings = SchemaSettings::draft2020_12().for_deserialize();
    match op {
        "tasks.list" => describe::<Filters>(settings),
        "tasks.read" => {
            let mut schema = describe::<Lookup>(settings);
            schema["type"] = json!("object");
            schema
        }
        "tasks.references" => describe::<References>(settings),
        "tasks.create" => describe::<Create>(settings),
        "tasks.update" => describe::<Update>(settings),
        "tasks.delete" => describe::<Revision>(settings),
        "tasks.progress" => describe::<ProgressPage>(settings),
        "tasks.addProgress" => describe::<NewProgress>(settings),
        _ => Value::Null,
    }
}

/// Describe the serialized domain result, before the MCP transport wraps it.
pub(crate) fn output_schema(op: &str) -> Value {
    use crate::mcp::serialized_schema;
    match op {
        "tasks.list" => serialized_schema::<Page<Task, Cursor>>(),
        "tasks.read" => serialized_schema::<Task>(),
        "tasks.references" => serialized_schema::<Vec<Number>>(),
        "tasks.create" | "tasks.update" => serialized_schema::<Saved>(),
        "tasks.delete" => serialized_schema::<()>(),
        "tasks.progress" => serialized_schema::<Page<Progress, Uuid>>(),
        "tasks.addProgress" => serialized_schema::<Added>(),
        _ => Value::Null,
    }
}
