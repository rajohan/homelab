//! Work moves to another model when its own cannot run it: when the account that runs the
//! model is not connected, signed out or out of allowance, when the provider no longer
//! offers the model, or when the provider fails before the turn does any work. Each model
//! is tried at most once per run, in the order the operator chose. Work that ran and
//! failed stays failed.

use super::leases::Claim;
use crate::{Error, mira::runtime::Unavailable};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row};
use std::collections::BTreeMap;
use uuid::Uuid;

/// A model that could not run the work, and why.
#[derive(Clone, Serialize, Deserialize)]
pub(in crate::mira) struct Skipped {
    model: String,
    /// The name people see.
    name: String,
    reason: Unavailable,
}

/// Where a run is in its fallback models.
#[derive(Clone, Default)]
pub(in crate::mira) struct Fallback {
    /// The models still to try, in order.
    remaining: Vec<String>,
    /// The models that could not run the work, in the order they were tried.
    unavailable: Vec<Skipped>,
    /// The name of the model the run is on.
    name: String,
    /// The thinking level and speed the work chose. A fallback model keeps those it offers
    /// and otherwise uses its own defaults.
    effort: Option<String>,
    tier: Option<String>,
    /// Whether the work has fallback models at all. Work without any behaves as before.
    configured: bool,
}

/// One model the work may run on, as the executor's last check of its account found it.
struct Candidate {
    model: String,
    name: String,
    provider: String,
    connected: bool,
    images: bool,
    /// Whether the model offers the thinking level and speed the work chose.
    effort: bool,
    tier: bool,
}

/// A connected, distinct model for a private exchange.
pub(super) struct Partner {
    pub model: String,
    pub provider: String,
    pub name: String,
    pub effort: Option<String>,
    pub tier: Option<String>,
}

impl Partner {
    /// Check both model and account again before sending any follow-up context.
    pub(super) async fn connected(&self, pool: &PgPool) -> Result<bool, Error> {
        let mut db = pool.acquire().await?;
        Ok(
            candidates(&mut db, std::slice::from_ref(&self.model), None, None)
                .await?
                .iter()
                .any(|candidate| {
                    candidate.connected && candidate.provider == self.provider
                }),
        )
    }
}

/// What the run does after its model could not run it.
pub(super) enum Next {
    /// The run goes on with another model.
    Continue,
    /// No model could run the work. The text says which were tried and why.
    Exhausted(String),
    /// The run keeps the outcome its model gave: it did work, it was stopped or lost its
    /// lease, or it has no fallback models.
    Stay,
}

/// The model a claimed run starts on.
pub(super) struct Choice {
    pub model: String,
    pub provider: String,
    pub images: bool,
    pub effort: Option<String>,
    pub tier: Option<String>,
    pub fallback: Fallback,
}

fn listed(skipped: &[Skipped]) -> String {
    skipped
        .iter()
        .map(|entry| format!("{} ({})", entry.name, entry.reason.text()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// How each of `models` stands now, in the same order.
async fn candidates(
    conn: &mut PgConnection,
    models: &[String],
    effort: Option<&str>,
    tier: Option<&str>,
) -> Result<Vec<Candidate>, Error> {
    let rows = sqlx::query(concat!(
        "SELECT c.model,coalesce(nullif(m.entry->>'displayName',''),c.model) AS name,
            coalesce(m.entry->>'provider','') AS provider,
            EXISTS(SELECT 1 FROM jsonb_array_elements(s.providers) p
                WHERE p->>'provider'=m.entry->>'provider' AND ",connected_account!(),") AS connected,
            coalesce(m.entry->'inputModalities','[\"text\",\"image\"]'::jsonb)?'image' AS images,
            coalesce(m.entry->'supportedReasoningEfforts','[]'::jsonb)
                @> jsonb_build_array(jsonb_build_object('reasoningEffort',$2::text)) AS effort,
            coalesce(m.entry->'serviceTiers','[]'::jsonb)
                @> jsonb_build_array(jsonb_build_object('id',$3::text)) AS tier
         FROM unnest($1::text[]) WITH ORDINALITY c(model,n)
         JOIN mira_runtime_status s ON s.id=1
         LEFT JOIN LATERAL (SELECT v AS entry FROM jsonb_array_elements(s.models) v
             WHERE v->>'model'=c.model LIMIT 1) m ON true
         ORDER BY c.n"
    ))
    .bind(models)
    .bind(effort)
    .bind(tier)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            let model: String = row.try_get("model")?;
            let name = match crate::mira::settings::default_account(&model) {
                Some(account) => format!("{} default", account.name),
                None => row.try_get("name")?,
            };
            Ok(Candidate {
                model,
                name,
                provider: row.try_get("provider")?,
                connected: row.try_get("connected")?,
                images: row.try_get("images")?,
                effort: row.try_get::<Option<bool>, _>("effort")?.unwrap_or(false),
                tier: row.try_get::<Option<bool>, _>("tier")?.unwrap_or(false),
            })
        })
        .collect()
}

/// The first of `candidates` that can run now, with those before it that cannot.
fn first(
    candidates: Vec<Candidate>,
    failed: &BTreeMap<String, Unavailable>,
) -> (Vec<Skipped>, Option<(Candidate, Vec<String>)>) {
    let mut skipped = Vec::new();
    let mut rest = candidates.into_iter();
    for candidate in rest.by_ref() {
        if let Some(&reason) = failed.get(&candidate.model) {
            skipped.push(Skipped {
                model: candidate.model,
                name: candidate.name,
                reason,
            });
            continue;
        }
        if candidate.connected {
            return (skipped, Some((candidate, rest.map(|c| c.model).collect())));
        }
        skipped.push(Skipped {
            reason: if !candidate.provider.is_empty() {
                Unavailable::Disconnected
            } else {
                Unavailable::NotOffered
            },
            model: candidate.model,
            name: candidate.name,
        });
    }
    (skipped, None)
}

/// Record in the run's activity that it moved to `model`.
async fn note(
    conn: &mut PgConnection,
    run: Uuid,
    skipped: &[Skipped],
    name: &str,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO mira_work_notes(id,run_id,content) VALUES($1,$2,$3)")
        .bind(Uuid::now_v7())
        .bind(run)
        .bind(format!(
            "{} could not run this, so it runs on {name}.",
            listed(skipped)
        ))
        .execute(conn)
        .await?;
    Ok(())
}

/// Choose the model a claimed run starts on: its own when that can run, otherwise the
/// first of `fallbacks` that can. `None` when none can, and the run stays queued.
///
/// @param tx The claim's transaction, which holds the run.
/// @param run The run being claimed.
/// @param primary The model the work chose, or the default model.
/// @param fallbacks The fallback models that apply to the work, in order.
/// @param settings The run's settings, with the thinking level and speed it chose.
pub(super) async fn choose(
    tx: &mut PgConnection,
    run: Uuid,
    primary: Option<&str>,
    fallbacks: &[String],
    settings: &Value,
) -> Result<Option<Choice>, Error> {
    let mut models: Vec<String> = primary.into_iter().map(str::to_owned).collect();
    for model in fallbacks {
        if !models.contains(model) {
            models.push(model.clone());
        }
    }
    let effort = settings["effort"].as_str();
    let tier = settings["serviceTier"].as_str();
    let (skipped, chosen) = first(
        candidates(tx, &models, effort, tier).await?,
        &BTreeMap::new(),
    );
    let Some((chosen, remaining)) = chosen else {
        return Ok(None);
    };
    // A provider can change its default after the settings were saved.
    // Only send thinking levels and speeds supported by the actual model.
    let fallback = Fallback {
        remaining,
        configured: models.len() > 1,
        name: chosen.name,
        effort: effort.map(str::to_owned),
        tier: tier.map(str::to_owned),
        unavailable: skipped,
    };
    if !fallback.unavailable.is_empty() {
        note(tx, run, &fallback.unavailable, &fallback.name).await?;
    }
    Ok(Some(Choice {
        effort: effort.filter(|_| chosen.effort).map(str::to_owned),
        tier: tier.filter(|_| chosen.tier).map(str::to_owned),
        model: chosen.model,
        provider: chosen.provider,
        images: chosen.images,
        fallback,
    }))
}

impl Fallback {
    /// Offer the selected partner first, then any unused reserve. A lead that has
    /// already taken over for the partner must never call itself for a second vote.
    pub(super) async fn partners(
        &self,
        pool: &PgPool,
        selected: &str,
    ) -> Result<Vec<Partner>, Error> {
        if !self.remaining.iter().any(|m| m == selected) {
            return Ok(Vec::new());
        }
        let mut models = self.remaining.clone();
        models.sort_by_key(|model| model != selected);
        let mut db = pool.acquire().await?;
        Ok(candidates(
            &mut db,
            &models,
            self.effort.as_deref(),
            self.tier.as_deref(),
        )
        .await?
        .into_iter()
        .filter(|candidate| candidate.connected)
        .map(|candidate| Partner {
            model: candidate.model,
            provider: candidate.provider,
            name: candidate.name,
            effort: self.effort.clone().filter(|_| candidate.effort),
            tier: self.tier.clone().filter(|_| candidate.tier),
        })
        .collect())
    }

    /// What the run's effective settings record: the model it runs on, the thinking
    /// level and speed it uses with it, and the models that could not run it.
    pub(super) fn effective(
        &self,
        model: &str,
        provider: &str,
        effort: Option<&str>,
        tier: Option<&str>,
    ) -> Value {
        json!({"model":model,"provider":provider,"name":self.name,"effort":effort,"serviceTier":tier,
            "unavailable":self.unavailable})
    }
}

/// Move to the next approved model. A collaboration can also resume after
/// reads, confirmed local checkout work and saved task progress. An external
/// effect, unresolved write, attachment, in-flight guidance or lost lease still
/// fences replay.
///
/// @param pool Database the run lives in.
/// @param claim The run as it is being carried out, which is moved to the next model.
/// @param reason Why the model it was on could not run it.
/// @param failed Do not retry partners that already failed on this work.
pub(super) async fn next(
    pool: &PgPool,
    claim: &mut Claim,
    reason: Unavailable,
    failed: &BTreeMap<String, Unavailable>,
) -> Result<Next, Error> {
    if !claim.fallback.configured {
        return Ok(Next::Stay);
    }
    let mut tx = pool.begin().await?;
    let fresh = sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS(SELECT 1 FROM mira_tool_receipts t WHERE t.run_id=r.id
                AND (NOT $3 OR NOT (t.read_only OR (t.state='succeeded' AND t.tool IN (
                    'mira_code_workspace_open','mira_checkout_edit','mira_checkout_write','mira_checkout_exec',
                    'tasks_addProgress','tasks_changeProgress')))))
             AND NOT EXISTS(SELECT 1 FROM mira_chat_inputs i
                 WHERE i.run_id=r.id AND i.state IN ('sending','delivered'))
             AND NOT EXISTS(SELECT 1 FROM mira_messages m
                 WHERE m.id=r.assistant_message_id AND m.attachment_ids<>'[]'::jsonb)
         FROM mira_runs r WHERE r.id=$1 AND r.lease_token=$2 AND r.state='running'
             AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp()
         FOR UPDATE",
    )
    .bind(claim.id)
    .bind(claim.token)
    .bind(claim.settings["collaborationModel"].is_string())
    .fetch_optional(&mut *tx)
    .await?;
    if fresh == Some(false) && claim.settings["collaborationModel"].is_string() {
        return Ok(Next::Exhausted(
            "The lead became unavailable after work started. Check the latest actions and messages before continuing to avoid repeating work.".into(),
        ));
    }
    if fresh != Some(true) {
        return Ok(Next::Stay);
    }
    let fallback = &mut claim.fallback;
    let mut skipped = vec![Skipped {
        model: claim.model.clone(),
        name: std::mem::take(&mut fallback.name),
        reason,
    }];
    let remaining = std::mem::take(&mut fallback.remaining);
    let (unlisted, chosen) = first(
        candidates(
            &mut tx,
            &remaining,
            fallback.effort.as_deref(),
            fallback.tier.as_deref(),
        )
        .await?,
        failed,
    );
    skipped.extend(unlisted);
    fallback.unavailable.extend(skipped.iter().cloned());
    let Some((chosen, remaining)) = chosen else {
        let message = format!(
            "No model could run this: {}.",
            listed(&fallback.unavailable)
        );
        // The run stays recorded on the model it was last on.
        fallback.name = skipped[0].name.clone();
        sqlx::query("UPDATE mira_runs SET effective_settings=$2 WHERE id=$1")
            .bind(claim.id)
            .bind(fallback.effective(
                &claim.model,
                &claim.provider,
                claim.settings["effort"].as_str(),
                claim.settings["serviceTier"].as_str(),
            ))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(Next::Exhausted(message));
    };
    let effort = fallback.effort.clone().filter(|_| chosen.effort);
    let tier = fallback.tier.clone().filter(|_| chosen.tier);
    fallback.remaining = remaining;
    fallback.name = chosen.name;
    sqlx::query(
        "UPDATE mira_runs SET effective_settings=$2,provider_turn=NULL WHERE id=$1",
    )
    .bind(claim.id)
    .bind(fallback.effective(
        &chosen.model,
        &chosen.provider,
        effort.as_deref(),
        tier.as_deref(),
    ))
    .execute(&mut *tx)
    .await?;
    note(&mut tx, claim.id, &skipped, &fallback.name).await?;
    crate::event_as(
        &mut tx,
        &claim.owner,
        &format!("mira:{}", claim.id),
        "run.model_changed",
        &claim.id.to_string(),
    )
    .await?;
    tx.commit().await?;
    claim.model = chosen.model;
    claim.provider = chosen.provider;
    claim.images = chosen.images;
    claim.settings["effort"] = json!(effort);
    claim.settings["serviceTier"] = json!(tier);
    Ok(Next::Continue)
}

/// What a completed run says about the models that could not run it, from its effective
/// settings. `None` when it ran on its own model.
///
/// @param effective The run's effective settings.
pub(super) fn ran(effective: &Value) -> Option<String> {
    let skipped: Vec<Skipped> =
        serde_json::from_value(effective["unavailable"].clone()).ok()?;
    let name = effective["name"].as_str()?;
    (!skipped.is_empty())
        .then(|| format!("Ran on {name} after {} could not run it.", listed(&skipped)))
}
