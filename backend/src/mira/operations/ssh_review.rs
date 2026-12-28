use super::*;
use crate::mira::{
    activity::record,
    review::{Intent, Reviewed},
    turns,
};

fn candidate(tool: &str, command: &str) -> Result<bool, Error> {
    let sensitive = |s: &str| record::sensitive_command(&record::clean(s));
    Ok(match tool {
        SSH => !sensitive(command) && diagnostics::eligible(command),
        TERMINAL => {
            let action: Value = serde_json::from_str(command)?;
            ["command", "startedWith", "input"]
                .iter()
                .all(|key| !action[*key].as_str().is_some_and(sensitive))
                && terminal::reviewable(&action)
        }
        GH => {
            let call: GithubCommand = serde_json::from_str(command)?;
            call.validate().map_err(Error::bad)?;
            !call
                .args
                .iter()
                .chain(call.stdin.iter())
                .any(|s| record::private(s))
                && call.reviewable()
        }
        _ => false,
    })
}

// "Isolated" is a different execution path, never an exception to the
// direct host policy. Once open, a session keeps the route chosen at launch.
#[derive(PartialEq, Eq)]
pub(super) enum Route {
    Host,
    Isolated(Option<String>),
}

const INSPECT: &str = concat!(
    "if [ \"$(/usr/bin/id -u)\" = 0 ]; then exec /usr/local/libexec/homelab-host inspect-shell; ",
    "else exec /usr/bin/sudo -n -- /usr/local/libexec/homelab-host inspect-shell; fi"
);

impl Route {
    pub(super) fn choose(
        host: &str,
        isolated: bool,
        input: Option<String>,
    ) -> Result<Self, Error> {
        if !isolated {
            if input.is_some() {
                return Err(Error::bad("An input command requires isolated analysis."));
            }
            return Ok(Self::Host);
        }
        if !supported(host) {
            return Err(Error::bad(
                "This target has no isolated analysis environment.",
            ));
        }
        if input.as_ref().is_some_and(|source| {
            !diagnostics::producer(source) || record::sensitive_command(source)
        }) {
            return Err(Error::bad(
                "Use one read-only host diagnostic as input, without shell operators.",
            ));
        }
        Ok(Self::Isolated(input))
    }
    pub(super) fn isolated(&self) -> bool {
        matches!(self, Self::Isolated(_))
    }

    pub(super) fn command<'a>(
        &self,
        command: &'a str,
    ) -> Result<std::borrow::Cow<'a, str>, Error> {
        Ok(match self {
            Self::Host => command.into(),
            Self::Isolated(None) => INSPECT.into(),
            Self::Isolated(Some(source)) => {
                // Only the validated producer reaches the login shell. The
                // framed analysis text goes over stdin and stays in the guest.
                if !diagnostics::producer(source) {
                    return Err(unavailable());
                }
                // No quotes or shell operators are legal in a producer.
                // Preserve a failed source even if the isolated filter exits zero.
                format!("exec /bin/bash --noprofile --norc -o pipefail -c '{{ /bin/cat && {source}; }} | {{ {INSPECT}; }}'").into()
            }
        })
    }
    pub(super) fn frame(command: &str) -> String {
        format!("{:08x}{command}", command.len())
    }

    pub(super) fn record<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        match self {
            Self::Isolated(Some(source)) => {
                format!("{source} | [isolated] {text}").into()
            }
            Self::Isolated(None) => format!("[isolated] {text}").into(),
            Self::Host => text.into(),
        }
    }
}

pub(super) fn supported(host: &str) -> bool {
    static INVENTORY: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../../apps/dashboard/config/host-inventory.json"
        ))
        .expect("valid host inventory")
    });
    INVENTORY.get(host).is_some()
}

fn inspection(tool: &str, host: &str, command: &str) -> Result<bool, Error> {
    if !supported(host) {
        return Ok(false);
    }
    let sensitive = |s: &str| record::sensitive_command(&record::clean(s));
    Ok(match tool {
        SSH => !sensitive(command),
        TERMINAL => {
            let action: Value = serde_json::from_str(command)?;
            action["tty"] == false
                && match action["action"].as_str() {
                    Some("open") => {
                        action["command"].as_str().is_some_and(|s| !sensitive(s))
                    }
                    Some("write") => {
                        action["isolated"] == true
                            && action["input"].as_str().is_some_and(|s| {
                                !sensitive(s)
                                    && !s.chars().any(|ch| {
                                        ch.is_control()
                                            && !matches!(ch, '\n' | '\t' | '\r')
                                    })
                            })
                    }
                    _ => false,
                }
        }
        _ => false,
    })
}

impl HostCall<'_> {
    pub(super) async fn review_command(
        &self,
        command: &str,
        terminal: Option<&Value>,
        route: &Route,
    ) -> Result<Reviewed, Error> {
        let intent = Intent::load(self.pool, self.who, self.receipt, self.op).await?;
        if intent.reviewed.epoch != self.bound {
            return Err(unavailable());
        }
        let version = intent.reviewed.version;
        let t = self.target;
        // Only the exact action, not the private chat or terminal history,
        // may appear in a human approval or in a durable tool receipt.
        let mut evidence = json!({"target":t.id,"host":t.host,"port":t.port,"user":t.user,"command":command,"binding":turns::fingerprint(t)?,"permissionEpoch":self.bound,"receipt":self.receipt,"conversationVersion":version,"tool":self.op});
        if self.op == GH {
            evidence["githubVersion"] = json!(self.github_version);
        }
        let eligible = match route {
            Route::Host
                if self.op == SSH
                    && self.who.direct_chat()
                    && diagnostics::controlled_read(&t.id, command).as_deref()
                        == Some(command)
                    && !record::sensitive_command(command) =>
            {
                evidence["controlledRead"] = json!(true);
                true
            }
            Route::Host => candidate(self.op, command)?,
            Route::Isolated(source) => {
                evidence["isolated"] = json!(true);
                if let Some(source) = source {
                    evidence["inputFrom"] = json!(source);
                }
                inspection(self.op, &t.id, command)?
            }
        };
        if eligible && intent.permits(&evidence, terminal).await {
            return Ok(intent.reviewed);
        }
        // A manual decision always shows the exact command, without reviewer hints.
        if let Some(fields) = evidence.as_object_mut() {
            fields.remove("controlledRead");
        }
        self.check().await?;
        intent
            .confirm(
                self.pool,
                self.who,
                self.receipt,
                self.op,
                evidence,
                "Check the exact target and effect before allowing this action.",
            )
            .await
    }
}
