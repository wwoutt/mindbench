// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

//! Lumo Code's plugins and extensions for Mindbench's own engine. A plugin is a
//! folder with a `plugin.json`, turned on in `$LUMO_HOME/config.json` (Lumo Code's
//! `lumo plugin add` clones or unpacks it into `$LUMO_HOME/plugins/<name>`); an
//! extension is a folder in `$LUMO_HOME/extensions` with an `extension.json`. Only
//! your own (in `$LUMO_HOME`): a project's need `lumo trust`, which Mindbench can't
//! check, so they stay with Lumo Code.
//!
//! What the own engine takes from them: skills and prompt templates (lib.rs
//! `list_skills`), MCP servers and command tools (mcp.rs, so they go through the
//! same asking and cards as MCP tools) and hooks (`plugin_hooks`, run by direct.ts).
//! Not their `ui` part, which is for Lumo Code's terminal.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Most of a tool's or hook's output that is kept.
const MAX_OUT: usize = 32_768;

#[derive(Clone, Debug)]
pub struct Plugin {
    pub name: String,
    pub dir: PathBuf,
    pub manifest: Value,
    pub options: Map<String, Value>,
    /// Why it isn't used: not installed, an option missing, a broken plugin.json.
    pub problem: Option<String>,
    /// An extension (tools only, `LUMO_EXTENSION_DIR`) rather than a plugin.
    pub extension: bool,
}

/// `~/x` or a path relative to `base`.
fn place(path: &str, base: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => crate::home_dir().map(|h| h.join(rest)).unwrap_or_else(|| PathBuf::from(path)),
        None => base.join(path),
    }
}

/// `${NAME}` from the environment, as Lumo Code fills in option values.
fn from_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else { break };
        out.push_str(&std::env::var(&rest[i + 2..i + j]).unwrap_or_default());
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

fn read_json(file: &Path) -> Result<Option<Value>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| format!("{}: {e}", file.display())),
        Err(_) => Ok(None),
    }
}

/// The plugins and extensions in `home` (Lumo Code's folder), in order: plugins as
/// `config.json` lists them, then extensions by folder name.
pub fn plugins_in(home: &Path) -> Vec<Plugin> {
    let mut out = Vec::new();
    let config = read_json(&home.join("config.json")).ok().flatten().unwrap_or_default();
    for (name, entry) in config.get("plugins").and_then(Value::as_object).into_iter().flatten() {
        if entry.get("enabled").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let dir = match entry.get("path").and_then(Value::as_str) {
            Some(p) => place(p, home),
            None => home.join("plugins").join(name),
        };
        let mut p = Plugin { name: name.clone(), dir, manifest: Value::Null, options: Map::new(), problem: None, extension: false };
        match read_json(&p.dir.join("plugin.json")) {
            Ok(Some(m)) => p.manifest = m,
            Ok(None) => p.problem = Some("plugin-not-installed".into()),
            Err(e) => p.problem = Some(format!("plugin-broken: {e}")),
        }
        let given = entry.get("options").and_then(Value::as_object).cloned().unwrap_or_default();
        let spec = p.manifest.get("options").and_then(Value::as_object).cloned().unwrap_or_default();
        for (key, value) in &given {
            let value = match value {
                Value::String(s) => json!(from_env(s)),
                v => v.clone(),
            };
            p.options.insert(key.clone(), value);
        }
        for (key, s) in &spec {
            let missing = p.options.get(key).is_none_or(|v| v.is_null() || v.as_str() == Some(""));
            if missing {
                match s.get("default") {
                    Some(d) => {
                        p.options.insert(key.clone(), d.clone());
                    }
                    None if s.get("required").and_then(Value::as_bool) == Some(true) && p.problem.is_none() => {
                        p.problem = Some(format!("plugin-needs-option: {key}"));
                    }
                    None => {}
                }
            }
        }
        out.push(p);
    }
    let mut ext: Vec<PathBuf> = std::fs::read_dir(home.join("extensions")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("extension.json").is_file()).collect();
    ext.sort();
    for dir in ext {
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (manifest, problem) = match read_json(&dir.join("extension.json")) {
            Ok(m) => (m.unwrap_or_default(), None),
            Err(e) => (Value::Null, Some(format!("plugin-broken: {e}"))),
        };
        let name = manifest.get("name").and_then(Value::as_str).unwrap_or(&folder).to_string();
        out.push(Plugin { name, dir, manifest, options: Map::new(), problem, extension: true });
    }
    out
}

/// Yours, from Lumo Code's folder.
pub fn plugins() -> Vec<Plugin> {
    crate::lumo_home().map(|h| plugins_in(&h)).unwrap_or_default()
}

impl Plugin {
    pub fn ok(&self) -> bool {
        self.problem.is_none()
    }

    /// `${PLUGIN_DIR}` and `${options.NAME}` filled in; other `${…}` stay.
    pub fn fill(&self, s: &str) -> String {
        let mut out = s.replace("${PLUGIN_DIR}", &self.dir.to_string_lossy());
        for (k, v) in &self.options {
            let text = match v {
                Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            out = out.replace(&format!("${{options.{k}}}"), &text);
        }
        out
    }

    fn fill_all(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => json!(self.fill(s)),
            Value::Array(a) => Value::Array(a.iter().map(|x| self.fill_all(x)).collect()),
            Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), self.fill_all(x))).collect()),
            v => v.clone(),
        }
    }

    /// What its commands get in their environment.
    pub fn env(&self) -> Vec<(String, String)> {
        let dir = self.dir.to_string_lossy().into_owned();
        if self.extension {
            return vec![("LUMO_EXTENSION_DIR".into(), dir)];
        }
        vec![("LUMO_PLUGIN".into(), self.name.clone()), ("LUMO_PLUGIN_DIR".into(), dir), ("LUMO_PLUGIN_OPTIONS".into(), Value::Object(self.options.clone()).to_string())]
    }

    /// A folder of it: `skills` or `prompts`, or what `plugin.json` names instead.
    pub fn folder(&self, key: &str) -> Option<PathBuf> {
        if self.extension || !self.ok() {
            return None;
        }
        let sub = self.manifest.get(key).and_then(Value::as_str).unwrap_or(key);
        Some(self.dir.join(sub)).filter(|d| d.is_dir())
    }
}

/// The MCP servers of your plugins, as mcp.json entries: named like the plugin when
/// the server is, else `<plugin>-<server>` (as in Lumo Code).
pub fn mcp_servers() -> Vec<(String, Value)> {
    servers_of(&plugins())
}

fn servers_of(plugins: &[Plugin]) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for p in plugins.iter().filter(|p| p.ok() && !p.extension) {
        for (key, cfg) in p.manifest.get("mcpServers").and_then(Value::as_object).into_iter().flatten() {
            let name = if *key == p.name { key.clone() } else { format!("{}-{key}", p.name) };
            let mut cfg = p.fill_all(cfg);
            if let Some(o) = cfg.as_object_mut() {
                if o.contains_key("command") {
                    let env = o.entry("env").or_insert_with(|| json!({}));
                    if let Some(env) = env.as_object_mut() {
                        for (k, v) in p.env() {
                            env.entry(k).or_insert(json!(v));
                        }
                    }
                }
            }
            out.push((name, cfg));
        }
    }
    out
}

/// A command tool of a plugin or extension.
#[derive(Clone, Debug)]
pub struct CmdTool {
    pub plugin: Plugin,
    pub name: String,
    pub description: String,
    pub parameters: Option<Value>,
    pub command: String,
    /// `"effect": "read"`: it changes nothing, so it goes without asking.
    pub read_only: bool,
    pub timeout: Duration,
}

pub fn command_tools() -> Vec<CmdTool> {
    tools_of(&plugins())
}

fn tools_of(plugins: &[Plugin]) -> Vec<CmdTool> {
    let mut out = Vec::new();
    for p in plugins.iter().filter(|p| p.ok()) {
        for t in p.manifest.get("tools").and_then(Value::as_array).into_iter().flatten() {
            let s = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            if s("name").is_empty() || s("command").is_empty() {
                continue;
            }
            out.push(CmdTool {
                plugin: p.clone(),
                name: s("name"),
                description: s("description"),
                parameters: t.get("parameters").cloned(),
                command: p.fill(&s("command")),
                read_only: s("effect") == "read",
                timeout: Duration::from_millis(t.get("timeout_ms").and_then(Value::as_u64).unwrap_or(120_000)),
            });
        }
    }
    out
}

/// Runs `cmd` in `cwd` with `input` on its input; its exit code (None when it was
/// stopped after `timeout`), what it printed and what it printed as errors.
pub fn run(cmd: &str, cwd: &Path, input: &str, env: &[(String, String)], timeout: Duration) -> Result<(Option<i32>, String, String), String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.raw_arg(format!("/D /S /C \"{cmd}\""));
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).envs(env.iter().map(|(k, v)| (k, v)));
    let mut child = command.spawn().map_err(|e| format!("couldn't start `{cmd}`: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.by_ref().take(4 * MAX_OUT as u64).read_to_end(&mut buf);
                let _ = std::io::copy(&mut p, &mut std::io::sink());
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if start.elapsed() > timeout => {
                crate::engine::kill_tree(&mut child);
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let cut = |mut s: String| {
        if s.len() > MAX_OUT {
            let at = (0..=MAX_OUT).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
            s.truncate(at);
            s.push_str("\n… (cut off)");
        }
        s
    };
    Ok((code, cut(out.join().unwrap_or_default()), cut(err.join().unwrap_or_default())))
}

/// A tool call by its name for the AI (mcp.rs `fn_name`), or None when it isn't a
/// plugin's tool. It runs in the project folder (or the plugin's, in Chat) and gets
/// the arguments as JSON on its input. Returns the text and whether it failed.
pub async fn call_tool(fn_name: &str, args: &Value, cwd: Option<&str>) -> Option<Result<(String, bool), String>> {
    let tool = command_tools().into_iter().find(|t| crate::mcp::fn_name(&t.plugin.name, &t.name) == fn_name)?;
    let cwd = cwd.filter(|c| !c.is_empty()).map(PathBuf::from).unwrap_or_else(|| tool.plugin.dir.clone());
    let mut env = tool.plugin.env();
    env.push(("LUMO_ROOT".into(), cwd.to_string_lossy().into_owned()));
    let input = if args.is_object() { args.to_string() } else { "{}".into() };
    let r = tauri::async_runtime::spawn_blocking(move || run(&tool.command, &cwd, &input, &env, tool.timeout)).await;
    Some(match r {
        Err(e) => Err(e.to_string()),
        Ok(Err(e)) => Err(e),
        Ok(Ok((code, out, err))) => {
            let mut text = out.trim_end().to_string();
            if !err.trim().is_empty() {
                text.push_str(&format!("\n[stderr]\n{}", err.trim_end()));
            }
            match code {
                Some(0) => Ok((text, false)),
                Some(c) => Ok((format!("{text}\n[exit code {c}]"), true)),
                None => Ok((format!("{text}\n[stopped: it ran longer than {} s]", tool.timeout.as_secs()), true)),
            }
        }
    })
}

/// The events a hook can be for, as Lumo Code names them.
const EVENTS: [&str; 7] = ["session_start", "user_prompt", "pre_tool", "post_tool", "turn_end", "pre_compact", "session_end"];

/// `sessionStart`, `SessionStart` and `session_start` alike.
fn event_name(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
struct Hook {
    event: String,
    matcher: Option<String>,
    command: String,
    env: Vec<(String, String)>,
    timeout: Duration,
}

/// A plugin's hooks, from a list or (as Cursor and Claude Code write them) an
/// object keyed by event, with matcher groups.
fn hooks_of(p: &Plugin) -> Vec<Hook> {
    fn one(event: &str, h: &Value, matcher: Option<&str>, p: &Plugin) -> Option<Hook> {
        if h.get("type").and_then(Value::as_str).is_some_and(|t| t != "command") {
            return None;
        }
        let command = h.get("command").and_then(Value::as_str)?;
        let event = event_name(h.get("event").and_then(Value::as_str).unwrap_or(event));
        if !EVENTS.contains(&event.as_str()) {
            return None;
        }
        let ms = h.get("timeout_ms").and_then(Value::as_u64).or_else(|| h.get("timeout").and_then(Value::as_u64).map(|s| s * 1000)).unwrap_or(60_000);
        let env = h.get("env").and_then(Value::as_object).map(|o| o.iter().map(|(k, v)| (k.clone(), p.fill(v.as_str().unwrap_or(&v.to_string())))).collect()).unwrap_or_default();
        let matcher = h.get("match").or_else(|| h.get("matcher")).and_then(Value::as_str).or(matcher).map(String::from);
        Some(Hook { event, matcher, command: p.fill(command), env, timeout: Duration::from_millis(ms) })
    }
    let mut out = Vec::new();
    match p.manifest.get("hooks") {
        Some(Value::Array(list)) => out.extend(list.iter().filter_map(|h| one("", h, None, p))),
        Some(Value::Object(by_event)) => {
            for (event, list) in by_event {
                for h in list.as_array().into_iter().flatten() {
                    match h.get("hooks").and_then(Value::as_array) {
                        Some(group) => {
                            let m = h.get("matcher").or_else(|| h.get("match")).and_then(Value::as_str);
                            out.extend(group.iter().filter_map(|x| one(event, x, m, p)));
                        }
                        None => out.extend(one(event, h, None, p)),
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// `*` for anything, `|` between alternatives.
fn matches(pattern: &str, name: &str) -> bool {
    fn glob(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => glob(&p[1..], s) || (!s.is_empty() && glob(p, &s[1..])),
            (Some(a), Some(b)) if a == b => glob(&p[1..], &s[1..]),
            _ => false,
        }
    }
    pattern.split('|').any(|alt| glob(alt.trim().as_bytes(), name.as_bytes()))
}

/// The names a hook may match a tool of the own engine by: its own, and what Lumo
/// Code calls the same tool (hooks are written for Lumo Code).
fn tool_names(tool: &str) -> Vec<String> {
    let lumo = match tool {
        "run_command" => Some("bash__run".to_string()),
        "write_file" => Some("filesystem__fs_write".into()),
        "edit_file" => Some("filesystem__fs_edit".into()),
        "read_file" => Some("filesystem__fs_read".into()),
        "list_dir" | "find_files" | "search" => Some("filesystem__fs_search".into()),
        "web_fetch" => Some("web__fetch".into()),
        "skill" => Some("skills__load".into()),
        t => t.strip_prefix("mcp__").map(|rest| format!("mcp-{rest}")),
    };
    std::iter::once(tool.to_string()).chain(lumo).collect()
}

#[derive(Serialize, Debug)]
pub struct HookRun {
    pub plugin: String,
    /// None: it was stopped after its time.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Runs the hooks of your plugins for `event`, one after another, in the project
/// folder (or the home folder, in Chat), with `input` plus `event` on their input.
/// direct.ts decides what their exit codes and output mean.
#[tauri::command]
pub async fn plugin_hooks(event: String, cwd: Option<String>, input: Value) -> Result<Vec<HookRun>, String> {
    let tool = input.get("tool").and_then(Value::as_str).unwrap_or("").to_string();
    let names = tool_names(&tool);
    let jobs: Vec<(Plugin, Hook)> = plugins()
        .into_iter()
        .filter(|p| p.ok() && !p.extension)
        .flat_map(|p| hooks_of(&p).into_iter().map(move |h| (p.clone(), h)))
        .filter(|(_, h)| h.event == event && h.matcher.as_deref().is_none_or(|m| names.iter().any(|n| matches(m, n))))
        .collect();
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let root = cwd.filter(|c| !c.is_empty()).map(PathBuf::from).or_else(crate::home_dir).unwrap_or_else(|| PathBuf::from("."));
    let mut stdin = input.as_object().cloned().unwrap_or_default();
    stdin.insert("event".into(), json!(event));
    stdin.entry("session_id").or_insert(json!(""));
    let stdin = Value::Object(stdin).to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for (p, h) in jobs {
            let mut env = p.env();
            env.extend([("LUMO_HOOK_EVENT".into(), event.clone()), ("LUMO_TOOL".into(), tool.clone()), ("LUMO_ROOT".into(), root.to_string_lossy().into_owned())]);
            env.extend(h.env.clone());
            let (code, o, e) = run(&h.command, &root, &stdin, &env, h.timeout).unwrap_or_else(|e| (Some(1), String::new(), e));
            out.push(HookRun { plugin: p.name, code, out: o, err: e });
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub name: String,
    pub extension: bool,
    pub description: String,
    pub problem: Option<String>,
    pub skills: usize,
    pub prompts: usize,
    pub servers: Vec<String>,
    pub tools: Vec<String>,
    pub hooks: Vec<String>,
}

/// What each of your plugins and extensions gives the own engine (the Plugins tab).
#[tauri::command]
pub fn plugins_overview() -> Vec<Overview> {
    let all = plugins();
    let count = |d: Option<PathBuf>, skill: bool| {
        d.and_then(|d| std::fs::read_dir(d).ok())
            .map(|r| r.flatten().filter(|e| if skill { e.path().join("SKILL.md").is_file() } else { e.path().extension().is_some_and(|x| x == "md") }).count())
            .unwrap_or(0)
    };
    all.iter()
        .map(|p| {
            let one = std::slice::from_ref(p);
            // turn_end hooks are Lumo Code's only: the own engine doesn't run them.
            let mut hooks: Vec<String> = hooks_of(p).into_iter().map(|h| h.event).filter(|e| e != "turn_end").collect();
            hooks.sort_by_key(|e| EVENTS.iter().position(|x| x == e));
            hooks.dedup();
            Overview {
                name: p.name.clone(),
                extension: p.extension,
                description: p.manifest.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                problem: p.problem.clone(),
                skills: count(p.folder("skills"), true),
                prompts: count(p.folder("prompts"), false),
                servers: servers_of(one).into_iter().map(|(n, _)| n).collect(),
                tools: tools_of(one).into_iter().map(|t| t.name).collect(),
                hooks: if p.extension { vec![] } else { hooks },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn plugins_as_lumo_code_has_them() {
        let home = std::env::temp_dir().join(format!("mindbench-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("MINDBENCH_TEST_KEY", "k3y");
        write(
            &home.join("config.json"),
            r#"{ "plugins": {
                "demo": { "source": "github:x/demo", "options": { "key": "${MINDBENCH_TEST_KEY}" } },
                "off": { "path": "~/nowhere", "enabled": false },
                "missing": { "source": "github:x/missing" },
                "needy": { "source": "github:x/needy" } } }"#,
        );
        write(
            &home.join("plugins/demo/plugin.json"),
            r#"{ "description": "A demo",
                "options": { "key": { "type": "string", "secret": true, "required": true }, "n": { "type": "integer", "default": 5 } },
                "mcpServers": { "demo": { "command": "python3", "args": ["${PLUGIN_DIR}/s.py", "${options.n}"] },
                                "extra": { "url": "https://x.example/mcp", "headers": { "Authorization": "Bearer ${options.key}" } } },
                "tools": [ { "name": "hello", "description": "Says hi", "command": "echo hi ${options.n}", "effect": "read" } ],
                "hooks": { "UserPrompt": [ { "command": "echo ctx" } ],
                           "preTool": [ { "matcher": "bash__run", "hooks": [ { "type": "command", "command": "./check.sh", "timeout": 5 } ] } ],
                           "Stop": [ { "command": "not lumo's" } ] } }"#,
        );
        write(&home.join("plugins/demo/skills/groet/SKILL.md"), "---\nname: groet\n---\nZeg hoi.");
        write(&home.join("plugins/needy/plugin.json"), r#"{ "options": { "key": { "type": "string", "required": true } } }"#);
        write(&home.join("extensions/jira/extension.json"), r#"{ "name": "jira", "tools": [ { "name": "search", "command": "python3 s.py", "parameters": { "type": "object" } } ] }"#);

        let all = plugins_in(&home);
        let names: Vec<(&str, Option<&str>)> = all.iter().map(|p| (p.name.as_str(), p.problem.as_deref())).collect();
        assert_eq!(
            names,
            vec![("demo", None), ("missing", Some("plugin-not-installed")), ("needy", Some("plugin-needs-option: key")), ("jira", None)]
        );
        let demo = &all[0];
        assert_eq!(demo.options["key"], "k3y");
        assert_eq!(demo.options["n"], 5);
        assert!(demo.folder("skills").is_some());

        let servers = servers_of(&all);
        assert_eq!(servers.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), vec!["demo", "demo-extra"]);
        assert_eq!(servers[0].1["args"], json!([format!("{}/s.py", demo.dir.display()), "5"]));
        assert_eq!(servers[0].1["env"]["LUMO_PLUGIN"], "demo");
        assert_eq!(servers[1].1["headers"]["Authorization"], "Bearer k3y");
        assert!(servers[1].1.get("env").is_none());

        let tools = tools_of(&all);
        assert_eq!(tools.iter().map(|t| (t.plugin.name.as_str(), t.name.as_str(), t.read_only)).collect::<Vec<_>>(), vec![("demo", "hello", true), ("jira", "search", false)]);
        assert_eq!(tools[0].command, "echo hi 5");

        let hooks = hooks_of(demo);
        assert_eq!(hooks.len(), 2, "{hooks:?}");
        let pre = hooks.iter().find(|h| h.event == "pre_tool").unwrap();
        assert_eq!((pre.matcher.as_deref(), pre.timeout), (Some("bash__run"), Duration::from_secs(5)));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn hooks_match_tools_by_both_names() {
        assert!(tool_names("run_command").iter().any(|n| matches("filesystem__fs_*|bash__run", n)));
        assert!(tool_names("edit_file").iter().any(|n| matches("filesystem__fs_*", n)));
        assert!(!tool_names("read_file").iter().any(|n| matches("filesystem__fs_write|filesystem__fs_edit", n)));
        assert!(tool_names("mcp__ha__turn_on").iter().any(|n| matches("mcp-ha__*", n)));
        assert_eq!(event_name("SessionStart"), "session_start");
        assert_eq!(event_name("user_prompt"), "user_prompt");
    }

    #[cfg(unix)]
    #[test]
    fn commands_get_their_input_and_a_time_limit() {
        let dir = std::env::temp_dir();
        let (code, out, _) = run("cat; echo \" $LUMO_PLUGIN\"", &dir, "{\"q\":1}", &[("LUMO_PLUGIN".into(), "demo".into())], Duration::from_secs(5)).unwrap();
        assert_eq!((code, out.trim()), (Some(0), "{\"q\":1} demo"));
        let (code, _, err) = run("echo nee >&2; exit 2", &dir, "", &[], Duration::from_secs(5)).unwrap();
        assert_eq!((code, err.trim()), (Some(2), "nee"));
        let t = Instant::now();
        let (code, _, _) = run("sleep 5", &dir, "", &[], Duration::from_millis(300)).unwrap();
        assert!(code.is_none() && t.elapsed() < Duration::from_secs(3));
    }
}
