//! One outbound Dashboard operation per ticket. The handshake gets no general
//! MCP identity. Only tools/call can spend the ticket, including on a retry.
use crate::{
    App, Caller, Error,
    access::{self, Machine},
    mira::{authority::RunPrincipal, review::Reviewed, turns},
};
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row, types::Json};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Scope {
    owner: String,
    subject: String,
    ceiling: Vec<String>,
    request: String,
    review: Option<Reviewed>,
}

fn denied() -> Error {
    Error::forbidden("This dashboard request has expired, changed or already been used.")
}

// JSON member order can differ after serialization by the MCP transport.
// Include the live lease so a replacement executor cannot inherit an old call.
fn binding(
    run: &RunPrincipal,
    receipt: Uuid,
    op: &str,
    input: &Value,
) -> Result<String, Error> {
    let mut input = input.clone();
    input.sort_all_objects();
    turns::fingerprint(&(
        "dashboard/mcp",
        run.owner(),
        run.id(),
        run.lease(),
        receipt,
        op,
        input,
    ))
}

fn source(tool: &str, op: &str) -> bool {
    tool == op
        || matches!(
            (tool, op),
            (crate::mira::operations::PROPOSE, "ops_maintenance_plans")
                | (
                    crate::mira::operator::REQUEST,
                    "ops_maintenance_plans" | "ops_releases_deployment_overview"
                )
                | (
                    crate::mira::operations::backup::BACKUP,
                    "ops_backups_preview"
                )
                | (
                    crate::mira::operations::PUBLISH,
                    "ops_updates_sourceCapture"
                )
        )
}

pub(super) async fn issue(
    pool: &PgPool,
    run: &RunPrincipal,
    op: &str,
    input: &Value,
    review: Option<Reviewed>,
) -> Result<String, Error> {
    let receipt = crate::mira::active_receipt()?;
    if !super::operation(op) || !run.allows(op) {
        return Err(denied());
    }
    super::check_input(run, op, input)?;
    let account = run.connection()?;
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| {
        Error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not authorize the dashboard request.".into(),
        )
    })?;
    let token = format!("hlr_{}", URL_SAFE_NO_PAD.encode(random));
    let scope = Scope {
        owner: run.owner().to_owned(),
        subject: account.subject.clone(),
        ceiling: account.capabilities().to_vec(),
        request: binding(run, receipt, op, input)?,
        review,
    };
    let mut tx = pool.begin().await?;
    if let Some(decision) = &scope.review {
        decision.lock(&mut tx, run).await?;
    }
    // Count a short-lived ticket once, not every MCP handshake message.
    access::charge(&mut tx, account.id)
        .await
        .map_err(|status| {
            Error(
                status,
                "The dashboard account cannot start another request now.".into(),
            )
        })?;
    sqlx::query(
        "UPDATE mira_dashboard_calls SET ticket=NULL,authority=NULL,state='expired'
        WHERE ticket IS NOT NULL AND expires_at<=clock_timestamp()",
    )
    .execute(&mut *tx)
    .await?;
    let tool = sqlx::query_scalar::<_, String>(
        "SELECT t.tool FROM mira_tool_receipts t
        JOIN mira_runs r ON r.id=t.run_id
        WHERE t.id=$1 AND t.state='running' AND r.id=$2 AND r.owner=$3
        AND r.lease_token=$4 AND r.lease_expires_at>clock_timestamp()
        AND r.state='running' AND NOT r.cancel_requested",
    )
    .bind(receipt)
    .bind(run.id())
    .bind(run.owner())
    .bind(run.lease())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(denied)?;
    if !source(&tool, op) {
        return Err(denied());
    }
    sqlx::query("INSERT INTO mira_dashboard_calls(id,receipt_id,account_id,credential_id,operation,ticket,authority)
        VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(Uuid::now_v7()).bind(receipt).bind(account.id).bind(account.credential).bind(op)
        .bind(Sha256::digest(token.as_bytes()).as_slice()).bind(Json(scope))
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(token)
}

#[derive(Clone)]
pub(crate) struct Ticket([u8; 32]);

impl Ticket {
    pub(crate) async fn authenticate(
        pool: &PgPool,
        token: &str,
    ) -> Result<Self, StatusCode> {
        if token.len() != 47 || !token.starts_with("hlr_") {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        sqlx::query_scalar::<_, i32>(
            "SELECT 1 FROM mira_dashboard_calls
            WHERE ticket=$1 AND expires_at>clock_timestamp()",
        )
        .bind(digest.as_slice())
        .fetch_optional(pool)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
        Ok(Self(digest))
    }

    pub(crate) async fn invoke(
        &self,
        app: &App,
        op: &str,
        input: Value,
    ) -> Result<Value, Error> {
        // Commit consumption first. A mismatched call or a lost response must
        // never leave a usable ticket. Competing requests cannot both win.
        let row = sqlx::query("WITH claimed AS (
                SELECT id, authority FROM mira_dashboard_calls
                WHERE ticket=$1 AND expires_at>clock_timestamp() FOR UPDATE
            ) UPDATE mira_dashboard_calls d
            SET ticket=NULL,authority=NULL,state='accepted'
            FROM claimed c WHERE d.id=c.id AND d.ticket=$1
            RETURNING d.id,d.receipt_id,d.account_id,d.credential_id,d.operation,c.authority")
            .bind(self.0.as_slice()).fetch_optional(&app.pool).await?.ok_or_else(denied)?;
        let call: Uuid = row.try_get("id")?;
        let result = match authorize(&app.pool, &row, op, &input).await {
            Ok(account) => {
                let result = app
                    .call(Caller::Automation(account.clone()), op, input)
                    .await;
                crate::automation::usage::record(
                    &app.pool,
                    &account,
                    op,
                    true,
                    &result,
                    Some(call),
                )
                .await;
                result
            }
            Err(error) => Err(error),
        };
        let state = match &result {
            Ok(_) => "completed",
            Err(Error(StatusCode::FORBIDDEN | StatusCode::CONFLICT, _)) => "denied",
            Err(_) => "failed",
        };
        let ids = result
            .as_ref()
            .ok()
            .and_then(|value| crate::mira::follow::jobs(op, value))
            .unwrap_or_default();
        if sqlx::query("UPDATE mira_dashboard_calls SET state=$2,job_ids=$3 WHERE id=$1")
            .bind(call)
            .bind(state)
            .bind(ids)
            .execute(&app.pool)
            .await
            .is_err()
        {
            tracing::warn!("Could not record the dashboard response for a run");
        }
        result
    }
}

// The receiver rechecks the original account, current grants, run, approval,
// delegation chain and automation controls without borrowing another connection.
async fn authorize(
    pool: &PgPool,
    call: &sqlx::postgres::PgRow,
    op: &str,
    input: &Value,
) -> Result<Machine, Error> {
    if !super::operation(op) || call.try_get::<&str, _>("operation")? != op {
        return Err(denied());
    }
    let receipt: Uuid = call.try_get("receipt_id")?;
    let Json(scope): Json<Scope> = call.try_get("authority")?;
    let mut tx = pool.begin().await?;
    let (id, lease) = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT r.id,r.lease_token
        FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
        WHERE r.owner=$1 AND t.id=$2 AND t.state='running' AND r.lease_token IS NOT NULL",
    )
    .bind(&scope.owner)
    .bind(receipt)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(denied)?;
    let run = RunPrincipal::in_connection(&mut tx, id, lease).await?;
    if binding(&run, receipt, op, input)? != scope.request {
        return Err(denied());
    }
    if let Some(decision) = &scope.review {
        decision.lock(&mut tx, &run).await?;
    }
    let machine = super::profile::locked(
        &mut tx,
        &scope.owner,
        call.try_get("account_id")?,
        call.try_get("credential_id")?,
    )
    .await?
    .filter(|m| m.subject == scope.subject)
    .ok_or_else(denied)?
    .within(&scope.ceiling);
    let run = run.accept(machine.clone(), op)?;
    super::check_input(&run, op, input)?;
    tx.commit().await?;
    Ok(machine)
}
