use super::*;
use tokio::time::{Instant, sleep};
impl Baseline {
    async fn changed(&self) -> Result<bool> {
        let current = properties(BUS, &["InvocationID"]).await?;
        Ok(invocation(&current["InvocationID"])
            && current["InvocationID"] != self.invocation
            && id().await? != self.bus)
    }
    async fn reconnect(&self) -> Result<()> {
        let rows = connections().await?;
        if !rows.iter().any(|r| r.name == "org.freedesktop.systemd1") {
            system::reconnect_manager()?;
        }
        let login = properties(LOGIN, &["InvocationID", "MainPID"]).await?;
        if !rows.iter().any(|r| r.name == "org.freedesktop.login1")
            && login["InvocationID"] == self.login
        {
            let (code, _) = command::capture_with_timeout(
                SYSTEMCTL,
                ["try-restart", "--", LOGIN],
                false,
                Duration::from_secs(25),
            )
            .await?;
            require(code.success(), "login")?;
        }
        let rows = connections().await?;
        let login_pid = properties(LOGIN, &["MainPID"]).await?["MainPID"].parse()?;
        let bound = clients::bind(self.profile, &rows, false).await?;
        let (_, connected) = bound.endpoints(
            &rows,
            &self.users.keys().cloned().collect(),
            login_pid,
            false,
        )?;
        for (unit, pid) in &self.users {
            if connected.get(unit) != Some(pid)
                && properties(unit, &["MainPID"]).await?["MainPID"] == pid.to_string()
            {
                system::reconnect_user(unit, *pid).await?;
            }
        }
        Ok(())
    }
    async fn recover_clients(&self) -> Result<()> {
        let mut attempted = Names::new();
        let deadline = Instant::now() + Duration::from_secs(65);
        sleep(Duration::from_secs(3)).await;
        while Instant::now() < deadline {
            let missing: Result<Names> = async {
                let bound =
                    clients::bind(self.profile, &connections().await?, false).await?;
                let missing: Names =
                    self.clients.difference(&bound.ready).cloned().collect();
                if missing.is_empty() {
                    let held = bound.inhibitors(self.profile).await?;
                    return Ok(self.inhibitors.difference(&held).cloned().collect());
                }
                Ok(missing)
            }
            .await;
            if let Ok(missing) = missing {
                if missing.is_empty() {
                    return Ok(());
                }
                for &(unit, _) in self.profile.clients() {
                    if !missing.contains(unit) || attempted.contains(unit) {
                        continue;
                    }
                    let state = properties(unit, &["ActiveState"]).await?;
                    if matches!(
                        state["ActiveState"].as_str(),
                        "activating" | "deactivating" | "reloading"
                    ) {
                        continue;
                    }
                    attempted.insert(unit.to_owned());
                    run(SYSTEMCTL, &["--no-block", "restart", "--", unit]).await?;
                    break;
                }
            }
            sleep(Duration::from_secs(1)).await;
        }
        Err("clients".into())
    }
}
pub(in crate::maintenance) async fn dispatch(
    s: &Baseline,
    intent: &super::super::Intent,
) -> Result<()> {
    require(
        id().await? == s.bus
            && properties(BUS, &["InvocationID"]).await?["InvocationID"] == s.invocation,
        "identity",
    )?;
    intent.check_deadline()?;
    let _ = command::capture_with_timeout(
        SYSTEMCTL,
        ["try-restart", "--", BUS],
        false,
        Duration::from_secs(30),
    )
    .await;
    if s.profile == Profile::Sentinel {
        run(
            SYSTEMCTL,
            &["--no-block", "start", "--", "NetworkManager.service"],
        )
        .await?;
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while !s.changed().await.unwrap_or(false) {
        require(Instant::now() < deadline, "unverified")?;
        sleep(Duration::from_millis(500)).await;
    }
    s.reconnect().await?;
    for aux in &s.auxiliaries {
        run(SYSTEMCTL, &["--no-block", "start", "--", aux]).await?;
    }
    if s.profile != Profile::Debian {
        s.recover_clients().await?;
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    while restored(s, false).await.is_err() {
        require(Instant::now() < deadline, "unverified")?;
        sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}
pub(in crate::maintenance) async fn restored(
    s: &Baseline,
    confirmed: bool,
) -> Result<()> {
    require(s.changed().await?, "unverified")?;
    let rows = connections().await?;
    let login_pid = properties(LOGIN, &["MainPID"]).await?["MainPID"].parse()?;
    let clients = clients::bind(s.profile, &rows, false).await?;
    let (names, users) =
        clients.endpoints(&rows, &s.users.keys().cloned().collect(), login_pid, false)?;
    require(NAMES.iter().all(|n| names.contains(*n)), "login")?;
    for (unit, pid) in &s.users {
        if users.get(unit) == Some(pid) {
            continue;
        }
        require(confirmed, "clients")?;
        let current = properties(unit, &["MainPID", "ActiveState"]).await?;
        if current["ActiveState"] == "inactive" && current["MainPID"] == "0" {
            continue;
        }
        require(
            current["ActiveState"] == "active"
                && users.get(unit).is_some_and(|new| {
                    current["MainPID"] == new.to_string()
                        && system::executable(*new, "/usr/lib/systemd/systemd")
                }),
            "clients",
        )?;
    }
    login("ListSessions", false).await?;
    require(
        s.clients.is_subset(&clients.ready)
            && s.inhibitors
                .is_subset(&clients.inhibitors(s.profile).await?),
        "clients",
    )?;
    for u in &s.auxiliaries {
        require(
            properties(u, &["ActiveState"]).await?["ActiveState"] == "active",
            "clients",
        )?;
    }
    require(s.profile.health().await?.covers(&s.health), "unverified")
}
