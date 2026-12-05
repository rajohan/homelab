use super::*;
use serde::Serialize;
use std::time::Duration;
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    id: Uuid,
    epoch: Uuid,
    controller: Controller,
}
#[derive(Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Controller {
    Mira,
    Human,
}

pub(super) async fn current(
    db: &mut PgConnection,
    owner: &str,
    id: Uuid,
) -> Result<PgRow, Error> {
    grants::lock(db, owner).await?;
    grants::get(db, owner, id)
        .await?
        .filter(|r| {
            r.get::<bool, _>("available")
                && r.get::<String, _>("state") == "active"
                && r.get::<Option<Value>, _>("policy").is_some()
        })
        .ok_or_else(|| {
            Error::precondition(
                "Browser control is unavailable or changed. Refresh before continuing.",
            )
        })
}
pub(super) async fn model_busy(db: &mut PgConnection, id: Uuid) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mira_browser_commands c JOIN mira_tool_receipts t ON t.id=c.id WHERE c.access_id=$1 AND (c.state IN ('queued','claimed','completed') OR (c.state='consumed' AND t.state='running')))").bind(id).fetch_one(db).await?)
}
#[cfg(unix)]
pub(crate) async fn try_input_fence(
    db: &PgPool,
    access: Uuid,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, Error> {
    let mut tx = db.begin().await?;
    let held: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("mira:browser:input:{access}"))
            .fetch_one(&mut *tx)
            .await?;
    if !held {
        return Err(Error::conflict("Browser control is changing."));
    }
    Ok(tx)
}
// The browser host runs separately from the authenticated dashboard. Record the
// two trusted origins where they are configured, when the operator hands control back.
fn protected_origins() -> Option<[String; 2]> {
    let origin = |name| {
        let url = url::Url::parse(&std::env::var(name).ok()?).ok()?;
        matches!(url.scheme(), "https" | "http")
            .then(|| url.origin().ascii_serialization())
    };
    Some([
        origin("HOMELAB_DASHBOARD_ORIGIN")?,
        origin("HOMELAB_DASHBOARD_AUTH_ISSUER")?,
    ])
}
pub(super) async fn transfer(
    pool: &PgPool,
    owner: &str,
    t: Transfer,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("mira:browser:input:{}", t.id))
        .execute(&mut *tx)
        .await?;
    let a = current(&mut tx, owner, t.id).await?;
    if a.try_get::<bool, _>("retained")? && t.controller == Controller::Mira {
        return Err(Error::precondition(
            "Ask Mira to use the browser in this chat to return control.",
        ));
    }
    let idle: bool = sqlx::query_scalar(
        "SELECT state='idle' FROM mira_browser_consoles WHERE access_id=$1 AND epoch=$2",
    )
    .bind(t.id)
    .bind(t.epoch)
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or(false);
    if !idle {
        return Err(Error::precondition(
            "Browser control is unavailable or changed.",
        ));
    }
    if model_busy(&mut tx, t.id).await? {
        return Err(Error::conflict(
            "Mira is finishing a browser action. Try again when it finishes.",
        ));
    }
    let controller = if t.controller == Controller::Human {
        "human"
    } else {
        "mira"
    };
    if a.try_get::<String, _>("controller")? != controller {
        let epoch = Uuid::now_v7();
        sqlx::query("UPDATE mira_browser_consoles SET controller=$1,epoch=$2,frame=NULL,frame_at=NULL WHERE access_id=$3").bind(controller).bind(epoch).bind(t.id).execute(&mut *tx).await?;
        // Only the signed-in operator's transfer records this grant. A resumed run gets a new epoch.
        let grant = if t.controller == Controller::Mira
            && a.try_get::<bool, _>("manual_chat")?
            && a.try_get::<&str, _>("mode")? == "control"
            && a.try_get::<Option<&str>, _>("placement")? == Some("windows")
        {
            protected_origins().map(|origins| json!({"epoch":epoch, "protected":origins}))
        } else {
            None
        };
        sqlx::query("UPDATE mira_browser_access SET policy = (policy - 'pageInput') ||
            CASE WHEN $2::jsonb IS NOT NULL AND run_id IS NOT NULL AND run_lease IS NOT NULL
              THEN jsonb_build_object('pageInput',$2 || jsonb_build_object('run',run_id,'lease',run_lease))
              ELSE '{}'::jsonb END WHERE id=$1")
            .bind(t.id).bind(grant).execute(&mut *tx).await?;
        let event = if t.controller == Controller::Human {
            "browser.taken_over"
        } else {
            "browser.returned"
        };
        crate::event(&mut tx, owner, event, &t.id.to_string()).await?;
    }
    tx.commit().await?;
    windows::release(owner, t.id, Some(t.epoch)).await;
    Ok(Value::Null)
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct Element {
    r#ref: String,
    role: String,
    label: String,
    actions: Vec<Action>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Action {
    Click,
    Type,
    Upload,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
struct FileRequest {
    id: Uuid,
    kind: Kind,
    observation_id: Uuid,
    r#ref: String,
    origin: String,
    label: String,
    suggested_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Uuid")]
    recipient: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Destination")]
    destination: Option<Destination>,
    expires_at: DateTime<Utc>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Destination {
    Chat,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Upload,
    Download,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    observation_id: Uuid,
    url: Option<String>,
    title: String,
    refs: Vec<Element>,
    file_request: Option<FileRequest>,
}

/// Validate and normalize the single file control selected on the live website.
#[cfg(unix)]
pub(crate) fn file_gesture(
    value: Value,
    scope: &str,
    recipient: Option<Uuid>,
) -> Result<Value, Error> {
    let invalid = || Error::bad("Invalid browser file gesture.");
    let p: Preview = serde_json::from_value(value)?;
    let [target] = p.refs.as_slice() else {
        return Err(invalid());
    };
    let mut r = p.file_request.ok_or_else(invalid)?;
    let site = p
        .url
        .as_deref()
        .and_then(|u| homelab_browser::website(u, scope))
        .ok_or_else(invalid)?;
    let action = matches!(
        (&r.kind, target.actions.as_slice()),
        (Kind::Upload, [Action::Upload])
    ) || matches!((&r.kind,target.actions.as_slice()),(Kind::Download,[Action::Click]) if target.role=="link");
    let now = Utc::now();
    if !action
        || !download::valid_reference(&r.r#ref)
        || r.r#ref != target.r#ref
        || r.observation_id != p.observation_id
        || site.origin().ascii_serialization() != r.origin
        || r.label != target.label
        || r.label.encode_utf16().count() > 256
        || target.role.encode_utf16().count() > 64
        || p.title.encode_utf16().count() > 2048
        || r.expires_at <= now
        || r.expires_at > now + chrono::Duration::seconds(61)
        || r.suggested_name
            .as_deref()
            .is_some_and(|s| !download::valid_name(s.trim()))
    {
        return Err(invalid());
    }
    if recipient.is_some() {
        r.recipient = recipient;
    }
    Ok(
        json!({"observationId":p.observation_id,"url":p.url,"title":p.title,"refs":p.refs,"fileRequest":r}),
    )
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConsolePreview {
    observation_id: Uuid,
    url: String,
    title: String,
    refs: Vec<Element>,
    observed_at: DateTime<Utc>,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Console {
    pub epoch: Uuid,
    controller: Controller,
    busy: bool,
    preview: Option<ConsolePreview>,
    file_request: Option<FileRequest>,
    tabs: Option<Tabs>,
    download_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "output::Placement")]
    placement: Option<output::Placement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Uuid>")]
    pub verification: Option<Option<Uuid>>,
}
impl Console {
    pub(super) fn selected_url(&self) -> Option<&str> {
        let tabs = self.tabs.as_ref()?;
        tabs.items
            .iter()
            .find(|t| t.id == tabs.selected_id)?
            .url
            .as_deref()
    }
    pub(super) fn windows_operator(&self) -> bool {
        self.controller == Controller::Human
            && matches!(self.placement, Some(output::Placement::Windows))
    }
}

pub(super) async fn read(pool: &PgPool, owner: &str, id: Uuid) -> Result<Console, Error> {
    let mut tx = pool.begin().await?;
    let a = current(&mut tx, owner, id).await?;
    let c=sqlx::query("SELECT k.epoch,k.controller,k.state, g.download_origin,k.frame_at,
        CASE WHEN k.frame_at>clock_timestamp()-interval '60 seconds' THEN k.frame END AS frame,
        k.frame_at>clock_timestamp()-CASE WHEN k.controller='human' THEN interval '60 seconds' ELSE interval '10 seconds' END AS fresh
        FROM mira_browser_consoles k JOIN mira_browser_access g ON g.id=k.access_id WHERE k.access_id=$1 AND g.owner=$2").bind(id).bind(owner).fetch_one(&mut *tx).await?;
    let controller: Controller =
        serde_json::from_value(json!(c.try_get::<&str, _>("controller")?))?;
    let human = controller == Controller::Human;
    let idle = c.try_get::<String, _>("state")? == "idle";
    let epoch: Uuid = c.try_get("epoch")?;
    let busy = !idle || model_busy(&mut tx, id).await?;
    let policy: Option<Value> = a.try_get("policy")?;
    let scope = policy
        .as_ref()
        .and_then(|p| p["origins"].as_array())
        .filter(|s| s.len() == 1)
        .and_then(|s| s[0].as_str());
    let placement =
        serde_json::from_value(json!(a.try_get::<Option<&str>, _>("placement")?))?;
    let mut out = Console {
        epoch,
        controller,
        busy,
        preview: None,
        file_request: None,
        tabs: None,
        download_origin: c.try_get("download_origin")?,
        placement,
        verification: None,
    };
    if let Some(frame) = c.try_get::<Option<Value>, _>("frame")? {
        let p: Preview = serde_json::from_value(frame)?;
        let fresh = c.try_get::<Option<bool>, _>("fresh")? == Some(true);
        if let Some(url) = p.url {
            let policy = a
                .try_get::<Option<Value>, _>("policy")?
                .unwrap_or(Value::Null);
            let origins = policy["origins"].as_array();
            if !origins.is_some_and(|all| {
                all.iter()
                    .filter_map(Value::as_str)
                    .any(|o| reserve::checked_url(&url, o).is_ok())
            }) {
                return Err(Error::precondition(
                    "Browser page is outside its approved scope.",
                ));
            }
            let refs = if human && fresh { p.refs } else { vec![] };
            out.preview = Some(ConsolePreview {
                observation_id: p.observation_id,
                url,
                title: p.title,
                refs,
                observed_at: c.try_get("frame_at")?,
            });
        }
        if let Some(file) = p
            .file_request
            .filter(|f| human && idle && fresh && f.expires_at > Utc::now())
        {
            out.file_request = Some(file);
        }
    }
    tx.commit().await?;
    let q = live::QueryParams::new(id, Some(epoch));
    if let Ok(route) = live::route(pool, owner, &q).await
        && let Ok(v) = route
            .request(
                "workspace",
                json!(true),
                192 * 1024,
                Duration::from_millis(1500),
            )
            .await
        && let Some(tabs) = scope.and_then(|s| validated_tabs(v, s))
        && live::route(pool, owner, &q).await.is_ok_and(|r| r == route)
    {
        out.tabs = Some(tabs);
    }
    Ok(out)
}
pub(super) use homelab_browser::wire::tabs::Tabs;
use homelab_browser::wire::tabs::Viewport;

#[cfg(unix)]
pub(crate) fn scoped_tabs(v: Value, scope: &str) -> Option<Value> {
    validated_tabs(v, scope).map(|t| json!(t))
}

fn validated_tabs(v: Value, scope: &str) -> Option<Tabs> {
    let mut t: Tabs = serde_json::from_value(v).ok()?;
    if t.items.is_empty()
        || t.items.len() > 8
        || !t.items.iter().any(|x| x.id == t.selected_id)
        || t.items.iter().any(|x| {
            x.title.encode_utf16().count() > 2048
                || x.url.as_deref().is_some_and(|u| u.len() > 2048)
        })
        || t.warning.as_ref().is_some_and(|s| s.len() > 256)
    {
        return None;
    }
    if let Some(
        Viewport::Panel { width, height }
        | Viewport::Desktop { width, height }
        | Viewport::Mobile { width, height },
    ) = t.viewport
        && (!(240..=2560).contains(&width)
            || !(200..=2160).contains(&height)
            || width * height > 4_194_304)
    {
        return None;
    }
    let mut ids = std::collections::HashSet::new();
    for tab in &mut t.items {
        if !ids.insert(tab.id) {
            return None;
        }
        if let Some(u) = &tab.url {
            homelab_browser::website(u, scope)?;
        } else {
            tab.title.clear();
        }
    }
    Some(t)
}
