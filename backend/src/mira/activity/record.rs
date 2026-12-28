use crate::mira::TextPage;
use regex::RegexSet;
use serde_json::{Value, json};
use std::sync::LazyLock;

static PRIVATE: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new([
    r"(?i)-----BEGIN (?:[A-Z ]*PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----",
    r"(?i)\b(?:authorization|proxy-authorization|set-cookie|cookie)\s*:|\b(?:basic|bearer)\s+[\w.+/=-]{6,}",
    r"\b(?:gh[pousr]_|github_pat_|sk-(?:proj-|svcacct-)?|xox[baprs]-|dp\.(?:st|ct|sa|pt)\.)[\w.-]{8,}|\b(?:AKIA|ASIA)[A-Z\d]{16}\b|\beyJ[\w-]+\.[\w-]+\.[\w-]+",
    r"(?i)\b[a-z][a-z0-9+.-]{0,24}://[^/\s:@]+:[^/\s@]+@|\bdata:[^,\s]*;base64,",
    r#"(?i)(?:^|[^\w.-])[[:alnum:]_.-]*(?:password|passwd|token|secret|api[_-]?key|private[_-]?key|access[_-]?key|session[_-]?(?:id|key))[[:alnum:]_.-]*["']?\s*[:=]\s*\S"#,
]).expect("valid sensitive transcript patterns")
});

pub(in crate::mira) fn private(text: &str) -> bool {
    PRIVATE.is_match(text)
}

pub(in crate::mira) fn withheld(kind: &str) -> Value {
    json!({"kind":kind, "text":"Sensitive operation","target":"","exitCode":null,
        "hasOutput":false,"truncated":false,"withheld":true,"log":"","stdout":"","stderr":""})
}

pub(in crate::mira) fn clean(value: &str) -> String {
    static ESCAPES: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b\[[0-?]*[ -/]*[@-~]|[\p{Cf}]",
        )
        .expect("valid formatting escape pattern")
    });
    ESCAPES
        .replace_all(value, "")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

/// Only operator-visible fields enter the record. Suppress an entire transcript if a
/// credential occurs in it, including material past the retained display limit.
pub(crate) fn tool(
    kind: &str,
    title: &str,
    target: &str,
    output: &str,
    truncated: bool,
) -> Value {
    let title = clean(title);
    let output = clean(output);
    if private(&title) || private(&output) {
        return withheld(kind);
    }
    let (title, long_title) = TextPage::prefix(&title, 512);
    let (output, long_output) = TextPage::prefix(&output, 4096);
    json!({
        "kind":kind, "text":title, "target":target,
        "exitCode":null, "hasOutput":!output.is_empty(), "withheld":false,
        "truncated":truncated || long_title || long_output,
        "log":output, "stdout":"", "stderr":""
    })
}

pub(in crate::mira) fn sensitive_command(command: &str) -> bool {
    static PRIVATE_COMMAND: LazyLock<RegexSet> = LazyLock::new(|| {
        RegexSet::new([
        r"(?i)\b(?:printenv|setenv|keyring|keychain|sshpass|credential(?:s|-store|-cache)?|password|passwd|secrets?|token|authorization|private[_-]?key|api[_-]?key|access[_-]?key|client[_-]?secret)\b",
        r"(?i)(?:^|[\s;&|(])(?:env|declare\s+-[px]+|set|export(?:\s+-p)?)\s*(?:$|[|;&>])",
        r"(?i)(?:\bdocker\s+(?:container\s+)?inspect\b|\bkubectl\s+(?:get|describe)\s+secret\b|\b(?:pass\s+show|security\s+find-\S+-password)\b)",
        r#"(?i)(?:^|[/\\\s"'=])\.(?:env(?:[.\s/\\"']|$)|npmrc\b|netrc\b|pgpass\b|ssh[/\\]|aws[/\\]credentials\b|docker[/\\]config\.json)"#,
        r#"(?i)(?:[/\\\s"']id_(?:rsa|ed25519|ecdsa)\b|/proc/[^\s/]+/environ\b|/(?:run|var/run)/secrets/|\b(?:process\.env|os\.environ|os\.getenv)\b)"#,
        r#"(?i)\$[\{(\w-]*(?:token|password|secret|private_key|api_key)\b|\b(?:curl|wget)\b[^\n]*(?:--user(?:=|\s)|\s-u(?:\s|['"]))"#,
    ]).expect("valid sensitive command patterns")
    });
    PRIVATE_COMMAND.is_match(command) || private(command)
}

/// Withhold all output for commands that inspect credentials, even when the value itself has no recognizable prefix.
pub(in crate::mira) fn command(
    target: &str,
    command: &str,
    output: &str,
    exit: Option<i64>,
) -> Value {
    let title = clean(command);
    let output = clean(output);
    let hide_command = sensitive_command(&title);
    let withheld = hide_command || PRIVATE.is_match(&output);
    let (title, long_title) = TextPage::prefix(&title, 2048);
    let (output, long_output) = TextPage::prefix(&output, 4096);
    json!({"text":if hide_command {"Sensitive command"}else{title},"target":target,"exitCode":exit,
        "hasOutput":!withheld && !output.is_empty(),"withheld":withheld,"truncated":long_title||long_output,
        "log":if withheld{""}else{output},"stdout":"","stderr":""})
}
