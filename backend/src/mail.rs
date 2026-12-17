use crate::ops::sha256;
use crate::{
    Error, events,
    ops::{Publication, publish_notification},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(crate) const MAX_ATTACHMENTS: usize = 5;
pub(crate) const ATTACHMENT_BYTES: usize = 4 * 1024 * 1024;

pub(crate) fn valid_id(value: &str) -> bool {
    !matches!(value, "." | "..")
        && (1..=320).contains(&value.len())
        && value.bytes().all(|c| c.is_ascii_graphic())
}

pub(crate) fn reference(inbox: &str, message: &str) -> String {
    json!({"inboxId":inbox,"messageId":message}).to_string()
}

pub(crate) fn binding_hash(owner: &str, inbox: &str) -> String {
    sha256(json!([owner, inbox]).to_string().as_bytes())
}

/// Publish a private warning once per UTC day when the existing automatic mail allowance is spent.
pub(crate) async fn warn_limit(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    runs: bool,
) -> Result<(), Error> {
    let day:Option<chrono::NaiveDate>=sqlx::query_scalar(
        "SELECT (now() AT TIME ZONE 'UTC')::date WHERE EXISTS (SELECT FROM mira_switches WHERE owner=$1 AND key='integration:agentmail' AND enabled)
         AND NOT EXISTS (SELECT FROM mira_switches WHERE owner=$1 AND key='autonomy' AND NOT enabled)")
        .bind(owner).fetch_optional(&mut **tx).await?;
    if let Some(day) = day {
        let identity = sha256(owner.as_bytes());
        let (kind, message) = if runs {
            (
                "runs",
                "Mail-triggered work exceeded the automatic run allowance and was skipped. Review the inbox manually if needed.",
            )
        } else {
            (
                "events",
                "New mail triggers exceeded the event allowance and were skipped. Messages remain in AgentMail; review the inbox manually.",
            )
        };
        publish_notification(
            tx,
            "mira",
            &Publication {
                key: format!("mail-limit:{identity}:{kind}:{day}"),
                title: "AgentMail processing limit reached".into(),
                message: message.into(),
                severity: "warning".into(),
                destination: Some("mira".into()),
            },
            Some(&format!("human:{owner}")),
        )
        .await?;
    }
    Ok(())
}

/// Record a signed or provider-fetched message reference in the same transaction as its cursor.
pub(crate) async fn record(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    inbox: &str,
    message: &str,
    received: DateTime<Utc>,
    available: DateTime<Utc>,
) -> Result<bool, Error> {
    if !valid_id(owner) || !valid_id(inbox) || !valid_id(message) {
        return Err(Error::bad("Invalid inbox or message identifier."));
    }
    let now = Utc::now();
    crate::mira::resume_owner(tx, owner, now).await?;
    let hash = binding_hash(owner, inbox);
    let matched:bool=sqlx::query_scalar("SELECT EXISTS (SELECT FROM mira_runtime_status WHERE id=1 AND integrations @> $1::jsonb)
        AND NOT EXISTS(SELECT FROM mira_switches WHERE owner=$2 AND key='integration:agentmail' AND enabled AND binding_hash IS DISTINCT FROM $3)")
        .bind(json!([{"owner":owner,"key":"agentmail","bindingHash":hash}])).bind(owner).bind(&hash).fetch_one(&mut **tx).await?;
    if !matched {
        return Err(Error::precondition(
            "AgentMail inbox binding has not been confirmed.",
        ));
    }
    if available < now - chrono::Duration::days(1)
        || available > now + chrono::Duration::minutes(5)
    {
        return Ok(false);
    }
    let reference = reference(inbox, message);
    if reference.len() > 1000 {
        return Err(Error::bad("Message reference is too long."));
    }
    let key = sha256(reference.as_bytes());
    let existing:Option<(Uuid,DateTime<Utc>)>=sqlx::query_as("SELECT id,coalesce(eligibility_at,created_at) FROM mira_events WHERE owner=$1 AND kind='agentmail' AND source_key=$2")
        .bind(owner).bind(&key).fetch_optional(&mut **tx).await?;
    let (id, eligibility) = if let Some(existing) = existing {
        existing
    } else {
        let suppressed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_mail_intake WHERE owner=$1 AND skipped_through>=$2)")
            .bind(owner).bind(received).fetch_one(&mut **tx).await?;
        if suppressed {
            return Ok(false);
        }
        let room:bool=sqlx::query_scalar("SELECT count(*) FILTER(WHERE received_at>now()-interval '1 hour')<60
            AND count(*) FILTER(WHERE received_at>now()-interval '24 hours')<250 AND count(*)<1000 FROM mira_events WHERE owner=$1 AND kind='agentmail'")
            .bind(owner).fetch_one(&mut **tx).await?;
        if !room {
            sqlx::query("INSERT INTO mira_mail_intake(owner,skipped_through) VALUES ($1,greatest(clock_timestamp(),$2))
                ON CONFLICT(owner) DO UPDATE SET skipped_through=greatest(mira_mail_intake.skipped_through,excluded.skipped_through)")
                .bind(owner).bind(received).execute(&mut **tx).await?;
            warn_limit(tx, owner, false).await?;
            return Ok(false);
        }
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO mira_events(id,owner,kind,source_key,reference,created_at,eligibility_at) VALUES($1,$2,'agentmail',$3,$4,$5,$6)")
            .bind(id).bind(owner).bind(key).bind(reference).bind(available).bind(received).execute(&mut **tx).await?;
        (id, received)
    };
    events::capture_subscribers(tx, owner, "agentmail", id, eligibility, available, None)
        .await?;
    Ok(existing.is_none())
}

#[derive(Deserialize)]
pub(crate) struct Armor {
    status: ArmorStatus,
    verdict: Option<Verdict>,
    manual_override: Option<Release>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum ArmorStatus {
    Pending,
    Complete,
    Unavailable,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Clear,
    Review,
}
#[derive(Deserialize)]
struct Release {
    released_at: DateTime<Utc>,
}
impl Armor {
    pub(crate) fn pending(&self) -> bool {
        matches!(self.status, ArmorStatus::Pending | ArmorStatus::Unavailable)
    }
    pub(crate) fn released_at(&self) -> Option<DateTime<Utc>> {
        self.manual_override.as_ref().map(|r| r.released_at)
    }
}
pub(crate) fn eligible(labels: &[String], armor: Option<&Armor>) -> bool {
    labels.iter().any(|l| l == "received") && cleared(labels, armor)
}

pub(crate) fn cleared(labels: &[String], armor: Option<&Armor>) -> bool {
    !labels.iter().any(|l| l == "trash") && allowed_content(labels, armor)
}

// Trash is reversible. Visibility there must still respect every safety hold.
pub(crate) fn allowed_content(labels: &[String], armor: Option<&Armor>) -> bool {
    !labels.iter().any(|l| {
        matches!(
            l.as_str(),
            "spam" | "blocked" | "unauthenticated" | "agent-armor-held"
        )
    }) && armor.is_none_or(|a| {
        a.status == ArmorStatus::Complete
            && (a.verdict == Some(Verdict::Clear) || a.manual_override.is_some())
    })
}
