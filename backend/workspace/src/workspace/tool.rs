//! One Mira workspace tool call in the checkout: the request on stdin, the result on
//! stdout. A call that cannot be carried out answers with `{"error": …}`, which the model
//! reads.
use super::{ROOT, Result};
use homelab_workspace::tool::{
    EXEC_SECONDS, EXEC_SECONDS_MAX, Edit, Edited, Exec, FILE_BYTES, Found, LINE_CHARS,
    Lines, OUTPUT_HEAD, OUTPUT_TAIL, READ_BYTES, READ_LINES, REPLY_BYTES, REQUEST_BYTES,
    Ran, Read as ReadFile, Request, SEARCH_SECONDS, Search, Write as WriteFile, Written,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{self, BufRead, Read, Write},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

type Answer<T> = std::result::Result<T, String>;

/// The caller gave the call up: the command and everything it started end.
static GIVEN_UP: AtomicBool = AtomicBool::new(false);
/// What the command started outlasted its cleanup. The helper then fails, and the host
/// ends every process in the guest.
static LEFT_RUNNING: AtomicBool = AtomicBool::new(false);

pub(super) fn run() -> Result<()> {
    // Processes the command leaves behind come to this one when their parents end, even
    // those that left its process group or session, so none outlives the call.
    // SAFETY: prctl only changes how this process's orphaned descendants are reparented.
    unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(REQUEST_BYTES as u64 + 1)
        .read_until(b'\n', &mut input)?;
    // The caller keeps the input open while it waits for the answer, and closes it when it
    // gives the call up.
    thread::spawn(|| {
        let mut rest = [0; 64];
        while matches!(io::stdin().read(&mut rest), Ok(read) if read > 0) {}
        GIVEN_UP.store(true, Ordering::SeqCst);
    });
    let reply = match serde_json::from_slice::<Request>(&input) {
        Ok(request) => answer(request).unwrap_or_else(|error| json!({"error":error})),
        // A line cut at the limit is a request larger than one call may carry.
        Err(_) if input.len() > REQUEST_BYTES && input.last() != Some(&b'\n') => {
            json!({"error":too_large()})
        }
        Err(_) => json!({"error":"The workspace tool call is invalid."}),
    };
    let mut reply = serde_json::to_vec(&reply)?;
    // The host takes no larger result. Output and reads are kept well within it, so only
    // what a call repeats, such as a very long path, can reach it.
    if reply.len() >= REPLY_BYTES {
        reply = serde_json::to_vec(
            &json!({"error":"The result is larger than one call may return."}),
        )?;
    }
    reply.push(b'\n');
    io::stdout().lock().write_all(&reply)?;
    if LEFT_RUNNING.load(Ordering::SeqCst) {
        return Err("Processes the command started kept running.".into());
    }
    Ok(())
}

/// What a call larger than one call may carry is told.
fn too_large() -> String {
    format!(
        "One call carries at most {} MiB. Write a larger file in parts, or change it in several edits.",
        REQUEST_BYTES >> 20
    )
}

fn answer(request: Request) -> Answer<Value> {
    fn value(result: impl serde::Serialize) -> Answer<Value> {
        serde_json::to_value(result).map_err(|e| e.to_string())
    }
    match request {
        Request::Exec(call) => value(exec(call)?),
        Request::Read(call) => value(read(call)?),
        Request::Write(call) => value(write(call, false)?),
        Request::Edit(call) => value(edit(call, false)?),
        Request::AssignedWrite(call) => value(write(call, true)?),
        Request::AssignedEdit(call) => value(edit(call, true)?),
        Request::Search(call) => value(search(call)?),
    }
}

/// The checkout path a call names. A path is relative to the checkout, or absolute inside
/// it, and may not leave it through `..` or through a link.
fn inside(path: &str) -> Answer<PathBuf> {
    let outside = || format!("{path} is outside the checkout {ROOT}.");
    let root = Path::new(ROOT);
    let named = Path::new(path);
    let mut out = root.to_path_buf();
    for part in named.strip_prefix(root).unwrap_or(named).components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            _ => return Err(outside()),
        }
    }
    // A link can still lead out, so the nearest part that exists must resolve inside.
    let mut existing = out.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent().ok_or_else(outside)?;
    }
    let real = existing.canonicalize().map_err(|_| outside())?;
    let base = root.canonicalize().map_err(|_| outside())?;
    if !real.starts_with(&base) {
        return Err(outside());
    }
    // A named pipe in the checkout can block a read or write indefinitely.
    let kind = real.metadata().map_err(|e| failed(path, &e))?.file_type();
    if !kind.is_file() && !kind.is_dir() {
        return Err(format!("{path} is not a regular file or directory."));
    }
    Ok(out)
}

fn failed(path: &str, error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => format!("{path} does not exist."),
        io::ErrorKind::IsADirectory => format!("{path} is a directory."),
        _ => format!("{path} could not be used: {error}."),
    }
}

/// A file's text, when it is a text file small enough to work with.
fn text(path: &str, file: &Path) -> Answer<String> {
    let mut bytes = Vec::new();
    fs::File::open(file)
        .and_then(|file| file.take(FILE_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| failed(path, &e))?;
    if bytes.len() > FILE_BYTES {
        return Err(format!(
            "{path} is larger than {} MiB. Read parts of it with a command.",
            FILE_BYTES >> 20
        ));
    }
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Err(format!("{path} is not a text file."));
    }
    String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text."))
}

/// What a process wrote, kept from its start and its end.
#[derive(Default)]
struct Output {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: usize,
}
impl Output {
    fn push(&mut self, bytes: &[u8]) {
        let room = OUTPUT_HEAD.saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        self.tail.extend(&bytes[room..]);
        let over = self.tail.len().saturating_sub(OUTPUT_TAIL);
        self.tail.drain(..over);
        self.dropped += over;
    }
    /// The output as text. Its start and its end are kept within their bytes as JSON
    /// escapes them, so control characters cannot make the result larger than the guest
    /// may return.
    fn text(self) -> (String, bool) {
        let gap = self.dropped > 0;
        let mut bytes = self.head;
        let tail = Vec::from(self.tail);
        // Without a gap the two are one stream, and a character may span them.
        let (start, end) = if gap {
            (units(&bytes), units(&tail))
        } else {
            bytes.extend(tail);
            (units(&bytes), Vec::new())
        };
        let mut size = 0;
        let kept = start
            .iter()
            .take_while(|unit| {
                size += unit.size;
                size <= OUTPUT_HEAD
            })
            .count();
        let (start, rest) = start.split_at(kept);
        let end = if gap { &end[..] } else { rest };
        let mut size = 0;
        let kept = end
            .iter()
            .rev()
            .take_while(|unit| {
                size += unit.size;
                size <= OUTPUT_TAIL
            })
            .count();
        let (cut, end) = end.split_at(end.len() - kept);
        let count = |units: &[Unit]| units.iter().map(|unit| unit.bytes).sum::<usize>();
        let dropped = self.dropped + count(cut) + if gap { count(rest) } else { 0 };
        let mut text: String = start.iter().map(|unit| unit.text).collect();
        if dropped > 0 {
            text.push_str(&format!("\n[… {dropped} bytes left out …]\n"));
        }
        text.extend(end.iter().map(|unit| unit.text));
        (text, dropped > 0)
    }
}

/// One character of output: as it is sent, its size in a JSON string, and the bytes it
/// came from.
struct Unit {
    text: char,
    size: usize,
    bytes: usize,
}

/// Output as characters, each invalid sequence as one replacement character, as
/// `String::from_utf8_lossy` reads it.
fn units(bytes: &[u8]) -> Vec<Unit> {
    let mut all = Vec::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        all.extend(chunk.valid().chars().map(|text| Unit {
            text,
            size: escaped(text),
            bytes: text.len_utf8(),
        }));
        if !chunk.invalid().is_empty() {
            all.push(Unit {
                text: char::REPLACEMENT_CHARACTER,
                size: char::REPLACEMENT_CHARACTER.len_utf8(),
                bytes: chunk.invalid().len(),
            });
        }
    }
    all
}

/// Bytes a character takes in a JSON string.
fn escaped(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        '\0'..='\u{1f}' => 6,
        _ => c.len_utf8(),
    }
}

/// How a process ended: its status, or none when it was stopped at its deadline.
struct Finished {
    status: Option<ExitStatus>,
    output: Output,
}

/// One process in /proc: its id, its parent's, its state and when it started.
struct Process {
    pid: i32,
    parent: i32,
    state: char,
    started: u64,
}

/// Every process this one can see.
fn processes() -> Vec<Process> {
    let mut all = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        // The fields follow the command name, which ends at the last parenthesis.
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some((_, rest)) = stat.rsplit_once(')') else {
            continue;
        };
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let (Some(state), Some(parent), Some(started)) = (
            fields.first().and_then(|s| s.chars().next()),
            fields.get(1).and_then(|s| s.parse().ok()),
            fields.get(19).and_then(|s| s.parse().ok()),
        ) else {
            continue;
        };
        all.push(Process {
            pid,
            parent,
            state,
            started,
        });
    }
    all
}

/// The processes descended from `root`.
fn descendants(root: i32) -> Vec<i32> {
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for process in processes() {
        children
            .entry(process.parent)
            .or_default()
            .push(process.pid);
    }
    let mut found = Vec::new();
    let mut next = vec![root];
    while let Some(pid) = next.pop() {
        for &child in children.get(&pid).into_iter().flatten() {
            found.push(child);
            next.push(child);
        }
    }
    found
}

/// End every process this one started, however it left the command's process group:
/// stop them all first, so none starts another meanwhile, then kill and reap them.
/// Whether none is left.
fn end_descendants() -> bool {
    let me = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    for _ in 0..100 {
        let all = descendants(me);
        if all.is_empty() {
            return true;
        }
        for signal in [libc::SIGSTOP, libc::SIGKILL] {
            for &pid in &all {
                // SAFETY: kill only signals; each process descends from this one.
                unsafe { libc::kill(pid, signal) };
            }
        }
        // SAFETY: waitpid reaps this process's ended children and writes through no pointer.
        while unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) } > 0 {}
        thread::sleep(Duration::from_millis(10));
    }
    descendants(me).is_empty()
}

/// End every process in the guest but init and the process that holds the guest open,
/// whatever a command left behind, also after it killed the helper of its call, which
/// runs as the same user. Each pass first stops them all with one signal, so none can
/// start another or stop this one meanwhile, then kills them.
pub(super) fn reap() -> Result<()> {
    let me = i32::try_from(std::process::id())?;
    for _ in 0..250 {
        // SAFETY: kill only signals; -1 reaches every process this one may signal except
        // init and itself.
        unsafe { libc::kill(-1, libc::SIGSTOP) };
        let all = processes();
        // The guest's own process is init's first child; processes left without a parent
        // come to init later.
        let guest = all
            .iter()
            .filter(|p| p.parent == 1)
            .min_by_key(|p| p.started)
            .map(|p| p.pid);
        let kept =
            |p: &Process| p.pid == me || Some(p.pid) == guest || Some(p.parent) == guest;
        let mut left = false;
        for process in &all {
            if process.pid != 1 && !matches!(process.state, 'Z' | 'X') && !kept(process) {
                // SAFETY: kill only signals a process of the guest.
                unsafe { libc::kill(process.pid, libc::SIGKILL) };
                left = true;
            }
        }
        for process in all.iter().filter(|p| p.pid != me && kept(p)) {
            // SAFETY: kill only signals the guest's own process, which the pass stopped.
            unsafe { libc::kill(process.pid, libc::SIGCONT) };
        }
        if !left {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err("Processes in the workspace kept running.".into())
}

/// Run `command` in a process group of its own, its output and errors together, until it
/// ends, `seconds` pass or the caller gives the call up. Everything it started ends with
/// it, so nothing it left running keeps working or holds the output open.
fn bounded(command: &mut Command, seconds: u64) -> Answer<Finished> {
    let fail = |error: io::Error| format!("The command could not start: {error}.");
    let (mut reader, writer) = io::pipe().map_err(fail)?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(writer.try_clone().map_err(fail)?)
        .stderr(writer)
        .process_group(0)
        .spawn()
        .map_err(fail)?;
    // The command keeps its copies of the pipe; drop this side's so the output ends.
    drop(std::mem::replace(command, Command::new("/bin/true")));
    let group =
        i32::try_from(child.id()).map_err(|_| "The command has no process ID.")?;
    let collect = thread::spawn(move || {
        let mut output = Output::default();
        let mut buffer = [0; 8192];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 {
                break;
            }
            output.push(&buffer[..read]);
        }
        output
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline && !GIVEN_UP.load(Ordering::SeqCst) => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => break None,
        }
    };
    // SAFETY: kill only signals; the group is the one the command was started in.
    unsafe { libc::kill(-group, libc::SIGKILL) };
    if status.is_none() {
        let _ = child.wait();
    }
    // A process that keeps starting others between passes can outlast them. It may still
    // hold the output open, so the call ends without it.
    if !end_descendants() {
        LEFT_RUNNING.store(true, Ordering::SeqCst);
        return Err(
            "Processes the command started kept starting others, so every process in the workspace is being ended.".into(),
        );
    }
    let output = collect
        .join()
        .map_err(|_| "The command's output could not be read.")?;
    if GIVEN_UP.load(Ordering::SeqCst) {
        return Err("The call was given up, and its command stopped.".into());
    }
    Ok(Finished { status, output })
}

fn exec(call: Exec) -> Answer<Ran> {
    let cwd = call.cwd.as_deref().unwrap_or(".");
    let dir = inside(cwd)?;
    if !dir.is_dir() {
        return Err(format!("{cwd} is not a directory in the checkout."));
    }
    let seconds = call
        .timeout_seconds
        .unwrap_or(EXEC_SECONDS)
        .clamp(1, EXEC_SECONDS_MAX);
    let ran = bounded(
        Command::new("/bin/bash")
            .args(["-c", &call.command])
            .current_dir(dir),
        seconds,
    )?;
    let (output, truncated) = ran.output.text();
    Ok(Ran {
        exit_code: ran.status.and_then(|s| s.code()),
        timed_out: ran.status.is_none(),
        output,
        truncated,
    })
}

fn read(call: ReadFile) -> Answer<Lines> {
    let content = text(&call.path, &inside(&call.path)?)?;
    let from = call.offset.unwrap_or(1).max(1);
    let limit = call.limit.unwrap_or(READ_LINES).clamp(1, READ_LINES);
    let mut numbered = String::new();
    let mut size = 0;
    let mut shown = 0;
    let mut shortened = Vec::new();
    for (index, line) in content.lines().enumerate().skip(from - 1).take(limit) {
        let cut = line.char_indices().nth(LINE_CHARS).map(|(end, _)| end);
        let entry = format!("{:>6}\t{}\n", index + 1, &line[..cut.unwrap_or(line.len())]);
        let cost = entry.chars().map(escaped).sum::<usize>();
        if size + cost > READ_BYTES {
            break;
        }
        size += cost;
        numbered.push_str(&entry);
        shown += 1;
        if cut.is_some() {
            shortened.push(index + 1);
        }
    }
    Ok(Lines {
        total_lines: content.lines().count(),
        path: call.path,
        content: numbered,
        from_line: from,
        lines: shown,
        shortened_lines: shortened,
    })
}

/// Each checkout executes one call at a time. Check the actual path in the
/// guest during that call, including existing parents of a new file.
fn destination(path: &str, assigned: bool) -> Answer<PathBuf> {
    if !assigned {
        return inside(path);
    }
    if !homelab_workspace::repo_path(path) {
        return Err("An assigned file needs an exact repository path.".into());
    }
    let mut file = PathBuf::from(ROOT);
    for part in path.split('/') {
        file.push(part);
        match fs::symlink_metadata(&file) {
            Ok(meta) if meta.is_dir() || (meta.is_file() && meta.nlink() == 1) => {}
            Ok(_) => {
                return Err(format!("{path} must name a regular file without links."));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => break,
            Err(err) => return Err(failed(path, &err)),
        }
    }
    Ok(Path::new(ROOT).join(path))
}

fn write(call: WriteFile, assigned: bool) -> Answer<Written> {
    let file = destination(&call.path, assigned)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| failed(&call.path, &e))?;
    }
    fs::write(&file, call.content.as_bytes()).map_err(|e| failed(&call.path, &e))?;
    Ok(Written {
        bytes: call.content.len(),
        path: call.path,
    })
}

fn edit(call: Edit, assigned: bool) -> Answer<Edited> {
    if call.old_text.is_empty() {
        return Err("Give the text to replace.".into());
    }
    let file = destination(&call.path, assigned)?;
    let content = text(&call.path, &file)?;
    let found = content.matches(&call.old_text).count();
    if found == 0 {
        return Err(format!("The text to replace is not in {}.", call.path));
    }
    if found > 1 && call.replace_all != Some(true) {
        return Err(format!(
            "The text to replace occurs {found} times in {}. Include more of the text around it, or set replaceAll.",
            call.path
        ));
    }
    // Check expansion before allocating. Even a short input can repeat many times.
    let growth = call.new_text.len().saturating_sub(call.old_text.len());
    if growth > (FILE_BYTES - content.len()) / found {
        return Err(format!(
            "The edited file would be larger than {} MiB.",
            FILE_BYTES >> 20
        ));
    }
    let changed = content.replace(&call.old_text, &call.new_text);
    fs::write(&file, changed).map_err(|e| failed(&call.path, &e))?;
    Ok(Edited {
        path: call.path,
        replacements: found,
    })
}

fn search(call: Search) -> Answer<Found> {
    let mut command = Command::new("/usr/local/bin/rg");
    command
        .current_dir(ROOT)
        .args(["--line-number", "--no-heading", "--color", "never"])
        .args(["--max-columns", "400", "--max-columns-preview"]);
    if call.ignore_case == Some(true) {
        command.arg("--ignore-case");
    }
    if let Some(glob) = &call.glob {
        command.arg("--glob").arg(glob);
    }
    command.arg("--regexp").arg(&call.pattern);
    if let Some(path) = &call.path {
        let target = inside(path)?;
        let relative = target.strip_prefix(ROOT).unwrap_or(&target);
        command.arg("--").arg(if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        });
    }
    let ran = bounded(&mut command, SEARCH_SECONDS)?;
    let (output, truncated) = ran.output.text();
    match ran.status.and_then(|s| s.code()) {
        Some(0) => Ok(Found {
            matches: output,
            truncated,
        }),
        Some(1) => Ok(Found {
            matches: String::new(),
            truncated: false,
        }),
        Some(_) => Err(output.trim().to_owned()),
        None => Err(format!(
            "The search did not finish within {SEARCH_SECONDS} seconds. Narrow it with a path or a glob."
        )),
    }
}
