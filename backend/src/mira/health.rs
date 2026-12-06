use crate::Error;
use axum::{Router, extract::State, http::StatusCode, routing::get};
use std::time::{Duration, Instant};
use tokio::{net::TcpListener, sync::watch};

pub(super) async fn bind(variable: &str, default: u16) -> Result<TcpListener, Error> {
    let value = std::env::var(variable).unwrap_or_else(|_| default.to_string());
    let port = value
        .parse::<u16>()
        .ok()
        .filter(|v| *v > 0)
        .ok_or_else(|| Error::bad("Invalid Mira health port."))?;
    TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|_| Error::precondition("Mira's local health listener could not start."))
}
pub(super) async fn serve(
    listener: TcpListener,
    checks: Vec<(watch::Receiver<Option<Instant>>, Duration)>,
) -> Result<(), Error> {
    async fn readiness(
        State(checks): State<Vec<(watch::Receiver<Option<Instant>>, Duration)>>,
    ) -> (StatusCode, &'static str) {
        if checks.iter().all(|(clock, age)| {
            clock.has_changed().is_ok()
                && clock.borrow().is_some_and(|last| last.elapsed() < *age)
        }) {
            (StatusCode::OK, "ready")
        } else {
            (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
        }
    }
    let app = Router::new()
        .route("/health/live", get(|| async { "ok" }))
        .route("/health/ready", get(readiness))
        .fallback(|| async { (StatusCode::SERVICE_UNAVAILABLE, "unavailable") })
        .layer(axum::middleware::from_fn(crate::logging::request))
        .with_state(checks);
    axum::serve(listener, app)
        .await
        .map_err(|_| Error::precondition("Mira's local health service stopped."))
}
