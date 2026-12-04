use super::*;
use crate::ops::http;
use chrono::Duration;
#[derive(Deserialize)]
pub(super) struct Verification {
    #[serde(rename = "verification_code")]
    pub code: String,
    #[serde(rename = "challenge_text")]
    pub text: String,
    pub expires_at: DateTime<Utc>,
}
pub(super) enum Outcome {
    Unknown,
    Limited(DateTime<Utc>),
    Confirmed {
        id: Option<String>,
        status: &'static str,
        verification: Option<Verification>,
    },
}
fn completed(id: Option<String>, status: &'static str) -> Outcome {
    Outcome::Confirmed {
        id,
        status,
        verification: None,
    }
}
fn created(v: &Value, kind: &str) -> Outcome {
    let item = &v[kind];
    let Some(id) = item["id"]
        .as_str()
        .filter(|id| integrations::identifier(id))
        .map(String::from)
    else {
        return Outcome::Unknown;
    };
    let state = item.get("verification_status");
    if let Some(raw) = item
        .get("verification")
        .filter(|s| !s.is_null())
        .or(v.get("verification").filter(|s| !s.is_null()))
    {
        let Ok(challenge) = Verification::deserialize(raw) else {
            return completed(Some(id), "needs_attention");
        };
        if !(1..=512).contains(&challenge.code.encode_utf16().count())
            || !(1..=4000).contains(&challenge.text.encode_utf16().count())
        {
            return completed(Some(id), "needs_attention");
        }
        if state.is_none() || state == Some(&json!("pending")) {
            return Outcome::Confirmed {
                id: Some(id),
                status: "verification_required",
                verification: Some(challenge),
            };
        }
    }
    let required = v.get("verification_required");
    let accepted = (state.is_none()
        && (required.is_none() || required == Some(&Value::Bool(false))))
        || (state.and_then(Value::as_str) == Some("verified")
            && required != Some(&Value::Bool(true)));
    completed(
        Some(id),
        if accepted {
            "submitted"
        } else {
            "needs_attention"
        },
    )
}
pub(super) async fn submit(p: &Provider, a: &Attempt) -> Result<Outcome, Error> {
    let kind = match &a.content {
        Content::Post { .. } => "post",
        Content::Comment { .. } => "comment",
    };
    let (path, body) = if let Some((code, answer, _)) = &a.verification {
        (
            "verify".into(),
            json!({"verification_code":code,"answer":answer}),
        )
    } else {
        match &a.content {
            Content::Post {
                community,
                title,
                text,
            } => (
                "posts".into(),
                json!({"submolt_name":community,"title":title,"content":text,"type":"text"}),
            ),
            Content::Comment {
                post_id,
                parent_id,
                text,
            } => {
                let mut body = json!({"content":text});
                if let Some(id) = parent_id {
                    body["parent_id"] = json!(id);
                }
                (format!("posts/{post_id}/comments"), body)
            }
        }
    };
    let resp = p.submit(&path, body).await?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let delay = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1800)
            .clamp(20, 86400);
        return Ok(Outcome::Limited(
            Utc::now() + Duration::seconds(delay as i64),
        ));
    }
    let v: Value = http::decode(resp, 256 * 1024).await?;
    if v["success"] != true {
        return Ok(Outcome::Unknown);
    }
    if let Some((_, _, id)) = &a.verification {
        return Ok(
            if v["content_type"] == kind && v["content_id"].as_str() == Some(id) {
                completed(None, "submitted")
            } else {
                Outcome::Unknown
            },
        );
    }
    Ok(created(&v, kind))
}
