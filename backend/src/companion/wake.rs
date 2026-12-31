//! A wakeup is a hint to read the durable queue. It carries no command or authority.
//! The receiver and executor may run in different processes behind session pooling.
use sqlx::{PgConnection, PgPool, postgres::PgListener};
use tokio::{
    sync::{Mutex, Notify, broadcast},
    time::{Duration, Instant, sleep_until, timeout, timeout_at},
};
use uuid::Uuid;

const CHANNEL: &str = "mira_computer";
static LISTENER: Mutex<Option<broadcast::WeakSender<String>>> = Mutex::const_new(None);
static FOREGROUND: Notify = Notify::const_new();

/// Hint to the executor that has just been serving computer tools. Do not
/// reserve another database connection or keep a listener alive while idle.
pub(crate) async fn expedite(
    db: &mut PgConnection,
    chat: Uuid,
) -> Result<(), crate::Error> {
    sqlx::query(
        "SELECT pg_notify($1,'foreground') WHERE EXISTS(
        SELECT FROM mira_computer_access g JOIN mira_runs r ON r.id=g.run_id
        WHERE r.conversation_id=$2 AND g.keep_open AND g.state='active'
        AND g.mode='control' AND g.scope='displays' AND g.expires_at>clock_timestamp())",
    )
    .bind(CHANNEL)
    .bind(chat)
    .execute(db)
    .await?;
    Ok(())
}

pub(crate) async fn foreground() {
    FOREGROUND.notified().await;
}

fn key(id: Uuid) -> String {
    crate::ops::sha256(id.as_bytes())
}

/// PostgreSQL only delivers this on commit. Do not disclose pairing or run IDs.
pub(super) async fn signal(db: &mut PgConnection, id: Uuid) -> Result<(), crate::Error> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(key(id))
        .execute(db)
        .await?;
    Ok(())
}

async fn subscribe(pool: &PgPool) -> Result<broadcast::Receiver<String>, sqlx::Error> {
    // At most one pooled connection for all waiting PCs and runs in this process.
    let mut shared = LISTENER.lock().await;
    if let Some(tx) = shared.as_ref().and_then(broadcast::WeakSender::upgrade) {
        return Ok(tx.subscribe());
    }
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(CHANNEL).await?;
    let (tx, rx) = broadcast::channel(128);
    *shared = Some(tx.downgrade());
    tokio::spawn(async move {
        loop {
            match timeout(Duration::from_secs(15), listener.try_recv()).await {
                Ok(Ok(Some(note))) => {
                    if note.payload() == "foreground" {
                        FOREGROUND.notify_one();
                    } else if note.payload().len() == 64 {
                        let _ = tx.send(note.payload().to_owned());
                    }
                }
                Err(_) if tx.receiver_count() > 0 => continue,
                _ => break,
            }
        }
    });
    Ok(rx)
}

pub(super) struct Wake(Option<broadcast::Receiver<String>>);

impl Wake {
    /// Subscribe before the first transaction so a fast reply cannot slip past it.
    pub(super) async fn listen(pool: &PgPool) -> Self {
        Self(
            timeout(Duration::from_millis(250), subscribe(pool))
                .await
                .ok()
                .and_then(Result::ok),
        )
    }
    /// Connection loss, overflow and missed signals always fall back to a fresh read.
    pub(super) async fn wait(&mut self, id: Uuid, deadline: Instant) {
        let Some(rx) = &mut self.0 else {
            sleep_until(deadline.min(Instant::now() + Duration::from_millis(150))).await;
            return;
        };
        let expected = key(id);
        loop {
            match timeout_at(deadline, rx.recv()).await {
                Ok(Ok(received)) if received != expected => continue,
                Ok(Err(broadcast::error::RecvError::Closed)) => self.0 = None,
                _ => {}
            }
            return;
        }
    }
}
