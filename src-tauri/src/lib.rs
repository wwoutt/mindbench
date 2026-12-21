// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The Rust side only runs `lumo`: it starts `lumo acp` processes and passes their
// newline-delimited JSON-RPC lines to and from the web view, runs one-off `lumo`
// commands (plugin, mcp, whoami, ...) and lists skill folders. The protocol itself
// is handled in TypeScript (src/lib/rpc.ts).

use serde::Serialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

mod ai;
mod apk_update;
mod chat;
pub mod people;
pub mod guard;
pub mod mcp;
pub mod web;
pub mod github;
pub mod plugins;
pub mod memory;
pub mod engine;
pub mod sessions;
mod phone;
mod portable;
mod portable_update;
pub mod remote;
mod claude;
mod files;
mod local;
#[cfg(desktop)]
pub mod localai;
#[cfg(mobile)]
#[path = "localai_mobile.rs"]
pub mod localai;
mod search;
mod secrets;
mod share;
mod sync;
mod usage;
pub mod vault;

struct AgentProc {
    child: Child,
    stdin: ChildStdin,
    /// Tells a restarted agent apart from the one it replaced under the same id.
    generation: u64,
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Default)]
struct Agents(Mutex<HashMap<String, AgentProc>>);

#[derive(Clone, Serialize)]
struct LinePayload {
    id: String,
    line: String,
}

#[derive(Clone, Serialize)]
struct ExitPayload {
    id: String,
    code: Option<i32>,
    generation: u64,
}

#[derive(Serialize)]
struct CliOutput {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

#[derive(Serialize)]
struct Skill {
    name: String,
    description: String,
    path: String,
    scope: String,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// A folder typed as "~/Sync" or "~" means your home folder, as in a terminal.
pub(crate) fn expand_home(path: &str) -> String {
    let p = path.trim();
    let rest = if p == "~" { Some("") } else { p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) };
    match (rest, home_dir()) {
        (Some(rest), Some(home)) if rest.is_empty() => home.to_string_lossy().into_owned(),
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => p.to_string(),
    }
}

#[tauri::command]
fn path_expand(path: String) -> String {
    expand_home(&path)
}

pub(crate) fn lumo_home() -> Option<PathBuf> {
    std::env::var_os("LUMO_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".lumo")))
}

/// Finds the `lumo` program: `override_path` if given, then $LUMO_BIN, then PATH,
/// then the folder `install.sh` puts it in. A desktop launcher's PATH often lacks
/// ~/.local/bin, hence the fallback.
fn find_lumo(override_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = override_path.filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = std::env::var_os("LUMO_BIN") {
        return Some(PathBuf::from(p));
    }
    let exe = if cfg!(windows) { "lumo.exe" } else { "lumo" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    // Next to Mindbench (the portable version on a stick may carry it), where
    // Lumo Code's Windows installer puts it, where install.sh puts it.
    let beside = portable::exe_dir().map(|d| d.join(exe));
    let windows = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("lumo").join(exe));
    let home = home_dir();
    let unix = home.iter().flat_map(|h| [h.join(".local/bin").join(exe), h.join(".cargo/bin").join(exe)]);
    beside.into_iter().chain(windows).chain(unix).find(|p| p.is_file())
}

fn lumo_command(lumo: Option<&str>) -> Result<Command, String> {
    let path = find_lumo(lumo).ok_or_else(|| "lumo-not-found".to_string())?;
    let mut cmd = Command::new(path);
    cmd.env("NO_COLOR", "1");
    without_appimage_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(cmd)
}

/// Run from an AppImage, Mindbench has the AppImage's own GTK and GLib settings in its
/// environment. Programs it starts (Lumo Code, and the browser that one may open)
/// would load the AppImage's libraries with them and can hang, so they get the
/// environment as it was before the AppImage started.
pub(crate) fn without_appimage_env(cmd: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR").filter(|_| std::env::var_os("APPIMAGE").is_some()) else { return };
    for var in [
        "APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_DATA_PREFIX", "GTK_THEME", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH",
        "GIO_MODULE_DIR", "GTK_EXE_PREFIX", "GTK_PATH", "GTK_IM_MODULE_FILE", "GDK_PIXBUF_MODULE_FILE",
    ] {
        cmd.env_remove(var);
    }
    // Lists of folders: only the AppImage's own entries go.
    for var in ["XDG_DATA_DIRS", "LD_LIBRARY_PATH", "PATH"] {
        if let Some(v) = std::env::var_os(var) {
            let kept: Vec<_> = std::env::split_paths(&v).filter(|p| !p.starts_with(&appdir)).collect();
            match std::env::join_paths(kept) {
                Ok(j) if !j.is_empty() => cmd.env(var, j),
                _ => cmd.env_remove(var),
            };
        }
    }
}

#[tauri::command]
fn lumo_path(lumo: Option<String>) -> Option<String> {
    find_lumo(lumo.as_deref()).map(|p| p.to_string_lossy().into_owned())
}

/// Starts `lumo [args] acp` in `cwd` under the name `id`. Its stdout lines arrive as
/// `agent://line` events, stderr lines as `agent://stderr`, and its end as `agent://exit`.
#[tauri::command]
fn agent_start(
    app: AppHandle,
    agents: State<'_, Agents>,
    id: String,
    cwd: String,
    args: Vec<String>,
    env: HashMap<String, String>,
    lumo: Option<String>,
) -> Result<u64, String> {
    let mut map = agents.0.lock().map_err(|e| e.to_string())?;
    if let Some(mut old) = map.remove(&id) {
        let _ = old.child.kill();
        let _ = old.child.wait();
    }
    if let Some(p) = ai::provider_in(&args) {
        ai::ensure_provider(p)?;
    }
    let mut cmd = lumo_command(lumo.as_deref())?;
    // The key saved in Mindbench for this provider, if any (see ai.rs).
    if let Some((var, key)) = ai::key_env(&args) {
        cmd.env(var, key);
    }
    cmd.args(&args)
        .arg("acp")
        .current_dir(&cwd)
        .envs(&env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;

    let generation = GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (app_out, id_out) = (app.clone(), id.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let _ = app_out.emit("agent://line", LinePayload { id: id_out.clone(), line });
        }
        // stdout closed: the process is ending. Reap it and report its exit code.
        let code = app_out
            .state::<Agents>()
            .0
            .lock()
            .ok()
            .and_then(|mut m| match m.get(&id_out) {
                Some(p) if p.generation == generation => m.remove(&id_out),
                _ => None,
            })
            .and_then(|mut p| p.child.wait().ok())
            .and_then(|s| s.code());
        let _ = app_out.emit("agent://exit", ExitPayload { id: id_out, code, generation });
    });
    let (app_err, id_err) = (app.clone(), id.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            let _ = app_err.emit("agent://stderr", LinePayload { id: id_err.clone(), line });
        }
    });
    map.insert(id, AgentProc { child, stdin, generation });
    Ok(generation)
}

#[tauri::command]
fn agent_send(app: tauri::AppHandle, agents: State<'_, Agents>, id: String, line: String, mcp_http: Option<bool>) -> Result<(), String> {
    // Your MCP servers go to Lumo Code too, when a session starts (mcp.rs); their
    // secrets are filled in here, so they never pass through the page.
    let line = match mcp_http {
        Some(http) if mcp::ready(&app).is_ok() => mcp::with_acp_servers(&line, http),
        _ => line,
    };
    let mut map = agents.0.lock().map_err(|e| e.to_string())?;
    let proc_ = map.get_mut(&id).ok_or("agent-not-running")?;
    proc_
        .stdin
        .write_all(line.as_bytes())
        .and_then(|_| proc_.stdin.write_all(b"\n"))
        .and_then(|_| proc_.stdin.flush())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn agent_stop(agents: State<'_, Agents>, id: String) -> Result<(), String> {
    let mut map = agents.0.lock().map_err(|e| e.to_string())?;
    if let Some(p) = map.get_mut(&id) {
        let _ = p.child.kill();
    }
    Ok(())
}

/// Runs a one-off `lumo` command (e.g. `plugin list`) and returns its output.
#[tauri::command]
async fn lumo_cli(
    args: Vec<String>,
    cwd: Option<String>,
    lumo: Option<String>,
) -> Result<CliOutput, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = lumo_command(lumo.as_deref())?;
        cmd.args(&args).stdin(Stdio::null());
        if let Some(dir) = cwd.filter(|d| !d.is_empty()) {
            cmd.current_dir(dir);
        }
        let out = cmd.output().map_err(|e| e.to_string())?;
        Ok(CliOutput {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reads `name` and `description` from a SKILL.md front matter block.
fn parse_front_matter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    let (mut name, mut desc) = (None, None);
    // The key whose value continues on the indented lines below (`description: >`).
    let mut block: Option<(String, Vec<String>)> = None;
    let mut set = |key: &str, value: String| match key {
        "name" => name = Some(value),
        "description" => desc = Some(value),
        _ => {}
    };
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some((_, parts)) = block.as_mut() {
            if line.starts_with(' ') || line.starts_with('\t') || line.trim().is_empty() {
                parts.push(line.trim().to_string());
                continue;
            }
            let (key, parts) = block.take().unwrap();
            set(&key, parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" "));
        }
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim();
            if matches!(value, "" | ">" | ">-" | "|" | "|-") {
                block = Some((key.trim().to_string(), Vec::new()));
                continue;
            }
            let unquoted = if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                value[1..value.len() - 1].replace("\\\"", "\"")
            } else {
                value.trim_matches('\'').to_string()
            };
            set(key.trim(), unquoted);
        }
    }
    if let Some((key, parts)) = block {
        set(&key, parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" "));
    }
    (name, desc)
}

fn skills_in(dir: &Path, scope: &str, out: &mut Vec<Skill>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let file = entry.path().join("SKILL.md");
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let (name, description) = parse_front_matter(&text);
        out.push(Skill {
            name: name.unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned()),
            description: description.unwrap_or_default(),
            path: file.to_string_lossy().into_owned(),
            scope: scope.to_string(),
        });
    }
}

/// Prompt templates (`<name>.md`, used as `/name`): scope "prompt", or
/// "prompt:<plugin>".
fn prompts_in(dir: &Path, scope: &str, out: &mut Vec<Skill>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let file = entry.path();
        if file.extension().is_none_or(|x| x != "md") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let (name, description) = parse_front_matter(&text);
        let first = prompt_body(&text).lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(120).collect::<String>();
        out.push(Skill {
            name: name.unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            description: description.unwrap_or(first),
            path: file.to_string_lossy().into_owned(),
            scope: scope.to_string(),
        });
    }
}

/// A prompt template without its front matter.
fn prompt_body(text: &str) -> &str {
    text.strip_prefix("---").and_then(|rest| rest.split_once("\n---").map(|(_, body)| body.trim_start_matches(['-', '\r', '\n']))).unwrap_or(text)
}

/// Lists skills in the folders Lumo Code reads: its own home (~/.lumo/skills), your
/// plugins' skills and, for a project, its .lumo/skills, .agents/skills and
/// .claude/skills; and prompt templates (~/.lumo/prompts, your plugins', a project's
/// .lumo/prompts). Yours win over a plugin's of the same name, as in Lumo Code.
#[tauri::command]
fn list_skills(cwd: Option<String>) -> Vec<Skill> {
    let mut out = Vec::new();
    if let Some(home) = lumo_home() {
        skills_in(&home.join("skills"), "global", &mut out);
        prompts_in(&home.join("prompts"), "prompt", &mut out);
    }
    if let Some(dir) = cwd.filter(|d| !d.is_empty()) {
        let root = PathBuf::from(dir);
        for sub in [".lumo/skills", ".agents/skills", ".claude/skills"] {
            skills_in(&root.join(sub), "project", &mut out);
        }
        prompts_in(&root.join(".lumo/prompts"), "prompt", &mut out);
    }
    for p in plugins::plugins() {
        if let Some(d) = p.folder("skills") {
            skills_in(&d, &format!("plugin:{}", p.name), &mut out);
        }
        if let Some(d) = p.folder("prompts") {
            prompts_in(&d, &format!("prompt:{}", p.name), &mut out);
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|s| seen.insert((s.scope.starts_with("prompt"), s.name.clone())));
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// A skill for the own engine (direct.ts): its SKILL.md, with a list of the other
/// files in its folder; or with `file`, one of those. Only skills `list_skills`
/// finds, and only files inside the skill's folder.
/// With `prompt`, a prompt template's text instead (front matter left out).
#[tauri::command]
fn skill_read(cwd: Option<String>, name: String, file: Option<String>, prompt: Option<bool>) -> Result<String, String> {
    let prompt = prompt.unwrap_or(false);
    let skill = list_skills(cwd).into_iter().find(|s| s.name == name && s.scope.starts_with("prompt") == prompt).ok_or_else(|| format!("skill-unknown: {name}"))?;
    if prompt {
        let text = std::fs::read_to_string(&skill.path).map_err(|e| e.to_string())?;
        return Ok(prompt_body(&text).to_string());
    }
    let dir = Path::new(&skill.path).parent().ok_or("skill-unknown")?.canonicalize().map_err(|e| e.to_string())?;
    let read = |p: &Path| -> Result<String, String> {
        let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if meta.len() > 256 * 1024 {
            return Err("skill-file-too-big: more than 256 KB".into());
        }
        std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|e| e.to_string())
    };
    if let Some(f) = file.filter(|f| !f.trim().is_empty() && f.trim() != "SKILL.md") {
        let p = dir.join(f.trim()).canonicalize().map_err(|_| format!("skill-no-file: {f}"))?;
        if !p.starts_with(&dir) || !p.is_file() {
            return Err(format!("skill-no-file: {f}"));
        }
        return read(&p);
    }
    let mut text = read(&dir.join("SKILL.md"))?;
    let files: Vec<String> = walkdir::WalkDir::new(&dir)
        .max_depth(3)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.file_name() != "SKILL.md")
        .filter_map(|e| e.path().strip_prefix(&dir).ok().map(|p| p.to_string_lossy().replace('\\', "/")))
        .filter(|p| !p.split('/').any(|part| part.starts_with('.')))
        .take(60)
        .collect();
    text = format!("Skill folder: {}\n\n{text}", dir.display());
    if !files.is_empty() {
        text.push_str(&format!("\n\n--- Other files of this skill (read one with the skill tool's `file`):\n{}", files.join("\n")));
    }
    Ok(text)
}

/// `list_skills` for the dev tools (vault_cli).
pub fn skills_json(cwd: Option<String>) -> serde_json::Value {
    serde_json::to_value(list_skills(cwd)).unwrap_or_default()
}

/// `skill_read` for the dev tools (vault_cli).
pub fn skill_text(cwd: Option<String>, name: String, file: Option<String>, prompt: Option<bool>) -> Result<String, String> {
    skill_read(cwd, name, file, prompt)
}

/// Makes a new skill folder with a SKILL.md and returns the file's path.
#[tauri::command]
fn create_skill(
    name: String,
    description: String,
    cwd: Option<String>,
) -> Result<String, String> {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if slug.is_empty() {
        return Err("empty-name".into());
    }
    let base = match cwd.filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(".lumo/skills"),
        None => lumo_home().ok_or("no-home")?.join("skills"),
    };
    let dir = base.join(&slug);
    if dir.exists() {
        return Err("exists".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("SKILL.md");
    let body = format!(
        "---\nname: {slug}\ndescription: {}\n---\n\n# {}\n\nDescribe here what the agent should do when this skill is used.\n",
        description.replace('\n', " "),
        name.trim()
    );
    std::fs::write(&file, body).map_err(|e| e.to_string())?;
    Ok(file.to_string_lossy().into_owned())
}

/// The folder the chats without a project run in (Lumo Code needs a working folder).
#[tauri::command]
fn chat_dir(app: AppHandle) -> Result<String, String> {
    let dir = portable::data_dir(&app)?.join("chats");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Opens Lumo's own chat (lumo.proton.me) in a window of its own. That window gets
/// no capabilities (see capabilities/default.json), so the site can't call Mindbench.
#[tauri::command]
async fn open_lumo_chat(app: AppHandle) -> Result<(), String> {
    #[cfg(mobile)]
    return Err(format!("not on the phone: {}", app.package_info().name));
    #[cfg(desktop)]
    if let Some(w) = app.get_webview_window("lumo-chat") {
        let _ = w.unminimize();
        let _ = w.show();
        return w.set_focus().map_err(|e| e.to_string());
    }
    #[cfg(desktop)]
    {
        let url = "https://lumo.proton.me/".parse::<tauri::Url>().map_err(|e| e.to_string())?;
        tauri::WebviewWindowBuilder::new(&app, "lumo-chat", tauri::WebviewUrl::External(url))
            .title("Lumo")
            .inner_size(1100.0, 820.0)
            .build()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    portable::prepare();
    portable_update::tidy();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init());
    // The phone app is installed as an APK: no self-update; secrets in its own folder.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build()).plugin(tauri_plugin_process::init());
    #[cfg(mobile)]
    let builder = builder.setup(|app| {
        secrets::init(app.path().app_data_dir()?);
        Ok(())
    });
    builder
        // The pages of MCP tools (mcp.rs), each with its own strict policy.
        .register_uri_scheme_protocol("mcpapp", |_ctx, req| {
            let (status, headers, body) = mcp::serve(req.uri().path());
            let mut res = tauri::http::Response::builder().status(status);
            for (k, v) in headers {
                res = res.header(k, v);
            }
            res.body(std::borrow::Cow::<[u8]>::Owned(body)).unwrap_or_default()
        })
        .manage(Agents::default())
        .invoke_handler(tauri::generate_handler![
            lumo_path,
            agent_start,
            agent_send,
            agent_stop,
            lumo_cli,
            list_skills,
            create_skill,
            skill_read,
            web::web_fetch,
            plugins::plugin_hooks,
            plugins::plugins_overview,
            localai::local_ai_status,
            localai::local_ai_sort,
            localai::local_ai_download,
            localai::local_ai_cancel,
            localai::local_ai_remove,
            localai::local_ai_measure,
            github::github_login_start,
            github::github_login_finish,
            github::github_login_cancel,
            web::web_search,
            web::web_search_key,
            memory::memory_sync,
            chat_dir,
            open_lumo_chat,
            ai::ai_models,
            ai::ai_has_key,
            ai::ai_set_key,
            ai::lumo_login,
            local::local_models,
            local::ollama_pull,
            claude::claude_skills,
            claude::link_claude_skills,
            claude::unlink_claude_skill,
            files::project_files,
            files::revert_file,
            files::open_path,
            files::save_text_file,
            search::search_sessions,
            sync::device_name,
            vault::vault_tick,
            vault::vault_busy,
            vault::vault_read,
            vault::vault_search,
            vault::vault_usage,
            ai::openrouter_free_tier,
            chat::chat_models,
            chat::model_endings,
            chat::chat_set_key,
            chat::chat_send,
            chat::chat_cancel,
            share::share_pull,
            people::sync_people,
            guard::guard_check,
            engine::engine_tool,
            engine::engine_cancel,
            mcp::mcp_list,
            mcp::mcp_add,
            mcp::mcp_remove,
            mcp::mcp_enable,
            mcp::mcp_set_secret,
            mcp::mcp_import_lumo,
            mcp::mcp_tools,
            mcp::mcp_call,
            mcp::mcp_app_call,
            mcp::mcp_read,
            engine::engine_context,
            sessions::engine_sessions,
            sessions::session_delete,
            sessions::engine_session_read,
            sessions::engine_session_append,
            guard::guard_allow,
            guard::guard_install,
            ai::ai_set_url,
            portable::is_portable,
            portable_update::portable_update_install,
            vault::vault_browse,
            vault::vault_open,
            vault::vault_append,
            vault::vault_start,
            vault::vault_delete,
            phone::phone_find_sync,
            phone::phone_files_access,
            phone::phone_files_ask,
            path_expand,
            phone::phone_background,
            apk_update::android_update_check,
            apk_update::android_update_install,
            remote::remote_dir,
            remote::remote_password_set,
            remote::remote_password_has,
            remote::remote_check,
            remote::remote_mirror,
            vault::vault_fork_read,
            vault::vault_fork_delete,
            share::share_passphrase_set,
            share::share_passphrase_has,
            share::share_sync,
            usage::lumo_config,
            usage::usage_records,
            usage::plan_check_dir,
            usage::remove_check_session
        ])
        .on_window_event(|window, event| {
            // Don't leave `lumo acp` processes behind when the window closes.
            if let (tauri::WindowEvent::Destroyed, "main") = (event, window.label()) {
                if let Ok(mut map) = window.state::<Agents>().0.lock() {
                    for (_, mut p) in map.drain() {
                        let _ = p.child.kill();
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Mindbench");
}

#[cfg(test)]
mod tests {
    use super::parse_front_matter;

    #[test]
    fn skills_for_the_own_engine() {
        let root = std::env::temp_dir().join(format!("mindbench-skill-test-{}", std::process::id()));
        let skill = root.join(".claude/skills/greet");
        std::fs::create_dir_all(skill.join("ref")).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: greet\ndescription: Says hi\n---\nSay hi.\n").unwrap();
        std::fs::write(skill.join("ref/words.md"), "hoi").unwrap();
        std::fs::write(root.join("secret.txt"), "no").unwrap();
        let cwd = Some(root.to_string_lossy().into_owned());
        let text = super::skill_read(cwd.clone(), "greet".into(), None, None).unwrap();
        assert!(text.contains("Say hi.") && text.contains("ref/words.md"), "{text}");
        assert_eq!(super::skill_read(cwd.clone(), "greet".into(), Some("ref/words.md".into()), None).unwrap(), "hoi");
        assert!(super::skill_read(cwd.clone(), "greet".into(), Some("../../../secret.txt".into()), None).unwrap_err().starts_with("skill-no-file"));
        assert!(super::skill_read(cwd.clone(), "other".into(), None, None).unwrap_err().starts_with("skill-unknown"));
        // A prompt template of the same name: only as a prompt.
        std::fs::create_dir_all(root.join(".lumo/prompts")).unwrap();
        std::fs::write(root.join(".lumo/prompts/greet.md"), "---\ndescription: Greets\n---\nGreet $ARGUMENTS.\n").unwrap();
        std::fs::write(root.join(".lumo/prompts/plain.md"), "Just do it.\n").unwrap();
        let all = super::list_skills(cwd.clone());
        assert!(all.iter().any(|s| s.name == "greet" && s.scope == "prompt" && s.description == "Greets"));
        assert!(all.iter().any(|s| s.name == "plain" && s.description == "Just do it."));
        assert!(super::skill_read(cwd.clone(), "greet".into(), None, None).unwrap().contains("Say hi."));
        assert_eq!(super::skill_read(cwd, "greet".into(), None, Some(true)).unwrap().trim(), "Greet $ARGUMENTS.");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_front_matter() {
        let (n, d) = parse_front_matter("---\nname: review\ndescription: \"Check a diff\"\n---\nbody");
        assert_eq!(n.as_deref(), Some("review"));
        assert_eq!(d.as_deref(), Some("Check a diff"));
    }

    #[test]
    fn reads_folded_description() {
        let (n, d) = parse_front_matter("---\nname: cave\ndescription: >\n  Talk short.\n  Save tokens.\nother: x\n---\n");
        assert_eq!(n.as_deref(), Some("cave"));
        assert_eq!(d.as_deref(), Some("Talk short. Save tokens."));
        let (_, d) = parse_front_matter("---\ndescription: \"say \\\"hi\\\" first\"\n---\n");
        assert_eq!(d.as_deref(), Some("say \"hi\" first"));
    }

    #[test]
    fn a_tilde_means_home() {
        use crate::{expand_home, home_dir};
        let home = home_dir().unwrap();
        assert_eq!(expand_home("~"), home.to_string_lossy());
        assert_eq!(expand_home(" ~/Sync "), home.join("Sync").to_string_lossy());
        assert_eq!(expand_home("/data/sync"), "/data/sync");
        assert_eq!(expand_home("~other/x"), "~other/x");
    }

    #[test]
    fn no_front_matter() {
        assert_eq!(parse_front_matter("# Title"), (None, None));
    }
}
