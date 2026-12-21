use crate::Error;
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::{PgPool, Row};
use std::{
    env,
    fmt::Write,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

#[derive(Default)]
struct StateData {
    heartbeat: Option<Instant>,
    draining: bool,
    paused: bool,
    recent_failure: bool,
    schedules: Vec<(String, bool, bool)>,
    active: usize,
    completed: [u64; 5],
}
const OUTCOMES: [&str; 5] = [
    "succeeded",
    "failed",
    "interrupted",
    "timed_out",
    "manual_review",
];
type Shared = Arc<Mutex<StateData>>;

pub(super) struct Health {
    state: Shared,
    server: Option<JoinHandle<()>>,
}
impl Drop for Health {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            server.abort();
        }
    }
}
impl Health {
    pub async fn start(once: bool) -> Result<Self, Error> {
        let host = env::var("HOMELAB_DASHBOARD_WORKER_HOST").ok();
        let port = env::var("HOMELAB_DASHBOARD_WORKER_PORT").ok();
        let state = Shared::default();
        let serve = !once
            && (env::var_os("HOMELAB_DASHBOARD_DATABASE_URL").is_some()
                || host.is_some()
                || port.is_some());
        if !serve {
            return Ok(Self {
                state,
                server: None,
            });
        }
        let host = host
            .as_deref()
            .unwrap_or("127.0.0.1")
            .parse::<IpAddr>()
            .map_err(|_| Error::bad("Invalid worker health bind address."))?;
        let port = port.as_deref().unwrap_or("3112");
        let port = port
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0 && p.to_string() == port)
            .ok_or_else(|| Error::bad("Invalid worker health port."))?;
        let socket = tokio::net::TcpListener::bind(SocketAddr::new(host, port))
            .await
            .map_err(|_| {
                Error::precondition("Could not bind the worker health listener.")
            })?;
        let app = Router::new()
            .fallback(handler)
            .layer(axum::middleware::from_fn(crate::logging::request))
            .with_state(state.clone());
        let server = tokio::spawn(async move {
            if axum::serve(socket, app).await.is_err() {
                tracing::error!("Worker health listener stopped");
            }
        });
        Ok(Self {
            state,
            server: Some(server),
        })
    }
    pub async fn refresh(
        &self,
        pool: &PgPool,
        keys: &[String],
        grouped: &serde_json::Value,
    ) -> Result<(), Error> {
        if self.server.is_none() {
            return Ok(());
        }
        let rows=sqlx::query(concat!("WITH ", inspection_groups!(), ", control AS (
                SELECT EXISTS(SELECT 1 FROM worker_control WHERE id=1 AND paused) AS paused,
                       EXISTS(SELECT 1 FROM job_runs WHERE state IN ('failed','timed_out')
                              AND finished_at > now()-interval '15 minutes') AS recent_failure)
            SELECT paused,recent_failure,s.action,s.enabled,s.enabled AND NOT paused AND s.next_run_at<now()-interval '60 seconds' AND NOT EXISTS(
                SELECT 1 FROM job_runs j WHERE j.action=s.action AND j.state IN('queued','running')) AS overdue
            FROM control LEFT JOIN job_schedules s ON s.action=ANY($2)
                AND NOT EXISTS (SELECT FROM inspection_groups g WHERE g.action=s.action)
                ORDER BY s.action")).bind(grouped).bind(keys).fetch_all(pool).await?;
        let paused = rows[0].try_get("paused")?;
        let recent_failure = rows[0].try_get("recent_failure")?;
        let mut schedules = Vec::new();
        for row in rows {
            if let Some(action) = row.try_get::<Option<String>, _>("action")? {
                schedules.push((
                    action,
                    row.try_get("enabled")?,
                    row.try_get("overdue")?,
                ));
            }
        }
        let mut current = self.state.lock().unwrap();
        current.paused = paused;
        current.recent_failure = recent_failure;
        current.schedules = schedules;
        current.heartbeat = Some(Instant::now());
        Ok(())
    }
    pub fn start_job(&self) -> Job {
        self.state.lock().unwrap().active += 1;
        Job(self.state.clone())
    }
    pub fn drain(&self) {
        self.state.lock().unwrap().draining = true;
    }
}
pub(super) struct Job(Shared);
impl Job {
    pub fn complete(&self, outcome: &str) {
        if let Some(i) = OUTCOMES.iter().position(|s| *s == outcome) {
            self.0.lock().unwrap().completed[i] += 1;
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.0.lock().unwrap().active -= 1;
    }
}
async fn handler(State(shared): State<Shared>, req: Request) -> Response {
    if req.method() != Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let state = shared.lock().unwrap();
    let ready = !state.draining
        && state
            .heartbeat
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
    let path = req.uri().path();
    if path == "/health/live" || path == "/health/ready" {
        let ok = path == "/health/live" || ready;
        return (if ok{StatusCode::OK}else{StatusCode::SERVICE_UNAVAILABLE},[(header::CACHE_CONTROL,"no-store")],Json(json!({"service":"dashboard-worker","status":if ok{"ok"}else{"unavailable"},"paused":state.paused}))).into_response();
    }
    if path != "/metrics" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut body = String::new();
    macro_rules! metric {
        ($name:literal,$kind:literal,$help:literal) => {
            body.push_str(concat!(
                "# HELP ",
                $name,
                " ",
                $help,
                "\n# TYPE ",
                $name,
                " ",
                $kind,
                "\n"
            ));
        };
    }
    metric!(
        "homelab_worker_ready",
        "gauge",
        "Whether queue coordination is healthy, including an intentional pause."
    );
    writeln!(body, "homelab_worker_ready {}", u8::from(ready)).unwrap();
    metric!(
        "homelab_worker_paused",
        "gauge",
        "Whether new claims and scheduled submissions are intentionally paused."
    );
    writeln!(body, "homelab_worker_paused {}", u8::from(state.paused)).unwrap();
    metric!(
        "homelab_schedule_enabled",
        "gauge",
        "Whether the registered schedule is enabled."
    );
    for (action, enabled, _) in &state.schedules {
        writeln!(
            body,
            "homelab_schedule_enabled{{action=\"{action}\"}} {}",
            u8::from(*enabled)
        )
        .unwrap();
    }
    metric!(
        "homelab_schedule_overdue",
        "gauge",
        "Whether an enabled, idle schedule is overdue while workers are unpaused."
    );
    for (action, _, overdue) in &state.schedules {
        writeln!(
            body,
            "homelab_schedule_overdue{{action=\"{action}\"}} {}",
            u8::from(*overdue)
        )
        .unwrap();
    }
    metric!(
        "homelab_worker_active_jobs",
        "gauge",
        "Currently executing handlers in this process."
    );
    writeln!(body, "homelab_worker_active_jobs {}", state.active).unwrap();
    metric!(
        "homelab_worker_recent_job_failure",
        "gauge",
        "Whether a job ended as failed or timed out in the last 15 minutes, after retries."
    );
    writeln!(
        body,
        "homelab_worker_recent_job_failure {}",
        u8::from(state.recent_failure)
    )
    .unwrap();
    metric!(
        "homelab_worker_jobs_total",
        "counter",
        "Handler outcomes since this process started, not queue totals."
    );
    for (name, count) in OUTCOMES.iter().zip(state.completed) {
        writeln!(
            body,
            "homelab_worker_jobs_total{{outcome=\"{name}\"}} {count}"
        )
        .unwrap();
    }
    (
        [
            (header::CONTENT_TYPE, "text/plain; version=0.0.4"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}
