//! A reviewed invocation is an argument vector with optional standard input.
//! Both the executor and the unprivileged host helper check this boundary.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 32_768;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    /// OWNER/REPO on github.com. Required for repo-scoped commands without an explicit target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// One argument per entry, excluding the leading gh. For api, put the endpoint first.
    #[schemars(length(min = 1, max = 128))]
    pub args: Vec<String>,
    /// Optional text for --input - or --body-file -. Never include credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdin: Option<String>,
}

fn repository(value: &str) -> bool {
    let Some((owner, repo)) = value.split_once('/') else {
        return false;
    };
    let valid = |s: &str| {
        !matches!(s, "" | "." | "..")
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    owner.len() <= 100 && repo.len() <= 100 && valid(owner) && valid(repo)
}

impl Invocation {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=128).contains(&self.args.len())
            || self
                .args
                .iter()
                .chain(self.stdin.iter())
                .any(|s| s.contains('\0'))
            || serde_json::to_vec(self).map_or(true, |data| data.len() > LIMIT)
        {
            return Err(
                "Supply 1–128 arguments and at most 32768 bytes including standard input.",
            );
        }
        if self.repository.as_deref().is_some_and(|r| !repository(r)) {
            return Err("Use OWNER/REPO on github.com.");
        }
        let group = self.args[0].as_str();
        if !matches!(
            group,
            "api"
                | "pr"
                | "issue"
                | "discussion"
                | "label"
                | "repo"
                | "search"
                | "run"
                | "workflow"
                | "cache"
                | "release"
                | "status"
                | "ruleset"
                | "org"
                | "project"
                | "gist"
                | "variable"
                | "attestation"
                | "agent-task"
                | "gpg-key"
                | "ssh-key"
                | "secret"
                | "codespace"
                | "help"
                | "version"
                | "--version"
        ) {
            return Err(
                "Use a built-in GitHub command. For the account use api user. Local configuration, auth, extensions and shell aliases are unavailable.",
            );
        }
        if self.args.iter().skip(1).any(|s| {
            let lower = s.to_ascii_lowercase();
            let flag = s.split('=').next().unwrap_or_default();
            matches!(
                flag,
                "--hostname" | "--repo" | "--verbose" | "--show-token" | "--web"
            ) || s.starts_with("-R")
                || lower.contains(".ghe.com")
                || lower.contains("github.localhost")
        }) {
            return Err(
                "Use the repository field instead of -R. Only noninteractive github.com commands without debug or credential output are supported.",
            );
        }
        if group == "api" {
            api(&self.args[1..], self.stdin.as_deref())?;
        }
        Ok(())
    }

    /// No arbitrary API mutation, deletion, permissions change, release, workflow
    /// dispatch or merge can be authorized by a model alone.
    pub fn reviewable(&self, allow_discussion: bool) -> bool {
        let Some((group, tail)) = self.args.split_first() else {
            return false;
        };
        let sub = tail.first().map_or("", String::as_str);
        match (group.as_str(), sub) {
            ("api", _) => api(tail, self.stdin.as_deref()).unwrap_or(false),
            ("pr" | "issue", "list" | "view" | "status")
            | ("pr", "diff" | "checks")
            | ("repo" | "release" | "run" | "workflow" | "discussion", "view" | "list")
            | ("label" | "cache" | "ruleset" | "gpg-key" | "ssh-key", "list")
            | ("ruleset", "view" | "check")
            | ("search", "code" | "commits" | "issues" | "prs" | "repos")
            | ("status" | "version" | "--version" | "help", _) => true,
            ("pr" | "issue", "edit" | "comment") => {
                allow_discussion
                    && self.repository.is_some()
                    && discussion(tail, self.stdin.as_deref())
            }
            _ => false,
        }
    }
}

// A post must have one explicit repository, one issue/PR number and literal
// text. Keep file paths, last-comment edits, merge settings, base changes,
// removals and all other switches out of automatic review.
fn discussion(args: &[String], input: Option<&str>) -> bool {
    let [verb, number, fields @ ..] = args else {
        return false;
    };
    if fields.is_empty()
        || !number
            .parse::<u32>()
            .is_ok_and(|n| n > 0 && n.to_string() == *number)
    {
        return false;
    }
    let edit = verb == "edit";
    let (mut title, mut body, mut stdin) = (false, false, false);
    for pair in fields.chunks(2) {
        let [flag, value] = pair else { return false };
        let literal = !value.trim().is_empty() && !value.starts_with('-');
        match flag.as_str() {
            "--add-label" if edit && literal => (),
            "--title" if edit && !title && literal => title = true,
            "--body" if !body && literal => body = true,
            "--body-file"
                if !body
                    && value == "-"
                    && input.is_some_and(|s| !s.trim().is_empty()) =>
            {
                body = true;
                stdin = true;
            }
            _ => return false,
        }
    }
    stdin == input.is_some()
}

// Parse gh api once with explicit flag/value pairs. Never accept switches that
// can replace the verified host or credentials. Field arguments imply POST.
fn api(args: &[String], input: Option<&str>) -> Result<bool, &'static str> {
    let (path, flags) = args.split_first().ok_or("Missing API endpoint.")?;
    let endpoint = path.strip_prefix('/').unwrap_or(path);
    if !endpoint.starts_with(|c: char| c.is_ascii_alphanumeric())
        || path.contains("://")
        || path.contains('\\')
        || path.chars().any(char::is_whitespace)
    {
        return Err(
            "Use api followed by a relative GitHub endpoint or graphql, then flags.",
        );
    }
    let mut it = flags.iter().map(String::as_str);
    let mut query = None;
    let mut method = None;
    let mut data = false;
    let mut reads_input = false;
    let mut needs_review = false;
    while let Some(flag) = it.next() {
        if matches!(
            flag,
            "--paginate" | "--slurp" | "--silent" | "--include" | "-i"
        ) {
            continue;
        }
        let value = it
            .next()
            .ok_or("Supply each API flag and value as separate arguments.")?;
        match flag {
            "-q" | "--jq" | "-t" | "--template" | "--cache" | "-p" | "--preview" => (),
            "-X" | "--method" if method.is_none() => method = Some(value),
            "-H" | "--header"
                if !value.chars().any(char::is_control)
                    && value.split_once(':').is_some_and(|(name, _)| {
                        matches!(
                            name.to_ascii_lowercase().as_str(),
                            "accept"
                                | "x-github-api-version"
                                | "if-match"
                                | "if-none-match"
                                | "content-type"
                        )
                    }) => {}
            "--input" if value == "-" && input.is_some() && !reads_input => {
                data = true;
                reads_input = true;
            }
            "-F" | "--field" | "-f" | "--raw-field" => {
                data = true;
                let (name, field) = value
                    .split_once('=')
                    .ok_or("Use name=value for API fields.")?;
                if matches!(flag, "-F" | "--field") && field.starts_with('@') {
                    if field != "@-" || input.is_none() {
                        return Err("Pass file content through stdin with @-.");
                    }
                    needs_review = true;
                }
                if path == "graphql" {
                    if name == "query" && query.is_none() {
                        query = Some(field);
                    } else if name == "query"
                        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    {
                        needs_review = true;
                    }
                }
            }
            _ => {
                return Err(
                    "Unsupported API flag or header. Use separate arguments, the default credentials and --input - for a body.",
                );
            }
        }
    }
    if needs_review || reads_input || input.is_some() {
        return Ok(false);
    }
    if path == "graphql" {
        return Ok(method.is_none()
            && query.is_some_and(|body| {
                let q = body.trim_start();
                (q.starts_with('{') || q.starts_with("query")) && !q.contains("mutation")
            }));
    }
    Ok(method.map_or(!data, |verb| verb == "GET"))
}
