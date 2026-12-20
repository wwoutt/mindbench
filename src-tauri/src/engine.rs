// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Mindbench's own engine (docs/own-engine.md): the tools an AI can use on this
// computer when Lumo Code isn't there. The loop that asks the AI and runs these is
// src/lib/direct.ts; this side does the work, so the web view never gets direct file
// access. Every path stays inside the project folder (symbolic links too) and secret
// files are refused, as in guard.rs. Reading (step 2), changing files (step 3) and
// running commands (step 4); whether a call may go ahead (the mode, the user's OK)
// is decided in direct.ts, and risky commands also need the guard's approval here.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Characters of tool output the AI gets at most; the rest is cut with a note.
const MAX_OUT: usize = 20_000;
/// Lines `read_file` gives when no limit is asked.
const READ_LINES: usize = 2_000;
/// Files bigger than this aren't read or searched.
const MAX_FILE: u64 = 2_000_000;
/// Folders not walked when finding or searching (they are still listed).
const SKIP_DIRS: [&str; 16] = [
    ".git", "node_modules", "target", "dist", "build", ".venv", "venv", "__pycache__", ".next", ".nuxt", ".cache", ".gradle",
    ".idea", ".svelte-kit", "coverage", ".tox",
];

/// `p` inside the project folder `root`, as it really is on disk.
fn resolve(root: &Path, p: &str) -> Result<PathBuf, String> {
    let p = p.trim();
    let p = if p.is_empty() { "." } else { p };
    let root = fs::canonicalize(root).map_err(|e| format!("project folder: {e}"))?;
    let joined = if Path::new(p).is_absolute() { PathBuf::from(p) } else { root.join(p) };
    let real = fs::canonicalize(&joined).map_err(|_| format!("not found: {p}"))?;
    if !real.starts_with(&root) {
        return Err(format!("outside the project folder, not allowed: {p}"));
    }
    if crate::guard::is_secret_path(p) || crate::guard::is_secret_path(&real.to_string_lossy()) {
        return Err(format!("a secret file (keys, passwords), not read: {p}"));
    }
    Ok(real)
}

/// Where `p` would be inside `root`, for a file that may not exist yet: the folders
/// that do exist are followed as they really are (symbolic links too), so the file
/// can't end up outside the project. Nothing in `.git`, no secret files.
fn resolve_new(root: &Path, p: &str) -> Result<PathBuf, String> {
    use std::path::Component;
    let p = p.trim();
    if p.is_empty() {
        return Err("path is missing".into());
    }
    let root = fs::canonicalize(root).map_err(|e| format!("project folder: {e}"))?;
    let joined = if Path::new(p).is_absolute() { PathBuf::from(p) } else { root.join(p) };
    let mut plain = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            c => plain.push(c),
        }
    }
    // The deepest part that exists, as it really is, plus the rest.
    let mut base = plain.clone();
    let mut rest = Vec::new();
    while !base.exists() {
        let Some(name) = base.file_name().map(|n| n.to_os_string()) else { break };
        rest.push(name);
        base.pop();
    }
    let mut real = fs::canonicalize(&base).map_err(|e| e.to_string())?;
    for name in rest.iter().rev() {
        real.push(name);
    }
    if !real.starts_with(&root) || real == root {
        return Err(format!("outside the project folder, not allowed: {p}"));
    }
    if real.strip_prefix(&root).is_ok_and(|r| r.components().any(|c| c.as_os_str() == ".git")) {
        return Err(format!("inside .git, not allowed: {p}"));
    }
    if crate::guard::is_secret_path(p) || crate::guard::is_secret_path(&real.to_string_lossy()) {
        return Err(format!("a secret file (keys, passwords), not changed: {p}"));
    }
    Ok(real)
}

/// What a tool gives back: text for the AI and, for a change, the file before and
/// after (an ACP diff, so the chat shows it and Changes can undo it).
#[derive(Serialize, Debug, PartialEq)]
pub struct Output {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<Diff>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    /// The whole path.
    pub path: String,
    /// The file before; none for a new file.
    pub old_text: Option<String>,
    pub new_text: String,
}

impl From<String> for Output {
    fn from(text: String) -> Self {
        Output { text, diff: None }
    }
}

/// The text of the file at `file` before a change, none when it doesn't exist yet.
fn before_change(file: &Path) -> Result<Option<String>, String> {
    if !file.exists() {
        return Ok(None);
    }
    if file.is_dir() {
        return Err("this is a folder".into());
    }
    text_of(file).map(Some).map_err(|e| format!("can't change this file: {e}"))
}

fn write_file(root: &Path, args: &Value, apply: bool) -> Result<Output, String> {
    let p = str_arg(args, "path").ok_or("path is missing")?;
    let content = args.get("content").and_then(Value::as_str).ok_or("content is missing")?;
    let file = resolve_new(root, p)?;
    let old = before_change(&file)?;
    if old.as_deref() == Some(content) {
        return Err(format!("{p} already has exactly this content"));
    }
    if apply {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&file, content).map_err(|e| e.to_string())?;
    }
    let lines = content.lines().count();
    let what = if old.is_some() { "Wrote" } else { "Created" };
    Ok(Output {
        text: format!("{what} {} ({lines} lines)", rel(root, &file)),
        diff: Some(Diff { path: file.to_string_lossy().into_owned(), old_text: old, new_text: content.to_string() }),
    })
}

fn edit_file(root: &Path, args: &Value, apply: bool) -> Result<Output, String> {
    let p = str_arg(args, "path").ok_or("path is missing")?;
    let old_text = args.get("old_text").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("old_text is missing")?;
    let new_text = args.get("new_text").and_then(Value::as_str).ok_or("new_text is missing")?;
    if old_text == new_text {
        return Err("old_text and new_text are the same: nothing changes".into());
    }
    let file = resolve_new(root, p)?;
    let before = before_change(&file)?.ok_or_else(|| format!("not found: {p} (use write_file for a new file)"))?;
    // Windows line ends in the file, plain ones from the AI.
    let (old_t, new_t) = if !before.contains(old_text) && before.contains("\r\n") {
        (old_text.replace("\r\n", "\n").replace('\n', "\r\n"), new_text.replace("\r\n", "\n").replace('\n', "\r\n"))
    } else {
        (old_text.to_string(), new_text.to_string())
    };
    let count = before.matches(&old_t).count();
    if count == 0 {
        return Err(format!("old_text wasn't found in {p}. Read the file again and copy the text exactly, spaces and indentation included."));
    }
    let all = bool_arg(args, "replace_all");
    if count > 1 && !all {
        return Err(format!("old_text appears {count} times in {p}: add lines around it so it appears once, or set replace_all to true"));
    }
    let after = if all { before.replace(&old_t, &new_t) } else { before.replacen(&old_t, &new_t, 1) };
    if apply {
        fs::write(&file, &after).map_err(|e| e.to_string())?;
    }
    let n = if all { count } else { 1 };
    Ok(Output {
        text: format!("Edited {}: {n} replacement{}", rel(root, &file), if n == 1 { "" } else { "s" }),
        diff: Some(Diff { path: file.to_string_lossy().into_owned(), old_text: Some(before), new_text: after }),
    })
}

/// How a command runs: its id (to stop it), whether the guard is on, and where its
/// output goes while it runs.
pub struct Ctx<'a> {
    pub id: &'a str,
    pub guard: bool,
    pub on_out: &'a (dyn Fn(&str) + Sync),
}

impl Ctx<'_> {
    /// No id, guard on, output only at the end (tests, the dev bridge).
    pub fn quiet() -> Ctx<'static> {
        Ctx { id: "", guard: true, on_out: &|_| {} }
    }
}

/// Seconds a command may take when the AI says nothing, and at most.
const COMMAND_SECS: u64 = 120;
const COMMAND_MAX_SECS: u64 = 600;

static STOP: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn take_stop(id: &str) -> bool {
    !id.is_empty() && STOP.lock().unwrap().as_mut().is_some_and(|s| s.remove(id))
}

/// Stops command `id` (Stop in the app).
/// Files with instructions for AI agents that a project may have, read in this order.
const INSTRUCTION_FILES: [&str; 3] = ["AGENTS.md", "LUMO.md", "CLAUDE.md"];
/// At most this much of one instructions file.
const INSTRUCTIONS_MAX: usize = 32_000;

#[derive(Serialize, Debug, PartialEq)]
pub struct Instructions {
    /// Relative to the project folder ("../AGENTS.md" for the repository's own).
    pub path: String,
    pub text: String,
}

/// What the own engine tells the AI about the project: its instruction files
/// (`AGENTS.md`, `LUMO.md`, `CLAUDE.md`), from the repository root down to the
/// project folder, so the closest come last; and the guard's rules.
#[derive(Serialize)]
pub struct Context {
    pub files: Vec<Instructions>,
    pub rules: &'static str,
}

pub fn context(cwd: &Path) -> Context {
    // The folders from the project up to its repository root (the one with .git),
    // at most four up; without a repository only the project folder.
    let mut dirs = vec![cwd.to_path_buf()];
    if !cwd.join(".git").exists() {
        let mut d = cwd.parent();
        for _ in 0..4 {
            let Some(p) = d else { break };
            dirs.push(p.to_path_buf());
            if p.join(".git").exists() {
                break;
            }
            d = p.parent();
        }
        if !dirs.last().is_some_and(|d| d.join(".git").exists()) {
            dirs.truncate(1);
        }
    }
    let mut files = Vec::new();
    for (up, dir) in dirs.iter().enumerate().rev() {
        for name in INSTRUCTION_FILES {
            let p = dir.join(name);
            if !p.is_file() {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let mut cut: String = text.chars().take(INSTRUCTIONS_MAX).collect();
            if cut.len() < text.len() {
                cut.push_str("\n[…]");
            }
            let text = cut;
            files.push(Instructions { path: format!("{}{name}", "../".repeat(up)), text });
        }
    }
    Context { files, rules: crate::guard::RULES }
}

#[tauri::command]
pub fn engine_context(cwd: String) -> Context {
    context(Path::new(&cwd))
}

#[tauri::command]
pub fn engine_cancel(id: String) {
    STOP.lock().unwrap().get_or_insert_with(HashSet::new).insert(id);
}

/// Ends the command and everything it started.
pub(crate) fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill").args(["-TERM", "--", &group]).stderr(Stdio::null()).status();
        std::thread::sleep(Duration::from_millis(300));
        let _ = Command::new("kill").args(["-KILL", "--", &group]).stderr(Stdio::null()).status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Output for the AI: the start and the end when it is long.
fn cut_middle(out: &str) -> String {
    if out.len() <= MAX_OUT {
        return out.to_string();
    }
    let mut head = 6_000;
    while !out.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = out.len() - (MAX_OUT - 6_000);
    while !out.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}
[… {} characters cut …]
{}", &out[..head], tail - head, &out[tail..])
}

fn run_command(root: &Path, args: &Value, ctx: &Ctx) -> Result<String, String> {
    let cmd = str_arg(args, "command").ok_or("command is missing")?;
    let secs = num_arg(args, "timeout").map(|s| s as u64).unwrap_or(COMMAND_SECS).clamp(1, COMMAND_MAX_SECS);
    let root = fs::canonicalize(root).map_err(|e| format!("project folder: {e}"))?;
    if ctx.guard {
        if let Some(h) = crate::guard::check(Some("bash__run"), args, &root) {
            if !crate::guard::approved(args) {
                return Err(crate::guard::held_back(&h));
            }
        }
    }
    #[cfg(windows)]
    let mut command = {
        // cmd.exe has its own quoting: give it the line as it is.
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/D /S /C \"{cmd}\""));
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    command
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Nothing that waits for a person: no pager, no password prompt.
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| format!("couldn't start the command: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let readers: Vec<_> = [child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>)]
        .into_iter()
        .flatten()
        .map(|pipe| {
            let tx = tx.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                let mut r = std::io::BufReader::new(pipe);
                let mut line = Vec::new();
                while r.read_until(b'\n', &mut line).map(|n| n > 0).unwrap_or(false) {
                    let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
                    line.clear();
                }
            })
        })
        .collect();
    drop(tx);
    let start = Instant::now();
    let mut out = String::new();
    let mut ended: Option<String> = None;
    let mut status = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(piece) => {
                (ctx.on_out)(&piece);
                // Keep the start and a generous end; cut_middle trims the rest.
                if out.len() < 4 * MAX_OUT {
                    out.push_str(&piece);
                } else {
                    out.push_str(&piece);
                    let drop_to = out.len() - 2 * MAX_OUT;
                    let mut at = drop_to.max(8_000);
                    while !out.is_char_boundary(at) {
                        at += 1;
                    }
                    out.replace_range(8_000.min(at)..at, "");
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // Both pipes closed: the command is done (or about to be).
                if status.is_none() {
                    status = child.wait().ok();
                }
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if status.is_none() {
            status = child.try_wait().ok().flatten();
        }
        let stop = if take_stop(ctx.id) {
            Some("[stopped by the user]".to_string())
        } else if start.elapsed() > Duration::from_secs(secs) {
            Some(format!("[stopped: took longer than {secs} s; for a long task pass a bigger timeout (at most {COMMAND_MAX_SECS})]"))
        } else {
            None
        };
        if let Some(why) = stop {
            kill_tree(&mut child);
            ended = Some(why);
            status = child.wait().ok();
            // Whatever is still in the pipes.
            while let Ok(piece) = rx.recv_timeout(Duration::from_millis(200)) {
                out.push_str(&piece);
            }
            break;
        }
    }
    for r in readers {
        if ended.is_none() {
            let _ = r.join();
        }
    }
    let mut text = cut_middle(out.trim_end());
    if text.is_empty() {
        text = "(no output)".into();
    }
    match (ended, status.and_then(|s| s.code())) {
        (Some(why), _) => Ok(format!("{text}
{why}")),
        (None, Some(code)) => Ok(format!("{text}
[exit code {code}]")),
        (None, None) => Ok(format!("{text}
[ended by a signal]")),
    }
}

/// `path` relative to `root`, with `/`.
fn rel(root: &Path, path: &Path) -> String {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let r = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    if r.is_empty() {
        ".".into()
    } else {
        r
    }
}

/// The text of a file, or why not: too big, not text.
fn text_of(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err("this is a folder: use list_dir".into());
    }
    if meta.len() > MAX_FILE {
        return Err(format!("too big to read ({} MB)", meta.len() / 1_000_000));
    }
    let mut bytes = Vec::new();
    fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Err("not a text file".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Cuts tool output at `MAX_OUT` characters, with a note.
fn cut(mut out: String, hint: &str) -> String {
    if out.len() > MAX_OUT {
        let mut at = MAX_OUT;
        while !out.is_char_boundary(at) {
            at -= 1;
        }
        out.truncate(at);
        out.push_str(&format!("\n[… cut off here; {hint}]"));
    }
    out
}

fn str_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// A number argument; AIs sometimes send it as text.
fn num_arg(args: &Value, name: &str) -> Option<usize> {
    match args.get(name)? {
        Value::Number(n) => n.as_u64().map(|n| n as usize),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn bool_arg(args: &Value, name: &str) -> bool {
    match args.get(name) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true",
        _ => false,
    }
}

fn read_file(root: &Path, args: &Value) -> Result<String, String> {
    let p = str_arg(args, "path").ok_or("path is missing")?;
    let text = text_of(&resolve(root, p)?)?;
    let lines: Vec<&str> = text.lines().collect();
    let from = num_arg(args, "offset").unwrap_or(1).max(1);
    let count = num_arg(args, "limit").unwrap_or(READ_LINES).max(1);
    if lines.is_empty() {
        return Ok("(empty file)".into());
    }
    if from > lines.len() {
        return Err(format!("the file has only {} lines", lines.len()));
    }
    let end = (from - 1 + count).min(lines.len());
    let mut out = String::new();
    for (i, line) in lines[from - 1..end].iter().enumerate() {
        // No padding before the number: it was a token a line.
        out.push_str(&format!("{}\t{line}\n", from + i));
    }
    if end < lines.len() {
        out.push_str(&format!("[… {} more lines; read on with offset={}]", lines.len() - end, end + 1));
    }
    Ok(cut(out, "read a smaller part with offset and limit"))
}

fn list_dir(root: &Path, args: &Value) -> Result<String, String> {
    let dir = resolve(root, str_arg(args, "path").unwrap_or("."))?;
    if !dir.is_dir() {
        return Err("not a folder".into());
    }
    let mut entries: Vec<(bool, String)> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().into_owned()))
        .filter(|(_, name)| name != ".git")
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let total = entries.len();
    let mut out = format!("{}:\n", rel(root, &dir));
    for (is_dir, name) in entries.iter().take(500) {
        out.push_str(name);
        out.push_str(if *is_dir { "/\n" } else { "\n" });
    }
    if total > 500 {
        out.push_str(&format!("[… and {} more]", total - 500));
    }
    if total == 0 {
        out.push_str("(empty)");
    }
    Ok(out)
}

/// The files under `dir`, skipping build and package folders.
fn files_under(dir: &Path) -> impl Iterator<Item = PathBuf> {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !(e.file_type().is_dir() && SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref())))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| !crate::guard::is_secret_path(&p.to_string_lossy()))
}

/// A glob as a regular expression: `**` any folders, `*` and `?` within a name,
/// `{a,b}` either.
fn glob_regex(glob: &str) -> Result<regex::Regex, String> {
    let mut re = String::from("^");
    let mut chars = glob.trim().trim_start_matches("./").chars().peekable();
    let mut braces = 0;
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                if chars.peek() == Some(&'/') {
                    chars.next();
                    re.push_str("(?:.*/)?");
                } else {
                    re.push_str(".*");
                }
            }
            '*' => re.push_str("[^/]*"),
            '?' => re.push_str("[^/]"),
            '{' => {
                braces += 1;
                re.push_str("(?:");
            }
            '}' if braces > 0 => {
                braces -= 1;
                re.push(')');
            }
            ',' if braces > 0 => re.push('|'),
            c => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    re.push('$');
    regex::Regex::new(&re).map_err(|e| format!("bad pattern: {e}"))
}

/// Whether `path` (relative, with `/`) fits `glob`; a glob without `/` is about the
/// file name, in any folder.
fn glob_fits(glob: &regex::Regex, plain_name: bool, path: &str) -> bool {
    if plain_name {
        glob.is_match(path.rsplit('/').next().unwrap_or(path))
    } else {
        glob.is_match(path)
    }
}

fn find_files(root: &Path, args: &Value) -> Result<String, String> {
    let pattern = str_arg(args, "pattern").ok_or("pattern is missing")?;
    let base = resolve(root, str_arg(args, "path").unwrap_or("."))?;
    let glob = glob_regex(pattern)?;
    let plain = !pattern.contains('/');
    let found: Vec<String> = files_under(&base)
        .map(|p| rel(&base, &p))
        .filter(|r| glob_fits(&glob, plain, r))
        .map(|r| if base == fs::canonicalize(root).unwrap_or_default() { r } else { format!("{}/{r}", rel(root, &base)) })
        .collect();
    if found.is_empty() {
        return Ok(format!("no files match {pattern}"));
    }
    let mut out = found.iter().take(300).cloned().collect::<Vec<_>>().join("\n");
    if found.len() > 300 {
        out.push_str(&format!("\n[… and {} more; use a narrower pattern]", found.len() - 300));
    }
    Ok(out)
}

fn search(root: &Path, args: &Value) -> Result<String, String> {
    let query = args.get("query").and_then(Value::as_str).filter(|q| !q.is_empty()).ok_or("query is missing")?;
    let base = resolve(root, str_arg(args, "path").unwrap_or("."))?;
    let pattern = if bool_arg(args, "regex") { query.to_string() } else { regex::escape(query) };
    let re = regex::RegexBuilder::new(&pattern)
        .case_insensitive(!bool_arg(args, "case_sensitive"))
        .build()
        .map_err(|e| format!("bad regular expression: {e}"))?;
    let include = str_arg(args, "include").map(|g| glob_regex(g).map(|r| (r, !g.contains('/')))).transpose()?;
    let files: Vec<PathBuf> = if base.is_file() { vec![base.clone()] } else { files_under(&base).collect() };
    let mut out = String::new();
    let mut hits = 0;
    for file in files {
        let r = rel(root, &file);
        if include.as_ref().is_some_and(|(g, plain)| !glob_fits(g, *plain, &r)) {
            continue;
        }
        let Ok(text) = text_of(&file) else { continue };
        for (n, line) in text.lines().enumerate() {
            if !re.is_match(line) {
                continue;
            }
            hits += 1;
            if hits <= 200 {
                let shown: String = line.trim().chars().take(300).collect();
                out.push_str(&format!("{r}:{}: {shown}\n", n + 1));
            }
        }
    }
    if hits == 0 {
        return Ok(format!("no matches for {query}"));
    }
    if hits > 200 {
        out.push_str(&format!("[… {} matches in all; the first 200 shown. Narrow it with path or include]", hits));
    }
    Ok(cut(out, "narrow the search with path or include"))
}

/// Runs tool `name` with `args` (the AI's JSON) in the project folder `root`; the
/// text goes back to the AI. An error is the AI's to read too.
pub fn run(root: &Path, name: &str, args: &Value) -> Result<Output, String> {
    run_as(root, name, args, true, &Ctx::quiet())
}

/// `run`, or with `apply` false only what a change would do (to ask the user with
/// the diff first): nothing is written.
pub fn run_as(root: &Path, name: &str, args: &Value, apply: bool, ctx: &Ctx) -> Result<Output, String> {
    match name {
        "run_command" if !apply => Ok(Output::from(String::new())),
        "run_command" => run_command(root, args, ctx).map(Output::from),
        "read_file" => read_file(root, args).map(Output::from),
        "list_dir" => list_dir(root, args).map(Output::from),
        "find_files" => find_files(root, args).map(Output::from),
        "search" => search(root, args).map(Output::from),
        "write_file" => write_file(root, args, apply),
        "edit_file" => edit_file(root, args, apply),
        _ => Err(format!("unknown tool: {name}")),
    }
}

#[derive(Serialize, Clone)]
struct OutputPiece<'a> {
    id: &'a str,
    text: &'a str,
}

/// One tool call of the own engine; with `preview` only what it would change. A
/// command's output comes in as "engine-output" events {id, text} while it runs;
/// `guard`: the guard setting (risky commands need the user's approval).
#[tauri::command]
pub async fn engine_tool(
    app: tauri::AppHandle,
    cwd: String,
    name: String,
    args: Value,
    preview: Option<bool>,
    id: Option<String>,
    guard: Option<bool>,
) -> Result<Output, String> {
    use tauri::Emitter;
    let apply = !preview.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let id = id.unwrap_or_default();
        take_stop(&id);
        let on_out = |text: &str| {
            let _ = app.emit("engine-output", OutputPiece { id: &id, text });
        };
        let ctx = Ctx { id: &id, guard: guard.unwrap_or(true), on_out: &on_out };
        run_as(Path::new(&cwd), &name, &args, apply, &ctx)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A small project in a temporary folder.
    fn project() -> PathBuf {
        let root = std::env::temp_dir().join(format!("mindbench-engine-{}-{}", std::process::id(), rand_tag()));
        for (p, text) in [
            ("src/main.rs", "fn main() {\n    println!(\"hallo\");\n}\n"),
            ("src/lib/util.ts", "export const TODO = 1;\n// todo: later\n"),
            ("README.md", "# Test\n"),
            (".env", "API_KEY=secret_test_value\n"),
            ("node_modules/x/index.js", "todo in a package\n"),
        ] {
            let f = root.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap();
        }
        fs::write(root.join("logo.png"), [137u8, 80, 78, 71, 0, 0, 1]).unwrap();
        root
    }

    /// A tool's text, as the AI gets it.
    fn txt(root: &Path, name: &str, args: &Value) -> Result<String, String> {
        run(root, name, args).map(|o| o.text)
    }

    fn rand_tag() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64
    }

    #[test]
    fn reads_files_with_line_numbers() {
        let root = project();
        let out = txt(&root, "read_file", &json!({ "path": "src/main.rs" })).unwrap();
        assert_eq!(out, "1\tfn main() {\n2\t    println!(\"hallo\");\n3\t}\n");
        let part = txt(&root, "read_file", &json!({ "path": "src/main.rs", "offset": "2", "limit": 1 })).unwrap();
        assert_eq!(part, "2\t    println!(\"hallo\");\n[… 1 more lines; read on with offset=3]");
        assert!(txt(&root, "read_file", &json!({ "path": "logo.png" })).unwrap_err().contains("not a text file"));
        assert!(txt(&root, "read_file", &json!({ "path": "src" })).unwrap_err().contains("folder"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn stays_inside_the_project_and_away_from_secrets() {
        let root = project();
        for p in ["../../etc/passwd", "/etc/passwd", "~/.bashrc", "src/../../x"] {
            let e = txt(&root, "read_file", &json!({ "path": p })).unwrap_err();
            assert!(e.contains("outside the project") || e.contains("not found"), "{p}: {e}");
        }
        assert!(txt(&root, "read_file", &json!({ "path": ".env" })).unwrap_err().contains("secret"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", root.join("etc-link")).unwrap();
            assert!(txt(&root, "read_file", &json!({ "path": "etc-link/hostname" })).unwrap_err().contains("outside the project"));
            assert!(txt(&root, "list_dir", &json!({ "path": "etc-link" })).unwrap_err().contains("outside the project"));
        }
        // Searching doesn't show secret files either.
        let out = txt(&root, "search", &json!({ "query": "secret_test_value" })).unwrap();
        assert_eq!(out, "no matches for secret_test_value");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn lists_folders_first() {
        let root = project();
        let out = txt(&root, "list_dir", &json!({})).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], ".:");
        assert_eq!(&lines[1..3], ["node_modules/", "src/"]);
        assert!(lines.contains(&"README.md") && lines.contains(&".env"));
        assert_eq!(txt(&root, "list_dir", &json!({ "path": "src" })).unwrap(), "src:\nlib/\nmain.rs\n");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn finds_files_by_pattern() {
        let root = project();
        assert_eq!(txt(&root, "find_files", &json!({ "pattern": "*.ts" })).unwrap(), "src/lib/util.ts");
        assert_eq!(txt(&root, "find_files", &json!({ "pattern": "src/**/*.{rs,ts}" })).unwrap(), "src/lib/util.ts\nsrc/main.rs");
        assert_eq!(txt(&root, "find_files", &json!({ "pattern": "*.rs", "path": "src" })).unwrap(), "src/main.rs");
        assert_eq!(txt(&root, "find_files", &json!({ "pattern": "*.js" })).unwrap(), "no files match *.js", "node_modules is skipped");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn searches_text_in_files() {
        let root = project();
        let out = txt(&root, "search", &json!({ "query": "todo" })).unwrap();
        assert_eq!(out, "src/lib/util.ts:1: export const TODO = 1;\nsrc/lib/util.ts:2: // todo: later\n");
        let exact = txt(&root, "search", &json!({ "query": "TODO", "case_sensitive": true })).unwrap();
        assert_eq!(exact, "src/lib/util.ts:1: export const TODO = 1;\n");
        let re = txt(&root, "search", &json!({ "query": "fn \\w+\\(", "regex": true, "include": "*.rs" })).unwrap();
        assert_eq!(re, "src/main.rs:1: fn main() {\n");
        assert!(txt(&root, "search", &json!({ "query": "(", "regex": true })).unwrap_err().contains("bad regular expression"));
        assert!(txt(&root, "nonsense", &json!({})).unwrap_err().contains("unknown tool"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn writes_new_and_existing_files() {
        let root = project();
        let out = run(&root, "write_file", &json!({ "path": "src/new/mod.rs", "content": "pub fn a() {}\n" })).unwrap();
        assert_eq!(out.text, "Created src/new/mod.rs (1 lines)");
        let d = out.diff.unwrap();
        assert!(d.path.ends_with("/src/new/mod.rs") && d.old_text.is_none() && d.new_text == "pub fn a() {}\n");
        assert_eq!(fs::read_to_string(root.join("src/new/mod.rs")).unwrap(), "pub fn a() {}\n");
        let again = run(&root, "write_file", &json!({ "path": "README.md", "content": "# Nieuw\n" })).unwrap();
        assert_eq!(again.text, "Wrote README.md (1 lines)");
        assert_eq!(again.diff.unwrap().old_text.as_deref(), Some("# Test\n"));
        assert!(txt(&root, "write_file", &json!({ "path": "README.md", "content": "# Nieuw\n" })).unwrap_err().contains("already has"));
        assert!(txt(&root, "write_file", &json!({ "path": "logo.png", "content": "x" })).unwrap_err().contains("not a text file"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn edits_one_exact_piece() {
        let root = project();
        let out = run(&root, "edit_file", &json!({ "path": "src/main.rs", "old_text": "\"hallo\"", "new_text": "\"dag\"" })).unwrap();
        assert_eq!(out.text, "Edited src/main.rs: 1 replacement");
        let d = out.diff.unwrap();
        assert_eq!(d.old_text.as_deref(), Some("fn main() {\n    println!(\"hallo\");\n}\n"));
        assert_eq!(d.new_text, "fn main() {\n    println!(\"dag\");\n}\n");
        assert!(txt(&root, "edit_file", &json!({ "path": "src/main.rs", "old_text": "hallo", "new_text": "x" })).unwrap_err().contains("wasn't found"));
        fs::write(root.join("twice.txt"), "a\na\n").unwrap();
        assert!(txt(&root, "edit_file", &json!({ "path": "twice.txt", "old_text": "a", "new_text": "b" })).unwrap_err().contains("appears 2 times"));
        assert_eq!(txt(&root, "edit_file", &json!({ "path": "twice.txt", "old_text": "a", "new_text": "b", "replace_all": true })).unwrap(), "Edited twice.txt: 2 replacements");
        assert_eq!(fs::read_to_string(root.join("twice.txt")).unwrap(), "b\nb\n");
        // A file with Windows line ends, the AI's text with plain ones.
        fs::write(root.join("win.txt"), "een\r\ntwee\r\n").unwrap();
        txt(&root, "edit_file", &json!({ "path": "win.txt", "old_text": "een\ntwee", "new_text": "een\ndrie" })).unwrap();
        assert_eq!(fs::read_to_string(root.join("win.txt")).unwrap(), "een\r\ndrie\r\n");
        assert!(txt(&root, "edit_file", &json!({ "path": "nieuw.txt", "old_text": "a", "new_text": "b" })).unwrap_err().contains("use write_file"));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_preview_writes_nothing() {
        let root = project();
        let p = run_as(&root, "edit_file", &json!({ "path": "src/main.rs", "old_text": "hallo", "new_text": "dag" }), false, &Ctx::quiet()).unwrap();
        assert!(p.diff.unwrap().new_text.contains("dag"));
        assert!(fs::read_to_string(root.join("src/main.rs")).unwrap().contains("hallo"));
        run_as(&root, "write_file", &json!({ "path": "nieuw/a.txt", "content": "x" }), false, &Ctx::quiet()).unwrap();
        assert!(!root.join("nieuw").exists());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn changes_stay_inside_the_project() {
        let root = project();
        for p in ["../buiten.txt", "/tmp/buiten.txt", "src/../../buiten.txt", ".git/config", ".env", "keys/server.key", "."] {
            let e = txt(&root, "write_file", &json!({ "path": p, "content": "x" })).unwrap_err();
            assert!(e.contains("not allowed") || e.contains("secret") || e.contains("folder"), "{p}: {e}");
        }
        assert!(!root.parent().unwrap().join("buiten.txt").exists());
        #[cfg(unix)]
        {
            let outside = std::env::temp_dir().join(format!("mindbench-outside-{}", rand_tag()));
            fs::create_dir_all(&outside).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
            let e = txt(&root, "write_file", &json!({ "path": "link/new/x.txt", "content": "x" })).unwrap_err();
            assert!(e.contains("outside the project"), "{e}");
            assert!(!outside.join("new").exists());
            fs::remove_dir_all(outside).ok();
        }
        fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn reads_the_projects_instructions_up_to_the_repository() {
        let repo = std::env::temp_dir().join(format!("mindbench-engine-{}-{}", std::process::id(), rand_tag()));
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("app/web")).unwrap();
        fs::write(repo.join("AGENTS.md"), "Use tabs.\n").unwrap();
        fs::write(repo.join("app/web/CLAUDE.md"), "Run npm test.").unwrap();
        fs::write(repo.join("app/web/LUMO.md"), "  \n").unwrap();
        fs::write(repo.join("app/web/AGENTS.md"), "x".repeat(INSTRUCTIONS_MAX + 10)).unwrap();
        let c = context(&repo.join("app/web"));
        let paths: Vec<_> = c.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["../../AGENTS.md", "AGENTS.md", "CLAUDE.md"]);
        assert_eq!(c.files[0].text, "Use tabs.");
        assert!(c.files[1].text.ends_with("\n[…]"));
        assert!(c.rules.contains("git push"));
        // Without a repository: only the project folder itself.
        let lone = std::env::temp_dir().join(format!("mindbench-engine-{}-{}", std::process::id(), rand_tag()));
        fs::create_dir_all(lone.join("sub")).unwrap();
        fs::write(lone.join("AGENTS.md"), "outer").unwrap();
        assert!(context(&lone.join("sub")).files.is_empty());
        assert_eq!(context(&lone).files[0].text, "outer");
    }

    #[test]
    fn runs_commands_in_the_project() {
        let root = project();
        let out = txt(&root, "run_command", &json!({ "command": "pwd; echo fout >&2; exit 3" })).unwrap();
        let real = fs::canonicalize(&root).unwrap();
        // stdout and stderr come in as they come, in either order.
        assert!(out.lines().any(|l| l == real.to_string_lossy()), "{out}");
        assert!(out.contains("fout") && out.ends_with("[exit code 3]"), "{out}");
        assert_eq!(txt(&root, "run_command", &json!({ "command": "true" })).unwrap(), "(no output)\n[exit code 0]");
        // Nothing waits for input.
        assert!(txt(&root, "run_command", &json!({ "command": "cat" })).unwrap().ends_with("[exit code 0]"));
        fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_takes_too_long_is_stopped_with_what_it_started() {
        let root = project();
        let t0 = Instant::now();
        let out = txt(&root, "run_command", &json!({ "command": "echo begin; sleep 30 & sleep 30", "timeout": 1 })).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(5), "took {:?}", t0.elapsed());
        assert!(out.starts_with("begin") && out.contains("took longer than 1 s"), "{out}");
        fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn stop_ends_a_command_and_output_comes_in_while_it_runs() {
        let root = project();
        let seen = Mutex::new(Vec::<String>::new());
        let on_out = |t: &str| seen.lock().unwrap().push(t.to_string());
        let stopper = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(600));
            engine_cancel("stop-test".into());
        });
        let ctx = Ctx { id: "stop-test", guard: true, on_out: &on_out };
        let t0 = Instant::now();
        let out = run_as(&root, "run_command", &json!({ "command": "echo een; sleep 20; echo twee" }), true, &ctx).unwrap().text;
        stopper.join().unwrap();
        assert!(t0.elapsed() < Duration::from_secs(5));
        assert_eq!(out, "een\n[stopped by the user]");
        assert_eq!(seen.into_inner().unwrap(), vec!["een\n"]);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn risky_commands_need_the_users_ok() {
        let root = project();
        let push = json!({ "command": "git push origin main" });
        let e = txt(&root, "run_command", &push).unwrap_err();
        assert!(e.starts_with("Mindbench: this needs the user's OK first (publish: "), "{e}");
        // With the guard off in the settings it would run (not run here: no remote).
        let ctx = Ctx { id: "", guard: false, on_out: &|_| {} };
        assert!(run_as(&root, "run_command", &json!({ "command": "echo ok" }), true, &ctx).is_ok());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn long_command_output_keeps_start_and_end() {
        let long = format!("START{}END", "x".repeat(3 * MAX_OUT));
        let out = cut_middle(&long);
        assert!(out.starts_with("START") && out.ends_with("END") && out.contains("characters cut"));
        assert!(out.len() < MAX_OUT + 100);
    }

    #[test]
    fn long_output_is_cut_for_the_ai() {
        let out = cut("é".repeat(MAX_OUT), "narrow it");
        assert!(out.ends_with("[… cut off here; narrow it]"));
        assert!(out.len() < MAX_OUT + 40);
    }
}
