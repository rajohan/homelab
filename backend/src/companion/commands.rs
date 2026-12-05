use super::{consent, device};
use crate::Error;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row, postgres::PgRow};
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    access_id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Finish {
    access_id: Uuid,
    connection_id: Uuid,
    target_id: Uuid,
    command_id: Uuid,
    result: Value,
}
#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Operation {
    Observe,
    #[serde(untagged)]
    Input(Input),
}
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Input {
    Click {
        observation_id: Uuid,
        x: u16,
        y: u16,
    },
    ClickElement {
        observation_id: Uuid,
        element_token: String,
    },
    Type {
        observation_id: Uuid,
        text: String,
    },
}
static ELEMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^s[0-9a-f]{8}:[0-9]+\z").expect("element syntax"));
fn element(s: &str) -> bool {
    s.len() <= 32 && ELEMENT.is_match(s)
}
impl Operation {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Observe => true,
            Self::Input(input) => input.valid(),
        }
    }
    pub(super) fn action(&self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Input(Input::Click { .. }) => "click",
            Self::Input(Input::ClickElement { .. }) => "click_element",
            Self::Input(Input::Type { .. }) => "type",
        }
    }
}
impl Input {
    pub(super) fn observation(&self) -> Uuid {
        match self {
            Self::Click { observation_id, .. }
            | Self::ClickElement { observation_id, .. }
            | Self::Type { observation_id, .. } => *observation_id,
        }
    }
    fn valid(&self) -> bool {
        match self {
            Self::Click { x, y, .. } => *x <= 8191 && *y <= 8191,
            Self::ClickElement { element_token, .. } => element(element_token),
            Self::Type { text, .. } => {
                !text.is_empty()
                    && !text.contains('\0')
                    && text.encode_utf16().count() <= 4096
            }
        }
    }
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Element {
    token: String,
    label: String,
    role: String,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frame {
    #[schemars(extend("const" = "image"))]
    r#type: String,
    #[schemars(extend("enum" = ["image/png", "image/jpeg"]))]
    media_type: String,
    #[schemars(length(max = 2796204))]
    data: String,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    observation_id: Uuid,
    #[schemars(range(min = 1, max = 8192))]
    width: usize,
    #[schemars(range(min = 1, max = 8192))]
    height: usize,
    content: [Frame; 1],
    #[schemars(length(max = 200))]
    elements: Option<Vec<Element>>,
    coordinate_input: Option<bool>,
}
/// The device result is returned without reserializing it. Optional fields may be
/// missing or explicitly null, exactly as accepted by the command validator.
pub(super) fn observation_schema() -> Value {
    let mut settings =
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    settings
        .into_generator()
        .into_root_schema_for::<Observation>()
        .to_value()
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Delivered {
    Confirmed,
    Partial,
    Unverified,
    Refused,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Effect<T> {
    effect: T,
}

pub(super) type CompletedEffect = Effect<Delivered>;

fn result(action: &str, data: &Value) -> Result<Option<Uuid>, Error> {
    let invalid = || Error::bad("Invalid companion command result.");
    if action != "observe" {
        let effect = serde_json::from_value::<Effect<String>>(data.clone())?.effect;
        if effect != "unknown" {
            serde_json::from_value::<Delivered>(Value::String(effect))
                .map_err(|_| invalid())?;
        }
        return Ok(None);
    }
    let o: Observation = serde_json::from_value(data.clone())?;
    if let Some(elements) = o.elements {
        let mut seen = HashSet::new();
        if elements.len() > 200
            || elements.iter().any(|e| {
                !element(&e.token)
                    || e.role.encode_utf16().count() > 64
                    || e.label.encode_utf16().count() > 128
                    || !seen.insert(&e.token)
            })
        {
            return Err(invalid());
        }
    }
    let _ = o.coordinate_input;
    let [f] = o.content;
    crate::browser::image::validate(
        &f.r#type,
        &f.media_type,
        &f.data,
        o.width,
        o.height,
    )?;
    Ok(Some(o.observation_id))
}

pub(super) async fn retire(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<(), Error> {
    let retired=sqlx::query("UPDATE mira_computer_commands SET state=CASE WHEN state='queued' THEN 'refused' ELSE 'unknown' END,payload=NULL,result=NULL,finished_at=clock_timestamp()
           WHERE owner=$1 AND access_id=$2 AND state IN ('queued','claimed','completed')").bind(owner).bind(id).execute(&mut *db).await?.rows_affected();
    if retired > 0 {
        sqlx::query("UPDATE mira_computer_access SET state='stopped',stopped_at=clock_timestamp() WHERE id=$1 AND owner=$2 AND state<>'stopped'").bind(id).bind(owner).execute(db).await?;
    }
    Ok(())
}
async fn bound(
    db: &mut PgConnection,
    owner: &str,
    dev: Uuid,
    b: &Binding,
) -> Result<Option<PgRow>, Error> {
    let Some(first) = consent::read(db, owner, b.access_id).await? else {
        return Ok(None);
    };
    if first.try_get::<Uuid, _>("computerId")? != dev {
        return Ok(None);
    }
    // The executor can finish a run independently. Fence both the live run and receipts before disclosing a payload.
    sqlx::query("SELECT id FROM mira_runs WHERE id=$1 OR id IN (SELECT run_id FROM mira_computer_commands WHERE access_id=$2 AND state IN ('queued','claimed','completed')) ORDER BY id FOR SHARE").bind(first.try_get::<Uuid,_>("runId")?).bind(b.access_id).fetch_all(&mut *db).await?;
    sqlx::query("SELECT t.id FROM mira_tool_receipts t JOIN mira_computer_commands c ON c.id=t.id WHERE c.access_id=$1 AND c.state IN ('queued','claimed','completed') ORDER BY t.id FOR SHARE OF t").bind(b.access_id).fetch_all(&mut *db).await?;
    Ok(consent::read(db, owner, b.access_id).await?.filter(|r| {
        r.get::<bool, _>("available")
            && r.get::<String, _>("state") == "active"
            && r.get::<Uuid, _>("computerId") == dev
            && r.get::<Uuid, _>("connectionId") == b.connection_id
            && r.get::<Option<Uuid>, _>("targetId") == Some(b.target_id)
    }))
}
pub(super) async fn reconcile(db: &mut PgConnection, owner: &str) -> Result<(), Error> {
    let items:Vec<(Uuid,bool)>=sqlx::query_as("SELECT access_id,expires_at<=clock_timestamp() FROM mira_computer_commands WHERE owner=$1 AND state IN ('queued','claimed','completed') ORDER BY id").bind(owner).fetch_all(&mut *db).await?;
    for (id, expired) in items {
        if expired
            || !consent::read(db, owner, id).await?.is_some_and(|r| {
                r.get::<bool, _>("available") && r.get::<String, _>("state") == "active"
            })
        {
            retire(db, owner, id).await?;
        }
    }
    Ok(())
}

pub(super) async fn claim(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let b: Binding = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(b.connection_id)).await?;
    reconcile(&mut tx, &owner).await?;
    let mut command = Value::Null;
    if let Some(grant)=bound(&mut tx,&owner,dev,&b).await? && let Some(row)=sqlx::query("SELECT id,payload FROM mira_computer_commands WHERE owner=$1 AND access_id=$2 AND connection_id=$3 AND target_id=$4 AND state='queued' AND expires_at>clock_timestamp() FOR UPDATE")
        .bind(&owner).bind(b.access_id).bind(b.connection_id).bind(b.target_id).fetch_optional(&mut *tx).await?{
        let op:Operation=serde_json::from_value(row.try_get("payload")?)?;
        if !op.valid(){return Err(Error::bad("Invalid computer command."));}
        if matches!(op,Operation::Observe)||grant.try_get::<String,_>("mode")?=="control"{
            let id:Uuid=row.try_get("id")?;
            let ttl:Option<i32>=sqlx::query_scalar("UPDATE mira_computer_commands SET state='claimed',payload=NULL,claimed_at=clock_timestamp(),expires_at=least(expires_at,clock_timestamp()+interval '10 seconds') WHERE id=$1 AND state='queued' AND expires_at>clock_timestamp()
                RETURNING greatest(0,floor(extract(epoch FROM (expires_at-clock_timestamp()))*1000))::int").bind(id).fetch_optional(&mut *tx).await?;
            if let Some(ms)=ttl.filter(|ms|*ms>0){command=json!({"commandId":id,"accessId":b.access_id,"connectionId":b.connection_id,"targetId":b.target_id,"validForMs":ms.min(10_000),"operation":op});}
            else{retire(&mut tx,&owner,b.access_id).await?;}
        }
    }
    tx.commit().await?;
    Ok(json!({"command":command}))
}
pub(super) async fn finish(
    pool: &PgPool,
    token: &str,
    input: Value,
) -> Result<Value, Error> {
    let f: Finish = serde_json::from_value(input)?;
    let b = Binding {
        access_id: f.access_id,
        connection_id: f.connection_id,
        target_id: f.target_id,
    };
    let mut tx = pool.begin().await?;
    let (dev, owner) = device::require(&mut tx, token, Some(b.connection_id)).await?;
    let mut accepted = false;
    if bound(&mut tx,&owner,dev,&b).await?.is_some() && let Some(action)=sqlx::query_scalar::<_,String>("SELECT action FROM mira_computer_commands WHERE id=$1 AND owner=$2 AND access_id=$3 AND connection_id=$4 AND target_id=$5 AND state='claimed' FOR UPDATE")
       .bind(f.command_id).bind(&owner).bind(b.access_id).bind(b.connection_id).bind(b.target_id).fetch_optional(&mut *tx).await?{
        let observed=result(&action,&f.result)?;
        if f.result["effect"]!="unknown"{accepted=sqlx::query("UPDATE mira_computer_commands SET state='completed',result=$1,observation_id=$2,finished_at=clock_timestamp() WHERE id=$3 AND state='claimed' AND expires_at>clock_timestamp()")
            .bind(f.result).bind(observed).bind(f.command_id).execute(&mut *tx).await?.rows_affected()==1;}
        if !accepted{retire(&mut tx,&owner,b.access_id).await?;}
    }
    tx.commit().await?;
    Ok(json!({"commandId":f.command_id,"accepted":accepted}))
}
