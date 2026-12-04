use super::{ContainerKind, Engine, OwnedContainer, invalid};
use crate::check::Egress;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

fn absent_or_empty(v: &Value, object: bool) -> bool {
    v.is_null()
        || if object {
            v.as_object().is_some_and(|m| m.is_empty())
        } else {
            v.as_array().is_some_and(|a| a.is_empty())
        }
}
impl Engine {
    /// Code uses the public-only proxy. A browser slot may instead explicitly include its operator-network policy.
    pub async fn verify_slot(
        &self,
        slot: &Egress,
        guest: Option<&str>,
        mode: Option<&str>,
    ) -> io::Result<()> {
        self.verify_slot_state(slot, guest, mode, None).await
    }

    async fn verify_slot_state(
        &self,
        slot: &Egress,
        guest: Option<&str>,
        mode: Option<&str>,
        collecting: Option<&OwnedContainer<'_>>,
    ) -> io::Result<()> {
        if !slot.valid()
            || guest.is_some_and(|s| !crate::valid_hash(s))
            || mode.is_some_and(|s| !matches!(s, "connected" | "internet"))
        {
            return Err(invalid());
        }
        let network_path = format!("/networks/{}", slot.network_id);
        let proxy_path = format!("/containers/{}/json", slot.proxy_id);
        let image_path = format!("/images/{}/json", slot.proxy_image_id);
        let (network, proxy, image) = tokio::try_join!(
            self.get(&network_path),
            self.get(&proxy_path),
            self.get(&image_path)
        )?;
        let expected = std::iter::once(slot.proxy_id.as_str())
            .chain(guest)
            .collect::<BTreeSet<_>>();
        let peers = network["Containers"]
            .as_object()
            .ok_or_else(invalid)?
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let attached = peers == expected;
        let proxy_only = peers == BTreeSet::from([slot.proxy_id.as_str()]);
        if network["Id"] != slot.network_id
            || network["Driver"] != "bridge"
            || network["Internal"] != true
            || network["EnableIPv6"] != false
            || network["Options"]["com.docker.network.bridge.gateway_mode_ipv4"]
                != "isolated"
            || !(attached || collecting.is_some() && proxy_only)
        {
            return Err(invalid());
        }
        let host = &proxy["HostConfig"];
        let config = &proxy["Config"];
        let connections = proxy["NetworkSettings"]["Networks"]
            .as_object()
            .ok_or_else(invalid)?;
        let private = connections
            .values()
            .find(|c| c["NetworkID"] == slot.network_id)
            .ok_or_else(invalid)?;
        let capabilities = host["CapAdd"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|v| v.as_str().map(|s| s.strip_prefix("CAP_").unwrap_or(s)))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        let cmd = &config["Cmd"];
        let mode_ok = match mode {
            None => absent_or_empty(cmd, false),
            Some(mode) => cmd.as_array().is_some_and(|a| {
                a.first().is_some_and(|v| v == mode)
                    && (a.len() == 4 || mode == "connected" && a.len() == 5)
            }),
        };
        if proxy["Id"] != slot.proxy_id
            || proxy["Image"] != slot.proxy_image_id
            || image["Id"] != slot.proxy_image_id
            || proxy["Mounts"] != json!([])
            || proxy["State"]["Running"] != true
            || proxy["State"]["Health"]["Status"] != "healthy"
            || host["Privileged"] != false
            || host["ReadonlyRootfs"] != true
            || host["PidMode"] != ""
            || host["IpcMode"] != "private"
            || !absent_or_empty(&host["Binds"], false)
            || !absent_or_empty(&host["PortBindings"], true)
            || !(host["Init"].is_null() || host["Init"] == false)
            || host["CapDrop"] != json!(["ALL"])
            || capabilities.len() != 4
            || capabilities.into_iter().collect::<BTreeSet<_>>()
                != BTreeSet::from(["NET_ADMIN", "SETGID", "SETPCAP", "SETUID"])
            || host["SecurityOpt"] != json!(["no-new-privileges:true"])
            || host["Sysctls"]["net.ipv4.ip_forward"] != "0"
            || !host["NetworkMode"].as_str().is_some_and(|s| {
                !s.is_empty()
                    && !matches!(s, "host" | "none" | "default")
                    && !s.starts_with("container:")
            })
            || connections.len() != 2
            || !private["Aliases"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == "mira-egress"))
            || private["DriverOpts"]["com.docker.network.endpoint.ifname"] != "browser"
            || config["User"] != "0:0"
            || config["Entrypoint"] != json!(["/usr/local/bin/mira-egress"])
            || !mode_ok
            || !config["Env"].is_array()
            || config["Env"] != image["Config"]["Env"]
            || config["Healthcheck"]["Test"]
                != json!(["CMD", "/usr/local/bin/mira-egress-health"])
        {
            return Err(invalid());
        }
        if let Some(id) = guest {
            let item = self.get(&format!("/containers/{id}/json")).await?;
            let networks = item["NetworkSettings"]["Networks"]
                .as_object()
                .ok_or_else(invalid)?;
            let has_network = networks.len() == 1
                && networks.values().all(|n| n["NetworkID"] == slot.network_id);
            // Docker may detach an exited checker before its last stdout frame is collected.
            let exited_check = collecting.is_some()
                && item["State"]["Running"] == false
                && item["State"]["Status"] == "exited"
                && networks.len() <= 1
                && networks
                    .values()
                    .all(|n| n["NetworkID"] == "" || n["NetworkID"] == slot.network_id);
            if item["Id"] != id
                || item["HostConfig"]["NetworkMode"] != slot.network_id
                || item["HostConfig"]["Dns"] != json!(["127.0.0.1"])
                || collecting.is_some_and(|container| !container.owns(&item))
                || !(exited_check || attached && has_network)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

impl OwnedContainer<'_> {
    pub async fn verify_check_output(&self, slot: &Egress, id: &str) -> io::Result<()> {
        if !matches!(self.kind, ContainerKind::Code) {
            return Err(invalid());
        }
        self.engine
            .verify_slot_state(slot, Some(id), None, Some(self))
            .await
    }
}
