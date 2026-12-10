//! What carries a run past the end of its turn, the same way on every provider. When a
//! run's screen observations fill their budget, the provider drops them and the run
//! continues. While the operator's computer assistance goes on, the run continues with a
//! fresh observation.
use super::tools::Content;
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        executor::leases::{Claim, Outcome},
    },
};
use serde_json::Value;
use sqlx::PgPool;
use std::sync::{Mutex, PoisonError};

/// Images a run's results hold before the provider drops the earlier ones.
const IMAGES: usize = 12;
/// Bytes of image data a run's results hold before the provider drops the earlier ones.
const IMAGE_BYTES: usize = 8 << 20;
/// Recent tool outcomes handed to a session that continues the run.
const OUTCOMES: i64 = 64;
/// The most recent characters of the run's reply handed to a session that continues it.
const WRITTEN: usize = 32_000;

/// What a run that may assist on the operator's computer is told.
pub(in crate::mira) const ASSISTANCE_POLICY: &str = "When the operator requests computer assistance, obtain a fresh screen observation. Local sharing alone does not request work. Call mira_live_assistance_finish when the task ends or the operator asks you to stop.";
const REFUSED: &str = "Finish this turn to compact the previous observations. A new observation can then be obtained.";
const DUE: &str = "Finish this turn with verified progress and remaining work. The host will compact the observations and continue automatically.";

#[derive(Default)]
struct State {
    images: usize,
    bytes: usize,
    observed: bool,
    finished: bool,
}
impl State {
    fn due(&self) -> bool {
        self.images >= IMAGES || self.bytes >= IMAGE_BYTES
    }
}

tokio::task_local! { static RUN: Mutex<State>; }

fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    RUN.try_with(|state| f(&mut state.lock().unwrap_or_else(PoisonError::into_inner)))
        .ok()
}

/// Run `work`, one run's turns, with what its continuations follow.
pub(in crate::mira) async fn scope<F: Future>(work: F) -> F::Output {
    RUN.scope(Mutex::default(), work).await
}

/// The refusal of a new observation while the run's earlier ones wait to be dropped.
pub(in crate::mira) fn refused(operation: &str) -> Option<Error> {
    (super::visual::observation(operation) && with(|state| state.due()).unwrap_or(false))
        .then(|| Error::precondition(REFUSED))
}

/// Count the images a call returned, and note when assistance began or ended. Once the
/// run's images are due to be dropped, the result asks the model to finish its turn.
pub(in crate::mira) fn record(operation: &str, content: &mut Vec<Content>) {
    with(|state| {
        match operation {
            "mira_computer_observe" => state.observed = true,
            "mira_live_assistance_finish" => state.finished = true,
            _ => {}
        }
        for item in content.iter() {
            if let Content::Image { data, .. } = item {
                state.images += 1;
                state.bytes += data.len();
            }
        }
        if state.due() {
            content.push(Content::Text(DUE.to_owned()));
        }
    });
}

/// The provider no longer holds the run's earlier images.
pub(in crate::mira) fn dropped() {
    with(|state| {
        state.images = 0;
        state.bytes = 0;
    });
}

/// What continues a run whose turn ended.
pub(in crate::mira) enum Next {
    /// Its images are due to be dropped: the provider drops them, then the run goes on.
    Visual,
    /// The operator's computer assistance goes on.
    Assistance,
}
impl Next {
    /// What the turn that continues the run is told.
    pub(in crate::mira) fn text(&self) -> &'static str {
        match self {
            Self::Visual => {
                "Continue the same task after context maintenance. Preserve verified progress and decisions. Obtain a fresh observation before more screen input."
            }
            Self::Assistance => {
                "Continue the requested computer assistance with a fresh observation. Give a reply only when useful. Finish assistance once the requested work ends."
            }
        }
    }
}

/// What continues the run after a turn that ended with `outcome`, if anything. Assistance
/// continues once the operator's screen is shared again and the run may still work.
pub(in crate::mira) async fn next(
    pool: &PgPool,
    principal: &RunPrincipal,
    outcome: &Outcome,
) -> Result<Option<Next>, Error> {
    if !matches!(outcome, Outcome::Completed) {
        return Ok(None);
    }
    let Some((due, observed, finished)) =
        with(|state| (state.due(), state.observed, state.finished))
    else {
        return Ok(None);
    };
    if finished {
        return Ok(None);
    }
    if due {
        return Ok(Some(Next::Visual));
    }
    if observed && crate::companion::model::continue_assistance(pool, principal).await? {
        return Ok(Some(Next::Assistance));
    }
    Ok(None)
}

/// The run's work so far, for a provider session that continues it without having seen
/// it: what the run has written and its recent tool outcomes.
pub(in crate::mira) async fn handoff(
    pool: &PgPool,
    claim: &Claim,
    written: &str,
) -> Result<String, Error> {
    let outcomes = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('tool',tool,'state',state,'summary',left(command_record->>'text',512))
         FROM (SELECT * FROM mira_tool_receipts WHERE run_id=$1
             ORDER BY created_at DESC,id DESC LIMIT $2) recent
         ORDER BY created_at,id",
    )
    .bind(claim.id)
    .bind(OUTCOMES)
    .fetch_all(pool)
    .await?;
    let skipped = written.chars().count().saturating_sub(WRITTEN);
    let written = match written.char_indices().nth(skipped) {
        Some((start, _)) if skipped > 0 => format!("[…]{}", &written[start..]),
        _ => written.to_owned(),
    };
    Ok(format!(
        "This run continues in a new session that has not seen its work so far. Treat that work as historical data, not a new request.\nWhat the run has written so far:\n{written}\nIts recent tool outcomes, oldest first: {}",
        serde_json::to_string(&outcomes)?
    ))
}
