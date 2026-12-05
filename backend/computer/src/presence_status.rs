//! Process status shared by the companion and its Windows supervisor.
pub(crate) const CONNECTED: &str = "Connected. Press Ctrl+C to stop.";
pub(crate) const RECONNECTING: &str = "Connection interrupted. Reconnecting.";
pub(crate) const UNPAIRED: &str = "Pairing required.";
pub(crate) const TEMPORARY_FAILURE: u8 = 75;
