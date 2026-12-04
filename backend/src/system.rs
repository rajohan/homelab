use crate::Error;
use chrono::{NaiveDate, Utc};
use rmcp::model::Tool;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub(super) fn catalog() -> Vec<Tool> {
    [
        (
            "system_status",
            "Read the dashboard version and configured capabilities.",
        ),
        (
            "system_weather",
            "Read the current Spydeberg weather and four-day forecast.",
        ),
    ]
    .into_iter()
    .map(|(name, description)| {
        Tool::new(
            name,
            description,
            json!({"type":"object","additionalProperties":false})
                .as_object()
                .unwrap()
                .clone(),
        )
    })
    .collect()
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    weather_code: f64,
    is_day: u8,
}
#[derive(Deserialize)]
struct Daily {
    time: [NaiveDate; 4],
    weather_code: [f64; 4],
    temperature_2m_min: [f64; 4],
    temperature_2m_max: [f64; 4],
}
#[derive(Deserialize)]
struct Forecast {
    current: Current,
    daily: Daily,
}
struct Cached {
    until: Instant,
    result: Option<Value>,
}
async fn forecast() -> Result<Value, Error> {
    const ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";
    let response = crate::ops::http::client()?
        .get(ENDPOINT)
        .query(&[
            ("latitude", "59.62"),
            ("longitude", "11.08"),
            ("timezone", "Europe/Oslo"),
            ("current", "temperature_2m,weather_code,is_day"),
            (
                "daily",
                "weather_code,temperature_2m_min,temperature_2m_max",
            ),
            ("forecast_days", "4"),
        ])
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| crate::ops::http::failed())?;
    let Forecast { current, daily } = crate::ops::http::decode(response, 65536).await?;
    if current.is_day > 1 {
        return Err(crate::ops::http::failed());
    }
    let days:Vec<_>=daily.time.iter().enumerate().map(|(i,date)|json!({"date":date,"code":daily.weather_code[i],"low":daily.temperature_2m_min[i],"high":daily.temperature_2m_max[i]})).collect();
    Ok(
        json!({"location":"Spydeberg","temperature":current.temperature_2m,"code":current.weather_code,"daylight":current.is_day==1,"fetchedAt":Utc::now().timestamp_millis(),"days":days}),
    )
}
async fn weather() -> Result<Value, Error> {
    static CACHE: LazyLock<Mutex<Option<Cached>>> = LazyLock::new(|| Mutex::new(None));
    let mut entry = CACHE.lock().await;
    if let Some(cached) = entry.as_ref().filter(|e| e.until > Instant::now()) {
        return cached.result.clone().ok_or_else(crate::ops::http::failed);
    }
    let result = forecast().await;
    *entry = Some(Cached {
        until: Instant::now()
            + Duration::from_secs(if result.is_ok() { 900 } else { 30 }),
        result: result.as_ref().ok().cloned(),
    });
    result
}
pub(super) async fn call(op: &str, input: Value) -> Result<Value, Error> {
    if !input.as_object().is_some_and(|object| object.is_empty()) {
        return Err(Error::bad("This operation takes no arguments."));
    }
    match op {
        "system_status" => Ok(
            json!({"name":"Homelab","service":"dashboard","status":"ok","version":env!("CARGO_PKG_VERSION"),"phase":"operations","authenticationImplemented":true,"integrationsImplemented":true,"operationsConfigured":true,"auth":{"provider":"homelab"}}),
        ),
        "system_weather" => weather().await,
        _ => Err(Error::missing("Unknown system operation.")),
    }
}
