//! Explicit, operator-only checks. Never forward raw replies, error strings or credentials.
use super::*;
use crate::mira::{
    authority, automations::controls::main_binding, connection, git_view,
    integration_records::mail,
};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::sync::Semaphore;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Target {
    Dashboard,
    Models,
    Github,
    Code,
    Mail,
    Metrics,
    Logs,
    Alerts,
    Rules,
    Backups,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    #[schemars(length(min = 1, max = 10))]
    targets: Vec<Target>,
    request_id: Option<Uuid>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum State {
    Passed,
    Limited,
    Failed,
    Paused,
    Missing,
    Pending,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResultRow {
    target: Target,
    state: State,
    detail: String,
    checked_at: Option<DateTime<Utc>>,
    request_id: Option<Uuid>,
}

pub(in crate::mira) fn schema() -> Value {
    crate::mcp::serialized_schema::<Vec<ResultRow>>()
}

impl Target {
    fn result(self, state: State, detail: impl Into<String>) -> ResultRow {
        ResultRow {
            target: self,
            state,
            detail: detail.into(),
            checked_at: Some(Utc::now()),
            request_id: None,
        }
    }

    async fn dashboard(self, pool: &PgPool, owner: &str) -> Result<ResultRow, Error> {
        use State::*;
        let Some(machine) = authority::inspection::observed(pool, owner, None).await?
        else {
            return Ok(self.result(
                Failed,
                "No current Mira account. Check the executor and its API token.",
            ));
        };
        let missing = [
            ("ops_infrastructure_inventory", "infrastructure"),
            ("ops_jobs_activity", "jobs"),
            ("ops_alerts_list", "incidents"),
            ("ops_backups_inventory", "backups"),
            ("ops_updates_inventory", "updates"),
        ]
        .into_iter()
        .filter_map(|(operation, label)| (!machine.allows(operation)).then_some(label))
        .collect::<Vec<_>>();
        Ok(if missing.is_empty() {
            self.result(
                Passed,
                "Read permissions checked for hosts, jobs, incidents, backups and updates.",
            )
        } else {
            self.result(
                Limited,
                format!(
                    "Mira lacks read access to {}. Review API access in Connections.",
                    missing.join(", ")
                ),
            )
        })
    }

    async fn accounts(self, pool: &PgPool) -> Result<ResultRow, Error> {
        use State::*;
        let live = sqlx::query_as::<_, (bool, Value, DateTime<Utc>)>(concat!(
            "SELECT ready,providers,heartbeat_at FROM mira_runtime_status WHERE id=1 AND ",
            recent_db_time!("heartbeat_at", "30 seconds")
        ))
        .fetch_optional(pool)
        .await?;
        let Some((ready, providers, at)) = live else {
            return Ok(
                self.result(Failed, "No recent report from Mira. Check the executor.")
            );
        };
        let (count, total) = connection::checked_accounts(&providers);
        let mut row = if !ready || count == 0 {
            self.result(
                Failed,
                "No provider is ready for work. Check sign-in and the model catalog.",
            )
        } else {
            let state = if count == total { Passed } else { Limited };
            self.result(state, format!(
                "{count} of {total} accounts ready in Mira’s latest checks. No model request sent."
            ))
        };
        row.checked_at = Some(at);
        Ok(row)
    }

    async fn agent(
        self,
        pool: &PgPool,
        owner: &str,
        request: Option<Uuid>,
        key: &str,
        binding: Option<&str>,
    ) -> Result<ResultRow, Error> {
        use State::*;
        let Some(binding) = binding else {
            return Ok(self.result(Missing, "No connection configured for this account."));
        };
        let enabled = sqlx::query_scalar::<_, bool>(
            "SELECT enabled FROM mira_switches WHERE owner=$1 AND key=$2",
        )
        .bind(owner)
        .bind(key)
        .fetch_optional(pool)
        .await?
        .unwrap_or(false);
        if !enabled {
            return Ok(
                self.result(Paused, "Access is off. The connection was not tested.")
            );
        }
        Ok(match self {
            Self::Code => {
                let mut db = pool.acquire().await?;
                if main_binding::permission(&mut db, owner, binding)
                    .await?
                    .is_none()
                {
                    self.result(
                        Failed,
                        "Check Main’s code host and confirm its configuration in Automations.",
                    )
                } else {
                    self.result(
                        Passed,
                        "Main’s heartbeat and approved configuration match. No code ran.",
                    )
                }
            }
            Self::Mail => {
                let (trash, update, send) =
                    mail::inbox::client::check_connection(pool, owner).await?;
                let mut missing = Vec::new();
                if !trash {
                    missing.push("Trash read access");
                }
                if !update {
                    missing.push("the label key");
                }
                if !send {
                    missing.push("the sender connection");
                }
                if missing.is_empty() {
                    self.result(
                        Passed,
                        "Inbox and Trash are readable. Sending and label changes were not tested.",
                    )
                } else {
                    self.result(
                        Limited,
                        format!("Inbox read passed. Check {}.", missing.join(" and ")),
                    )
                }
            }
            Self::Github => {
                let (id, outcome) =
                    git_view::repository_check(pool, owner, request).await?;
                match outcome {
                    None => ResultRow {
                        target: self,
                        state: Pending,
                        detail: "Waiting for Mira to check the repository.".into(),
                        checked_at: None,
                        request_id: Some(id),
                    },
                    Some((at, ok)) => {
                        let mut row = if ok {
                            self.result(
                        Passed,
                        "Mira verified its role and read main and open PRs. No push attempted.",
                    )
                        } else {
                            self.result(
                        Failed,
                        "Mira could not verify repository access. Check its GitHub account and token.",
                    )
                        };
                        row.checked_at = Some(at);
                        row
                    }
                }
            }
            _ => return Err(Error::bad("Unknown agent integration.")),
        })
    }

    async fn check(
        self,
        pool: &PgPool,
        owner: &str,
        request: Option<Uuid>,
    ) -> Result<ResultRow, Error> {
        use State::*;
        let (kind, success, empty) = match self {
            Self::Dashboard => return self.dashboard(pool, owner).await,
            Self::Models => return self.accounts(pool).await,
            Self::Github => {
                return self
                    .agent(
                        pool,
                        owner,
                        request,
                        "integration:github",
                        owner_hash(owner, "github")?,
                    )
                    .await;
            }
            Self::Mail => {
                return self
                    .agent(
                        pool,
                        owner,
                        request,
                        "integration:agentmail",
                        owner_hash(owner, "agentmail")?,
                    )
                    .await;
            }
            Self::Code => {
                return self
                    .agent(
                        pool,
                        owner,
                        request,
                        "code:main",
                        main_binding::hash(owner)?.as_deref(),
                    )
                    .await;
            }
            Self::Metrics => (
                "METRICS",
                "Monitoring returned a recent host measurement.",
                "No host samples in the last three minutes. Check collection.",
            ),
            Self::Logs => (
                "LOGS",
                "The log reader found a recent host record.",
                "No host logs in the last five minutes. Check forwarding.",
            ),
            Self::Rules => (
                "RULES",
                "The monitoring rule list was readable.",
                "No alert rules were returned. Check the rule groups.",
            ),
            Self::Alerts => (
                "ALERTMANAGER",
                "The current incident list was readable.",
                "",
            ),
            Self::Backups => (
                "PBS",
                "All configured catalog reads passed. No backup action ran.",
                "No snapshots were visible. Check datastore and namespace access.",
            ),
        };
        Ok(match crate::ops::runtime::check_connection(kind).await? {
            Some(true) => self.result(Passed, success),
            Some(false) => self.result(Limited, empty),
            None => self.result(Missing, "No endpoint configured."),
        })
    }

    async fn bounded(
        self,
        pool: &PgPool,
        owner: &str,
        request: Option<Uuid>,
    ) -> ResultRow {
        let query = self.check(pool, owner, request);
        let reason = match tokio::time::timeout(Duration::from_secs(8), query).await {
            Ok(Ok(row)) => return row,
            Err(_) => "The check timed out after eight seconds. Try again.",
            Ok(Err(_)) => match self {
                Self::Github => {
                    "Check Mira’s GitHub connection and access in Automations, then retry."
                }
                Self::Mail => {
                    "Check the inbox binding and read key. Verify your session before retrying."
                }
                Self::Code => "Check the code host configuration and current grant.",
                Self::Dashboard | Self::Models => {
                    "Could not verify Mira’s account. Check the executor and try again."
                }
                Self::Backups => {
                    "Check PBS connectivity, its audit token and configured datastores."
                }
                _ => {
                    "Could not validate the response. Check the endpoint and read permissions."
                }
            },
        };
        self.result(State::Failed, reason)
    }
}

pub(in crate::mira) async fn run(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    static CHECKS: Semaphore = Semaphore::const_new(2);
    let Request {
        targets,
        request_id,
    } = serde_json::from_value(input)?;
    if !(1..=10).contains(&targets.len())
        || targets
            .iter()
            .enumerate()
            .any(|(i, t)| targets[..i].contains(t))
        || request_id.is_some() && targets != [Target::Github]
    {
        return Err(Error::bad(
            "Select distinct connections or follow one GitHub check.",
        ));
    }
    let _slot = CHECKS.try_acquire().map_err(|_| {
        Error::precondition("Other connection checks are in progress. Retry shortly.")
    })?;
    let rows = stream::iter(
        targets
            .into_iter()
            .map(|target| target.bounded(pool, owner, request_id)),
    )
    .buffered(5)
    .collect::<Vec<_>>()
    .await;
    Ok(json!(rows))
}
