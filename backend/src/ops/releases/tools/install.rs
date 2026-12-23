//! Apply one confirmed package through the normal installers. An uncertain
//! result always stops the sequence, including after a lost worker lease.
use super::*;
use crate::ops::host;
use crate::ops::updates::{checker, configuration, worker};

const REVIEW: &str = "The pre-release tools could not be verified. Check the last reported target before continuing manually.";

async fn linux(target: &Target, archives: &Archives) -> Result<Value, Error> {
    let mut report = configuration::observe(target).await?;
    let installed = report.tool_version.take().ok_or_else(changed)?;
    if installed == archives.version {
        // A retry started by the previous timer can still be finishing its write.
        // Only repeat the read for the confirmed tool. Never repeat an install.
        let mut delays = [250, 500, 1000, 2000].into_iter();
        loop {
            if configuration::catalog_match(&target.source, &report) != Some(true)
                || report
                    .changed
                    .iter()
                    .any(|path| path.starts_with("/etc/nginx/"))
            {
                return Err(changed());
            }
            match report.apply_pending {
                Some(false) => break,
                Some(true) => {
                    let ms = delays.next().ok_or_else(changed)?;
                    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                    report = configuration::observe(target).await?;
                    if report.tool_version.as_ref() != Some(&installed) {
                        return Err(changed());
                    }
                }
                None => return Err(changed()),
            }
        }
    } else if report.apply_pending != Some(false) || !archives.newer_than(&installed) {
        return Err(changed());
    }
    Ok(
        json!({"id":"application:homelab-host","name":target.label,"installed":installed,"available":archives.version}),
    )
}

async fn program(target: &Target, archives: &Archives) -> Result<Value, Error> {
    let entry = checker::live_ha_item(target).await?;
    let installed = entry["installed"].as_str().ok_or_else(changed)?;
    if entry["candidateVerified"] != true
        || !evidence::hash(&entry["availableChecksum"], 64)
        || !matches!(entry["status"].as_str(), Some("available" | "current"))
        || (entry["status"] == "current") != (entry["installed"] == entry["available"])
        || (installed != archives.version && !archives.newer_than(installed))
    {
        return Err(changed());
    }
    Ok(entry)
}

async fn observe(target: &Target, archives: &Archives) -> Result<Value, Error> {
    if matches!(target.driver, Driver::Native { .. }) {
        return linux(target, archives).await;
    }
    let current = program(target, archives).await?;
    if current["available"] != archives.version {
        return Err(changed());
    }
    Ok(current)
}

async fn preflight(
    pool: &PgPool,
    job: &Job,
    targets: &Targets<'_>,
    archives: &Archives,
) -> Result<(), Error> {
    for t in &targets.hosts {
        job.progress(pool, &format!("Checking {} before installation.", t.source))
            .await?;
        linux(t, archives).await?;
    }
    // Read the guest before replacing the hypervisor tool, while its
    // current archive still identifies the programs already on the guest.
    if !targets.programs.is_empty() {
        job.progress(pool, "Checking the installed Home Assistant programs.")
            .await?;
        for t in &targets.programs {
            program(t, archives).await?;
        }
    }
    Ok(())
}

async fn apply(
    pool: &PgPool,
    job: &Job,
    targets: &Targets<'_>,
    target: &Target,
    archives: &Archives,
    step: &str,
) -> Result<Completion, Error> {
    let item = observe(target, archives).await?;
    if item["installed"] == archives.version {
        job.progress(
            pool,
            &format!("{step} already matches {}.", archives.version),
        )
        .await?;
        return Ok(Completion::Succeeded);
    }
    let id = item["id"].as_str().ok_or_else(changed)?;
    let (op, mut request) = worker::install_request(target, id, &item, false).await?;
    request["preview"] = json!(archives);
    let message = format!("{step} · Installing {}.", archives.version);
    // Recheck ownership and cancellation immediately before the one host request.
    job.progress(pool, &message).await?;
    let receipt = job
        .wait_for_host(
            pool,
            &message,
            host::call(target, op, &request, worker::INSTALL_TIMEOUT),
        )
        .await?;
    if let Some(reason) = receipt.get("refused") {
        let message = reason
            .as_str()
            .and_then(|code| homelab_versions::update_failure(op, code))
            .unwrap_or(REVIEW);
        job.progress(pool, &format!("{step} · {message}")).await?;
        return Ok(Completion::Refused(message));
    }
    let verified = observe(target, archives).await?;
    if verified["installed"] != archives.version
        || verified["availableChecksum"] != item["availableChecksum"]
    {
        return Err(changed());
    }
    worker::record(
        job,
        pool,
        target,
        &item,
        receipt,
        target.sole_endpoint_for_source(targets.all),
    )
    .await?;
    job.progress(pool, &format!("{step} · Verified {}.", archives.version))
        .await?;
    Ok(Completion::Succeeded)
}

pub(super) async fn run(
    pool: &PgPool,
    job: &Job,
    targets: &Targets<'_>,
    archives: &Archives,
) -> Result<Completion, Error> {
    if preflight(pool, job, targets, archives).await.is_err() {
        return Ok(Completion::Refused(
            "Pre-release tool checks failed before installation. No tools were changed.",
        ));
    }
    let total = targets.hosts.len() + targets.programs.len();
    for (index, target) in targets.hosts.iter().chain(&targets.programs).enumerate() {
        let step = format!("{}/{} · {}", index + 1, total, target.label);
        job.progress(pool, &format!("{step} · Checking version."))
            .await?;
        match apply(pool, job, targets, target, archives, &step).await {
            Ok(Completion::Succeeded) => (),
            Ok(other) => return Ok(other),
            Err(_) => {
                let remaining = total - index - 1;
                job.progress(
                    pool,
                    &format!(
                        "{step} · Result unverified. Tools left unstarted: {remaining}."
                    ),
                )
                .await?;
                return Ok(Completion::Refused(REVIEW));
            }
        }
    }
    Ok(Completion::Succeeded)
}
