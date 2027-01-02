//! Exclusive ownership of the two services in the private browser host.
use crate::Error;
use sqlx::{PgConnection, PgPool};
use tokio::time::{self, Duration, Instant};

// Shorter than the server's idle limit even with a full graceful shutdown.
// Keep the session out of the pool so neither the lock nor the timeout can leak.
const CHECK_DEADLINE: Duration = Duration::from_secs(15);

pub(super) struct HostLock {
    session: PgConnection,
    checked: Instant,
}

fn unconfirmed() -> Error {
    Error::precondition("The private host could not confirm database ownership.")
}

impl HostLock {
    pub(super) async fn acquire(
        pool: &PgPool,
        name: &str,
        conflict: &str,
    ) -> Result<Self, Error> {
        let mut session = pool.acquire().await?.detach();
        let checked = Instant::now();
        time::timeout(CHECK_DEADLINE, async {
            sqlx::query("SET idle_session_timeout = '90s'")
                .execute(&mut session)
                .await?;
            let exclusive: bool = sqlx::query_scalar(
                "SELECT pg_try_advisory_lock(hashtextextended($1, 0))",
            )
            .bind(name)
            .fetch_one(&mut session)
            .await?;
            if !exclusive {
                return Err(Error::conflict(conflict));
            }
            Ok(Self { session, checked })
        })
        .await
        .map_err(|_| unconfirmed())?
    }

    /// Check the same session independently of long jobs, cleanup and single-run waits.
    pub(super) async fn monitor(&mut self, interval: Duration) -> Result<(), Error> {
        loop {
            time::sleep_until(self.checked + interval).await;
            let deadline = self.checked + CHECK_DEADLINE;
            let sent = Instant::now();
            if sent >= deadline {
                return Err(unconfirmed());
            }
            time::timeout_at(
                deadline,
                sqlx::query("SELECT 1").execute(&mut self.session),
            )
            .await
            .map_err(|_| unconfirmed())??;
            self.checked = sent;
        }
    }
}
