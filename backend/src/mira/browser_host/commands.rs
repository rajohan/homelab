//! One browser input per durable claim. Lost replies or expired grants never replay input.
use super::files::{self, Transfers};
use super::{channel::Channel, lease::Lease, lost, observation, tabs::Tabs};
use crate::attachments::{FileIdentity, PendingFile, Reservations};
use crate::{
    Error,
    browser::{console, output},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row};
use tokio::time::{Duration, Instant, timeout_at};
use uuid::Uuid;

struct Command {
    id: Uuid,
    epoch: Uuid,
    /// From the operator's own queue.
    human: bool,
    /// A tab command of the operator while Mira works: what she saw stays as it is.
    shared: bool,
    payload: Value,
    until: Instant,
}

async fn receipt(
    tx: &mut PgConnection,
    l: &Lease,
    id: Uuid,
    method: &str,
) -> Result<(), Error> {
    let tool = match method {
        "act" => "mira_browser_input".into(),
        "save_attachment" => "mira_browser_download".into(),
        "observe" | "tabs" | "navigate" => format!("mira_browser_{method}"),
        _ => return Err(lost()),
    };
    let current:Option<Uuid>=sqlx::query_scalar("SELECT t.id FROM mira_tool_receipts t JOIN mira_browser_commands c ON c.id=t.id AND c.run_id=t.run_id JOIN mira_browser_access g ON g.id=c.access_id AND g.run_id=c.run_id AND g.run_lease=c.run_lease JOIN mira_runs r ON r.id=g.run_id AND r.lease_token=g.run_lease WHERE t.id=$1 AND g.id=$2 AND t.tool=$3 AND t.state='running' AND r.manual AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp() FOR SHARE OF t,r")
        .bind(id).bind(l.access).bind(tool).fetch_optional(&mut *tx).await?;
    current.map(|_| ()).ok_or_else(lost)
}
impl Command {
    async fn claim(pool: &PgPool, l: &Lease) -> Result<Option<Self>, Error> {
        let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_browser_consoles WHERE access_id=$1 AND state='queued' UNION ALL SELECT FROM mira_browser_commands WHERE access_id=$1 AND state='queued')").bind(l.access).fetch_one(pool).await?;
        if !waiting {
            return Ok(None);
        }
        let start = Instant::now();
        let mut tx = pool.begin().await?;
        // What a stopped run still had queued went with the browser's return.
        let Some(access) = l.command_authority(&mut tx).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        let paused = access.try_get::<String, _>("controller")? == "human";
        // The operator's tab commands, file transfers and reading of the page for its file
        // controls run beside Mira's work. Everything else of theirs waits for a handover.
        let own = sqlx::query("SELECT command_id AS id,method,payload,floor(extract(epoch FROM expires_at-clock_timestamp())*1000)::bigint AS ms FROM mira_browser_consoles WHERE access_id=$1 AND state='queued' AND (controller='human' OR method IN ('tabs','upload','download','observe')) FOR UPDATE")
            .bind(l.access)
            .fetch_optional(&mut *tx)
            .await?;
        let human = own.is_some();
        let row = match own {
            Some(row) => row,
            None if paused => return Ok(None),
            None => {
                let Some(row) = sqlx::query("SELECT id,method,payload,floor(extract(epoch FROM expires_at-clock_timestamp())*1000)::bigint AS ms FROM mira_browser_commands WHERE access_id=$1 AND state='queued' ORDER BY created_at,id LIMIT 1 FOR UPDATE")
                    .bind(l.access)
                    .fetch_optional(&mut *tx)
                    .await?
                else {
                    return Ok(None);
                };
                row
            }
        };
        let id = row.try_get("id")?;
        let epoch = access.try_get("epoch")?;
        let payload: Value = row.try_get("payload")?;
        let method: String = row.try_get("method")?;
        let ms = row.try_get::<i64, _>("ms")?.min(25000);
        if payload["method"] != method
            || ms <= 0
            || (l.mode != "control"
                && (human && method != "observe"
                    || matches!(method.as_str(), "act" | "save_attachment")))
        {
            return Err(lost());
        }
        let n = if human {
            sqlx::query("UPDATE mira_browser_consoles SET state='claimed',payload=NULL WHERE access_id=$1 AND command_id=$2 AND epoch=$3 AND state='queued' AND expires_at>clock_timestamp()").bind(l.access).bind(id).bind(epoch).execute(&mut *tx).await?
        } else {
            receipt(&mut tx, l, id, &method).await?;
            sqlx::query("UPDATE mira_browser_commands SET state='claimed',payload=NULL,process_id=$2,process_token=$3,claimed_at=clock_timestamp(),expires_at=least(expires_at,clock_timestamp()+interval '25 seconds') WHERE id=$1 AND state='queued' AND expires_at>clock_timestamp()").bind(id).bind(l.id).bind(l.token).execute(&mut *tx).await?
        };
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        Ok(Some(Self {
            id,
            epoch,
            human,
            shared: human && !paused,
            payload,
            until: start + Duration::from_millis(ms as u64),
        }))
    }
    async fn settle(
        &self,
        pool: &PgPool,
        l: &Lease,
        mut result: Value,
        preview: Option<Value>,
        file: Option<PendingFile<'_>>,
    ) -> Result<bool, Error> {
        let mut tx = pool.begin().await?;
        let Some(row) = l.command_authority(&mut tx).await? else {
            tx.commit().await?;
            return Ok(false);
        };
        let paused = row.try_get::<String, _>("controller")? == "human";
        if row.try_get::<Uuid, _>("epoch")? != self.epoch
            || paused != (self.human && !self.shared)
        {
            // The browser went back to the operator while this ran, at the end of
            // Mira's run. The command is already answered as unknown: its result is
            // dropped, and the operator keeps the browser.
            if paused && row.try_get::<bool, _>("retained")? {
                return Ok(false);
            }
            return Err(lost());
        }
        if self.payload["method"] == "save_attachment" {
            files::approval(&mut tx, l, &self.payload).await?;
        }
        if let Some(file) = file {
            let run = if row.try_get::<bool, _>("retained")? {
                None
            } else {
                Some(row.try_get::<Uuid, _>("run_id")?)
            };
            let actor = if self.human {
                format!("human:{}", l.owner)
            } else {
                format!("mira:{}", run.ok_or_else(lost)?)
            };
            let meta = file.accept(&mut tx, &actor).await?;
            crate::browser::attachments::link(&mut tx, &l.owner, l.chat, run, meta.id)
                .await?;
            crate::event_as(
                &mut tx,
                &l.owner,
                &actor,
                "file.browser_downloaded",
                &meta.id.to_string(),
            )
            .await?;
            result = json!(output::Download {
                attachment: output::SharedAttachment {
                    id: meta.id,
                    name: meta.name,
                    media_type: meta.media_type,
                    bytes: meta.bytes
                }
            });
        }
        if self.human && self.payload["destination"] == "device" {
            crate::event_as(
                &mut tx,
                &l.owner,
                &format!("human:{}", l.owner),
                "file.browser_download_to_device",
                &self.id.to_string(),
            )
            .await?;
        }
        let n = if self.human {
            sqlx::query("UPDATE mira_browser_consoles SET state='idle',payload=NULL,expires_at=NULL,method=NULL WHERE access_id=$1 AND command_id=$2 AND epoch=$3 AND (controller='human' OR method IN ('tabs','upload','download','observe')) AND state='claimed' AND expires_at>clock_timestamp()").bind(l.access).bind(self.id).bind(self.epoch).execute(&mut *tx).await?
        } else {
            receipt(
                &mut tx,
                l,
                self.id,
                self.payload["method"].as_str().ok_or_else(lost)?,
            )
            .await?;
            sqlx::query("UPDATE mira_browser_commands SET result=$5,state='completed',finished_at=clock_timestamp() WHERE id=$1 AND access_id=$2 AND process_id=$3 AND process_token=$4 AND state='claimed' AND expires_at>clock_timestamp()").bind(self.id).bind(l.access).bind(l.id).bind(l.token).bind(&result).execute(&mut *tx).await?
        };
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        if !self.shared {
            sqlx::query("UPDATE mira_browser_consoles SET frame=$2,frame_at=CASE WHEN $2::jsonb IS NOT NULL THEN clock_timestamp() END WHERE access_id=$1").bind(l.access).bind(preview).execute(&mut *tx).await?;
        } else if preview.is_some() {
            // What the operator read of the page beside Mira's work is kept apart from
            // what she observed.
            sqlx::query("UPDATE mira_browser_consoles SET file_frame=$2,file_frame_at=clock_timestamp() WHERE access_id=$1").bind(l.access).bind(preview).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        if !self.human
            && let Some(image) = result.pointer("/content/content/0")
        {
            crate::browser::preview::remember(
                crate::browser::preview::Binding {
                    owner: l.owner.clone(),
                    access: l.access,
                    process: l.id,
                    epoch: self.epoch,
                    command: self.id,
                },
                image,
            );
        }
        Ok(true)
    }
}
pub(super) async fn step(
    pool: &PgPool,
    l: &Lease,
    channel: &mut Channel,
    tabs: &mut Tabs,
    files: &mut Transfers,
    downloads: &super::device::Downloads,
    endpoint: &super::stream::Endpoint,
) -> Result<bool, Error> {
    let Some(c) = Command::claim(pool, l).await? else {
        return Ok(false);
    };
    let mut reservations = Reservations::new(pool);
    let execute = async {
        if !c.human {
            endpoint.control.settled(c.epoch).await?;
        }
        if *endpoint.closed().borrow() {
            return Err(lost());
        }
        let input = &c.payload["input"];
        let method = c.payload["method"].as_str().ok_or_else(lost)?;
        let mut preview = None;
        let mut stored = None;
        let bytes;
        let mut delivery = None;
        let started = Instant::now();
        // The app's browser lets Mira open nothing in a session she may only view.
        if !c.human
            && matches!(channel, Channel::Windows { .. })
            && l.mode != "control"
            && (method == "navigate"
                || method == "tabs" && input != &json!({"action":"list"}))
        {
            return Err(lost());
        }
        if !(matches!(method, "upload" | "download" | "save_attachment") || c.shared) {
            files.clear();
        }
        // The operator's tab command leaves the page whose file control they pressed.
        if c.human && method == "tabs" {
            files.forget();
        }

        let result = match method {
            "tabs" if c.human => {
                if input
                    .get("url")
                    .and_then(Value::as_str)
                    .is_some_and(|u| homelab_browser::website(u, &l.scope).is_none())
                {
                    return Err(lost());
                }
                let mut strip =
                    channel.request("workspace", json!({"input":input})).await?;
                // A site may replace a tab while the browser lists them. The command is
                // done by then, so the list is asked for again until it is whole.
                while strip.is_null() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    strip = channel.workspace().await?.unwrap_or_default();
                }
                let strip = console::validated_tabs(strip, &l.scope).ok_or_else(lost)?;
                tabs.checkpoint(pool, l, Some(&strip), Duration::ZERO)
                    .await?;
                json!(strip)
            }
            "observe" | "tabs" => {
                let params =
                    if method == "tabs" {
                        if !matches!(
                            input["action"].as_str(),
                            Some("list" | "open" | "select" | "close")
                        ) || input.get("url").and_then(Value::as_str).is_some_and(
                            |u| homelab_browser::website(u, &l.scope).is_none(),
                        ) {
                            return Err(lost());
                        }
                        json!({"input":input,"operator":false})
                    } else {
                        json!({"operator":c.human})
                    };
                let result = channel.request(method, params).await?;
                let (result, frame, strip) = observation::validate(result, &l.scope)?;
                tabs.checkpoint(pool, l, strip.as_ref(), Duration::ZERO)
                    .await?;
                if c.shared {
                    files.requested(c.epoch, frame.clone(), started);
                } else {
                    files.observed(c.epoch, c.human, frame.clone(), started);
                }
                preview = Some(frame);
                result
            }
            "navigate" if !c.human => {
                let url = c.payload["url"]
                    .as_str()
                    .and_then(|u| homelab_browser::website(u, &l.scope))
                    .ok_or_else(lost)?;
                let reply = channel
                    .request("navigate", json!({"url":url.as_str()}))
                    .await?;
                let url = reply["url"]
                    .as_str()
                    .and_then(|u| homelab_browser::website(u, &l.scope))
                    .ok_or_else(lost)?;
                json!(output::Location { url: url.as_str() })
            }
            "act" if !c.human => {
                // Spend the observation before dispatch, including when the host loses its reply.
                let mut tx = pool.begin().await?;
                let Some(_) = l.command_authority(&mut tx).await? else {
                    tx.commit().await?;
                    return Ok(true);
                };
                receipt(&mut tx, l, c.id, method).await?;
                let frame: Option<Value> = sqlx::query_scalar(
                    "UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL
                     WHERE access_id=$1 AND epoch=$2 AND controller='mira'
                       AND frame->>'observationId'=$3
                       AND frame_at>clock_timestamp()-interval '10 seconds'
                     RETURNING OLD.frame",
                )
                .bind(l.access)
                .bind(c.epoch)
                .bind(input["observationId"].as_str().ok_or_else(lost)?)
                .fetch_optional(&mut *tx)
                .await?;
                let Some(frame) = frame else {
                    // The observation is spent or too old. Nothing is done, and the
                    // model observes again.
                    tx.commit().await?;
                    c.settle(pool, l, json!(output::InputOutcome::Stale), None, None)
                        .await?;
                    return Ok(true);
                };
                crate::browser::model::confirm_input(&frame, input)?;
                tx.commit().await?;
                let result = channel.apply(input.clone(), c.epoch).await?;
                if result != json!(output::InputOutcome::Unverified)
                    && result != json!(output::InputOutcome::Stale)
                {
                    return Err(lost());
                }
                result
            }
            "upload" if c.human => {
                let expires =
                    files.consume(l, c.epoch, &c.payload, "upload", c.shared)?;
                files::upload(pool, l, channel, &c.payload, expires).await?
            }
            "download" | "save_attachment" => {
                files.consume(l, c.epoch, &c.payload, "download", c.shared)?;
                let mut input = input.clone();
                if !c.human {
                    let mut tx = pool.begin().await?;
                    l.authority(&mut tx).await?;
                    files::approval(&mut tx, l, &c.payload).await?;
                    tx.commit().await?;
                    input["chatOrigin"] = c.payload["origin"].clone();
                }
                let device = c.payload["destination"] == "device";
                if device && (!c.human || !downloads.waiting(c.id, l, c.epoch)) {
                    return Err(lost());
                }
                bytes = files.download(channel, input).await?;
                if device {
                    delivery = Some(bytes);
                } else {
                    stored = Some(
                        reservations
                            .prepare(
                                &l.owner,
                                FileIdentity::Upload(c.id),
                                c.payload["name"].as_str().ok_or_else(lost)?.to_owned(),
                                &bytes,
                            )
                            .await?,
                    );
                }
                Value::Null
            }
            _ => return Err(lost()),
        };
        if c.settle(pool, l, result, preview, stored).await?
            && let Some(bytes) = delivery
        {
            downloads.deliver(c.id, l, c.epoch, bytes);
        }
        Ok(true)
    };
    let result = timeout_at(c.until, execute).await.map_err(|_| lost())?;
    reservations.finish(result).await
}
