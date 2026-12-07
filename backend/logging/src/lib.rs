//! Process logging shared by the Homelab services.
//!
//! Events carry fixed messages and identifiers only. Never record secrets, tokens,
//! terminal or message content, request paths or personal data.

#[cfg(feature = "http")]
use axum::{extract::Request, middleware::Next, response::Response};
use serde_json::{Map, Value};
use std::{
    fmt,
    io::{IsTerminal, stderr},
};
#[cfg(feature = "http")]
use tracing::Instrument;
use tracing::{Event, Level, Subscriber, field};
use tracing_subscriber::{
    filter::Targets,
    fmt::{
        FmtContext, FormatEvent, FormatFields, FormattedFields,
        format::{JsonFields, Writer},
    },
    layer::SubscriberExt,
    registry::LookupSpan,
    util::SubscriberInitExt,
};

/// Start logging to standard error: one JSON object per line, or readable lines on a
/// terminal. Call once, before the service starts, with `env!("CARGO_CRATE_NAME")` as
/// `own`. Only the calling crate's events and this crate's request span and failure event
/// are written, because a dependency may put a URL or statement into its own.
pub fn init(service: &'static str, own: &'static str) {
    let own = Targets::new()
        .with_target(own, Level::INFO)
        .with_target(env!("CARGO_CRATE_NAME"), Level::INFO);
    let registry = tracing_subscriber::registry().with(own);
    if stderr().is_terminal() {
        registry
            .with(tracing_subscriber::fmt::layer().with_writer(stderr))
            .init();
    } else {
        registry
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(stderr)
                    .fmt_fields(JsonFields::new())
                    .event_format(Json(service)),
            )
            .init();
    }
}

/// Give each HTTP request an identifier. Every event logged while the request is handled
/// carries it, and the response returns it in `x-request-id`.
#[cfg(feature = "http")]
pub async fn request(request: Request, next: Next) -> Response {
    let id = uuid::Uuid::now_v7();
    let method = request.method().clone();
    let span = tracing::info_span!("request", request_id = %id);
    let mut response = next.run(request).instrument(span.clone()).await;
    if response.status().is_server_error() {
        let _entered = span.enter();
        tracing::warn!(
            method = %method,
            status = response.status().as_u16(),
            "Request failed"
        );
    }
    if let Ok(value) = id.to_string().parse() {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

/// One line per event: time, level, service, the fields of the enclosing spans (request,
/// job or Mira run identifier) and the event's own fields.
struct Json(&'static str);

impl<S, N> FormatEvent<S, N> for Json
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut line = Map::new();
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        line.insert("timestamp".into(), now.into());
        let level = event.metadata().level().as_str().to_ascii_lowercase();
        line.insert("level".into(), level.into());
        line.insert("service".into(), self.0.into());
        for span in context
            .event_scope()
            .into_iter()
            .flat_map(|s| s.from_root())
        {
            let extensions = span.extensions();
            if let Some(fields) = extensions.get::<FormattedFields<N>>()
                && let Ok(Value::Object(fields)) = serde_json::from_str(fields)
            {
                line.extend(fields);
            }
        }
        event.record(&mut Fields(&mut line));
        writeln!(writer, "{}", Value::Object(line))
    }
}

struct Fields<'a>(&'a mut Map<String, Value>);

impl field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &field::Field, value: &dyn fmt::Debug) {
        self.0
            .insert(field.name().into(), format!("{value:?}").into());
    }
    fn record_str(&mut self, field: &field::Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_i64(&mut self, field: &field::Field, value: i64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_u64(&mut self, field: &field::Field, value: u64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_bool(&mut self, field: &field::Field, value: bool) {
        self.0.insert(field.name().into(), value.into());
    }
}
