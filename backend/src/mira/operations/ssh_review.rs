use super::*;
use crate::mira::{
    activity::record,
    review::{Intent, Reviewed},
    turns,
};

// A live session can reach privileged files, sockets and the network. Only
// server-verifiable effects may use it without a one-use human decision.
fn verified_action(tool: &str, command: &str, from_call: bool) -> Result<bool, Error> {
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
                && call.reviewable(!from_call)
        }
        _ => false,
    })
}

// "Isolated" is a different execution path, never an exception to the
// direct host policy. Once open, a session keeps the route chosen at launch.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Route {
    Host,
    Isolated(Option<String>),
    // A requested host command that can be answered in the inspection
    // service. Require the host's root filesystem accounting in this case.
    Inspection(Option<Pipeline>),
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pipeline {
    source: String,
    analysis: String,
}

// Split only after a complete, independently validated producer. It cannot
// contain a quote, escape or substitution. The remainder never enters the
// host command line. It travels over the same channel as explicit analysis.
fn pipeline(command: &str) -> Option<Pipeline> {
    let (source, analysis) = command.split_once('|')?;
    (diagnostics::producer(source)
        && !analysis.starts_with(['|', '&'])
        && !analysis.trim().is_empty())
    .then(|| Pipeline {
        source: source.trim().to_owned(),
        analysis: analysis.to_owned(),
    })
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
        !matches!(self, Self::Host)
    }

    fn source(&self) -> Option<&str> {
        match self {
            Self::Isolated(Some(source))
            | Self::Inspection(Some(Pipeline { source, .. })) => Some(source),
            _ => None,
        }
    }

    fn analysis<'a>(&'a self, command: &'a str) -> &'a str {
        match self {
            Self::Inspection(Some(split)) => &split.analysis,
            _ => command,
        }
    }

    pub(super) fn command<'a>(
        &self,
        command: &'a str,
    ) -> Result<std::borrow::Cow<'a, str>, Error> {
        Ok(match self.source() {
            None if !self.isolated() => command.into(),
            None => INSPECT.into(),
            Some(source) => {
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
    pub(super) fn frame(&self, command: &str) -> String {
        let command = self.analysis(command);
        if matches!(self, Self::Inspection(_)) {
            format!("R{:07x}{command}", command.len())
        } else {
            format!("{:08x}{command}", command.len())
        }
    }

    pub(super) fn record<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        match self.source() {
            Some(source) => {
                format!("{source} | [isolated] {}", self.analysis(text).trim_start())
                    .into()
            }
            None if self.isolated() => format!("[isolated] {text}").into(),
            None => text.into(),
        }
    }
}

// A program outside the direct read grammar can still be reviewed. The
// enforced environment determines what it can do, regardless of its syntax.
// An already-open session must always keep its original route.
fn review_route(
    requested: &Route,
    tool: &str,
    host: &str,
    command: &str,
    continuing: bool,
    from_call: bool,
) -> Result<Option<Route>, Error> {
    if *requested == Route::Host {
        if verified_action(tool, command, from_call)? {
            return Ok(Some(Route::Host));
        }
        if continuing {
            return Ok(None);
        }
        return Ok(inspection(tool, host, command)?.then(|| {
            Route::Inspection(if tool == SSH { pipeline(command) } else { None })
        }));
    }
    Ok(inspection(tool, host, command)?.then(|| requested.clone()))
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
        requested: Route,
    ) -> Result<(Reviewed, Route), Error> {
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
        if let Route::Isolated(Some(source)) = &requested {
            evidence["inputFrom"] = json!(source);
        }
        if requested.isolated() {
            evidence["isolated"] = json!(true);
        }
        let controlled = requested == Route::Host
            && self.op == SSH
            && self.who.direct_chat()
            && diagnostics::controlled_read(&t.id, command).as_deref() == Some(command)
            && !record::sensitive_command(command);
        let plan = if controlled {
            Some(Route::Host)
        } else {
            review_route(
                &requested,
                self.op,
                &t.id,
                command,
                terminal.is_some(),
                self.who.from_call,
            )?
        };
        if let Some(route) = plan {
            let mut proposed = evidence.clone();
            if controlled {
                proposed["controlledRead"] = json!(true);
            }
            if matches!(route, Route::Inspection(_)) {
                proposed["isolated"] = json!(true);
                proposed["verifiedRoot"] = json!(true);
                if let Some(source) = route.source() {
                    proposed["inputFrom"] = json!(source);
                    proposed["command"] = json!(route.analysis(command));
                }
            }
            if intent.permits(&proposed, terminal).await {
                return Ok((intent.reviewed, route));
            }
        }
        // A human reviews the original request. No command has been started.
        self.check().await?;
        let reviewed = intent
            .confirm(
                self.pool,
                self.who,
                self.receipt,
                self.op,
                evidence,
                "Check the exact target and effect before allowing this action.",
            )
            .await?;
        Ok((reviewed, requested))
    }
}
