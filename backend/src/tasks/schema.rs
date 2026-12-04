use super::{ASSIGNEES, MAX_REFERENCE, PRIORITIES, STATUSES};
use serde_json::{Value, json};

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn text(max: usize) -> Value {
    json!({"type":"string","maxLength":max})
}

/// Describe task operations for MCP clients. Authorization is checked at execution.
pub fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    let at = json!({"type":"string","format":"date-time"});
    let version = json!({"type":"integer","minimum":1});
    let number = json!({"type":"integer","minimum":1,"maximum":MAX_REFERENCE});
    match op {
        "tasks.list" => {
            let cursor = object(
                json!({"id":id,"rank":{"type":"integer","minimum":0,"maximum":3},"at":at}),
                &["id", "rank", "at"],
            );
            object(
                json!({"search":text(160),"assignee":{"enum":["operator","mira"]},"status":{"enum":STATUSES},
                "due":{"type":"boolean"},"before":{"oneOf":[id,cursor]},"archived":{"type":"boolean"}}),
                &[],
            )
        }
        "tasks.read" => {
            let mut lookup = object(json!({"id":id,"number":number}), &[]);
            lookup["oneOf"] = json!([{"required":["id"]},{"required":["number"]}]);
            lookup
        }
        "tasks.references" => object(
            json!({"numbers":{"type":"array","minItems":1,"maxItems":100,"items":number}}),
            &["numbers"],
        ),
        "tasks.progress" => object(json!({"id":id,"before":id}), &["id"]),
        "tasks.addProgress" => object(
            json!({"taskId":id,"text":{"type":"string","minLength":1,"maxLength":4000}}),
            &["taskId", "text"],
        ),
        "tasks.delete" => object(json!({"id":id,"version":version}), &["id", "version"]),
        "tasks.create" | "tasks.update" => {
            let mut props = json!({
                "title":{"type":"string","minLength":1,"maxLength":160},
                "description":text(32000),"status":{"enum":STATUSES},"assignee":{"enum":ASSIGNEES},
                "priority":{"enum":PRIORITIES},
                "labels":{"type":"array","maxItems":12,"items":{"type":"string","minLength":1,"maxLength":40}},
                "dueAt":{"anyOf":[at,{"type":"null"}]},"completionCriteria":text(4000),
                "conversationId":{"anyOf":[id,{"type":"null"}]},"autoStart":{"type":"boolean"}
            });
            let mut required = vec![
                "title",
                "description",
                "status",
                "assignee",
                "priority",
                "labels",
                "completionCriteria",
            ];
            if op == "tasks.update" {
                props["id"] = id;
                props["version"] = version;
                required.extend(["id", "version"]);
            }
            object(props, &required)
        }
        _ => Value::Null,
    }
}
