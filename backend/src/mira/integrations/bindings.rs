use crate::{
    mail,
    mira::git::{ACCOUNT_ID, REPO_ID},
};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Clone)]
pub(super) struct Binding {
    pub owner: String,
    pub hash: String,
}
fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}
pub(super) type Bindings = BTreeMap<&'static str, Binding>;
fn load() -> Result<Bindings, &'static str> {
    let mut map = Bindings::new();
    if let Some(owner) = env_value("HOMELAB_MIRA_GITHUB_OWNER") {
        if !mail::valid_id(&owner) {
            return Err("Invalid GitHub operator.");
        }
        let hash = crate::mira::turns::fingerprint(&(1, &owner, ACCOUNT_ID, REPO_ID))
            .map_err(|_| "Invalid GitHub mapping.")?;
        map.insert("github", Binding { owner, hash });
    }
    match (
        env_value("HOMELAB_MIRA_AGENTMAIL_OWNER"),
        env_value("HOMELAB_MIRA_AGENTMAIL_INBOX"),
    ) {
        (None, None) => {}
        (Some(owner), Some(inbox))
            if mail::valid_id(&owner) && mail::valid_id(&inbox) =>
        {
            if env_value("HOMELAB_MIRA_AGENTMAIL_WEBHOOK_SECRET").is_some() {
                let hash = mail::binding_hash(&owner, &inbox);
                map.insert("agentmail", Binding { owner, hash });
            }
        }
        _ => return Err("AgentMail requires a valid operator and inbox."),
    }
    Ok(map)
}
pub(super) fn configured() -> Result<&'static Bindings, &'static str> {
    static BINDINGS: OnceLock<Result<Bindings, &'static str>> = OnceLock::new();
    BINDINGS.get_or_init(load).as_ref().map_err(|error| *error)
}
