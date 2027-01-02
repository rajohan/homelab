//! A run may prepare a control that only the operator can exercise. The
//! executor never gets a browser session. The approved input goes straight
//! from the owner's review card to the same handler used by the dashboard.
use super::{Operation, authority::RunPrincipal, dashboard::profile, review, turns};
use crate::{Error, access::Machine};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool};
use std::time::Duration;
use uuid::Uuid;
mod plan;
mod team;

#[derive(serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Description {
    action: &'static str,
    description: String,
    inspect: &'static str,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "DashboardActions")]
pub(super) enum Controls {
    List {
        actions: Vec<Description>,
    },
    Detail {
        #[serde(flatten)]
        description: Description,
        schema: Map<String, Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        current: Option<Value>,
    },
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "DashboardActionResult")]
pub(super) enum Outcome {
    Saved,
    RecordSaved {
        id: Uuid,
    },
    RunRequested {
        id: Uuid,
    },
    DeploymentRequested {
        id: Uuid,
    },
    Queued {
        channel: super::proposals::Channel,
        id: Uuid,
    },
}

pub(super) const ACTIONS: &str = "mira_dashboard_actions";
pub(super) const REQUEST: &str = "mira_dashboard_request";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DashboardActionQuery")]
struct Catalog {
    /// Omit to list permitted actions. Supply one exact name to get its input schema.
    action: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DashboardActionRequest")]
struct Request {
    /// Exact action returned by mira_dashboard_actions.
    action: String,
    /// Arguments for that action. Use the current revision from its read tool.
    arguments: Map<String, Value>,
}

pub(super) const OPS: &[Operation] = &[
    Operation::operator::<Catalog>(
        ACTIONS,
        "List the operator controls you can prepare, including schedules, team setup, deployments, policy changes, restarts, phone delivery and Edge security. Pass an action name for its schema. Check the current plan first.",
    ),
    Operation::operator::<Request>(
        REQUEST,
        "Request one of the actions from mira_dashboard_actions. The operator decides in Chat. A queued job or deployment is not a verified result. Check its status. Do not repeat an uncertain or rejected request.",
    ),
];

pub(super) fn handles(op: &str) -> bool {
    matches!(op, ACTIONS | REQUEST)
}

// The operation is fixed here, never selected from the entire MCP surface.
// Each entry requires both the new choice and its underlying permissions.
struct Control {
    name: &'static str,
    grant: &'static str,
    requires: &'static [&'static str],
    inspect: &'static str,
    result: ResultKind,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum ResultKind {
    Saved,
    Record,
    StartedRun,
    Deployment,
    Job,
    Restart,
}

const fn control(
    name: &'static str,
    grant: &'static str,
    requires: &'static [&'static str],
    inspect: &'static str,
    result: ResultKind,
) -> Control {
    Control {
        name,
        grant,
        requires,
        inspect,
        result,
    }
}

const DEPLOY: &[&str] = &["updates:read", "updates:apply", "jobs:run"];
const PLANS: &str = "ops_releases_deployment_overview";
const SERVICES: &[Control] = &[
    control(
        "ops_releases_deployment_request",
        "mira:deployments:manage",
        DEPLOY,
        PLANS,
        ResultKind::Deployment,
    ),
    control(
        "ops_releases_deployment_cancel",
        "mira:deployments:manage",
        DEPLOY,
        PLANS,
        ResultKind::Saved,
    ),
    control(
        "ops_releases_deployment_policy",
        "mira:deployments:policy",
        &["updates:read"],
        PLANS,
        ResultKind::Saved,
    ),
    control(
        "ops_releases_deployment_pause",
        "mira:deployments:policy",
        &["updates:read"],
        PLANS,
        ResultKind::Saved,
    ),
    control(
        "ops_updates_policy",
        "mira:updates:policy",
        &["updates:read"],
        "ops_updates_policies",
        ResultKind::Saved,
    ),
    control(
        "ops_updates_policyGroup",
        "mira:updates:policy",
        &["updates:read"],
        "ops_updates_policies",
        ResultKind::Saved,
    ),
    control(
        "ops_updates_configurationRequest",
        "mira:updates:configuration",
        DEPLOY,
        "ops_updates_configuration",
        ResultKind::Job,
    ),
    control(
        "ops_updates_request",
        "mira:updates:operator",
        DEPLOY,
        "ops_updates_plan",
        ResultKind::Job,
    ),
    control(
        "ops_maintenance_request",
        "mira:maintenance:hosts",
        &["updates:read", "maintenance:restart", "jobs:run"],
        "ops_maintenance_plans",
        ResultKind::Restart,
    ),
    control(
        "ops_maintenance_restartAll",
        "mira:maintenance:hosts",
        &["updates:read", "maintenance:restart", "jobs:run"],
        "ops_maintenance_plans",
        ResultKind::Job,
    ),
    control(
        "ops_security_control",
        "mira:security:manage",
        &["alerts:read", "jobs:run"],
        "ops_security_overview",
        ResultKind::Job,
    ),
    control(
        "ops_security_observe",
        "mira:security:manage",
        &["alerts:read", "jobs:run"],
        "ops_security_overview",
        ResultKind::Job,
    ),
    control(
        "ops_notifications_setPhone",
        "mira:notifications:phone",
        &["notifications:read"],
        "ops_notifications_phone",
        ResultKind::Saved,
    ),
];

fn controls() -> impl Iterator<Item = &'static Control> {
    SERVICES.iter().chain(team::CONTROLS)
}

pub(super) fn read_grant(op: &str) -> Option<&'static str> {
    team::READS
        .iter()
        .find_map(|(name, grant)| (*name == op).then_some(*grant))
}

pub(super) fn permissions() -> impl Iterator<Item = &'static str> {
    static KEYS: std::sync::LazyLock<Vec<&str>> = std::sync::LazyLock::new(|| {
        let mut keys = vec!["mira:jobs:submit", "updates:configure"];
        for key in team::READS
            .iter()
            .map(|entry| entry.1)
            .chain(controls().map(|c| c.grant))
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    });
    KEYS.iter().copied()
}

fn choices(account: &Machine) -> impl Iterator<Item = &'static Control> {
    controls().filter(move |c| {
        account.is_mira_profile()
            && account.has_grant(c.grant)
            && c.requires.iter().all(|g| account.has_grant(g))
    })
}

pub(super) fn available(account: &Machine) -> bool {
    choices(account).next().is_some()
}

fn denied() -> Error {
    Error::forbidden(
        "This control is unavailable for this chat or the reviewed request changed.",
    )
}

impl Control {
    fn find(account: &Machine, name: &str) -> Result<&'static Self, Error> {
        choices(account).find(|c| c.name == name).ok_or_else(denied)
    }

    fn tool(&self) -> Result<&'static rmcp::model::Tool, Error> {
        crate::mcp::catalog()
            .iter()
            .find(|(op, _)| op == self.name)
            .map(|(_, tool)| tool)
            .ok_or_else(denied)
    }

    fn description(&self) -> Result<&'static str, Error> {
        match self.name {
            "mira_controls_set" => Ok(
                "Pause or resume a schedule. Use its automation:<id> key and switch version from mira_controls_list.",
            ),
            "mira_automations_create" | "mira_automations_update" => Ok(
                "Save the schedule with its explicit mailScope. Preserve flow and maintenance fields when keeping them. New schedules start paused.",
            ),
            "mira_agents_save" => Ok(
                "Create a specialist without edit access or update one and preserve its Changes and Code edits settings.",
            ),
            _ => self.tool()?.description.as_deref().ok_or_else(denied),
        }
    }

    fn prompt(&self, args: &Value) -> Result<&'static str, Error> {
        match self.name {
            "mira_controls_set" if args["enabled"] == true => Ok("Resume this schedule?"),
            "mira_controls_set" => Ok("Pause this schedule?"),
            "mira_automations_run" => Ok("Run this schedule once?"),
            "mira_automations_update" => Ok("Save changes to this schedule?"),
            "mira_automations_create" => Ok("Add this paused schedule?"),
            "mira_agents_save" if args["id"].is_null() => Ok("Add this specialist?"),
            "mira_agents_save" => Ok("Update this specialist?"),
            _ => self.description(),
        }
    }

    fn describe(&self) -> Result<Description, Error> {
        Ok(Description {
            action: self.name,
            description: self.description()?.to_owned(),
            inspect: self.inspect,
        })
    }

    async fn catalog(
        pool: &PgPool,
        run: &RunPrincipal,
        input: Value,
    ) -> Result<Value, Error> {
        let account = run.connection()?;
        let Catalog { action } = serde_json::from_value(input)?;
        if let Some(name) = action {
            let control = Self::find(account, &name)?;
            // This shared preference has no account or notification content.
            let current = if control.inspect == "ops_notifications_phone" {
                Some(
                    crate::ops::call(pool, run.owner(), control.inspect, json!({}))
                        .await?,
                )
            } else {
                None
            };
            return Ok(json!(Controls::Detail {
                description: control.describe()?,
                schema: control.tool()?.input_schema.as_ref().clone(),
                current
            }));
        }
        Ok(json!(Controls::List {
            actions: choices(account)
                .map(Self::describe)
                .collect::<Result<Vec<_>, _>>()?
        }))
    }

    // Catch missing or mistaken top-level fields before interrupting the
    // operator. Only the domain handler can validate the live target.
    fn check(&self, args: &Map<String, Value>) -> Result<(), Error> {
        let schema = &self.tool()?.input_schema;
        if args
            .keys()
            .any(|k| schema.get("properties").and_then(|v| v.get(k)).is_none())
            || schema
                .get("required")
                .and_then(Value::as_array)
                .is_some_and(|keys| {
                    keys.iter()
                        .any(|k| k.as_str().is_none_or(|k| !args.contains_key(k)))
                })
        {
            return Err(Error::bad(
                "Check the required fields in mira_dashboard_actions before requesting approval.",
            ));
        }
        Ok(())
    }
}

fn binding(run: &RunPrincipal) -> Result<String, Error> {
    let m = run.connection()?;
    turns::fingerprint(&(run.owner(), run.id(), run.lease(), m.id, m.credential))
}

pub(super) async fn call(
    pool: &PgPool,
    run: &RunPrincipal,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let account = run.connection()?;
    if op == ACTIONS {
        return Control::catalog(pool, run, input).await;
    }
    let receipt = super::active_receipt()?;
    let mut intent = review::Intent::load(pool, run, receipt, REQUEST).await?;
    intent.matches(&input)?;
    if input.to_string().len() > 48_000 {
        return Err(Error::bad("This action is too large for a single review."));
    }
    let request: Request = serde_json::from_value(input.clone())?;
    let control = Control::find(account, &request.action)?;
    control.check(&request.arguments)?;
    let mut evidence = json!({"binding":binding(run)?,"arguments":input});
    plan::describe(pool, run, control, &mut evidence).await?;
    let prompt = control.prompt(&evidence["arguments"]["arguments"])?;
    let (hash, expires) = intent
        .present(pool, run, receipt, REQUEST, &mut evidence, prompt)
        .await?;
    wait(pool, run, receipt, &hash, expires).await
}

async fn wait(
    pool: &PgPool,
    run: &RunPrincipal,
    receipt: Uuid,
    hash: &str,
    expires: i64,
) -> Result<Value, Error> {
    // A late approval cannot race the executor into issuing a second call.
    // The browser owns execution even if the waiting model disconnects.
    loop {
        super::runtime::tools::Order::wait_for_operator(Duration::from_millis(500)).await;
        let row: Option<(String,Option<String>,Option<Value>,bool)> = sqlx::query_as(
            "SELECT t.state,d.state,t.proposal->'result',
             clock_timestamp()<to_timestamp($3::double precision + CASE WHEN d.state='accepted' THEN 30 ELSE 0 END)
             AND r.lease_token IS NOT DISTINCT FROM $4 AND r.state='running' AND NOT r.cancel_requested
             AND coalesce(r.lease_expires_at>clock_timestamp(),false)
             AND (d.id IS NOT NULL OR (c.version::text=t.proposal->>'conversationVersion'
             AND r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch') IS TRUE)
             FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id
             LEFT JOIN mira_dashboard_calls d ON d.id=t.id AND d.receipt_id=t.id
             WHERE t.id=$1 AND t.input_hash=$2 AND t.run_id=$5")
        .bind(receipt).bind(hash).bind(expires as f64).bind(run.lease()).bind(run.id()).fetch_optional(pool).await?;
        let Some((state, delivery, result, active)) = row else {
            return Err(denied());
        };
        if state == "rejected" {
            return Err(Error::precondition(
                "The operator declined this request. Do not retry it.",
            ));
        }
        if let Some(delivery) = delivery {
            if delivery == "accepted" {
                if active {
                    continue;
                }
                return Err(Error::conflict(
                    "The action was accepted but the result is uncertain. Inspect its status before continuing.",
                ));
            }
            if state != "approved"
                || !run.refresh_for(pool, REQUEST).await?.allows(REQUEST)
            {
                return Err(denied());
            }
            if delivery == "completed" {
                return result.ok_or_else(denied);
            }
            return Err(Error::conflict(
                "The dashboard could not confirm the action. Check the current status in its read tool before continuing.",
            ));
        }
        if active && state == "awaiting_approval" {
            continue;
        }
        let changed=sqlx::query("UPDATE mira_tool_receipts SET state='failed',finished_at=clock_timestamp(),proposal=NULL,
            message='The request expired or the chat changed.' WHERE id=$1 AND state='awaiting_approval' AND input_hash=$2")
            .bind(receipt).bind(hash).execute(pool).await?;
        if changed.rows_affected() == 0 && state == "awaiting_approval" {
            continue;
        }
        return Err(denied());
    }
}

pub(super) struct Dispatch {
    receipt: Uuid,
    control: &'static Control,
    arguments: Value,
    schedule_version: Option<i32>,
}

impl Dispatch {
    /// Claim an exact, one-use decision under the existing chat, run and receipt
    /// locks. The browser just authorized mira_proposals_decide with fresh MFA.
    pub(super) async fn claim(
        db: &mut PgConnection,
        owner: &str,
        receipt: Uuid,
        id: Uuid,
        payload: &Value,
    ) -> Result<Self, Error> {
        if !crate::CALLER.with(
            |c| matches!(c,crate::Caller::Browser(b) if b.owner==owner && !b.expired()),
        ) || payload["receipt"] != json!(receipt)
        {
            return Err(denied());
        }
        let lease = sqlx::query_scalar::<_,Uuid>("SELECT lease_token FROM mira_runs WHERE id=$1 AND owner=$2 AND lease_token IS NOT NULL")
            .bind(id).bind(owner).fetch_optional(&mut *db).await?.ok_or_else(denied)?;
        let run = RunPrincipal::in_connection(db, id, lease).await?;
        let account = profile::locked_profile(db, owner)
            .await?
            .ok_or_else(denied)?;
        let run = run.accept(account, REQUEST)?;
        if payload["binding"] != binding(&run)? {
            return Err(denied());
        }
        let account = run.connection()?;
        let decision = review::Reviewed {
            version: serde_json::from_value(payload["conversationVersion"].clone())?,
            epoch: serde_json::from_value(payload["permissionEpoch"].clone())?,
            expires: Some(serde_json::from_value(payload["expires"].clone())?),
        };
        decision.lock(db, &run).await?;
        let request: Request = serde_json::from_value(payload["arguments"].clone())?;
        let control = Control::find(account, &request.action)?;
        control.check(&request.arguments)?;
        crate::access::charge(db, account.id)
            .await
            .map_err(|_| Error::precondition("Too many dashboard requests."))?;
        sqlx::query("INSERT INTO mira_dashboard_calls(id,receipt_id,account_id,credential_id,operation,state)
            VALUES($1,$1,$2,$3,$4,'accepted')")
        .bind(receipt).bind(account.id).bind(account.credential).bind(control.name).execute(db).await?;
        Ok(Self {
            receipt,
            control,
            arguments: Value::Object(request.arguments),
            schedule_version: serde_json::from_value(
                payload["target"]["scheduleVersion"].clone(),
            )?,
        })
    }

    // The original operator is still the caller, never a constructed session.
    // Do not hold the proposal locks over another handler's transaction.
    pub(super) async fn execute(self, pool: &PgPool, owner: &str) -> Result<(), Error> {
        let name = self.control.name;
        let response = if name.starts_with("ops_") {
            crate::ops::call(pool, owner, name, self.arguments).await
        } else {
            team::execute(pool, owner, name, self.arguments, self.schedule_version).await
        };
        let mut jobs = vec![];
        let mut follow = None;
        let (state, result, message) = match response {
            Ok(value) => {
                let mut result = Outcome::Saved;
                let message = match self.control.result {
                    ResultKind::Saved => "The dashboard confirmed the change.",
                    ResultKind::Record => {
                        result = Outcome::RecordSaved {
                            id: serde_json::from_value(value["id"].clone())?,
                        };
                        "The dashboard saved the record."
                    }
                    ResultKind::StartedRun => {
                        result = Outcome::RunRequested {
                            id: serde_json::from_value(value["id"].clone())?,
                        };
                        "Run requested. Check its status in Run history."
                    }
                    ResultKind::Deployment => {
                        result = Outcome::DeploymentRequested {
                            id: serde_json::from_value(value["id"].clone())?,
                        };
                        "Deployment requested. Check progress in Releases."
                    }
                    ResultKind::Job | ResultKind::Restart => {
                        let id: Uuid = serde_json::from_value(value["id"].clone())?;
                        let controller=self.control.result==ResultKind::Restart &&
                          sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM operation_snapshots WHERE key=$1 AND value->>'actor'=$2)")
                              .bind(format!("maintenance.proxmox.run:{id}")).bind(crate::actor(owner)).fetch_one(pool).await?;
                        let channel = if controller {
                            super::proposals::Channel::Controller
                        } else {
                            super::proposals::Channel::Job
                        };
                        if !controller {
                            jobs.push(id);
                        }
                        result = Outcome::Queued { channel, id };
                        follow = Some(json!({"ids":[id],"controller":controller}));
                        "Job queued. Waiting for the outcome."
                    }
                };
                ("completed", json!(result), message)
            }
            Err(Error(code, _)) if code.is_client_error() => (
                "denied",
                Value::Null,
                "The dashboard declined the request. Check the latest plan.",
            ),
            Err(_) => (
                "failed",
                Value::Null,
                "The result is uncertain. Check the current status before retrying.",
            ),
        };
        let mut details = json!({"result":result});
        if let Some(follow) = follow {
            details["follow"] = follow;
        }
        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE mira_dashboard_calls SET state=$2,job_ids=$3 WHERE id=$1 AND state='accepted'")
          .bind(self.receipt).bind(state).bind(jobs).execute(&mut *tx).await?;
        sqlx::query("UPDATE mira_tool_receipts SET proposal=$2,message=$3,finished_at=clock_timestamp()
               WHERE id=$1 AND state='approved'")
          .bind(self.receipt).bind(details).bind(message).execute(&mut *tx).await?;
        crate::event(
            &mut tx,
            owner,
            &format!("control.{state}"),
            &self.receipt.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
