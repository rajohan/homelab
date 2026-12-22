//! Validate Home Assistant identifiers on both sides of an update or restart.
//! The host still verifies the live guest and the component before dispatch.

use std::time::Duration;

/// A complete inventory has two sequential phases. A single candidate only
/// needs one. Leave the worker time to open SSH and read the final reply.
pub const INVENTORY_PHASE: Duration = Duration::from_secs(75);
pub const ITEM_TIMEOUT: Duration =
    INVENTORY_PHASE.saturating_add(Duration::from_secs(15));
pub const INVENTORY_TIMEOUT: Duration = ITEM_TIMEOUT.saturating_add(INVENTORY_PHASE);

/// Only Supervisor add-ons count against this limit. Core, OS, Supervisor,
/// the card, the two host programs and the local Alloy app have their own IDs.
pub const MAX_ADDONS: usize = 512;

/// PVE identity shared by inventory, maintenance and local recovery.
pub const VM_ID: u16 = 105;
pub const GUEST_NAME: &str = "homeassistant";

pub fn registered_guest(vmid: u16, guest: &str) -> bool {
    vmid == VM_ID && guest == GUEST_NAME
}

pub fn valid_hostname(s: &str) -> bool {
    s.len() <= 253
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
pub fn valid_slug(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
}

pub fn addon_slug(id: &str) -> Option<&str> {
    id.strip_prefix("ha:addon:").filter(|s| valid_slug(s))
}

pub fn restartable(unit: &str) -> bool {
    matches!(unit, "ha:core" | "ha:supervisor") || addon_slug(unit).is_some()
}

/// Approval and evidence for one update target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Update {
    Core,
    OperatingSystem,
    Latest,
    Checksummed,
}

impl Update {
    /// A wildcard is valid only in configuration. An inventory reports a real slug.
    pub(super) fn configured(item: &str) -> Option<Self> {
        Some(match item {
            "ha:core" => Self::Core,
            "ha:os" => Self::OperatingSystem,
            "ha:supervisor" | "ha:addon:*" => Self::Latest,
            "ha:card:bubble-card"
            | "ha:program:certificate-receive"
            | "ha:program:core-restart"
            | "ha:app:homelab-alloy" => Self::Checksummed,
            _ => return None,
        })
    }

    pub fn reported(item: &str) -> Option<Self> {
        if item.starts_with("ha:addon:") {
            addon_slug(item).map(|_| Self::Latest)
        } else {
            Self::configured(item)
        }
    }
}
