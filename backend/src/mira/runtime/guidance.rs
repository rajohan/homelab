//! Operator updates for a run that is working: a chat message sent meanwhile, or a change
//! to the run's task. Every runtime takes them here and hands them to its model in its
//! own way, so a message given to a working run is not also queued as a new run.
use crate::{Error, mira::executor::leases::Claim};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

/// How long a provider may take to confirm that it took an update into the run.
pub(in crate::mira) const LIMIT: Duration = Duration::from_secs(30);

/// One update, held for the run until the provider confirms that it took it.
pub(in crate::mira) struct Guidance {
    id: Uuid,
    /// The operator's own words, when the update is a chat message.
    message: Option<String>,
    /// What the model is given.
    pub text: String,
}

impl Guidance {
    /// The next update the run has not been given, held for it. Merge task edits while respecting
    /// the order of chat messages. Only a run still working on `turn` gets one.
    pub(in crate::mira) async fn next(
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
    ) -> Result<Option<Self>, Error> {
        if claim.peer.is_some() {
            return Ok(None);
        }
        if claim.task.is_some()
            && let Some((id, text)) = claim.next_edit(pool, turn).await?
        {
            return Ok(Some(Self {
                id,
                message: None,
                text,
            }));
        }
        let Some((id, message, step)) = claim.claim_message(pool, turn).await? else {
            return Ok(None);
        };
        let reference = step.map_or_else(String::new, |step| format!(
            "The operator refers to step {} of your plan. Its title is quoted data: {}.\n",
            step.number, serde_json::json!(step.label)
        ));
        Ok(Some(Self {
            id,
            text: format!(
                "{reference}New operator message during this run:\n\n{message}"
            ),
            message: Some(message),
        }))
    }

    /// The operator's own words, when the update is a chat message.
    pub(in crate::mira) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Record that the provider took the update into the run working on `turn`.
    pub(in crate::mira) async fn accept(
        self,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
    ) -> Result<(), Error> {
        match self.message {
            Some(_) => claim.ack_message(pool, turn, self.id).await,
            None => claim.ack_edit(pool, turn, self.id).await,
        }
    }
}
