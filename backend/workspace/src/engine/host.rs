use super::{Egress, invalid};
use serde::Deserialize;
use std::{collections::BTreeSet, io, path::PathBuf};
use uuid::Uuid;

/// The code and browser hosts share the operator's existing nonsecret deployment description.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Host {
    pub host_id: Uuid,
    pub socket_path: PathBuf,
    pub image_id: String,
    pub networks: Option<Vec<Slot>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Slot {
    network_id: String,
    proxy_id: String,
    proxy_image_id: String,
    pub network: Option<Network>,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    Internet,
    Connected,
}
impl Slot {
    pub fn egress(&self) -> Egress {
        Egress {
            network_id: self.network_id.clone(),
            proxy_id: self.proxy_id.clone(),
            proxy_image_id: self.proxy_image_id.clone(),
        }
    }
}
impl Host {
    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let host: Self = serde_json::from_slice(bytes)?;
        if !host.socket_path.is_absolute()
            || host.socket_path.as_os_str().len() > 4096
            || !host
                .image_id
                .strip_prefix("sha256:")
                .is_some_and(crate::valid_hash)
        {
            return Err(invalid());
        }
        if let Some(slots) = &host.networks {
            let mut networks = BTreeSet::new();
            let mut proxies = BTreeSet::new();
            if !(1..=4).contains(&slots.len())
                || slots.iter().any(|s| {
                    !s.egress().valid()
                        || !networks.insert(&s.network_id)
                        || !proxies.insert(&s.proxy_id)
                })
            {
                return Err(invalid());
            }
        }
        Ok(host)
    }
    pub fn check_slot(&self, host: Uuid, code: &Egress) -> io::Result<()> {
        if self.host_id != host
            || !code.valid()
            || self
                .networks
                .iter()
                .flatten()
                .any(|s| s.network_id == code.network_id || s.proxy_id == code.proxy_id)
        {
            return Err(invalid());
        }
        Ok(())
    }
}
