//! Attach target names from the current plan to a review. The actual
//! admission path verifies the same revision again after the decision.
use super::{Control, Error, PLANS, PgPool, RunPrincipal, Value, json};
use crate::mira::dashboard;

fn changed() -> Error {
    Error::conflict("The target or revision changed. Read the latest plan first.")
}

pub(super) async fn describe(
    pool: &PgPool,
    run: &RunPrincipal,
    control: &Control,
    evidence: &mut Value,
) -> Result<(), Error> {
    let args = &evidence["arguments"]["arguments"];
    match control.name {
        "ops_releases_deployment_request" => {
            let current = dashboard::call(pool, run, PLANS, json!({})).await?;
            evidence["target"] = release(&current, args)?;
        }
        "ops_maintenance_request" => {
            let current =
                dashboard::call(pool, run, "ops_maintenance_plans", json!({})).await?;
            let item = current
                .as_array()
                .and_then(|items| {
                    items.iter().find(|item| {
                        item["target"] == args["target"]
                            && item["revision"] == args["revision"]
                            && item["allowed"] == true
                    })
                })
                .ok_or_else(changed)?;
            if item["kind"] == "service" {
                return Err(Error::bad(
                    "Use mira_service_restart_propose to restart one service.",
                ));
            }
            evidence["target"] =
                json!({"host":item["host"]["label"],"label":item["label"]});
            evidence["impact"] = item["impact"].clone();
        }
        _ => super::team::describe(pool, run, control.name, evidence).await?,
    }
    Ok(())
}

fn release(current: &Value, args: &Value) -> Result<Value, Error> {
    let plan = current["targets"]
        .as_array()
        .and_then(|items| {
            items.iter().find(|plan| {
                plan["id"] == args["target"]
                    && plan["revision"].is_string()
                    && plan["revision"] == args["revision"]
            })
        })
        .ok_or_else(changed)?;
    let version = plan["version"].as_str().ok_or_else(changed)?;
    if args["prerelease"].as_str() != version.contains('-').then_some(version)
        || args["includeTools"].as_bool().unwrap_or(false) == plan["tools"].is_null()
    {
        return Err(changed());
    }
    Ok(json!({"name":plan["label"],"version":version,"tools":plan["tools"]}))
}
