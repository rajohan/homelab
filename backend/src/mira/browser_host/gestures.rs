use super::{
    channel::Channel,
    files::Transfers,
    lease::Lease,
    lost,
    operator::{Control, Viewer},
};
use crate::{Error, browser::console};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tokio::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Gestures {
    last: Option<(Viewer, Instant)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cleared {
    cleared: Uuid,
}

impl Gestures {
    /// Arm file controls before the first RFB input and clear their references when this viewer leaves.
    pub async fn sync(
        &mut self,
        pool: &PgPool,
        l: &Lease,
        io: &mut Channel,
        control: &Control,
        view: &super::display::SessionView,
        files: &mut Transfers,
    ) -> Result<(), Error> {
        let current = view.operator();
        if let Some((previous, _)) = self.last
            && Some(previous) != current
        {
            let Some(result) = io.file_gesture(None).await? else {
                forget(pool, l, previous, files).await?;
                return Ok(());
            };
            publish(pool, l, previous, result, files, false).await?;
            self.last = None;
        }
        let Some(viewer) = current else {
            return Ok(());
        };
        if self
            .last
            .is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(300))
        {
            return Ok(());
        }
        let mut tx = pool.begin().await?;
        let row = l.authority(&mut tx).await?;
        let valid = row.try_get::<String, _>("controller")? == "human"
            && row.try_get::<Option<Uuid>, _>("epoch")? == Some(viewer.epoch);
        tx.commit().await?;
        if !valid || l.mode != "control" || view.operator() != Some(viewer) {
            return Ok(());
        }
        let started = Instant::now();
        let result = io.file_gesture(Some(viewer.epoch)).await?;
        self.last = Some((viewer, started));
        let Some(result) = result else {
            forget(pool, l, viewer, files).await?;
            return Ok(());
        };
        if view.operator() == Some(viewer) {
            publish(pool, l, viewer, result, files, true).await?;
            control.ack(viewer.id);
        }
        Ok(())
    }
}
async fn forget(
    pool: &PgPool,
    l: &Lease,
    viewer: Viewer,
    files: &mut Transfers,
) -> Result<(), Error> {
    if files.pending_gesture() {
        let mut tx = pool.begin().await?;
        l.authority(&mut tx).await?;
        sqlx::query("UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL WHERE access_id=$1 AND epoch=$2 AND controller='human' AND frame ? 'fileRequest'")
            .bind(l.access).bind(viewer.epoch).execute(&mut *tx).await?;
        tx.commit().await?;
        files.clear();
    }
    Ok(())
}
async fn publish(
    pool: &PgPool,
    l: &Lease,
    viewer: Viewer,
    result: Value,
    files: &mut Transfers,
    accepting: bool,
) -> Result<(), Error> {
    if result.is_null() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    l.authority(&mut tx).await?;
    if result.get("cleared").is_some() {
        let id = serde_json::from_value::<Cleared>(result)?.cleared;
        sqlx::query("UPDATE mira_browser_consoles SET frame=NULL,frame_at=NULL WHERE access_id=$1 AND epoch=$2 AND controller='human' AND state='idle' AND frame->'fileRequest'->>'id'=$3")
            .bind(l.access).bind(viewer.epoch).bind(id.to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        files.clear_gesture(id);
    } else {
        if !accepting {
            return Err(lost());
        }
        let frame = console::file_gesture(result, &l.scope, viewer.recipient)?;
        let n=sqlx::query("UPDATE mira_browser_consoles SET frame=$3,frame_at=clock_timestamp() WHERE access_id=$1 AND epoch=$2 AND controller='human' AND state='idle'")
            .bind(l.access).bind(viewer.epoch).bind(&frame).execute(&mut *tx).await?;
        tx.commit().await?;
        if n.rows_affected() == 1 {
            files.observed(viewer.epoch, true, frame, Instant::now());
        }
    }
    Ok(())
}
