use super::{
    config::{Deployment, Recipe},
    *,
};
use std::time::Duration;

pub(super) trait Transport {
    async fn publication(&self, prerelease: Option<&str>) -> Result<Value, Error>;
    async fn call(
        &self,
        cfg: &Deployment,
        target: &Recipe,
        op: &str,
        input: Value,
    ) -> Result<Value, Error>;
}
pub(super) struct Host;
impl Transport for Host {
    async fn publication(&self, prerelease: Option<&str>) -> Result<Value, Error> {
        published::deployment(prerelease).await
    }
    async fn call(
        &self,
        cfg: &Deployment,
        target: &Recipe,
        op: &str,
        mut input: Value,
    ) -> Result<Value, Error> {
        input["targetHash"] = evidence::digest(&json!(target)).into();
        let timeout = if op == "release-submit" { 60 } else { 30 };
        host::call(
            cfg.connection(target)?,
            op,
            &input,
            Duration::from_secs(timeout),
        )
        .await
    }
}

pub(super) async fn observe(
    transport: &impl Transport,
    cfg: &Deployment,
    target: &Recipe,
    release: &Value,
    allow_current: bool,
    drained: bool,
) -> Result<Value, Error> {
    let actual = transport
        .call(
            cfg,
            target,
            "release-inspect",
            json!({"release":release,"allowCurrent":allow_current,"drained":drained}),
        )
        .await?;
    if !evidence::observation(&actual)
        || actual["targetHash"] != evidence::digest(&json!(target))
    {
        return Err(Error::conflict(
            "The deployment evidence could not be verified.",
        ));
    }
    Ok(actual)
}
