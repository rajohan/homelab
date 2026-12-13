use super::*;
use serde::Serialize;

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Command {
    pub(super) id: Uuid,
    pub(super) epoch: Uuid,
    command_id: Uuid,
    operation: Operation,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "method", rename_all = "lowercase", deny_unknown_fields)]
enum Operation {
    Observe {},
    Tabs {
        input: Tab,
    },
    Download {
        input: Element,
        origin: String,
        name: String,
    },
    Upload {
        input: Element,
        origin: String,
        file: File,
    },
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Tab {
    Open {
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    Select {
        tab_id: Uuid,
    },
    Close {
        tab_id: Uuid,
    },
    Back {
        tab_id: Uuid,
    },
    Forward {
        tab_id: Uuid,
    },
    Reload {
        tab_id: Uuid,
    },
    /// Reload without what the browser kept of the page.
    Refresh {
        tab_id: Uuid,
    },
    /// Remove the site's cookies and stored data, then reload.
    Cookies {
        tab_id: Uuid,
    },
    /// Remove what the browser kept to load pages faster, then reload.
    Cache {
        tab_id: Uuid,
    },
    Devtools {
        tab_id: Uuid,
    },
    Navigate {
        tab_id: Uuid,
        url: String,
    },
    Viewport {
        tab_id: Uuid,
        viewport: Value,
    },
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Element {
    pub(super) observation_id: Uuid,
    #[serde(rename = "ref")]
    pub(super) reference: String,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    pub id: Uuid,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl Command {
    pub(super) fn tabs(id: Uuid, epoch: Uuid, command_id: Uuid, input: Tab) -> Self {
        Self {
            id,
            epoch,
            command_id,
            operation: Operation::Tabs { input },
        }
    }

    pub(super) fn navigation(&self) -> Option<(windows::Navigation, Option<String>)> {
        use windows::Navigation;
        let Operation::Tabs { input } = &self.operation else {
            return None;
        };
        let (name, url) = match input {
            Tab::Open { url } => (Navigation::Open, url.as_deref()),
            Tab::Navigate { url, .. } => (Navigation::Navigate, Some(url.as_str())),
            Tab::Close { .. } => (Navigation::Close, None),
            Tab::Select { .. } => (Navigation::Select, None),
            Tab::Back { .. } => (Navigation::Back, None),
            Tab::Forward { .. } => (Navigation::Forward, None),
            Tab::Reload { .. } | Tab::Refresh { .. } => (Navigation::Reload, None),
            Tab::Cookies { .. } | Tab::Cache { .. } => (Navigation::Clear, None),
            Tab::Devtools { .. } => (Navigation::Devtools, None),
            Tab::Viewport { .. } => (Navigation::Viewport, None),
        };
        Some((
            name,
            url.and_then(|s| url::Url::parse(s).ok())
                .map(|u| u.origin().ascii_serialization()),
        ))
    }
}

fn allowed(url: &str, policy: &Value) -> bool {
    policy["origins"].as_array().is_some_and(|scopes| {
        scopes
            .iter()
            .filter_map(Value::as_str)
            .any(|s| reserve::checked_url(url, s).is_ok())
    })
}

pub(crate) fn confirm_element(
    frame: &Value,
    policy: &Value,
    origin: &str,
    element: &Element,
    method: &str,
) -> Result<(), Error> {
    let site = frame["url"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok());
    if policy["origins"].as_array().is_none_or(|a| a.len() != 1)
        || !allowed(origin, policy)
        || site.is_none_or(|u| u.origin().ascii_serialization() != origin)
    {
        return Err(Error::precondition(
            "Choose the file again on the current website.",
        ));
    }
    let obs = json!(element.observation_id);
    let reference = &element.reference;
    let pending = &frame["fileRequest"];
    if !download::valid_reference(reference)
        || frame["observationId"] != obs
        || (!pending.is_null()
            && (pending["kind"] != method
                || pending["observationId"] != obs
                || pending["ref"].as_str() != Some(reference.as_str())
                || pending["origin"] != origin
                || pending["expiresAt"]
                    .as_str()
                    .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                    .is_none_or(|t| t <= Utc::now())))
    {
        return Err(Error::precondition("Request a fresh browser observation."));
    }
    let action = if method == "upload" {
        "upload"
    } else {
        "click"
    };
    if !frame["refs"].as_array().is_some_and(|refs| {
        refs.iter().any(|r| {
            r["ref"].as_str() == Some(reference.as_str())
                && (method != "download" || r["role"] == "link")
                && r["actions"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == action))
        })
    }) {
        return Err(Error::precondition(
            "Refresh the browser view and choose a current page element.",
        ));
    }
    Ok(())
}

pub(super) async fn enqueue(
    pool: &PgPool,
    owner: &str,
    req: Command,
    window: Option<(&windows::Binding, std::time::Instant)>,
) -> Result<Value, Error> {
    enqueue_to(pool, owner, req, window, false).await
}
#[cfg(unix)]
pub(crate) async fn enqueue_device(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
    epoch: Uuid,
    command: Uuid,
    body: Value,
) -> Result<Value, Error> {
    let req = Command {
        id,
        epoch,
        command_id: command,
        operation: serde_json::from_value(body)?,
    };
    if !matches!(req.operation, Operation::Download { .. }) {
        return Err(Error::bad("Choose a browser download."));
    }
    enqueue_to(pool, owner, req, None, true).await
}
async fn enqueue_to(
    pool: &PgPool,
    owner: &str,
    mut req: Command,
    window: Option<(&windows::Binding, std::time::Instant)>,
    device: bool,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    let access = console::current(&mut tx, owner, req.id).await?;
    // The operator's tab commands, file transfers and the reading of the page that
    // lists its file controls run beside Mira's work, without a handover.
    let transfer = matches!(
        req.operation,
        Operation::Download { .. } | Operation::Upload { .. }
    );
    let beside = access.try_get::<&str, _>("controller")? == "mira";
    let row = sqlx::query("SELECT CASE WHEN $4 AND NOT $3 AND frame_at>clock_timestamp()-interval '60 seconds' THEN frame - 'content' END AS frame,
        CASE WHEN $4 AND file_frame_at>clock_timestamp()-interval '60 seconds' THEN file_frame END AS file_frame
        FROM mira_browser_consoles WHERE access_id=$1 AND epoch=$2 AND state='idle' AND (controller='human' OR $3) FOR UPDATE")
        .bind(req.id).bind(req.epoch).bind(beside).bind(transfer).fetch_optional(&mut *tx).await?
        .ok_or_else(|| Error::precondition("Browser control changed. Refresh before continuing."))?;
    if !matches!(req.operation, Operation::Observe {})
        && access.try_get::<&str, _>("mode")? != "control"
    {
        return Err(Error::forbidden("This browser is read only."));
    }
    if !beside && console::model_busy(&mut tx, req.id).await? {
        return Err(Error::conflict("Mira is finishing a browser action."));
    }
    let policy: Value = access.try_get("policy")?;
    let frame: Option<Value> = row.try_get("frame")?;
    let pressed: Option<Value> = row.try_get("file_frame")?;
    // A transfer names the file control or link the operator pressed, or an element of
    // their own reading of the page. Beside Mira's work both are kept apart from what she
    // observed, which is never theirs to name.
    let chosen = |input: &Element| {
        pressed
            .as_ref()
            .filter(|p| p["observationId"] == json!(input.observation_id))
            .or(frame.as_ref())
            .unwrap_or(&Value::Null)
    };
    let method = match &mut req.operation {
        Operation::Observe {} => "observe",
        Operation::Tabs { input } => {
            match input {
                Tab::Open { url: Some(url) } | Tab::Navigate { url, .. }
                    if !allowed(url, &policy) =>
                {
                    return Err(Error::bad(
                        "Choose a website within this browser session’s approved scope.",
                    ));
                }
                Tab::Viewport { viewport, .. } if !view_contract::viewport(viewport) => {
                    return Err(view_contract::invalid());
                }
                _ => {}
            }
            "tabs"
        }
        Operation::Download {
            origin,
            input,
            name,
        } => {
            *name = name.trim().to_owned();
            if !download::valid_name(name) {
                return Err(Error::bad("Choose a valid file name."));
            }
            confirm_element(chosen(input), &policy, origin, input, "download")?;
            "download"
        }
        Operation::Upload {
            origin,
            input,
            file,
        } => {
            confirm_element(chosen(input), &policy, origin, input, "upload")?;
            let files =
                grants::choices(&mut tx, owner, access.try_get("conversation_id")?)
                    .await?;
            if !files.contains(&json!(file)) {
                return Err(Error::precondition(
                    "Choose a current attachment from this conversation and confirm it again.",
                ));
            }
            "upload"
        }
    };
    if let Some((window, until)) = window {
        window.guard(&mut tx).await?;
        if std::time::Instant::now() >= until {
            return Err(Error::precondition("This browser verification has ended."));
        }
    }
    let mut payload = json!(req.operation);
    if device {
        payload["destination"] = json!("device");
    }
    let updated=sqlx::query("UPDATE mira_browser_consoles SET command_id=$2, state='queued', method=$3, payload=$4,
        expires_at=clock_timestamp()+interval '25 seconds', frame=CASE WHEN controller='human' THEN NULL ELSE frame END,
        frame_at=CASE WHEN controller='human' THEN NULL ELSE frame_at END,
        file_frame=CASE WHEN $6 THEN NULL ELSE file_frame END,
        file_frame_at=CASE WHEN $6 THEN NULL ELSE file_frame_at END, attempts=attempts||$5
        WHERE access_id=$1 AND jsonb_array_length(attempts)<128 AND NOT attempts @> $5")
        .bind(req.id).bind(req.command_id).bind(method).bind(payload).bind(json!([req.command_id])).bind(method != "observe").execute(&mut *tx).await?;
    if updated.rows_affected() != 1 {
        return Err(Error::conflict("This browser action cannot be repeated."));
    }
    crate::event_as(
        &mut tx,
        owner,
        &format!("human:{owner}"),
        &format!("browser.operator_{method}"),
        &req.id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!(output::CommandStatus::Accepted))
}
