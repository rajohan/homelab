use super::Connection;
use crate::{Error, mira::executor::leases::Claim};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

enum Guidance {
    Message(Uuid),
    Edit(Uuid),
}

pub(super) struct Pending {
    request: u64,
    guidance: Guidance,
    pub(super) deadline: tokio::time::Instant,
}

impl Pending {
    pub(super) async fn send(
        rpc: &mut Connection,
        pool: &PgPool,
        claim: &Claim,
        thread: &str,
        turn: &str,
        skills: &super::Selections,
    ) -> Result<Option<Self>, Error> {
        let edit = if claim.task.is_some() {
            claim.next_edit(pool).await?
        } else {
            None
        };
        let mut selected = vec![];
        let (guidance, text) = if let Some(id) = edit {
            (Guidance::Edit(id), "The operator edited this task. Read its current details and progress, then adapt the ongoing work.".to_owned())
        } else if let Some((id, text)) = claim.claim_message(pool, turn).await? {
            selected = super::native_skills::mentions(&text, skills);
            (
                Guidance::Message(id),
                format!("New operator message during this run:\n\n{text}"),
            )
        } else {
            return Ok(None);
        };
        let mut input = vec![json!({"type":"text","text":text,"text_elements":[]})];
        input.extend(selected);
        let request = rpc
            .begin(
                "turn/steer",
                json!({
                    "threadId": thread, "expectedTurnId": turn,
                    "input": input
                }),
            )
            .await?;
        Ok(Some(Self {
            request,
            guidance,
            deadline: tokio::time::Instant::now() + super::transport::LIMIT,
        }))
    }

    pub(super) async fn accept(
        self,
        rpc: &mut Connection,
        pool: &PgPool,
        claim: &Claim,
        turn: &str,
        response: Value,
    ) -> Result<(), Error> {
        if rpc.result(self.request, response)?["turnId"] != turn {
            return Err(Error::conflict("Codex acknowledged a different turn."));
        }
        match self.guidance {
            Guidance::Message(id) => claim.ack_message(pool, turn, id).await,
            Guidance::Edit(id) => claim.ack_edit(pool, id).await,
        }
    }
}
