use super::*;
mod github;
mod moltbook;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Message {
    message_id: String,
    timestamp: chrono::DateTime<chrono::Utc>,
    from: String,
    subject: String,
    preview: String,
    flags: mail::inbox::organize::Flags,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Inbox {
    #[schemars(extend("const"="untrusted_mail"))]
    trust: String,
    inbox_id: String,
    messages: Vec<Message>,
    next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageDetail {
    #[schemars(extend("const"="untrusted_mail"))]
    trust: String,
    inbox_id: String,
    read_status: mail::inbox::organize::ReadStatus,
    message_id: String,
    thread_id: String,
    from: String,
    reply_to: Vec<String>,
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    format: BodyFormat,
    content: String,
    truncated: bool,
    attachments: Vec<mail::inbox::Attached>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MailSource {
    message_id: String,
    attachment_id: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Imported {
    file: crate::attachments::Metadata,
    source: MailSource,
    #[schemars(extend("const"="untrusted_mail_attachment"))]
    trust: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum BodyFormat {
    UntrustedText,
    UntrustedHtmlText,
}

pub(super) fn schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_integrations" => crate::mira::integrations::output_schema(),
        "mira_mail_unread" => serialized_schema::<mail::inbox::client::Unread>(),
        "mira_mail_browse" => serialized_schema::<mail::inbox::client::Mailbox>(),
        "mira_mail_thread" => serialized_schema::<mail::inbox::client::ThreadPage>(),
        mail::inbox::organize::PROPOSE => {
            serialized_schema::<crate::mira::proposals::Awaiting>()
        }
        mail::inbox::organize::NAME | mail::inbox::organize::MANAGE => {
            serialized_schema::<mail::inbox::organize::Flags>()
        }
        "mira_mail_list" => serialized_schema::<Inbox>(),
        mail::inbox::READ => serialized_schema::<MessageDetail>(),
        "mira_mail_attachment_import" => serialized_schema::<Imported>(),
        _ => {
            return github::schema(name)
                .or_else(|| moltbook::schema(name))
                .or_else(|| crate::mira::integrations::herenow::output_schema(name));
        }
    })
}
