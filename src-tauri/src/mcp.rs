// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// MCP servers for Mindbench's own engine (docs/own-engine.md): their tools go to
// the AI, Mindbench runs the calls. Lumo Code has MCP of its own; this is for the
// AIs Mindbench talks to itself.
//
// - The list is Mindbench's own `mcp.json` (the `mcpServers` form Lumo Code and
//   others use), in its data folder, per device: commands are local. Secrets in it
//   are `${secret:NAME}` and live in Mindbench's keyring; `${env:NAME}` comes from
//   the environment. Servers from Lumo Code's list can be taken over.
// - Both kinds of server: a command (stdio, one JSON-RPC message per line) and a URL
//   (Streamable HTTP). Both versions of the protocol: 2026-07-28, where every
//   request carries its version in `_meta` and there are no sessions, and the older
//   ones with `initialize` (and `Mcp-Session-Id` over HTTP). A server is asked
//   `server/discover` first; anything else than a 2026-07-28 answer gets the old
//   handshake.
// - Only tools. A server that wants more (asking the user, sampling) gets "no".
// - MCP Apps: a tool with a `ui://` page gets that page shown in the chat, served
//   under `mcpapp://` with a strict Content-Security-Policy, in a sandboxed frame.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex, OnceLock};
use std::time::Duration;

pub const VERSION: &str = "2026-07-28";
const LEGACY: &str = "2025-06-18";
const APP_MIME: &str = "text/html;profile=mcp-app";
const MAX_TEXT: usize = 30_000;
/// A server's first answer: `npx -y …` may download its package first.
const WAIT_START: Duration = Duration::from_secs(60);
const WAIT_CALL: Duration = Duration::from_secs(120);

// ---------------------------------------------------------------- the list

/// Where the list (and, for the dev bridge and tests, the secrets) are.
struct Place {
    dir: PathBuf,
    /// Secrets in `mcp-secrets.json` next to the list instead of the keyring.
    dev: bool,
}
static PLACE: OnceLock<Place> = OnceLock::new();

/// For the dev bridge and tests: the list and its secrets in this folder, never
/// the keyring.
pub fn use_dev_dir(dir: PathBuf) {
    let _ = PLACE.set(Place { dir, dev: true });
}

fn place() -> Result<&'static Place, String> {
    PLACE.get().ok_or_else(|| "mcp: not set up".to_string())
}

fn place_of(app: &tauri::AppHandle) -> Result<&'static Place, String> {
    if PLACE.get().is_none() {
        let dir = crate::portable::data_dir(app)?;
        let _ = PLACE.set(Place { dir, dev: false });
    }
    place()
}

/// Sets up where the list is, for callers outside this file (github.rs).
pub fn ready(app: &tauri::AppHandle) -> Result<(), String> {
    place_of(app).map(|_| ())
}

fn list_file() -> Result<PathBuf, String> {
    Ok(place()?.dir.join("mcp.json"))
}

fn read_file(file: &Path) -> Result<Map<String, Value>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            Ok(v.get("mcpServers").and_then(Value::as_object).cloned().unwrap_or_default())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

fn read_list() -> Result<Map<String, Value>, String> {
    read_file(&list_file()?)
}

/// The servers the own engine uses: your list, plus your Lumo Code plugins' servers
/// (plugins.rs). Yours win when a name is the same, as in Lumo Code.
fn running_list() -> Result<Map<String, Value>, String> {
    let mut list = read_list()?;
    for (name, cfg) in crate::plugins::mcp_servers() {
        list.entry(name).or_insert(cfg);
    }
    Ok(list)
}

fn write_list(servers: Map<String, Value>) -> Result<(), String> {
    let file = list_file()?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&json!({ "mcpServers": servers })).map_err(|e| e.to_string())?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

fn secret_account(server: &str, key: &str) -> String {
    format!("mcp:{server}:{key}")
}

fn dev_secrets() -> Result<(PathBuf, Map<String, Value>), String> {
    let file = place()?.dir.join("mcp-secrets.json");
    let map = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    Ok((file, map))
}

fn secret_get(server: &str, key: &str) -> Option<String> {
    let account = secret_account(server, key);
    if place().ok()?.dev {
        return dev_secrets().ok()?.1.get(&account).and_then(Value::as_str).map(String::from);
    }
    #[cfg(test)]
    return None;
    #[cfg(not(test))]
    crate::secrets::get(&account)
}

fn secret_set(server: &str, key: &str, value: Option<&str>) -> Result<(), String> {
    // A running server keeps what it was started with: start it again next time.
    forget(server);
    let account = secret_account(server, key);
    if place()?.dev {
        let (file, mut map) = dev_secrets()?;
        let _ = std::fs::create_dir_all(&place()?.dir);
        match value {
            Some(v) => map.insert(account, json!(v)),
            None => map.remove(&account),
        };
        return std::fs::write(file, Value::Object(map).to_string()).map_err(|e| e.to_string());
    }
    #[cfg(test)]
    return Err("no keyring in tests".into());
    #[cfg(not(test))]
    match value {
        Some(v) => crate::secrets::set(&account, v),
        None => crate::secrets::delete(&account),
    }
}

/// Fills in `${secret:NAME}` (Mindbench's keyring) and `${env:NAME}` or `${NAME}`
/// (the environment). A secret that isn't there is an error naming it.
fn resolve(server: &str, text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else { break };
        let name = &rest[i + 2..i + j];
        if let Some(key) = name.strip_prefix("secret:") {
            out.push_str(&secret_get(server, key).ok_or_else(|| format!("needs-secret:{key}"))?);
        } else {
            out.push_str(&std::env::var(name.strip_prefix("env:").unwrap_or(name)).unwrap_or_default());
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The `${secret:…}` names in a server's settings that have no value stored.
fn missing(server: &str, cfg: &Value) -> Vec<String> {
    let mut found = secret_names(cfg);
    found.retain(|k| secret_get(server, k).is_none());
    found
}

/// All `${secret:…}` names in a server's settings.
fn secret_names(cfg: &Value) -> Vec<String> {
    fn walk(v: &Value, found: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                let mut rest = s.as_str();
                while let Some(i) = rest.find("${secret:") {
                    let Some(j) = rest[i..].find('}') else { break };
                    found.push(rest[i + 9..i + j].to_string());
                    rest = &rest[i + j + 1..];
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, found)),
            Value::Object(o) => o.values().for_each(|x| walk(x, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(cfg, &mut found);
    found.sort();
    found.dedup();
    found
}

fn is_secret(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    ["TOKEN", "KEY", "SECRET", "PASSWORD", "AUTHORIZATION", "COOKIE"].iter().any(|w| k.contains(w))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A command line in words, with "…" and '…' for words with spaces.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut any = false;
    for c in line.chars() {
        match (quote, c) {
            (None, '"' | '\'') => (quote, any) = (Some(c), true),
            (Some(q), c) if c == q => quote = None,
            (None, c) if c.is_whitespace() => {
                if any {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            (_, c) => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub name: String,
    /// "command" or "url"; "other" for a kind Mindbench can't start (Lumo Code's connectors).
    pub kind: &'static str,
    pub target: String,
    pub disabled: bool,
    /// Secrets it needs that aren't stored in Mindbench yet.
    pub missing: Vec<String>,
    /// All its secrets, to put in a new one (a token that expired).
    pub secrets: Vec<String>,
}

pub fn list() -> Result<Vec<ServerInfo>, String> {
    Ok(read_list()?
        .iter()
        .map(|(name, cfg)| {
            let s = |k: &str| cfg.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let (kind, target) = if !s("url").is_empty() {
                ("url", shown_url(&s("url")))
            } else if !s("command").is_empty() {
                let args: Vec<&str> = cfg.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                ("command", std::iter::once(s("command").as_str()).chain(args).collect::<Vec<_>>().join(" "))
            } else {
                ("other", String::new())
            };
            ServerInfo { name: name.clone(), kind, target, disabled: cfg.get("disabled").and_then(Value::as_bool).unwrap_or(false), missing: missing(name, cfg), secrets: secret_names(cfg) }
        })
        .collect())
}

/// An address as shown in the list: its scheme, host and the start of its path, so
/// a webhook's secret id isn't on screen ("https://ha.example/api/webhook/…").
fn shown_url(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else { return "…".into() };
    let parts: Vec<&str> = u.path().split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 && u.query().is_none() {
        return u.to_string();
    }
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    format!("{}://{}{port}/{}/…", u.scheme(), u.host_str().unwrap_or(""), parts.iter().take(2).copied().collect::<Vec<_>>().join("/"))
}

/// Adds a server: a URL with headers, or a command line with environment
/// variables. Values that look secret (Authorization, *_TOKEN, …) go to the keyring;
/// the list gets `${secret:NAME}` in their place.
pub fn add(name: &str, url: &str, command: &str, headers: &[(String, String)], env: &[(String, String)]) -> Result<(), String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err("mcp-bad-name".into());
    }
    let mut list = read_list()?;
    if list.contains_key(name) {
        return Err("mcp-name-taken".into());
    }
    let mut cfg = Map::new();
    let keep = |key: String, value: &str, out: &mut Map<String, Value>| -> Result<(), String> {
        if is_secret(&key) && !value.contains("${") {
            let secret = key.to_ascii_lowercase().replace(|c: char| !c.is_ascii_alphanumeric() && c != '_', "_");
            secret_set(name, &secret, Some(value))?;
            out.insert(key, json!(format!("${{secret:{secret}}}")));
        } else {
            out.insert(key, json!(value));
        }
        Ok(())
    };
    if !url.trim().is_empty() {
        let url = url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("mcp-bad-url".into());
        }
        cfg.insert("url".into(), json!(url));
        let mut h = Map::new();
        for (k, v) in headers.iter().filter(|(k, _)| !k.trim().is_empty()) {
            // A token as a header's name (pasted without "Name:") would sit in the
            // list in the open, and the server would refuse it anyway.
            if k.trim().len() > 64 || !k.trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err("mcp-bad-header".into());
            }
            keep(k.trim().to_string(), v.trim(), &mut h)?;
        }
        if !h.is_empty() {
            cfg.insert("headers".into(), Value::Object(h));
        }
    } else {
        let mut words = split_words(command);
        if words.is_empty() {
            return Err("mcp-no-target".into());
        }
        cfg.insert("command".into(), json!(words.remove(0)));
        if !words.is_empty() {
            cfg.insert("args".into(), json!(words));
        }
        let mut e = Map::new();
        for (k, v) in env.iter().filter(|(k, _)| !k.trim().is_empty()) {
            keep(k.trim().to_string(), v, &mut e)?;
        }
        if !e.is_empty() {
            cfg.insert("env".into(), Value::Object(e));
        }
    }
    list.insert(name.to_string(), Value::Object(cfg));
    write_list(list)
}

pub fn remove(name: &str) -> Result<(), String> {
    let mut list = read_list()?;
    if let Some(cfg) = list.remove(name) {
        for key in secret_names(&cfg) {
            let _ = secret_set(name, &key, None);
        }
    }
    forget(name);
    write_list(list)
}

pub fn enable(name: &str, on: bool) -> Result<(), String> {
    let mut list = read_list()?;
    let cfg = list.get_mut(name).and_then(Value::as_object_mut).ok_or("mcp-unknown-server")?;
    if on {
        cfg.remove("disabled");
    } else {
        cfg.insert("disabled".into(), json!(true));
    }
    forget(name);
    write_list(list)
}

pub fn set_secret(name: &str, key: &str, value: &str) -> Result<(), String> {
    if !read_list()?.contains_key(name) {
        return Err("mcp-unknown-server".into());
    }
    let value = value.trim();
    // A bare token for an Authorization header: as a bearer token.
    let bearer = format!("Bearer {value}");
    secret_set(name, key, Some(if key == "authorization" && !value.contains(' ') { &bearer } else { value }))
}

#[derive(Serialize)]
pub struct Imported {
    pub added: Vec<String>,
    /// Already in Mindbench's list, or a kind Mindbench can't start.
    pub skipped: Vec<String>,
}

/// Copies the servers of Lumo Code's list (`$LUMO_HOME/mcp.json`) that Mindbench's
/// list doesn't have. Their secrets stay with Lumo Code: Mindbench asks for them.
pub fn import_lumo() -> Result<Imported, String> {
    let theirs = read_file(&crate::lumo_home().ok_or("no home folder")?.join("mcp.json"))?;
    let mut list = read_list()?;
    let mut out = Imported { added: vec![], skipped: vec![] };
    for (name, cfg) in theirs {
        let startable = cfg.get("url").and_then(Value::as_str).is_some() || cfg.get("command").and_then(Value::as_str).is_some();
        if list.contains_key(&name) || !startable || !valid_name(&name) {
            out.skipped.push(name);
        } else {
            list.insert(name.clone(), cfg);
            out.added.push(name);
        }
    }
    write_list(list)?;
    Ok(out)
}

/// Your servers for Lumo Code, as ACP's `mcpServers` of `session/new` and
/// `session/load`, secrets filled in: the ones of your list that are on (Lumo Code
/// starts its plugins' servers itself), web servers only when it takes them
/// (`http`). One with a secret that isn't stored is left out.
pub fn acp_servers(http: bool) -> Vec<Value> {
    let Ok(list) = read_list() else { return vec![] };
    list.iter()
        .filter(|(_, cfg)| !cfg.get("disabled").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|(name, cfg)| acp_server(name, cfg, http))
        .collect()
}

fn acp_server(name: &str, cfg: &Value, http: bool) -> Option<Value> {
    let field = |k: &str| cfg.get(k).and_then(Value::as_str).map(|v| resolve(name, v));
    let pairs = |k: &str| -> Option<Vec<Value>> {
        let Some(o) = cfg.get(k).and_then(Value::as_object) else { return Some(vec![]) };
        o.iter().map(|(k, v)| resolve(name, v.as_str().unwrap_or("")).ok().map(|v| json!({ "name": k, "value": v }))).collect()
    };
    if let Some(url) = field("url") {
        return http.then(|| Some(json!({ "type": "http", "name": name, "url": url.ok()?, "headers": pairs("headers")? }))).flatten();
    }
    let command = field("command")?.ok()?;
    let args: Vec<String> = cfg.get("args").and_then(Value::as_array).map(|a| a.iter().map(|v| resolve(name, v.as_str().unwrap_or("")).ok()).collect()).unwrap_or(Some(vec![]))?;
    Some(json!({ "name": name, "command": command, "args": args, "env": pairs("env")? }))
}

/// `line` (a message to Lumo Code) with your servers in it when it starts or loads
/// a session without any; else unchanged.
pub fn with_acp_servers(line: &str, http: bool) -> String {
    if !line.contains("\"session/new\"") && !line.contains("\"session/load\"") {
        return line.to_string();
    }
    let Ok(mut msg) = serde_json::from_str::<Value>(line) else { return line.to_string() };
    let starts = matches!(msg.get("method").and_then(Value::as_str), Some("session/new" | "session/load"));
    match msg.get_mut("params").and_then(|p| p.get_mut("mcpServers")) {
        Some(Value::Array(list)) if starts && list.is_empty() => {
            let ours = acp_servers(http);
            if ours.is_empty() {
                return line.to_string();
            }
            *list = ours;
            msg.to_string()
        }
        _ => line.to_string(),
    }
}

// ---------------------------------------------------------------- talking

#[derive(Debug)]
enum Fail {
    /// A JSON-RPC error from the server.
    Rpc { code: i64, message: String },
    /// An HTTP error without a JSON-RPC error in it.
    Http { status: u16, text: String },
    Other(String),
}

impl Fail {
    fn text(&self) -> String {
        match self {
            Fail::Rpc { code, message, .. } => format!("{message} ({code})"),
            Fail::Http { status, text } => format!("HTTP {status}: {}", text.chars().take(300).collect::<String>()),
            Fail::Other(s) => s.clone(),
        }
    }
}

fn answer(msg: Value) -> Result<Value, Fail> {
    if let Some(e) = msg.get("error") {
        return Err(Fail::Rpc {
            code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: e.get("message").and_then(Value::as_str).unwrap_or("error").to_string(),
        });
    }
    Ok(msg.get("result").cloned().unwrap_or(Value::Null))
}

fn capabilities() -> Value {
    json!({ "extensions": { "io.modelcontextprotocol/ui": { "mimeTypes": [APP_MIME] } } })
}

fn client_info() -> Value {
    json!({ "name": "Mindbench", "version": env!("CARGO_PKG_VERSION") })
}

/// A 2026-07-28 request's own version and capabilities.
fn with_meta(mut params: Value) -> Value {
    if !params.is_object() {
        params = json!({});
    }
    let meta = params.as_object_mut().unwrap().entry("_meta").or_insert_with(|| json!({}));
    if let Some(m) = meta.as_object_mut() {
        m.insert("io.modelcontextprotocol/protocolVersion".into(), json!(VERSION));
        m.insert("io.modelcontextprotocol/clientCapabilities".into(), capabilities());
        m.insert("io.modelcontextprotocol/clientInfo".into(), client_info());
    }
    params
}

fn speaks_ours(discovered: &Value) -> bool {
    discovered.get("supportedVersions").and_then(Value::as_array).is_some_and(|v| v.iter().any(|x| x == VERSION))
}

/// A server started as a program: JSON-RPC over its stdin and stdout.
struct Pipe {
    child: Mutex<Child>,
    stdin: Arc<Mutex<ChildStdin>>,
    waiting: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>,
    next: AtomicI64,
    alive: Arc<AtomicBool>,
    stderr: Arc<Mutex<String>>,
}

fn write_line(stdin: &Mutex<ChildStdin>, msg: &Value) -> Result<(), String> {
    let mut line = msg.to_string();
    line.push('\n');
    let mut s = stdin.lock().unwrap();
    s.write_all(line.as_bytes()).and_then(|_| s.flush()).map_err(|e| format!("couldn't write to the server: {e}"))
}

impl Pipe {
    fn start(command: &str, args: &[String], env: &[(String, String)]) -> Result<Arc<Pipe>, String> {
        let build = |program: &str, args: &[String]| {
            let mut c = Command::new(program);
            c.args(args).envs(env.iter().map(|(k, v)| (k, v))).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            if let Some(home) = crate::home_dir() {
                c.current_dir(home);
            }
            #[cfg(desktop)]
            crate::without_appimage_env(&mut c);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                c.process_group(0);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            c
        };
        let mut child = match build(command, args).spawn() {
            Ok(c) => c,
            // `npx` and friends are .cmd files on Windows, which only cmd starts.
            #[cfg(windows)]
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut all = vec!["/D".to_string(), "/S".into(), "/C".into(), command.to_string()];
                all.extend(args.iter().cloned());
                build("cmd", &all).spawn().map_err(|e| format!("couldn't start {command}: {e}"))?
            }
            Err(e) => return Err(format!("couldn't start {command}: {e}")),
        };
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let mut err = child.stderr.take().ok_or("no stderr")?;
        let pipe = Arc::new(Pipe {
            stdin: Arc::new(Mutex::new(child.stdin.take().ok_or("no stdin")?)),
            child: Mutex::new(child),
            waiting: Default::default(),
            next: AtomicI64::new(1),
            alive: Arc::new(AtomicBool::new(true)),
            stderr: Default::default(),
        });
        let tail = pipe.stderr.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = err.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut t = tail.lock().unwrap();
                t.push_str(&String::from_utf8_lossy(&buf[..n]));
                if t.len() > 4000 {
                    let cut = t.len() - 2000;
                    let cut = (cut..t.len()).find(|&i| t.is_char_boundary(i)).unwrap_or(0);
                    t.drain(..cut);
                }
            }
        });
        let (waiting, alive, stdin) = (pipe.waiting.clone(), pipe.alive.clone(), pipe.stdin.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else { continue };
                let id = msg.get("id").cloned().filter(|v| !v.is_null());
                match (msg.get("method").and_then(Value::as_str), id) {
                    // A request of the server's own (older servers): only ping is answered.
                    (Some(method), Some(id)) => {
                        let reply = if method == "ping" {
                            json!({ "jsonrpc": "2.0", "id": id, "result": {} })
                        } else {
                            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Mindbench doesn't offer this" } })
                        };
                        let _ = write_line(&stdin, &reply);
                    }
                    (None, Some(id)) => {
                        if let Some(tx) = id.as_i64().and_then(|i| waiting.lock().unwrap().remove(&i)) {
                            let _ = tx.send(msg);
                        }
                    }
                    _ => {}
                }
            }
            alive.store(false, Ordering::SeqCst);
            waiting.lock().unwrap().clear();
        });
        Ok(pipe)
    }

    fn stopped(&self) -> String {
        let tail = self.stderr.lock().unwrap();
        let last: Vec<&str> = tail.lines().filter(|l| !l.trim().is_empty()).collect();
        let last = last[last.len().saturating_sub(5)..].join("\n");
        if last.is_empty() {
            "the server stopped".into()
        } else {
            format!("the server stopped: {last}")
        }
    }

    fn request(&self, method: &str, params: Value, wait: Duration) -> Result<Value, Fail> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err(Fail::Other(self.stopped()));
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().unwrap().insert(id, tx);
        write_line(&self.stdin, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).map_err(Fail::Other)?;
        match rx.recv_timeout(wait) {
            Ok(msg) => answer(msg),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.waiting.lock().unwrap().remove(&id);
                let _ = self.notify("notifications/cancelled", json!({ "requestId": id, "reason": "timeout" }));
                Err(Fail::Other(format!("no answer from the server within {} s", wait.as_secs())))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // The reader may have seen the answer just before the end.
                std::thread::sleep(Duration::from_millis(100));
                Err(Fail::Other(self.stopped()))
            }
        }
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        write_line(&self.stdin, &json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        if let Ok(None) = child.try_wait() {
            crate::engine::kill_tree(&mut child);
        }
        let _ = child.wait();
    }
}

/// A server at a URL: Streamable HTTP.
struct Web {
    url: String,
    headers: Vec<(String, String)>,
    /// Older servers: the session `initialize` gave.
    session: Mutex<Option<String>>,
    next: AtomicI64,
}

/// A header value as 2026-07-28 wants it: plain ASCII, or Base64 in `=?base64?…?=`.
fn header_value(v: &str) -> String {
    use base64::Engine;
    if v.bytes().all(|b| (0x20..0x7f).contains(&b)) && !v.starts_with("=?") && v.trim() == v {
        v.to_string()
    } else {
        format!("=?base64?{}?=", base64::engine::general_purpose::STANDARD.encode(v))
    }
}

impl Web {
    /// One message; the answer to a request, None for a notification.
    async fn post(&self, body: &Value, version: Option<&str>, modern: bool, extra: &[(String, String)], wait: Duration) -> Result<Option<Value>, Fail> {
        let method = body.get("method").and_then(Value::as_str).unwrap_or("");
        let mut req = crate::ai::http_client()
            .map_err(Fail::Other)?
            .post(&self.url)
            .timeout(wait)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(v) = version {
            req = req.header("MCP-Protocol-Version", v);
        }
        if modern {
            req = req.header("Mcp-Method", method);
        }
        if let Some(s) = self.session.lock().unwrap().clone() {
            req = req.header("Mcp-Session-Id", s);
        }
        for (k, v) in self.headers.iter().chain(extra) {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut res = req.json(body).send().await.map_err(|e| Fail::Other(format!("couldn't reach the server: {e}")))?;
        let status = res.status().as_u16();
        if let Some(s) = res.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
            if method == "initialize" {
                *self.session.lock().unwrap() = Some(s.to_string());
            }
        }
        if status == 202 || (body.get("id").is_none() && res.status().is_success()) {
            return Ok(None);
        }
        let sse = res.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("text/event-stream"));
        if !res.status().is_success() {
            let text = res.text().await.unwrap_or_default();
            return match serde_json::from_str::<Value>(&text).ok().filter(|v| v.get("error").is_some()) {
                Some(v) if status != 401 && status != 403 => answer(v).map(Some),
                _ => Err(Fail::Http { status, text }),
            };
        }
        if !sse {
            let text = res.text().await.map_err(|e| Fail::Other(e.to_string()))?;
            return serde_json::from_str(&text).map(Some).map_err(|_| Fail::Other(format!("not an MCP answer: {}", text.chars().take(200).collect::<String>())));
        }
        // An event stream: progress and log messages, then the answer.
        let want = body.get("id").cloned();
        let (mut buf, mut data) = (String::new(), String::new());
        while let Some(chunk) = res.chunk().await.map_err(|e| Fail::Other(e.to_string()))? {
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(i) = buf.find('\n') {
                let line = buf[..i].trim_end_matches('\r').to_string();
                buf.drain(..=i);
                if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.strip_prefix(' ').unwrap_or(d));
                    data.push('\n');
                } else if line.is_empty() && !data.is_empty() {
                    if let Ok(msg) = serde_json::from_str::<Value>(&data) {
                        if msg.get("method").is_none() && msg.get("id").cloned() == want {
                            return Ok(Some(msg));
                        }
                    }
                    data.clear();
                }
            }
        }
        Err(Fail::Other("the server ended the stream without an answer".into()))
    }

    async fn request(&self, method: &str, params: Value, legacy: Option<&str>, extra: &[(String, String)], wait: Duration) -> Result<Value, Fail> {
        let body = |id| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let first = self.post(&body(id), Some(legacy.unwrap_or(VERSION)), legacy.is_none(), extra, wait).await;
        match first {
            // An older server forgot the session: start a new one, once.
            Err(Fail::Http { status: 404, .. }) if legacy.is_some() && self.session.lock().unwrap().is_some() => {
                *self.session.lock().unwrap() = None;
                let version = self.initialize().await?;
                let id = self.next.fetch_add(1, Ordering::SeqCst);
                self.post(&body(id), Some(&version), false, extra, wait).await?.ok_or(Fail::Other("no answer".into())).and_then(answer)
            }
            r => r?.ok_or(Fail::Other("no answer".into())).and_then(answer),
        }
    }

    /// The older handshake; gives the version the server chose.
    async fn initialize(&self) -> Result<String, Fail> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let init = json!({ "jsonrpc": "2.0", "id": id, "method": "initialize",
            "params": { "protocolVersion": LEGACY, "capabilities": capabilities(), "clientInfo": client_info() } });
        let r = self.post(&init, None, false, &[], WAIT_START).await?.ok_or(Fail::Other("no answer".into())).and_then(answer)?;
        let version = r.get("protocolVersion").and_then(Value::as_str).unwrap_or(LEGACY).to_string();
        self.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), Some(&version), false, &[], WAIT_START).await?;
        Ok(version)
    }
}

enum Link {
    Pipe(Arc<Pipe>),
    Web(Web),
}

struct Conn {
    /// The settings it was started with; other settings, other connection.
    settings: String,
    link: Link,
    /// The version of an older server (handshake done); None: 2026-07-28.
    legacy: Option<String>,
    tools: Mutex<Vec<Value>>,
    /// `ui://` pages read once: (html, the page's `_meta.ui`).
    pages: Mutex<HashMap<String, (String, Value)>>,
}

impl Conn {
    fn alive(&self) -> bool {
        match &self.link {
            Link::Pipe(p) => p.alive.load(Ordering::SeqCst),
            Link::Web(_) => true,
        }
    }

    async fn request(&self, method: &str, params: Value, extra: &[(String, String)], wait: Duration) -> Result<Value, Fail> {
        let params = if self.legacy.is_none() { with_meta(params) } else { params };
        match &self.link {
            Link::Pipe(p) => {
                let (p, method) = (p.clone(), method.to_string());
                tauri::async_runtime::spawn_blocking(move || p.request(&method, params, wait)).await.map_err(|e| Fail::Other(e.to_string()))?
            }
            Link::Web(w) => w.request(method, params, self.legacy.as_deref(), extra, wait).await,
        }
    }
}

async fn connect(name: &str, cfg: &Value) -> Result<Conn, String> {
    let settings = cfg.to_string();
    let field = |k: &str| cfg.get(k).and_then(Value::as_str).map(|v| resolve(name, v)).transpose();
    let pairs = |k: &str| -> Result<Vec<(String, String)>, String> {
        let Some(o) = cfg.get(k).and_then(Value::as_object) else { return Ok(vec![]) };
        o.iter().map(|(k, v)| Ok((k.clone(), resolve(name, v.as_str().unwrap_or(""))?))).collect()
    };
    let conn = |link, legacy| Conn { settings: settings.clone(), link, legacy, tools: Default::default(), pages: Default::default() };
    if let Some(url) = field("url")? {
        let web = Web { url, headers: pairs("headers")?, session: Mutex::new(None), next: AtomicI64::new(1) };
        let first = match web.request("server/discover", with_meta(json!({})), None, &[], WAIT_START).await {
            Ok(r) if speaks_ours(&r) => return Ok(conn(Link::Web(web), None)),
            Ok(_) => Fail::Other(format!("the server doesn't speak {VERSION}")),
            Err(Fail::Http { status: s @ (401 | 403), text }) => return Err(format!("mcp-refused: HTTP {s}: {}", text.chars().take(200).collect::<String>())),
            Err(Fail::Other(e)) if e.starts_with("couldn't reach") => return Err(e),
            Err(f) => f,
        };
        return match web.initialize().await {
            Ok(v) => Ok(conn(Link::Web(web), Some(v))),
            Err(Fail::Http { status: s @ (401 | 403), text }) => Err(format!("mcp-refused: HTTP {s}: {}", text.chars().take(200).collect::<String>())),
            Err(e) => Err(format!("{} / {}", first.text(), e.text())),
        };
    }
    let command = field("command")?.ok_or("mcp-no-target")?;
    let args: Vec<String> = cfg.get("args").and_then(Value::as_array).map(|a| a.iter().map(|v| resolve(name, v.as_str().unwrap_or(""))).collect::<Result<_, _>>()).unwrap_or(Ok(vec![]))?;
    let env = pairs("env")?;
    let pipe = Pipe::start(&command, &args, &env)?;
    let p = pipe.clone();
    let discovered = tauri::async_runtime::spawn_blocking(move || p.request("server/discover", with_meta(json!({})), WAIT_START)).await.map_err(|e| e.to_string())?;
    let pipe = match discovered {
        Ok(r) if speaks_ours(&r) => return Ok(conn(Link::Pipe(pipe), None)),
        // Some older servers end when they get something before `initialize`.
        Err(Fail::Other(_)) if !pipe.alive.load(Ordering::SeqCst) => Pipe::start(&command, &args, &env)?,
        _ => pipe,
    };
    let p = pipe.clone();
    let init = tauri::async_runtime::spawn_blocking(move || {
        let r = p.request("initialize", json!({ "protocolVersion": LEGACY, "capabilities": capabilities(), "clientInfo": client_info() }), WAIT_START)?;
        p.notify("notifications/initialized", json!({})).map_err(Fail::Other)?;
        Ok::<_, Fail>(r.get("protocolVersion").and_then(Value::as_str).unwrap_or(LEGACY).to_string())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.text())?;
    Ok(conn(Link::Pipe(pipe), Some(init)))
}

static CONNS: LazyLock<Mutex<HashMap<String, Arc<Conn>>>> = LazyLock::new(Default::default);
static STARTING: LazyLock<Mutex<HashMap<String, Arc<tauri::async_runtime::Mutex<()>>>>> = LazyLock::new(Default::default);

fn forget(name: &str) {
    CONNS.lock().unwrap().remove(name);
}

/// The connection to this server, started when there's none yet (or its settings
/// changed, or it stopped).
async fn conn_for(name: &str, cfg: &Value) -> Result<Arc<Conn>, String> {
    let ready = || CONNS.lock().unwrap().get(name).filter(|c| c.alive() && c.settings == cfg.to_string()).cloned();
    if let Some(c) = ready() {
        return Ok(c);
    }
    // One start per server at a time: two chats asking at once share the one that
    // starts first, instead of starting the program twice.
    let gate = STARTING.lock().unwrap().entry(name.to_string()).or_default().clone();
    let _turn = gate.lock().await;
    if let Some(c) = ready() {
        return Ok(c);
    }
    let c = Arc::new(connect(name, cfg).await?);
    CONNS.lock().unwrap().insert(name.to_string(), c.clone());
    Ok(c)
}

fn server_cfg(name: &str) -> Result<Value, String> {
    let cfg = running_list()?.remove(name).ok_or("mcp-unknown-server")?;
    if cfg.get("disabled").and_then(Value::as_bool) == Some(true) {
        return Err("mcp-server-off".into());
    }
    Ok(cfg)
}

async fn list_tools(c: &Conn) -> Result<Vec<Value>, Fail> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let params = cursor.as_ref().map(|c| json!({ "cursor": c })).unwrap_or(json!({}));
        let r = c.request("tools/list", params, &[], WAIT_START).await?;
        all.extend(r.get("tools").and_then(Value::as_array).cloned().unwrap_or_default());
        cursor = r.get("nextCursor").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    Ok(all)
}

/// The tools of one server, with a new connection when the old one failed.
async fn server_tools(name: &str) -> Result<(Arc<Conn>, Vec<Value>), String> {
    let cfg = server_cfg(name)?;
    let c = conn_for(name, &cfg).await?;
    let tools = match list_tools(&c).await {
        Ok(t) => t,
        Err(_) if !c.alive() || matches!(c.link, Link::Web(_)) => {
            forget(name);
            let c2 = conn_for(name, &cfg).await?;
            let t = list_tools(&c2).await.map_err(|e| e.text())?;
            *c2.tools.lock().unwrap() = t.clone();
            return Ok((c2, t));
        }
        Err(e) => return Err(e.text()),
    };
    *c.tools.lock().unwrap() = tools.clone();
    Ok((c, tools))
}

fn ui_of(tool: &Value) -> Option<&Value> {
    tool.get("_meta").and_then(|m| m.get("ui"))
}

fn page_uri(tool: &Value) -> Option<String> {
    ui_of(tool)
        .and_then(|u| u.get("resourceUri"))
        .or_else(|| tool.get("_meta").and_then(|m| m.get("ui/resourceUri")))
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("ui://"))
        .map(String::from)
}

fn visible_to(tool: &Value, who: &str) -> bool {
    match ui_of(tool).and_then(|u| u.get("visibility")).and_then(Value::as_array) {
        Some(v) => v.iter().any(|x| x == who),
        None => true,
    }
}

/// Arguments that go in a header too (`x-mcp-header`, 2026-07-28 over HTTP): the
/// header names, or None when one is malformed (then the tool isn't offered).
fn param_headers(tool: &Value) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let props = tool.get("inputSchema").and_then(|s| s.get("properties")).and_then(Value::as_object);
    for (arg, schema) in props.into_iter().flatten() {
        match schema.get("x-mcp-header") {
            None => {}
            Some(Value::String(h)) if !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => out.push((arg.clone(), format!("Mcp-Param-{h}"))),
            Some(_) => return None,
        }
    }
    Some(out)
}

/// The tool's name for the AI: `mcp__server__tool`, at most 64 characters of
/// letters, digits, _ and - (what OpenAI's API and the others take).
pub fn fn_name(server: &str, tool: &str) -> String {
    use sha2::Digest;
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect::<String>();
    let full = format!("mcp__{}__{}", clean(server), clean(tool));
    if full.len() <= 64 {
        return full;
    }
    let hash = sha2::Sha256::digest(format!("{server}\n{tool}"));
    let tag: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{}_{tag}", &full[..55])
}

/// A tool's parameters as the AI gets them: an object schema, without what's only
/// for MCP.
fn clean_schema(schema: Option<&Value>) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.remove("$schema");
                o.remove("x-mcp-header");
                o.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut s = schema.filter(|s| s.is_object()).cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    strip(&mut s);
    if let Some(o) = s.as_object_mut() {
        o.entry("type").or_insert(json!("object"));
        o.entry("properties").or_insert(json!({}));
    }
    s
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    #[serde(rename = "fn")]
    pub fn_name: String,
    pub server: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub schema: Value,
    /// The server says it changes nothing (`readOnlyHint`).
    pub read_only: bool,
    /// Has a page of its own (MCP Apps).
    pub app: bool,
}

#[derive(Serialize)]
pub struct Problem {
    pub server: String,
    pub error: String,
}

#[derive(Serialize, Default)]
pub struct Tools {
    pub tools: Vec<Tool>,
    pub errors: Vec<Problem>,
}

/// Which server and tool an AI's tool name stands for, from the last `tools()`.
static NAMES: LazyLock<Mutex<HashMap<String, (String, String)>>> = LazyLock::new(Default::default);

fn export(server: &str, tool: &Value, web: bool) -> Option<Tool> {
    let name = tool.get("name").and_then(Value::as_str)?;
    if !visible_to(tool, "model") || (web && param_headers(tool).is_none()) {
        return None;
    }
    let s = |k: &str| tool.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let notes = tool.get("annotations");
    Some(Tool {
        fn_name: fn_name(server, name),
        server: server.to_string(),
        name: name.to_string(),
        title: Some(s("title")).filter(|t| !t.is_empty()).or_else(|| notes.and_then(|a| a.get("title")).and_then(Value::as_str).map(String::from)).unwrap_or_else(|| name.to_string()),
        description: format!("[{server}] {}", s("description")).trim().to_string(),
        schema: clean_schema(tool.get("inputSchema")),
        read_only: notes.and_then(|a| a.get("readOnlyHint")).and_then(Value::as_bool).unwrap_or(false),
        app: page_uri(tool).is_some(),
    })
}

/// The tools of every server that's on, each server at the same time. A server that
/// fails is named in `errors`; the others still count.
pub async fn tools() -> Result<Tools, String> {
    let names: Vec<String> = running_list()?.into_iter().filter(|(_, c)| c.get("disabled").and_then(Value::as_bool) != Some(true)).map(|(n, _)| n).collect();
    let jobs: Vec<_> = names.into_iter().map(|n| tauri::async_runtime::spawn(async move { (n.clone(), server_tools(&n).await) })).collect();
    let mut out = Tools::default();
    let mut map = HashMap::new();
    for job in jobs {
        let (server, r) = job.await.map_err(|e| e.to_string())?;
        match r {
            Ok((c, tools)) => {
                let web = matches!(c.link, Link::Web(_));
                for t in tools.iter().filter_map(|t| export(&server, t, web)) {
                    map.insert(t.fn_name.clone(), (server.clone(), t.name.clone()));
                    out.tools.push(t);
                }
            }
            Err(error) => out.errors.push(Problem { server, error }),
        }
    }
    // Your plugins' and extensions' command tools (plugins.rs runs them). An MCP
    // tool of the same name wins.
    for t in crate::plugins::command_tools() {
        let fn_name = fn_name(&t.plugin.name, &t.name);
        if map.contains_key(&fn_name) {
            continue;
        }
        out.tools.push(Tool {
            fn_name,
            server: t.plugin.name.clone(),
            name: t.name.clone(),
            title: t.name.clone(),
            description: format!("[{}] {}", t.plugin.name, t.description).trim().to_string(),
            schema: clean_schema(t.parameters.as_ref()),
            read_only: t.read_only,
            app: false,
        });
    }
    *NAMES.lock().unwrap() = map;
    Ok(out)
}

/// What a tool gave, as text for the AI.
fn result_text(r: &Value) -> String {
    let mut parts = Vec::new();
    for item in r.get("content").and_then(Value::as_array).into_iter().flatten() {
        let s = |k: &str| item.get(k).and_then(Value::as_str).unwrap_or("");
        match s("type") {
            "text" => parts.push(s("text").to_string()),
            "image" | "audio" => parts.push(format!("[{} {}]", s("type"), s("mimeType"))),
            "resource_link" => parts.push(format!("[link {} {}]", s("name"), s("uri"))),
            "resource" => {
                let res = item.get("resource").cloned().unwrap_or_default();
                match res.get("text").and_then(Value::as_str) {
                    Some(t) => parts.push(t.to_string()),
                    None => parts.push(format!("[resource {}]", res.get("uri").and_then(Value::as_str).unwrap_or(""))),
                }
            }
            _ => {}
        }
    }
    let mut text = parts.join("\n");
    if text.trim().is_empty() {
        if let Some(s) = r.get("structuredContent").filter(|v| !v.is_null()) {
            text = s.to_string();
        }
    }
    if text.len() > MAX_TEXT {
        let cut = (0..=MAX_TEXT).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        text.truncate(cut);
        text.push_str("\n… (cut off: the result was longer)");
    }
    text
}

/// One tool's call, with the server's own name for it.
async fn call_on(server: &str, name: &str, args: Value, who: &str) -> Result<(Arc<Conn>, Value, Value), String> {
    let (mut c, mut tools) = {
        let cfg = server_cfg(server)?;
        let c = conn_for(server, &cfg).await?;
        let t = c.tools.lock().unwrap().clone();
        (c, t)
    };
    if !tools.iter().any(|t| t.get("name").and_then(Value::as_str) == Some(name)) {
        (c, tools) = server_tools(server).await?;
    }
    let tool = tools.into_iter().find(|t| t.get("name").and_then(Value::as_str) == Some(name)).ok_or_else(|| format!("{server} has no tool {name}"))?;
    if !visible_to(&tool, who) {
        return Err(format!("{name} isn't offered to the {who}"));
    }
    let mut extra = vec![("Mcp-Name".to_string(), name.to_string())];
    for (arg, header) in param_headers(&tool).unwrap_or_default() {
        match args.get(&arg) {
            Some(Value::String(s)) => extra.push((header, header_value(s))),
            Some(v @ (Value::Number(_) | Value::Bool(_))) => extra.push((header, v.to_string())),
            _ => {}
        }
    }
    let params = json!({ "name": name, "arguments": args });
    let r = match c.request("tools/call", params.clone(), &extra, WAIT_CALL).await {
        Err(Fail::Other(_)) if !c.alive() => {
            forget(server);
            c = conn_for(server, &server_cfg(server)?).await?;
            c.request("tools/call", params, &extra, WAIT_CALL).await
        }
        r => r,
    }
    .map_err(|e| e.text())?;
    if r.get("resultType").and_then(Value::as_str) == Some("input_required") {
        return Err("the server asked for more input (a question or a sign-in), which Mindbench can't give yet".into());
    }
    Ok((c, tool, r))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// The page, at `mcpapp://localhost/<id>`.
    pub id: String,
    pub server: String,
    pub tool: String,
    pub input: Value,
    pub result: Value,
    pub border: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallOut {
    pub text: String,
    pub is_error: bool,
    pub app: Option<App>,
}

/// A tool call of the AI (its name for the tool, see `fn_name`).
/// A plugin's command tool runs in `cwd`, the chat's project folder.
pub async fn call(fn_name: &str, args: Value, cwd: Option<&str>) -> Result<CallOut, String> {
    if NAMES.lock().unwrap().get(fn_name).is_none() {
        if let Some(r) = crate::plugins::call_tool(fn_name, &args, cwd).await {
            let (text, is_error) = r?;
            return Ok(CallOut { text, is_error, app: None });
        }
        tools().await?;
    }
    let (server, name) = NAMES.lock().unwrap().get(fn_name).cloned().ok_or_else(|| format!("there is no tool {fn_name} (any more)"))?;
    let args = if args.is_object() { args } else { json!({}) };
    let (c, tool, r) = call_on(&server, &name, args.clone(), "model").await?;
    let is_error = r.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let mut app = None;
    if let (false, Some(uri)) = (is_error, page_uri(&tool)) {
        // A page that can't be read doesn't spoil the result.
        if let Ok((html, ui)) = read_page(&c, &uri).await {
            app = Some(App { id: keep_page(html, &ui), server, tool: name, input: args, result: r.clone(), border: ui.get("prefersBorder").and_then(Value::as_bool) });
        }
    }
    Ok(CallOut { text: result_text(&r), is_error, app })
}

/// A call from a tool's page (MCP Apps): only tools the server offers to apps.
pub async fn app_call(server: &str, name: &str, args: Value) -> Result<Value, String> {
    Ok(call_on(server, name, if args.is_object() { args } else { json!({}) }, "app").await?.2)
}

/// `resources/read` for a tool's page.
pub async fn read(server: &str, uri: &str) -> Result<Value, String> {
    let c = conn_for(server, &server_cfg(server)?).await?;
    c.request("resources/read", json!({ "uri": uri }), &[("Mcp-Name".into(), uri.into())], WAIT_CALL).await.map_err(|e| e.text())
}

async fn read_page(c: &Conn, uri: &str) -> Result<(String, Value), String> {
    if let Some(p) = c.pages.lock().unwrap().get(uri) {
        return Ok(p.clone());
    }
    let r = c.request("resources/read", json!({ "uri": uri }), &[("Mcp-Name".into(), uri.into())], WAIT_CALL).await.map_err(|e| e.text())?;
    let item = r.get("contents").and_then(Value::as_array).and_then(|a| a.first()).ok_or("no page")?;
    let mime = item.get("mimeType").and_then(Value::as_str).unwrap_or("");
    if !mime.starts_with("text/html") {
        return Err(format!("the page is {mime}, not HTML"));
    }
    let html = match (item.get("text").and_then(Value::as_str), item.get("blob").and_then(Value::as_str)) {
        (Some(t), _) => t.to_string(),
        (None, Some(b)) => {
            use base64::Engine;
            String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?
        }
        _ => return Err("an empty page".into()),
    };
    if html.len() > 5_000_000 {
        return Err("the page is too big".into());
    }
    let ui = item.get("_meta").and_then(|m| m.get("ui")).cloned().unwrap_or(json!({}));
    c.pages.lock().unwrap().insert(uri.to_string(), (html.clone(), ui.clone()));
    Ok((html, ui))
}

// ---------------------------------------------------------------- pages

/// Pages to show, by id: (html, Content-Security-Policy). The last 40 are kept.
static PAGES: LazyLock<Mutex<Vec<(String, String, String)>>> = LazyLock::new(Default::default);

/// Hosts a page may name for its scripts, styles and requests: `https://host`, with
/// `*.` in front at most. Anything else is left out.
fn domains(v: Option<&Value>) -> String {
    let ok = |d: &&str| {
        let host = d.strip_prefix("https://").or_else(|| d.strip_prefix("wss://")).unwrap_or("");
        let host = host.strip_prefix("*.").unwrap_or(host);
        !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':')
    };
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(ok).collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

pub fn csp(ui: &Value) -> String {
    let c = ui.get("csp");
    let res = domains(c.and_then(|c| c.get("resourceDomains")));
    let connect = domains(c.and_then(|c| c.get("connectDomains")));
    let connect = if connect.is_empty() { "'none'".to_string() } else { connect };
    format!(
        "default-src 'none'; script-src 'self' 'unsafe-inline' {res}; style-src 'self' 'unsafe-inline' {res}; img-src 'self' data: {res}; \
         font-src 'self' data: {res}; media-src 'self' data: {res}; connect-src {connect}; frame-src 'none'; form-action 'none'; base-uri 'none'"
    )
}

fn keep_page(html: String, ui: &Value) -> String {
    let id = crate::vault::random_hex(16);
    let mut pages = PAGES.lock().unwrap();
    pages.push((id.clone(), html, csp(ui)));
    let extra = pages.len().saturating_sub(40);
    pages.drain(..extra);
    id
}

/// A page by id: (html, Content-Security-Policy).
pub fn page(id: &str) -> Option<(String, String)> {
    PAGES.lock().unwrap().iter().find(|(i, ..)| i == id).map(|(_, h, c)| (h.clone(), c.clone()))
}

/// The `mcpapp://` protocol: a page, with its own policy and nothing cached.
pub fn serve(path: &str) -> (u16, Vec<(&'static str, String)>, Vec<u8>) {
    match page(path.trim_start_matches('/')) {
        Some((html, csp)) => (
            200,
            vec![
                ("Content-Type", "text/html; charset=utf-8".into()),
                ("Content-Security-Policy", csp),
                ("X-Content-Type-Options", "nosniff".into()),
                ("Cache-Control", "no-store".into()),
            ],
            html.into_bytes(),
        ),
        None => (404, vec![("Content-Type", "text/plain".into())], b"gone".to_vec()),
    }
}

// ---------------------------------------------------------------- commands

mod commands {
    use super::*;
    use tauri::AppHandle;

    #[tauri::command]
    pub fn mcp_list(app: AppHandle) -> Result<Vec<ServerInfo>, String> {
        place_of(&app)?;
        list()
    }

    #[tauri::command]
    pub fn mcp_add(app: AppHandle, name: String, url: String, command: String, headers: Vec<(String, String)>, env: Vec<(String, String)>) -> Result<(), String> {
        place_of(&app)?;
        add(&name, &url, &command, &headers, &env)
    }

    #[tauri::command]
    pub fn mcp_remove(app: AppHandle, name: String) -> Result<(), String> {
        place_of(&app)?;
        remove(&name)
    }

    #[tauri::command]
    pub fn mcp_enable(app: AppHandle, name: String, on: bool) -> Result<(), String> {
        place_of(&app)?;
        enable(&name, on)
    }

    #[tauri::command]
    pub fn mcp_set_secret(app: AppHandle, name: String, key: String, value: String) -> Result<(), String> {
        place_of(&app)?;
        set_secret(&name, &key, &value)
    }

    #[tauri::command]
    pub fn mcp_import_lumo(app: AppHandle) -> Result<Imported, String> {
        place_of(&app)?;
        import_lumo()
    }

    #[tauri::command]
    pub async fn mcp_tools(app: AppHandle) -> Result<Tools, String> {
        place_of(&app)?;
        tools().await
    }

    #[tauri::command]
    pub async fn mcp_call(app: AppHandle, name: String, args: Value, cwd: Option<String>) -> Result<CallOut, String> {
        place_of(&app)?;
        call(&name, args, cwd.as_deref()).await
    }

    #[tauri::command]
    pub async fn mcp_app_call(app: AppHandle, server: String, name: String, args: Value) -> Result<Value, String> {
        place_of(&app)?;
        app_call(&server, &name, args).await
    }

    #[tauri::command]
    pub async fn mcp_read(app: AppHandle, server: String, uri: String) -> Result<Value, String> {
        place_of(&app)?;
        read(&server, &uri).await
    }
}
pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_names() {
        assert_eq!(split_words(r#"npx -y "@scope/server x" 'a b'"#), vec!["npx", "-y", "@scope/server x", "a b"]);
        assert_eq!(split_words("  "), Vec::<String>::new());
        assert_eq!(fn_name("home assistant", "HassTurnOn"), "mcp__home_assistant__HassTurnOn");
        let long = fn_name("server", &"x".repeat(80));
        assert_eq!(long.len(), 64);
        assert!(long.starts_with("mcp__server__xxx"));
        assert_ne!(long, fn_name("server", &"x".repeat(81)));
        assert!(is_secret("Authorization") && is_secret("HA_TOKEN") && !is_secret("REGION"));
        assert_eq!(shown_url("https://ha.example/api/webhook/mcp_0123abcd"), "https://ha.example/api/webhook/…");
        assert_eq!(shown_url("http://ha.local:8123/api/mcp"), "http://ha.local:8123/api/mcp");
        assert_eq!(shown_url("https://api.githubcopilot.com/mcp/"), "https://api.githubcopilot.com/mcp/");
        assert_eq!(shown_url("https://x.example/mcp?key=geheim"), "https://x.example/mcp/…");
    }

    #[test]
    fn headers_and_policy() {
        assert_eq!(header_value("us-west1"), "us-west1");
        assert_eq!(header_value("café"), "=?base64?Y2Fmw6k=?=");
        let p = csp(&json!({ "csp": { "connectDomains": ["https://api.example.com", "javascript:alert(1)", "https://x; script-src *"], "resourceDomains": ["https://*.cdn.example"] } }));
        assert!(p.contains("connect-src https://api.example.com;"), "{p}");
        assert!(p.contains("script-src 'self' 'unsafe-inline' https://*.cdn.example;"), "{p}");
        assert!(!p.contains("javascript") && !p.contains("x;"));
        assert!(csp(&json!({})).contains("connect-src 'none'"));
    }

    #[test]
    fn tools_for_the_ai() {
        let t = json!({ "name": "get", "description": "Gets it", "annotations": { "readOnlyHint": true },
            "inputSchema": { "$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object",
                "properties": { "region": { "type": "string", "x-mcp-header": "Region" } } },
            "_meta": { "ui": { "resourceUri": "ui://s/page" } } });
        let e = export("s", &t, true).unwrap();
        assert!(e.read_only && e.app);
        assert_eq!(e.description, "[s] Gets it");
        assert!(e.schema.get("$schema").is_none() && e.schema["properties"]["region"].get("x-mcp-header").is_none());
        assert_eq!(param_headers(&t).unwrap(), vec![("region".to_string(), "Mcp-Param-Region".to_string())]);
        // Only for apps, or a header Mindbench can't send: not for the AI.
        assert!(export("s", &json!({ "name": "a", "_meta": { "ui": { "visibility": ["app"] } } }), false).is_none());
        let bad = json!({ "name": "b", "inputSchema": { "properties": { "x": { "x-mcp-header": 5 } } } });
        assert!(export("s", &bad, true).is_none() && export("s", &bad, false).is_some());
        assert_eq!(export("s", &json!({ "name": "c" }), false).unwrap().schema, json!({ "type": "object", "properties": {} }));
    }

    #[test]
    fn results_as_text() {
        let r = json!({ "content": [{ "type": "text", "text": "on" }, { "type": "image", "data": "AA", "mimeType": "image/png" },
            { "type": "resource", "resource": { "uri": "x://1", "text": "body" } }] });
        assert_eq!(result_text(&r), "on\n[image image/png]\nbody");
        assert_eq!(result_text(&json!({ "content": [], "structuredContent": { "t": 21 } })), r#"{"t":21}"#);
    }

    /// The list, its secrets and both kinds of server, against tools/mcp-test-server.mjs
    /// (needs node; skipped without it). One test, as the list's folder is set once.
    #[test]
    fn servers_end_to_end() {
        let Ok(node) = which("node") else {
            eprintln!("no node: skipped");
            return;
        };
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/mcp-test-server.mjs");
        let dir = std::env::temp_dir().join(format!("mindbench-mcp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        use_dev_dir(dir.clone());
        fn rt<F: std::future::Future>(f: F) -> F::Output {
            tauri::async_runtime::block_on(f)
        }

        // A modern and an older server as programs; the older one needs its token.
        let cmd = |mode: &str| format!("{} {} {mode}", node.display(), script.display());
        add("new", "", &cmd("stdio"), &[], &[]).unwrap();
        add("old", "", &cmd("stdio-legacy"), &[], &[("TEST_TOKEN".into(), "t0ken".into())]).unwrap();
        let saved = std::fs::read_to_string(dir.join("mcp.json")).unwrap();
        assert!(saved.contains("${secret:test_token}") && !saved.contains("t0ken"), "{saved}");
        assert_eq!(add("new", "", "x", &[], &[]), Err("mcp-name-taken".to_string()));

        // Two chats at once, server not running yet: it starts once.
        let both = rt(async {
            let start = || {
                let cfg = server_cfg("new").unwrap();
                tauri::async_runtime::spawn(async move { conn_for("new", &cfg).await })
            };
            let (a, b) = (start(), start());
            (a.await.unwrap().unwrap(), b.await.unwrap().unwrap())
        });
        assert!(Arc::ptr_eq(&both.0, &both.1));
        drop(both);

        let all = rt(tools()).unwrap();
        assert!(all.errors.is_empty(), "{:?}", all.errors.iter().map(|e| &e.error).collect::<Vec<_>>());
        let names: Vec<&str> = all.tools.iter().map(|t| t.fn_name.as_str()).collect();
        assert!(names.contains(&"mcp__new__light") && names.contains(&"mcp__old__light"), "{names:?}");
        assert!(!names.iter().any(|n| n.ends_with("__app_only")));

        // The modern one: no handshake; its page comes along.
        let out = rt(call("mcp__new__light", json!({ "room": "hall", "on": true }), None)).unwrap();
        assert_eq!(out.text, "hall light on (2026-07-28)");
        let app = out.app.expect("a page");
        let (html, policy) = page(&app.id).unwrap();
        assert!(html.contains("<title>light</title>") && policy.contains("connect-src 'none'"));
        assert_eq!(serve(&format!("/{}", app.id)).0, 200);
        assert_eq!(serve("/nope").0, 404);
        // The older one, after `initialize`; its token reached it.
        assert_eq!(rt(call("mcp__old__light", json!({ "room": "hall", "on": false }), None)).unwrap().text, "hall light off (2025-06-18, token ok)");
        // A tool error is a result, not a failure; asking for input is refused.
        assert!(rt(call("mcp__new__fails", json!({}), None)).unwrap().is_error);
        assert!(rt(call("mcp__new__asks", json!({}), None)).err().unwrap().contains("more input"));
        // Only for the page: refused to the AI, allowed to the page.
        assert!(rt(app_call("new", "app_only", json!({}))).is_ok());
        assert!(rt(call_on("new", "app_only", json!({}), "model")).is_err());

        // Over HTTP: a modern server, and an older one with sessions and a token.
        let (port, child) = start_http(&node, &script);
        let _server = Stop(child);
        remove("new").unwrap();
        add("web", &format!("http://127.0.0.1:{port}/mcp"), "", &[], &[]).unwrap();
        add("webold", &format!("http://127.0.0.1:{port}/legacy"), "", &[("Authorization".into(), "Bearer t0ken".into())], &[]).unwrap();
        add("webbad", &format!("http://127.0.0.1:{port}/legacy"), "", &[("Authorization".into(), "Bearer wrong".into())], &[]).unwrap();
        let all = rt(tools()).unwrap();
        assert_eq!(all.errors.len(), 1, "{:?}", all.errors.iter().map(|e| &e.error).collect::<Vec<_>>());
        assert!(all.errors[0].server == "webbad" && all.errors[0].error.starts_with("mcp-refused: HTTP 401"));
        assert_eq!(rt(call("mcp__web__light", json!({ "room": "café", "on": true }), None)).unwrap().text, "café light on (2026-07-28, region café)");
        assert_eq!(rt(call("mcp__webold__light", json!({ "room": "hall", "on": true }), None)).unwrap().text, "hall light on (2025-06-18, token ok)");

        // Off, then on again; a missing secret is named.
        enable("web", false).unwrap();
        assert!(!rt(tools()).unwrap().tools.iter().any(|t| t.server == "web"));
        enable("web", true).unwrap();
        secret_set("old", "test_token", None).unwrap();
        assert_eq!(list().unwrap().iter().find(|s| s.name == "old").unwrap().missing, vec!["test_token"]);
        assert!(rt(tools()).unwrap().errors.iter().any(|e| e.server == "old" && e.error == "needs-secret:test_token"));
        set_secret("old", "test_token", "t0ken").unwrap();
        assert!(rt(tools()).unwrap().errors.iter().all(|e| e.server != "old"));

        // For Lumo Code: secrets filled in, web servers only when it takes them, one
        // that's off or misses a secret left out; other messages as they were.
        let names = |line: &str| -> Vec<String> {
            let v: Value = serde_json::from_str(line).unwrap();
            let mut n: Vec<String> = v["params"]["mcpServers"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
            n.sort();
            n
        };
        let start = r#"{"jsonrpc":"2.0","id":3,"method":"session/new","params":{"cwd":"/p","mcpServers":[]}}"#;
        enable("webbad", false).unwrap();
        secret_set("old", "test_token", None).unwrap();
        assert_eq!(names(&with_acp_servers(start, true)), ["web", "webold"]);
        set_secret("old", "test_token", "t0ken").unwrap();
        let sent: Value = serde_json::from_str(&with_acp_servers(start, true)).unwrap();
        assert_eq!(names(&sent.to_string()), ["old", "web", "webold"]);
        let by = |n: &str| sent["params"]["mcpServers"].as_array().unwrap().iter().find(|s| s["name"] == n).unwrap().clone();
        assert_eq!(by("webold")["type"], "http");
        assert_eq!(by("webold")["headers"], json!([{ "name": "Authorization", "value": "Bearer t0ken" }]));
        assert_eq!(by("old")["env"], json!([{ "name": "TEST_TOKEN", "value": "t0ken" }]));
        assert!(by("old").get("type").is_none() && by("old")["command"].as_str().unwrap().contains("node"));
        assert_eq!(names(&with_acp_servers(&start.replace("session/new", "session/load"), false)), ["old"]);
        let own = r#"{"method":"session/new","params":{"mcpServers":[{"name":"x","command":"y","args":[],"env":[]}]}}"#;
        assert_eq!(with_acp_servers(own, true), own);
        let prompt = r#"{"method":"session/prompt","params":{"mcpServers":[]}}"#;
        assert_eq!(with_acp_servers(prompt, true), prompt);

        CONNS.lock().unwrap().clear();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn which(program: &str) -> Result<PathBuf, ()> {
        std::env::split_paths(&std::env::var_os("PATH").ok_or(())?).map(|d| d.join(program)).find(|p| p.is_file()).ok_or(())
    }

    /// Stops the stand-in server also when the test fails.
    struct Stop(Child);
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = self.0.kill();
        }
    }

    fn start_http(node: &Path, script: &Path) -> (u16, Child) {
        let mut child = Command::new(node).arg(script).arg("http").stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        (line.trim().parse().expect("port"), child)
    }
}
