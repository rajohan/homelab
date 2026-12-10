use super::Connection;
use crate::{
    Error,
    mira::{
        executor::leases::Claim,
        runtime::guidance::{self, Guidance},
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;

/// An operator update sent with `turn/steer`, waiting for Codex to confirm it.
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
        let Some(guidance) = Guidance::next(pool, claim, turn).await? else {
            return Ok(None);
        };
        let mut input =
            vec![json!({"type":"text","text":guidance.text,"text_elements":[]})];
        // Skills named in a chat message are given to Codex with it.
        if let Some(message) = guidance.message() {
            input.extend(super::native_skills::mentions(message, skills));
        }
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
            deadline: tokio::time::Instant::now() + guidance::LIMIT,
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
        self.guidance.accept(pool, claim, turn).await
    }
}
