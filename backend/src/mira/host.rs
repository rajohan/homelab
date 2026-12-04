//! The trusted host runs the browser and, when configured, Main code execution with its workspace broker.
use super::{automations::controls::main_binding, browser_host, code_host, health};
use crate::{Error, worker};
use sqlx::PgPool;
use std::time::{Duration, Instant};
use tokio::sync::watch;

pub(super) type Pulse = watch::Sender<Option<Instant>>;
async fn stopping(mut signal: watch::Receiver<bool>) {
    let _ = signal.wait_for(|stopped| *stopped).await;
}
pub(crate) async fn serve(pool: &PgPool) -> Result<(), Error> {
    let with_code = main_binding::configured()?.is_some();
    let listener = health::bind("HOMELAB_MIRA_BROWSER_HEALTH_PORT", 3441).await?;
    let (stop, signal) = watch::channel(false);
    let (browser_pulse, browser_ready) = watch::channel(None);
    let (code_pulse, code_ready) = watch::channel(None);
    let freshness = Duration::from_secs(15);
    let mut checks = vec![(browser_ready, freshness)];
    if with_code {
        checks.push((code_ready, freshness));
    }
    let browser =
        browser_host::serve(pool, false, stopping(signal.clone()), Some(&browser_pulse));
    let code = async {
        if with_code {
            code_host::serve(pool, false, stopping(signal.clone()), Some(&code_pulse))
                .await
        } else {
            stopping(signal.clone()).await;
            Ok(())
        }
    };
    tokio::pin!(browser, code);
    let (result, browser_done, code_done) = tokio::select! {
        r=&mut browser=>(r,true,false),
        r=&mut code=>(r,false,true),
        r=health::serve(listener,checks)=>(r,false,false),
        _=worker::shutdown()=>(Ok(()),false,false),
    };
    stop.send_replace(true);
    // Let both owners finish cleanup within the container's shutdown allowance.
    tokio::time::timeout(Duration::from_secs(30), async {
        let (b, c) = tokio::join!(
            async { if !browser_done { browser.await } else { Ok(()) } },
            async { if !code_done { code.await } else { Ok(()) } }
        );
        result.and(b).and(c)
    })
    .await
    .map_err(|_| Error::precondition("The private host did not finish shutting down."))?
}
