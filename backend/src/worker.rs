use crate::mira::{reminders, steering};
use sqlx::PgPool;
use std::{error::Error, time::Duration};
use tokio::time::MissedTickBehavior;

async fn tick(pool: &PgPool) -> Result<(), Box<dyn Error>> {
    let draining:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL) OR EXISTS(SELECT 1 FROM operation_snapshots WHERE key='maintenance.proxmox.active')")
        .fetch_one(pool).await?;
    if draining {
        return Ok(());
    }
    let (notifications, wakes, queued, deliveries) = tokio::join!(
        reminders::notify(pool),
        reminders::wake(pool),
        steering::schedule(pool),
        crate::events::deliver(pool)
    );
    let mut failed = false;
    for (kind, result) in [
        ("calendar notifications", notifications),
        ("calendar wakes", wakes),
        ("queued messages", queued),
    ] {
        match result {
            Ok(count) if count > 0 => {
                tracing::info!(operation = kind, count, "Worker operation finished")
            }
            Ok(_) => (),
            Err(err) => {
                tracing::error!(operation = kind, error = %err.1, "Worker operation failed");
                failed = true;
            }
        }
    }
    deliveries.map_err(|err| err.1)?;
    if failed {
        Err("A worker operation failed.".into())
    } else {
        Ok(())
    }
}

pub(crate) async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("Install SIGTERM handler");
        tokio::select! { _=term.recv()=>(), _=tokio::signal::ctrl_c()=>() }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

pub(crate) async fn run(pool: &PgPool, once: bool) -> Result<(), Box<dyn Error>> {
    let (stop, mut stopped) = tokio::sync::watch::channel(false);
    let jobs = crate::ops::runtime::run(pool.clone(), stop.subscribe(), once);
    tokio::pin!(jobs);
    if once {
        let (jobs, calendar) = tokio::join!(jobs, tick(pool));
        jobs.map_err(|e| e.1)?;
        return calendar;
    }
    let calendar = async {
        let mut timer = tokio::time::interval(Duration::from_secs(5));
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _=stopped.changed()=>return,
                _=timer.tick()=>{if let Err(e)=tick(pool).await{tracing::warn!(error = %e, "Reminder worker failed");}}
            }
        }
    };
    tokio::pin!(calendar);
    let early = tokio::select! {
        result=&mut jobs=>Some(result),
        _=shutdown()=>None,
        _=&mut calendar=>return Err("Reminder loop exited unexpectedly.".into()),
    };
    stop.send_replace(true);
    let result = match early {
        Some(result) => {
            calendar.await;
            result
        }
        None => {
            let (result, ()) = tokio::join!(jobs, calendar);
            result
        }
    };
    result.map_err(|e| e.1.into())
}
