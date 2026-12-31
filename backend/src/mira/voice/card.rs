//! The call can discuss one current card. Its full review stays in the dashboard.
//! Never put raw arguments, terminal input, recipients or credential IDs in Live.
use super::*;
use crate::mira::{operations, proposals::Review};

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Card {
    id: Uuid,
    input_hash: String,
    prompts: Vec<String>,
    // Free-form commands and private changes must be in view. A short spoken
    // description cannot replace their exact arguments.
    show_details: bool,
}

fn safe(text: &str) -> bool {
    !text.trim().is_empty() && super::live::shareable(text)
}

fn questions(input: &Value) -> Option<Vec<String>> {
    let items = input["questions"].as_array()?;
    if !(1..=3).contains(&items.len()) {
        return None;
    }
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut text = item["title"].as_str()?.to_owned();
            if let Some(options) = item["options"]
                .as_array()
                .filter(|options| !options.is_empty())
            {
                let options = options
                    .iter()
                    .map(Value::as_str)
                    .collect::<Option<Vec<_>>>()?;
                text.push_str(&format!(" Choices: {}", options.join(" / ")));
            }
            if i == 0
                && let Some(finding) = input["findings"].as_str()
                && text.len() + finding.len() <= 340
            {
                text = format!("{finding} {text}");
            }
            Some(text)
        })
        .collect()
}

impl Card {
    pub(super) fn new(
        id: Uuid,
        input_hash: String,
        tool: &str,
        input: Value,
    ) -> Option<Self> {
        let (prompts, show_details) = if tool == "mira_request_user_input" {
            (questions(&input)?, false)
        } else {
            let (question, details) = match proposals::review(tool, &input, &input_hash)?
            {
                Review::QueueRestart => (
                    format!(
                        "Restart {} on {}? {}",
                        input["label"].as_str()?,
                        input["host"].as_str()?,
                        input["impact"].as_str()?
                    ),
                    false,
                ),
                Review::QueueBackup {
                    action,
                    group,
                    datastore,
                    created_at,
                    impact,
                    ..
                } => (
                    format!("{action} for {datastore}, {group} ({created_at})? {impact}"),
                    false,
                ),
                Review::OrganizeMail { action } => {
                    (format!("{action} for the message shown?"), true)
                }
                Review::RunSsh if tool == operations::GH => (
                    "Allow the displayed GitHub request once as Mira?".into(),
                    true,
                ),
                Review::RunSsh => {
                    let target = input["target"].as_str()?;
                    let kind = if tool == operations::TERMINAL {
                        "terminal action"
                    } else if input["isolated"] == true {
                        "isolated analysis"
                    } else {
                        "SSH command"
                    };
                    (
                        format!("Allow the displayed {kind} for {target} once?"),
                        true,
                    )
                }
                Review::RunAction => (
                    format!(
                        "Allow the displayed action once? Action: {}",
                        tool.replace('_', " ")
                    ),
                    true,
                ),
                Review::Unavailable { .. } => return None,
            };
            (vec![question], details)
        };
        // A long or sensitive card remains available by touch. Never truncate
        // the scope of a proposed change to make it fit a speech event.
        if prompts.iter().any(|text| text.len() > 350 || !safe(text)) {
            return None;
        }
        Some(Self {
            id,
            input_hash,
            prompts,
            show_details,
        })
    }

    pub(super) fn matches(&self, id: Uuid, hash: &str) -> bool {
        self.id == id && self.input_hash == hash
    }
}
