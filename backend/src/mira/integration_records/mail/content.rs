use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use serde::Serialize;
use std::{collections::HashSet, sync::LazyLock};

pub(super) use super::super::AttachmentSnapshot as Attachment;
fn optional<T: JsonSchema>(
    generator: &mut schemars::SchemaGenerator,
) -> schemars::Schema {
    if generator.settings().contract.is_serialize() {
        generator.subschema_for::<T>()
    } else {
        generator.subschema_for::<Option<T>>()
    }
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Reply {
    pub(super) message_id: String,
    pub(super) thread_id: String,
    pub(super) from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, schema_with = "optional::<Vec<String>>")]
    pub(super) reply_to: Option<Vec<String>>,
    pub(super) subject: String,
}
impl Reply {
    pub fn validate(&self) -> Result<(), Error> {
        if !crate::mail::valid_id(&self.message_id)
            || !crate::mail::valid_id(&self.thread_id)
            || self.from.encode_utf16().count() > 1000
            || self.subject.encode_utf16().count() > 5000
            || self.reply_to.as_ref().is_some_and(|v| {
                v.len() > 100 || v.iter().any(|s| s.encode_utf16().count() > 1000)
            })
        {
            return Err(Error::bad("Invalid reply context."));
        }
        Ok(())
    }
}

// Order matches the reviewed JSON used to fingerprint existing drafts.
#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Fields {
    pub(super) to: Vec<String>,
    #[serde(default)]
    pub(super) cc: Vec<String>,
    #[serde(default)]
    pub(super) bcc: Vec<String>,
    pub subject: String,
    pub(super) text: String,
}

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Draft {
    #[serde(flatten)]
    pub fields: Fields,
    #[serde(default)]
    pub attachment_ids: Vec<Uuid>,
    /// Render text as Markdown and deliver both HTML and plain text.
    #[serde(default)]
    pub markdown: bool,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::mira::integration_records) struct Content {
    #[serde(flatten)]
    pub(super) fields: Fields,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, schema_with = "optional::<Reply>")]
    pub(super) reply: Option<Reply>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, schema_with = "optional::<String>")]
    pub(super) html: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

impl Fields {
    pub fn normalize(&mut self) -> Result<(), Error> {
        static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^[A-Za-z0-9_+-]+(?:\.[A-Za-z0-9_+-]+)*@[A-Za-z0-9]+(?:[.-][A-Za-z0-9]+)*\.[A-Za-z]{2,}$").expect("email pattern")
        });
        if self.to.is_empty() || self.to.len() + self.cc.len() + self.bcc.len() > 50 {
            return Err(Error::bad("Choose between one and fifty recipients."));
        }
        for group in [&mut self.to, &mut self.cc, &mut self.bcc] {
            if group.len() > 20 {
                return Err(Error::bad(
                    "Choose at most twenty recipients per address field.",
                ));
            }
            for address in group {
                *address = bounded(address, 1, 320)?.to_owned();
                if !EMAIL.is_match(address) {
                    return Err(Error::bad("Use a valid email address."));
                }
            }
        }
        self.subject = bounded(&self.subject, 1, 200)?.to_owned();
        if self.subject.contains(['\r', '\n']) {
            return Err(Error::bad("The subject must be on one line."));
        }
        self.text = bounded(&self.text, 1, 48_000)?.to_owned();
        Ok(())
    }
}

pub(super) async fn capture(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    ids: &[Uuid],
) -> Result<Vec<Attachment>, Error> {
    if ids.len() > crate::mail::MAX_ATTACHMENTS
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(Error::bad("Choose at most five different files."));
    }
    let mut snapshots = Vec::with_capacity(ids.len());
    let mut bytes = 0i64;
    for id in ids {
        let file = Attachment::load(tx, owner, *id).await?;
        bytes += i64::from(file.bytes);
        if bytes > crate::mail::ATTACHMENT_BYTES as i64 {
            return Err(Error::bad(
                "Email attachments must total no more than 4 MiB.",
            ));
        }
        snapshots.push(file);
    }
    Ok(snapshots)
}

impl Content {
    pub fn file_ids(&self) -> Vec<Uuid> {
        self.attachments.iter().map(|f| f.id).collect()
    }
    pub async fn request_body(&self) -> Result<Vec<u8>, Error> {
        let f = &self.fields;
        let mut body =
            json!({"to":f.to,"cc":f.cc,"bcc":f.bcc,"text":f.text,"track_opens":false});
        if let Some(html) = &self.html {
            body["html"] = json!(html);
        }
        if self.reply.is_some() {
            body["reply_all"] = json!(false);
        } else {
            body["subject"] = json!(f.subject);
        }
        let mut files = Vec::new();
        for f in &self.attachments {
            let data=crate::attachments::verified_bytes(f.id,f.bytes,&f.sha256).await
                .map_err(|_|Error::precondition("The email attachments could not be verified. Check the files before sending."))?;
            files.push(json!({"filename":f.name,"content_type":f.media_type,"content":STANDARD.encode(data)}));
        }
        if !files.is_empty() {
            body["attachments"] = Value::Array(files);
        }
        let body = serde_json::to_vec(&body)?;
        if body.len() > 6_000_000 {
            return Err(Error::bad(
                "This email exceeds the provider's 6 MB request limit.",
            ));
        }
        Ok(body)
    }
}
