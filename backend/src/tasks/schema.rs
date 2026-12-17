use super::model::*;
use crate::mcp::input_schema;
use serde_json::{Value, json};
use uuid::Uuid;

/// Describe the object passed in MCP arguments for each task operation.
pub fn schema(op: &str) -> Value {
    match op {
        "tasks.list" => input_schema::<Filters>(),
        "tasks.read" => {
            let mut schema = input_schema::<Lookup>();
            schema["type"] = json!("object");
            schema
        }
        "tasks.references" => input_schema::<References>(),
        "tasks.create" => input_schema::<Edit>(),
        "tasks.update" => input_schema::<Update>(),
        "tasks.delete" => input_schema::<Revision>(),
        "tasks.progress" => input_schema::<ProgressPage>(),
        "tasks.addProgress" => input_schema::<NewProgress>(),
        "tasks.changeProgress" => input_schema::<ChangeProgress>(),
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
        "tasks.addProgress" | "tasks.changeProgress" => serialized_schema::<Added>(),
        _ => Value::Null,
    }
}
