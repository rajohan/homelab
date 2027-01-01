use super::*;
use serde::{Deserializer, Serialize};
use sqlx::{PgConnection, Row};

pub(super) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_runtime_status",
        "Read Mira's last heartbeat and readiness.",
        "mira:runs:read",
    ),
    Operation::new::<Empty>(
        "mira_runtime_models",
        "List available models, reasoning levels, speed and quota.",
        "mira:runs:read",
    ),
    Operation::operator::<Edit>(
        "mira_runtime_settings",
        "Save chat preferences, the fallback model and permission to use memory, knowledge and history.",
    ),
    Operation::operator::<Preferred>(
        "mira_runtime_default",
        "Choose the model and thinking level for work that names neither, or clear the choice, and the models work falls back to.",
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Preferred {
    /// The default model. `null` leaves the choice to the provider.
    #[serde(deserialize_with = "required_option")]
    #[schemars(schema_with = "Option::<String>::json_schema")]
    model: Option<String>,
    /// The thinking level used with that model. `null` uses the model's own default.
    #[serde(deserialize_with = "required_option")]
    #[schemars(schema_with = "Option::<String>::json_schema")]
    effort: Option<String>,
    /// The model work moves to when its own model cannot run it: conversations,
    /// automations, task turns, reminders and delegated assignments that choose none and
    /// whose agent chooses none. Leave out to keep the current choice.
    #[serde(default)]
    #[schemars(with = "Fallbacks")]
    fallback_models: Option<Fallbacks>,
}

/// The most fallback models one list holds: one model to move to.
const FALLBACKS: usize = 1;

/// The model work moves to when its own model cannot run it, as a list of one model or
/// none. An empty list on a conversation, automation, task or agent uses the next one that
/// applies.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Fallbacks(#[schemars(length(max = FALLBACKS))] Vec<String>);
impl Fallbacks {
    /// Whether the list names no model, and the list in Mira's settings applies.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Check the list, and that one changed from `saved` adds only models Mira offers now.
    /// A list kept as it was stays valid, so the rest of a form can be saved while Mira is
    /// disconnected or a model is gone, and a list saved when lists held up to three keeps
    /// its models until it is changed.
    ///
    /// @param conn Database connection that reads the model catalog.
    /// @param saved The list stored before this change, if any.
    pub(crate) async fn validate(
        &self,
        conn: &mut PgConnection,
        saved: Option<&Self>,
    ) -> Result<(), Error> {
        let models = &self.0;
        let kept = saved.map_or(&[][..], |saved| &saved.0[..]);
        if !models.is_empty() && models.as_slice() == kept {
            return Ok(());
        }
        if models.len() > FALLBACKS {
            return Err(Error::bad("Choose one fallback model at most."));
        }
        if !models.iter().all(|model| identifier(model)) {
            return Err(Error::bad("Invalid fallback model."));
        }
        if models.iter().all(|model| kept.contains(model)) {
            return Ok(());
        }
        let data = catalog(conn).await?;
        if !data.fresh {
            return Err(Error::precondition(
                "Reconnect Mira before changing the fallback model.",
            ));
        }
        if !models.iter().all(|model| {
            kept.contains(model) || data.models.iter().any(|entry| entry.model == *model)
        }) {
            return Err(Error::bad("Choose a fallback model that is available."));
        }
        Ok(())
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Edit {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    settings: Settings,
}
fn required_option<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Settings {
    /// A paired Windows PC for direct chat, or "off". The first manual
    /// message pins the first PC in the operator's list if none is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    computer: Option<String>,
    /// A named flow for this chat, or "off". Omit to follow the specialist's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flow: Option<String>,
    #[serde(deserialize_with = "required_option")]
    #[schemars(schema_with = "Option::<String>::json_schema")]
    pub model: Option<String>,
    #[serde(deserialize_with = "required_option")]
    #[schemars(schema_with = "Option::<String>::json_schema")]
    pub effort: Option<String>,
    #[serde(deserialize_with = "required_option")]
    #[schemars(schema_with = "Option::<String>::json_schema")]
    pub service_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "preference_schema")]
    use_memory: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "preference_schema")]
    use_knowledge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "preference_schema")]
    use_history: Option<bool>,
    /// Save spoken turns in this chat. A delegated task still keeps its own request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "preference_schema")]
    save_calls: Option<bool>,
    /// A second named model for this work. Omit for ordinary single-model execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collaboration_model: Option<String>,
    /// The specialist agent this conversation runs as. Leave out for Mira herself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "agent_schema")]
    agent: Option<Uuid>,
    /// The share of the model's context window, in percent, at which the conversation is
    /// compacted. Leave out for the default: each provider compacts at its own threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "context_limit_schema")]
    context_limit: Option<u8>,
    /// The model the conversation's turns move to when their model cannot run them, as a
    /// list of one. Leave out or empty to use the agent's, else the one in Mira's settings.
    /// An automation chooses its own beside its settings, not here.
    #[serde(default, skip_serializing_if = "Fallbacks::is_empty")]
    fallback_models: Fallbacks,
}
/// The context limits a conversation can choose, in percent of the model's context window.
/// Without one, each provider compacts at its own threshold.
const CONTEXT_LIMITS: [u8; 4] = [25, 40, 60, 80];
fn context_limit_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    if generator.contract().is_serialize() {
        schemars::json_schema!({"type":"integer","enum":CONTEXT_LIMITS})
    } else {
        schemars::json_schema!({"anyOf":[{"type":"integer","enum":CONTEXT_LIMITS},{"type":"null"}]})
    }
}
/// The context limit a run's settings chose, in percent, or `None` for the default.
///
/// @param settings The run's settings.
pub(super) fn context_limit(settings: &Value) -> Option<u8> {
    settings["contextLimit"]
        .as_u64()
        .and_then(|limit| u8::try_from(limit).ok())
        .filter(|limit| CONTEXT_LIMITS.contains(limit))
}
fn agent_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    if generator.contract().is_serialize() {
        Uuid::json_schema(generator)
    } else {
        Option::<Uuid>::json_schema(generator)
    }
}
fn preference_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    if generator.contract().is_serialize() {
        bool::json_schema(generator)
    } else {
        Option::<bool>::json_schema(generator)
    }
}

impl Settings {
    pub(super) async fn validate_flow(
        &self,
        db: &mut PgConnection,
        owner: &str,
    ) -> Result<(), Error> {
        if let Some(value) = &self.flow
            && value != "off"
        {
            let id = Uuid::parse_str(value)
                .map_err(|_| Error::bad("Choose an available flow."))?;
            if value != &id.to_string() {
                return Err(Error::bad("Choose an available flow."));
            }
            flows::read(db, owner, id).await?;
        }
        Ok(())
    }

    /// Check the operator's selection at save time. Keep the specialist's defaults
    /// inherited so the next run still uses the normal model and access resolution.
    pub(crate) async fn for_work(
        &self,
        db: &mut PgConnection,
        owner: &str,
    ) -> Result<Value, Error> {
        if self.flow.is_some() {
            return Err(Error::bad(
                "Select a flow in the chat or on the specialist.",
            ));
        }
        if !self.fallbacks().is_empty() {
            return Err(Error::bad("Set the fallback on the task or automation."));
        }
        if let Some(agent) = self.agent {
            sqlx::query("SELECT id FROM mira_agents WHERE owner=$1 AND id=$2 FOR SHARE")
                .bind(owner)
                .bind(agent)
                .fetch_optional(&mut *db)
                .await?
                .ok_or_else(|| {
                    Error::conflict("The selected agent is no longer available.")
                })?;
        }
        validate(db, self, false).await
    }

    /// The conversation's own fallback model.
    pub(super) fn fallbacks(&self) -> &Fallbacks {
        &self.fallback_models
    }
    pub(super) fn value(&self) -> Result<Value, Error> {
        if let Some(pc) = &self.computer
            && pc != "off"
            && !Uuid::try_parse(pc).is_ok_and(|id| id.to_string() == *pc)
        {
            return Err(Error::bad(
                "Choose a paired computer or turn computer use off.",
            ));
        }
        if self
            .model
            .as_deref()
            .is_some_and(|id| !identifier(id) && default_account(id).is_none())
            || self.effort.as_deref().is_some_and(|id| !identifier(id))
            || self
                .service_tier
                .as_deref()
                .is_some_and(|id| !identifier(id))
        {
            return Err(Error::bad("Invalid model, effort or service tier."));
        }
        if let Some(partner) = self.collaboration_model.as_deref()
            && (!identifier(partner) || self.model.as_deref() == Some(partner))
        {
            return Err(Error::bad("Choose a different model for collaboration."));
        }
        if self
            .context_limit
            .is_some_and(|limit| !CONTEXT_LIMITS.contains(&limit))
        {
            return Err(Error::bad(
                "Choose a context limit of 25, 40, 60 or 80 percent.",
            ));
        }
        Ok(json!(self))
    }
}

/// An @ reference follows one account. A real model ID must start with a
/// letter or digit, so no catalog entry can impersonate this preference.
pub(super) fn default_account(choice: &str) -> Option<&'static runtime::Account> {
    let provider = choice.strip_prefix('@')?;
    [&codex::ACCOUNT, &claude::ACCOUNT]
        .into_iter()
        .find(|account| account.id == provider)
}

fn identifier(s: &str) -> bool {
    s.len() <= 160
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
    description: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
struct Tier {
    id: String,
    name: String,
    description: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Modality {
    Text,
    Image,
}
fn modalities() -> Vec<Modality> {
    vec![Modality::Text, Modality::Image]
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Model {
    model: String,
    is_default: bool,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    default_reasoning_effort: Option<String>,
    #[serde(default)]
    supported_reasoning_efforts: Vec<Effort>,
    default_service_tier: Option<String>,
    #[serde(default)]
    service_tiers: Vec<Tier>,
    #[serde(default = "modalities")]
    input_modalities: Vec<Modality>,
    /// Whose subscription carries the model: `chatgpt` or `claude`.
    #[serde(default = "chatgpt")]
    provider: String,
}
fn chatgpt() -> String {
    "chatgpt".into()
}
impl Model {
    fn valid(&self) -> bool {
        identifier(&self.model)
            && self.display_name.encode_utf16().count() <= 160
            && self.description.encode_utf16().count() <= 4000
            && self
                .default_reasoning_effort
                .as_deref()
                .is_none_or(identifier)
            && self.default_service_tier.as_deref().is_none_or(identifier)
            && self.supported_reasoning_efforts.len() <= 32
            && self.supported_reasoning_efforts.iter().all(|s| {
                identifier(&s.reasoning_effort)
                    && s.description.encode_utf16().count() <= 4000
            })
            && self.service_tiers.len() <= 16
            && self.service_tiers.iter().all(|t| {
                identifier(&t.id)
                    && t.name.encode_utf16().count() <= 160
                    && t.description.encode_utf16().count() <= 4000
            })
    }
}

/// Normalize the native provider document into the same public model used for chat settings.
pub(super) fn provider_model(
    account: &super::runtime::Account,
    mut raw: Value,
) -> Result<Value, Error> {
    if let Some(modalities) = raw.get_mut("inputModalities").and_then(Value::as_array_mut)
    {
        modalities.retain(|m| m == "text" || m == "image");
    }
    let mut model: Model = serde_json::from_value(raw)?;
    // The runtime that supplied the catalog owns its models.
    model.provider = account.id.to_owned();
    if !model.valid() {
        return Err(Error::precondition("Invalid provider model catalog."));
    }
    Ok(serde_json::to_value(model)?)
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct QuotaWindow {
    label: String,
    remaining_percent: f64,
    #[serde(deserialize_with = "required_option")]
    resets_at: Option<String>,
    /// When the window was read, for one the provider reported during a run rather than
    /// at the account's last check.
    #[serde(default)]
    observed_at: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Quota {
    /// The account the allowance belongs to, as its models name it.
    #[schemars(extend("enum" = ["chatgpt","claude"]))]
    provider: String,
    /// The account's name, as people see it.
    name: String,
    /// When the executor last checked the account.
    observed_at: String,
    windows: Vec<QuotaWindow>,
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeStatus {
    online: bool,
    /// Whether any provider account can take work.
    ready: bool,
    model: Option<String>,
    version: Option<String>,
    message: Option<String>,
    /// Every provider account the executor runs on, each with its own connection.
    providers: Vec<super::connection::Connection>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Catalog {
    models: Vec<Model>,
    quotas: Vec<Quota>,
    default_model: Option<String>,
    /// The default model the operator chose, when they chose one.
    chosen_model: Option<String>,
    /// The thinking level used with the chosen default model.
    chosen_effort: Option<String>,
    /// The models background work tries in order when its own model cannot run it.
    fallback_models: Fallbacks,
    fresh: bool,
}

impl Catalog {
    fn selected(&self, choice: &str) -> Option<&Model> {
        if let Some(account) = default_account(choice) {
            self.models
                .iter()
                .find(|m| m.is_default && m.provider == account.id)
        } else {
            self.models.iter().find(|m| m.model == choice)
        }
    }
}

async fn catalog(conn: &mut PgConnection) -> Result<Catalog, Error> {
    let entry=sqlx::query(concat!("SELECT models,quotas,model,chosen_model,chosen_effort,fallback_models,ready AND ", fresh_heartbeat!("heartbeat_at"), " AS fresh FROM mira_runtime_status WHERE id=1")).fetch_optional(conn).await?;
    let Some(row) = entry else {
        return Ok(Catalog {
            models: vec![],
            quotas: vec![],
            default_model: None,
            chosen_model: None,
            chosen_effort: None,
            fallback_models: Fallbacks::default(),
            fresh: false,
        });
    };
    let models = serde_json::from_value::<Vec<Model>>(row.try_get("models")?)
        .ok()
        .filter(|items| items.len() <= 2100 && items.iter().all(Model::valid))
        .unwrap_or_default();
    let quotas = serde_json::from_value::<Vec<Quota>>(row.try_get("quotas")?)
        .ok()
        .filter(|items| {
            items.iter().all(|q| {
                matches!(q.provider.as_str(), "chatgpt" | "claude")
                    && !q.name.is_empty()
                    && q.name.len() <= 64
                    && q.windows
                        .iter()
                        .all(|w| (0.0..=100.0).contains(&w.remaining_percent))
            })
        })
        .unwrap_or_default();
    Ok(Catalog {
        models,
        quotas,
        default_model: row.try_get("model")?,
        chosen_model: row.try_get("chosen_model")?,
        chosen_effort: row.try_get("chosen_effort")?,
        fallback_models: serde_json::from_value(row.try_get("fallback_models")?)
            .unwrap_or_default(),
        fresh: row.try_get("fresh")?,
    })
}

pub(super) async fn validate(
    tx: &mut PgConnection,
    settings: &Settings,
    require_live: bool,
) -> Result<Value, Error> {
    let value = settings.value()?;
    if !require_live
        && settings.model.is_none()
        && settings.collaboration_model.is_none()
        && settings.effort.is_none()
        && settings.service_tier.is_none()
    {
        return Ok(value);
    }
    let data = catalog(tx).await?;
    if !data.fresh {
        return Err(Error::precondition(
            "Reconnect Mira before changing model settings.",
        ));
    }
    let selected = match settings.model.as_deref().or(data.default_model.as_deref()) {
        Some(choice) => data.selected(choice),
        None => data.models.iter().find(|m| m.is_default),
    }
    .ok_or_else(|| {
        Error::precondition(
            "The selected model is unavailable. Choose another model in Chat settings.",
        )
    })?;
    if let Some(partner) = &settings.collaboration_model {
        if !data.models.iter().any(|m| m.model == *partner) {
            return Err(Error::bad("Choose an available partner model."));
        }
        if selected.model == *partner
            && (settings.agent.is_none()
                || settings.model.is_some()
                || settings.effort.is_some())
        {
            return Err(Error::bad("Choose a different model for collaboration."));
        }
    }
    if settings
        .effort
        .as_ref()
        .or(selected.default_reasoning_effort.as_ref())
        .is_some_and(|effort| {
            !selected
                .supported_reasoning_efforts
                .iter()
                .any(|e| e.reasoning_effort == *effort)
        })
    {
        return Err(Error::bad(
            "Choose a thinking level supported by this model.",
        ));
    }
    if settings
        .service_tier
        .as_ref()
        .or(selected.default_service_tier.as_ref())
        .is_some_and(|tier| !selected.service_tiers.iter().any(|t| t.id == *tier))
    {
        return Err(Error::bad("Choose a speed supported by this model."));
    }
    Ok(value)
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_runtime_models" => {
            let _: Empty = serde_json::from_value(input)?;
            let mut conn = pool.acquire().await?;
            Ok(json!(catalog(&mut conn).await?))
        }
        "mira_runtime_status" => {
            let _: Empty = serde_json::from_value(input)?;
            let row = sqlx::query_as::<
                _,
                (bool, Option<String>, String, Option<String>, bool, Value),
            >(concat!(
                "SELECT ready,model,version,message,",
                recent_db_time!("heartbeat_at", "30 seconds"),
                ",providers FROM mira_runtime_status WHERE id=1"
            ))
            .fetch_optional(pool)
            .await?;
            if let Some((ready, model, version, message, true, providers)) = row {
                return Ok(json!(RuntimeStatus {
                    online: true,
                    ready,
                    model,
                    version: Some(version),
                    message,
                    providers: super::connection::connections(&providers, true),
                }));
            }
            let providers = row
                .as_ref()
                .map_or_else(Vec::new, |r| super::connection::connections(&r.5, false));
            Ok(
                json!(RuntimeStatus { online:false, ready:false, model:row.as_ref().and_then(|r|r.1.clone()), version:row.map(|r|r.2), message:Some("Mira is not connected. Messages remain queued until the executor is ready.".into()), providers }),
            )
        }
        "mira_runtime_settings" => {
            let q: Edit = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            lock_controls(&mut tx, owner).await?;
            let old=sqlx::query_scalar::<_,Value>("SELECT settings FROM mira_conversations WHERE owner=$1 AND id=$2 AND version=$3 AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE")
                .bind(owner).bind(q.id).bind(q.version).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("The conversation changed. Refresh before saving settings."))?;
            q.settings.validate_flow(&mut tx, owner).await?;
            let mut value = q.settings.value()?;
            if ["model", "effort", "serviceTier"]
                .iter()
                .any(|k| old[k] != value[k])
                || (value["collaborationModel"].is_string()
                    && old["collaborationModel"] != value["collaborationModel"])
            {
                value = validate(&mut tx, &q.settings, true).await?;
            }
            // Older clients and the model editor may omit the PC. Never
            // turn an explicit opt-out back into an automatic selection.
            if value.get("computer").is_none()
                && let Some(previous) = old.get("computer")
            {
                value["computer"] = previous.clone();
            }
            if old["computer"] != value["computer"] {
                crate::companion::change_computer(
                    &mut tx,
                    owner,
                    q.id,
                    value["computer"].as_str(),
                )
                .await?;
            }
            let saved: Fallbacks =
                serde_json::from_value(old["fallbackModels"].clone()).unwrap_or_default();
            q.settings
                .fallback_models
                .validate(&mut tx, Some(&saved))
                .await?;
            sqlx::query("UPDATE mira_conversations SET settings=$3,version=version+1,updated_at=now() WHERE owner=$1 AND id=$2")
                .bind(owner).bind(q.id).bind(value).execute(&mut *tx).await?;
            crate::event(
                &mut tx,
                owner,
                "conversation.settings_changed",
                &q.id.to_string(),
            )
            .await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        "mira_runtime_default" => {
            let q: Preferred = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let data = catalog(&mut tx).await?;
            // A default kept as it was stays valid, so the fallback model can be saved
            // while it is unavailable.
            let kept = q.model == data.chosen_model && q.effort == data.chosen_effort;
            if let Some(model) = q.model.as_ref().filter(|_| !kept) {
                if !data.fresh {
                    return Err(Error::precondition(
                        "Reconnect Mira before changing the default model.",
                    ));
                }
                let selected = data
                    .selected(model)
                    .ok_or_else(|| Error::bad("Choose an available model."))?;
                if q.effort.as_ref().is_some_and(|effort| {
                    !selected
                        .supported_reasoning_efforts
                        .iter()
                        .any(|entry| entry.reasoning_effort == *effort)
                }) {
                    return Err(Error::bad(
                        "Choose a thinking level supported by this model.",
                    ));
                }
            } else if q.model.is_none() && q.effort.is_some() {
                return Err(Error::bad(
                    "Choose a default model to set its thinking level.",
                ));
            }
            if let Some(fallbacks) = &q.fallback_models {
                fallbacks
                    .validate(&mut tx, Some(&data.fallback_models))
                    .await?;
            }
            // Only the choice is stored. The executor's next heartbeat resolves the
            // default from it, after a model the deployment pins. Clearing the choice
            // also clears a default that was this choice, so the heartbeat falls back
            // to the provider's own instead of keeping it.
            sqlx::query(
                "UPDATE mira_runtime_status SET
                    model=CASE WHEN $1::text IS NULL AND model=chosen_model THEN NULL
                        ELSE model END,
                    chosen_model=$1,chosen_effort=$2,
                    fallback_models=COALESCE($3,fallback_models)
                 WHERE id=1",
            )
            .bind(&q.model)
            .bind(&q.effort)
            .bind(q.fallback_models.as_ref().map(|list| json!(list)))
            .execute(&mut *tx)
            .await?;
            crate::event(&mut tx, owner, "runtime.default_changed", "1").await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown runtime operation.")),
    }
}
