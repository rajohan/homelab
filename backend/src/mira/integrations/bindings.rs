use super::daytona;
use crate::Error;
use crate::{
    mail,
    mira::git::{ACCOUNT_ID, REPO_ID},
};
use reqwest::header::HeaderValue;
use std::{collections::BTreeMap, sync::OnceLock};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Binding {
    pub owner: String,
    pub hash: String,
    pub legacy: bool,
}
pub(super) fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}
pub(in crate::mira) fn identifier(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn account(
    owner_var: &str,
    account_var: &str,
    valid: fn(&str) -> bool,
) -> Result<Option<Binding>, &'static str> {
    match (env_value(owner_var), env_value(account_var)) {
        (None, None) => Ok(None),
        (Some(owner), Some(id)) if mail::valid_id(&owner) && valid(&id) => {
            Ok(Some(Binding {
                hash: mail::binding_hash(&owner, &id),
                owner,
                legacy: false,
            }))
        }
        _ => Err("Integration requires a valid operator and account."),
    }
}
pub(super) type Bindings = BTreeMap<&'static str, Binding>;
fn load() -> Result<Bindings, &'static str> {
    let mut map = Bindings::new();
    if let Some(binding) = account(
        "HOMELAB_MIRA_MOLTBOOK_OWNER",
        "HOMELAB_MIRA_MOLTBOOK_AGENT_NAME",
        identifier,
    )? {
        map.insert("moltbook", binding);
    }
    if let Some(binding) = account(
        "HOMELAB_MIRA_HERENOW_OWNER",
        "HOMELAB_MIRA_HERENOW_ACCOUNT_ID",
        |id| id.len() == 36 && Uuid::try_parse(id).is_ok(),
    )? {
        map.insert("here-now", binding);
    }
    if let Some(owner) = env_value("HOMELAB_MIRA_GITHUB_OWNER") {
        if !mail::valid_id(&owner) {
            return Err("Invalid GitHub operator.");
        }
        let hash = crate::mira::turns::fingerprint(&(1, &owner, ACCOUNT_ID, REPO_ID))
            .map_err(|_| "Invalid GitHub mapping.")?;
        map.insert(
            "github",
            Binding {
                owner,
                hash,
                legacy: false,
            },
        );
    }
    if let Some(binding) = account(
        "HOMELAB_MIRA_AGENTMAIL_OWNER",
        "HOMELAB_MIRA_AGENTMAIL_INBOX",
        mail::valid_id,
    )? && env_value("HOMELAB_MIRA_AGENTMAIL_WEBHOOK_SECRET").is_some()
    {
        map.insert("agentmail", binding);
    }
    if let Some(binding) = daytona::configured()? {
        map.insert("daytona", binding);
    }
    Ok(map)
}
pub(super) fn configured() -> Result<&'static Bindings, &'static str> {
    static BINDINGS: OnceLock<Result<Bindings, &'static str>> = OnceLock::new();
    BINDINGS.get_or_init(load).as_ref().map_err(|error| *error)
}
pub(super) fn get<'a>(bindings: &'a Bindings, key: &str) -> Option<&'a Binding> {
    bindings.get(if key == "moltbook-publish" {
        "moltbook"
    } else {
        key
    })
}

pub(super) fn bearer(raw: String) -> Result<HeaderValue, Error> {
    if !(20..=2048).contains(&raw.len()) || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::precondition("Invalid integration credential."));
    }
    let mut value = HeaderValue::from_str(&format!("Bearer {raw}"))
        .map_err(|_| Error::precondition("Invalid integration credential."))?;
    value.set_sensitive(true);
    Ok(value)
}
