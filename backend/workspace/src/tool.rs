//! Mira's workspace tools: what one call asks of the offline checkout, as the controller
//! sends it to the guest. Every provider's runs use the same tools.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Seconds a command may run when the call names no limit.
pub const EXEC_SECONDS: u64 = 120;
/// Seconds a command may run at most.
pub const EXEC_SECONDS_MAX: u64 = 600;
/// Seconds a search may run.
pub const SEARCH_SECONDS: u64 = 60;
/// Seconds the controller waits for one call: the longest command and the guest's start.
pub const CALL_SECONDS: u64 = EXEC_SECONDS_MAX + 60;
/// Bytes kept from the start of a command's output, as JSON escapes it.
pub const OUTPUT_HEAD: usize = 16 << 10;
/// Bytes kept from the end of a command's output, as JSON escapes it.
pub const OUTPUT_TAIL: usize = 48 << 10;
/// Lines one read returns at most.
pub const READ_LINES: usize = 2000;
/// Characters kept of each line read.
pub const LINE_CHARS: usize = 2000;
/// Bytes of numbered text one read returns at most, as JSON escapes it, within a tool
/// result's size.
pub const READ_BYTES: usize = 100_000;
/// Bytes of the largest file a call reads or edits.
pub const FILE_BYTES: usize = 4 << 20;
/// Bytes one call carries at most, as the JSON it is sent in. A file written whole, or an
/// edit's text, must fit in it with its escapes, so a larger file is written in parts.
pub const REQUEST_BYTES: usize = 1 << 20;
/// Bytes of the largest result the guest returns, with the newline that ends it.
pub const REPLY_BYTES: usize = 256 << 10;

/// Run a command in the checkout.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exec {
    /// The bash command. It runs offline and without a terminal, and anything it starts
    /// in the background ends with it.
    pub command: String,
    /// The directory to run it in, relative to the checkout. The checkout itself when left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Seconds before the command is stopped: 120 when left out, at most 600.
    #[schemars(range(min = 1, max = 600))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
}

/// Read a text file in the checkout, its lines numbered from 1.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Read {
    /// The file, relative to the checkout.
    pub path: String,
    /// The first line to return. 1 when left out.
    #[schemars(range(min = 1))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    /// How many lines to return: at most 2000, which is also the default.
    #[schemars(range(min = 1, max = 2000))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// Write a text file in the checkout, creating it and its directories when needed and
/// replacing what it held.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Write {
    /// The file, relative to the checkout.
    pub path: String,
    /// The file's whole new content.
    pub content: String,
}

/// Replace exact text in a file in the checkout.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    /// The file, relative to the checkout.
    pub path: String,
    /// The exact text to replace, as the file holds it. Without `replaceAll` it must occur
    /// once, so include enough of the surrounding text.
    pub old_text: String,
    /// The text to put in its place.
    pub new_text: String,
    /// Replace every occurrence instead of exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_all: Option<bool>,
}

/// Search the checkout's files with a regular expression, as ripgrep does: ignored and
/// hidden files are skipped.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Search {
    /// The regular expression, in ripgrep's syntax.
    pub pattern: String,
    /// The file or directory to search, relative to the checkout. The checkout itself when
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Only search files matching this glob, such as `*.rs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glob: Option<String>,
    /// Match letters of either case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_case: Option<bool>,
}

/// How a command ended.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ran {
    /// The command's exit code, if it exited rather than being stopped.
    pub exit_code: Option<i32>,
    /// Whether the command was stopped at its time limit.
    pub timed_out: bool,
    /// What the command wrote to its output and errors, together.
    pub output: String,
    /// Whether part of the middle of the output was left out.
    pub truncated: bool,
}

/// Numbered lines of a file.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Lines {
    pub path: String,
    /// The lines, each as its number, a tab and its text.
    pub content: String,
    /// The number of the first line returned.
    pub from_line: usize,
    /// How many lines were returned.
    pub lines: usize,
    /// How many lines the file has.
    pub total_lines: usize,
    /// The returned lines that were cut at their first 2,000 characters, by number. A
    /// command reads them whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shortened_lines: Vec<usize>,
}

/// A file written.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub path: String,
    pub bytes: usize,
}

/// A file edited.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Edited {
    pub path: String,
    /// How many occurrences were replaced.
    pub replacements: usize,
}

/// Lines that matched a search.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// Matching lines as path:line:text, empty when nothing matched.
    pub matches: String,
    /// Whether part of the matches was left out.
    pub truncated: bool,
}

/// One call, as the guest reads it.
#[derive(Deserialize, Serialize)]
#[serde(tag = "tool", rename_all = "camelCase")]
pub enum Request {
    Exec(Exec),
    Read(Read),
    Write(Write),
    Edit(Edit),
    /// Only the controller can select these variants. An assigned file may
    /// not name a different file through a symbolic link or hard link.
    AssignedWrite(Write),
    AssignedEdit(Edit),
    Search(Search),
}
