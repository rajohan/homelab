//! A connected API account can retain its own deletion rights, but only
//! an explicit operator selection can give a direct chat these tools.
use super::{
    Operation, Versioned, authority::RunPrincipal, dashboard, lifecycle, reports, turns,
};
use crate::Error;
use serde_json::Value;
use sqlx::PgConnection;

const REPORT: &str = "mira_reports_delete";
pub(super) const CONVERSATION: &str = "mira_conversations_delete";

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Versioned>(
        REPORT,
        "Delete the specified report's content at the version in mira_reports_list. References and run history remain.",
    ),
    Operation::operator::<Versioned>(
        CONVERSATION,
        "Delete another chat and its delegated threads. Use id and version from mira_history_titles. Never infer a target from an ambiguous request.",
    ),
];

#[derive(Clone, Copy)]
pub(super) enum Action {
    Task,
    Report,
    Conversation,
}

pub(super) fn action(op: &str) -> Option<Action> {
    match op {
        "tasks.delete" => Some(Action::Task),
        REPORT => Some(Action::Report),
        CONVERSATION => Some(Action::Conversation),
        _ => None,
    }
}

pub(super) fn profile_only(grant: &str) -> bool {
    [Action::Task, Action::Report, Action::Conversation]
        .iter()
        .any(|a| a.grant() == grant)
}

impl Action {
    pub(super) fn grant(self) -> &'static str {
        match self {
            Self::Task => "tasks:delete",
            Self::Report => "mira:reports:delete",
            Self::Conversation => "mira:conversations:delete",
        }
    }

    // Obtain the real title for the reviewer, independently of the model.
    // Repeat under the mutation lock. A revision change, archive or privacy
    // change must invalidate the target even after successful review.
    pub(super) async fn target(
        self,
        db: &mut PgConnection,
        run: &RunPrincipal,
        input: &Value,
    ) -> Result<(String, &'static str), Error> {
        let target: Versioned = serde_json::from_value(input.clone())?;
        let (select, effect) = match self {
            Self::Task => (
                "SELECT title FROM mira_tasks WHERE owner=$1 AND id=$2 AND version=$3 AND deleted_at IS NULL FOR SHARE",
                "Delete task details, progress notes and linked code job contents.",
            ),
            Self::Report => (
                "SELECT title FROM mira_reports WHERE owner=$1 AND id=$2 AND version=$3 AND deleted_at IS NULL FOR SHARE",
                "Delete report content. References and run history remain.",
            ),
            Self::Conversation => {
                if target.id == run.chat() {
                    return Err(Error::forbidden("Cannot delete the current chat."));
                }
                (
                    "SELECT title FROM mira_conversations WHERE owner=$1 AND id=$2 AND version=$3
                      AND deleted_at IS NULL AND archived_at IS NULL AND parent_run_id IS NULL
                      AND settings->>'useHistory' IS DISTINCT FROM 'false' FOR SHARE",
                    "Delete the chat, its messages and delegated conversations.",
                )
            }
        };
        let title: String = sqlx::query_scalar(select)
            .bind(run.owner())
            .bind(target.id)
            .bind(target.version)
            .fetch_optional(db)
            .await?
            .ok_or_else(|| Error::conflict("The record changed or is unavailable."))?;
        Ok((title, effect))
    }

    pub(super) async fn apply(
        self,
        tx: &mut turns::Tx<'_>,
        run: &RunPrincipal,
        op: &str,
        input: Value,
    ) -> Result<Value, Error> {
        let original = run.connection()?;
        let current =
            dashboard::profile::locked(tx, run.owner(), original.id, original.credential)
                .await?
                .filter(|m| m.subject == run.owner())
                .ok_or_else(|| Error::forbidden("Dashboard access changed."))?;
        let checked = run
            .recheck(tx)
            .await?
            .accept(current.within(original.capabilities()), op)?;
        self.target(tx, &checked, &input).await?;
        let owner = checked.owner();
        match self {
            Self::Task => return crate::tasks::write_in(tx, owner, op, input).await,
            Self::Report => {
                reports::delete_in(tx, owner, serde_json::from_value(input)?).await?
            }
            Self::Conversation => {
                lifecycle::delete_in(tx, owner, serde_json::from_value(input)?).await?
            }
        }
        Ok(Value::Null)
    }
}
