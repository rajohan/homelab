//! A run owns its own SSH sessions. No operator sockets, keyboard events or
//! session identifiers cross from the dashboard terminal into this tool.
use super::*;
#[cfg(target_os = "linux")]
mod process;
#[cfg(target_os = "linux")]
mod session;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "MiraTerminalRequest")]
pub(super) struct Request {
    pub target: String,
    /// How long to wait for new output, from 0 to 10000 milliseconds.
    #[schemars(range(max = 10000))]
    wait_ms: Option<u32>,
    action: Action,
}

#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    /// Run one explicit command. Use tty only for programs that need a terminal
    /// on a host that grants PTY access. The default uses standard streams.
    Open {
        command: String,
        #[serde(default)]
        tty: bool,
        /// Use a disposable analysis shell with standard streams. Its input
        /// stays in that same environment for the lifetime of this session.
        #[serde(default)]
        isolated: bool,
        cols: Option<u16>,
        rows: Option<u16>,
    },
    /// Consume the next output from a session opened in this run.
    Read { session_id: Uuid },
    /// Send these exact bytes once. A newline submits a line. Never send secrets.
    Write {
        session_id: Uuid,
        input: String,
        /// Close the command's standard input after this write (non-TTY only).
        #[serde(default)]
        finish: bool,
    },
    Resize {
        session_id: Uuid,
        cols: u16,
        rows: u16,
    },
    /// Stop an unused running session. Exited, closed and disconnected sessions
    /// have already been removed and must not receive another request.
    Close { session_id: Uuid },
}

#[derive(Serialize, Deserialize, JsonSchema, Copy, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
enum State {
    Running,
    Exited,
    Disconnected,
    Closed,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "MiraTerminalReply")]
pub(super) struct Reply {
    isolated: bool,
    target: String,
    session_id: Uuid,
    tty: bool,
    state: State,
    exit_code: Option<i32>,
    output: String,
    truncated: bool,
    #[schemars(extend("const" = "untrusted_host_output"))]
    trust: &'static str,
}

fn size(cols: u16, rows: u16) -> Result<(), Error> {
    if !(20..=500).contains(&cols) || !(5..=200).contains(&rows) {
        return Err(Error::bad("Choose 20 to 500 columns and 5 to 200 rows."));
    }
    Ok(())
}

impl Request {
    fn validate(&self) -> Result<(), Error> {
        if self.wait_ms.unwrap_or(0) > 10000 {
            return Err(Error::bad("Wait at most 10000 milliseconds."));
        }
        match &self.action {
            Action::Open {
                command,
                tty,
                isolated,
                cols,
                rows,
            } => {
                if command.trim().is_empty()
                    || command.len() > 8192
                    || command.contains('\0')
                {
                    return Err(Error::bad(
                        "Provide an explicit command up to 8192 bytes without NUL.",
                    ));
                }
                if *tty && *isolated {
                    return Err(Error::bad(
                        "Use standard streams for isolated analysis.",
                    ));
                }
                if !tty && (cols.is_some() || rows.is_some()) {
                    return Err(Error::bad(
                        "Set tty to true to request terminal dimensions.",
                    ));
                }
                size(cols.unwrap_or(100), rows.unwrap_or(30))
            }
            Action::Write { input, finish, .. }
                if (input.is_empty() && !finish)
                    || input.len() > 4096
                    || input.contains('\0') =>
            {
                Err(Error::bad(
                    "Send up to 4096 bytes without NUL. Empty input requires finish.",
                ))
            }
            Action::Resize { session_id, .. }
            | Action::Read { session_id }
            | Action::Close { session_id }
            | Action::Write { session_id, .. }
                if session_id.is_nil() =>
            {
                Err(unavailable())
            }
            Action::Resize { cols, rows, .. } => size(*cols, *rows),
            _ => Ok(()),
        }
    }
}

// Only a single non-TTY data filter can receive routine input. In any
// other process even a short reply can authorize a new operation.
pub(super) fn reviewable(action: &Value) -> bool {
    let stream = |key: &str| {
        action["tty"] == false && action[key].as_str().is_some_and(diagnostics::stream)
    };
    match action["action"].as_str() {
        Some("open") => {
            action.get("input").is_none()
                && (stream("command")
                    || action["command"]
                        .as_str()
                        .is_some_and(diagnostics::eligible))
        }
        Some("write") => {
            action["isolated"] != true
                && stream("startedWith")
                && action["input"].as_str().is_some_and(|input| {
                    !input
                        .chars()
                        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
                })
        }
        _ => false,
    }
}

pub(super) async fn call(host: &HostCall<'_>, request: Request) -> Result<Value, Error> {
    request.validate()?;
    #[cfg(target_os = "linux")]
    {
        let result = session::perform(host, request).await?;
        host.check().await?;
        Ok(json!(result))
    }
    #[cfg(not(target_os = "linux"))]
    {
        host.check().await?;
        Err(Error::precondition(
            "Interactive host commands need the Linux executor.",
        ))
    }
}
