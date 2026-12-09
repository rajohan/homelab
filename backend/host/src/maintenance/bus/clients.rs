use super::*;
pub(super) struct Clients {
    pub ready: Names,
    pids: BTreeMap<u32, String>,
    profile: Profile,
}
pub(super) async fn bind(
    profile: Profile,
    rows: &[Connection],
    strict: bool,
) -> Result<Clients> {
    let mut pids = BTreeMap::new();
    let mut ready = Names::new();
    for &(unit, name) in profile.clients() {
        let mut seen = rows
            .iter()
            .filter(|r| r.unit.as_deref() == Some(unit))
            .peekable();
        if seen.peek().is_none() {
            continue;
        }
        let pid: u32 = properties(unit, &["MainPID"]).await?["MainPID"].parse()?;
        let mut anonymous = false;
        let mut owns = name.is_empty();
        for row in seen {
            if row.pid != Some(pid) || (!row.name.starts_with(':') && row.name != name) {
                require(!strict, "clients")?;
                continue;
            }
            if row.name.starts_with(':') {
                anonymous = true
            } else {
                owns = true
            }
        }
        if anonymous && owns && pid > 1 {
            require(pids.insert(pid, unit.into()).is_none(), "clients")?;
            ready.insert(unit.to_owned());
        } else {
            require(!strict, "clients")?;
        }
    }
    require(
        !strict || profile.required().iter().all(|s| ready.contains(*s)),
        "clients",
    )?;
    Ok(Clients {
        ready,
        pids,
        profile,
    })
}
impl Clients {
    /// Docker keeps running without the bus, and PackageKit is started again by the
    /// bus when something asks for it, so neither has to reconnect.
    pub fn recoverable(&self) -> Names {
        self.ready
            .iter()
            .filter(|u| !matches!(u.as_str(), "docker.service" | "packagekit.service"))
            .cloned()
            .collect()
    }
    pub fn endpoints(
        &self,
        rows: &[Connection],
        allowed: &Names,
        login: u32,
        strict: bool,
    ) -> Result<(Names, Users)> {
        let mut owners = Names::new();
        let mut users = Users::new();
        for row in rows {
            let pid = row.pid.ok_or("unavailable")?;
            let unit = row.unit.as_deref().unwrap_or("");
            if self.profile.clients().iter().any(|(u, _)| *u == unit) {
                continue;
            }
            let name = row.name.as_str();
            if !name.starts_with(':') {
                require(!strict || NAMES.contains(&name), "clients")?;
                require(
                    (name != "org.freedesktop.systemd1" || pid == 1)
                        && (name != "org.freedesktop.login1" || pid == login),
                    "login",
                )?;
                owners.insert(name.to_owned());
            } else if !(pid == 1 && unit == "init.scope" || pid == login && unit == LOGIN)
            {
                if allowed.contains(unit) && row.process.as_deref() == Some("systemd") {
                    require(
                        users.insert(unit.into(), pid).is_none_or(|p| p == pid),
                        "clients",
                    )?;
                } else {
                    require(!strict, "clients")?;
                }
            }
        }
        Ok((owners, users))
    }
    pub async fn inhibitors(&self, p: Profile) -> Result<Names> {
        if p == Profile::Debian {
            require(
                login("ListInhibitors", false).await? == "a(ssssuu) 0",
                "inhibitors",
            )?;
            return Ok(Names::new());
        }
        let data: Value = serde_json::from_str(&login("ListInhibitors", true).await?)?;
        let sets = data["data"]
            .as_array()
            .filter(|v| v.len() == 1)
            .ok_or("inhibitors")?;
        let entries = sets[0].as_array().ok_or("inhibitors")?;
        let mut held = Names::new();
        for entry in entries {
            let r = entry
                .as_array()
                .filter(|r| r.len() == 6)
                .ok_or("inhibitors")?;
            let pid = u32::try_from(r[5].as_u64().ok_or("inhibitors")?)?;
            let unit = self.pids.get(&pid).ok_or("inhibitors")?;
            let (what, who, uid) = match (p, unit.as_str()) {
                (Profile::Main, "ModemManager.service") => ("sleep", "ModemManager", 0),
                (Profile::Main, "upower.service") => ("sleep", "UPower", 0),
                (
                    Profile::Main | Profile::Networkd | Profile::Edge | Profile::Mesh,
                    "unattended-upgrades.service",
                ) => ("shutdown", "Unattended Upgrades Shutdown", 0),
                (Profile::Sentinel, "NetworkManager.service") => {
                    ("sleep", "NetworkManager", 0)
                }
                (Profile::Sentinel, "nut-monitor.service") => {
                    ("sleep", "upsmon", system::nut_uid()?)
                }
                _ => return Err("inhibitors".into()),
            };
            require(
                r[0] == what
                    && r[1] == who
                    && r[3] == "delay"
                    && r[4].as_u64() == Some(u64::from(uid)),
                "inhibitors",
            )?;
            held.insert(unit.clone());
        }
        Ok(held)
    }
}
