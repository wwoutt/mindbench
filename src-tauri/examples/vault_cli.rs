// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// For development only (not part of the app): the conversation sync of
// src/vault.rs over stdin/stdout, one JSON request per line, so tools/dev-bridge.mjs
// and tests can run the real code without the desktop app. The passphrase comes
// in the request; in the app it comes from the system keyring.
//
//   cargo run --example vault_cli
//   {"cmd":"tick","root":"/sync","sessions":"/home/me/.lumo/sessions","state":"/tmp/st","device":"laptop","pass":"…","args":{}}

use mindbench_lib::{engine, guard, mcp, people, sessions};
use mindbench_lib::vault::{passphrase_changed, TickArgs, Vault};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

fn mcp_cmd(cmd: &str, req: &Value) -> Result<Value, String> {
    use tauri::async_runtime::block_on;
    let s = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let pairs = |k: &str| -> Vec<(String, String)> {
        req[k].as_array().into_iter().flatten().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).collect()
    };
    mcp::use_dev_dir(PathBuf::from(std::env::var("LUMO_HOME").map_err(|_| "LUMO_HOME not set")?).join("mindbench-mcp"));
    fn to<T: serde::Serialize>(v: Result<T, String>) -> Result<Value, String> {
        v.and_then(|x| serde_json::to_value(x).map_err(|e| e.to_string()))
    }
    match cmd {
        // The small local AI (localai.rs), with the model at $MINDBENCH_MODEL.
        "local_ai_status" | "local_ai_sort" | "local_ai_measure" => {
            use mindbench_lib::localai;
            let path = PathBuf::from(std::env::var("MINDBENCH_MODEL").unwrap_or_default());
            match cmd {
                "local_ai_status" => Ok(json!({ "available": true, "ready": localai::on_disk(&path), "bytes": localai::MODEL_BYTES, "downloading": false })),
                "local_ai_sort" => to(localai::sort_at(path, s("question"))),
                _ => to(localai::measure_at(&path)),
            }
        }
        "mcp_list" => to(mcp::list()),
        "mcp_add" => to(mcp::add(&s("name"), &s("url"), &s("command"), &pairs("headers"), &pairs("env"))),
        "mcp_remove" => to(mcp::remove(&s("name"))),
        "mcp_acp_line" => Ok(json!(mcp::with_acp_servers(&s("line"), req["http"].as_bool().unwrap_or(false)))),
        "mcp_enable" => to(mcp::enable(&s("name"), req["on"].as_bool().unwrap_or(true))),
        "mcp_set_secret" => to(mcp::set_secret(&s("name"), &s("key"), &s("value"))),
        "mcp_import_lumo" => to(mcp::import_lumo()),
        "github_save" => to(mindbench_lib::github::save(&s("token"))),
        "mcp_tools" => to(block_on(mcp::tools())),
        "mcp_call" => to(block_on(mcp::call(&s("name"), req["args"].clone(), req["cwd"].as_str()))),
        "mcp_app_call" => to(block_on(mcp::app_call(&s("server"), &s("name"), req["args"].clone()))),
        "mcp_read" => to(block_on(mcp::read(&s("server"), &s("uri")))),
        "skill_read" => to(mindbench_lib::skill_text(req["cwd"].as_str().map(String::from), s("name"), req["file"].as_str().map(String::from), req["prompt"].as_bool())),
        "web_fetch" => to(block_on(mindbench_lib::web::web_fetch(s("url"), req["start"].as_u64().map(|n| n as usize)))),
        "web_search" => to(block_on(mindbench_lib::web::search_with(&s("query"), None))),
        // Your Lumo Code plugins (plugins.rs), from $LUMO_HOME.
        "list_skills" => Ok(mindbench_lib::skills_json(req["cwd"].as_str().map(String::from))),
        "plugins_overview" => to(Ok(mindbench_lib::plugins::plugins_overview())),
        "plugin_hooks" => to(block_on(mindbench_lib::plugins::plugin_hooks(s("event"), req["cwd"].as_str().map(String::from), req["input"].clone()))),
        "mcp_page" => Ok(mcp::page(&s("id")).map(|(html, csp)| json!({ "html": html, "csp": csp })).unwrap_or(Value::Null)),
        _ => Err(format!("unknown {cmd}")),
    }
}

fn run(req: &Value) -> Result<Value, String> {
    let s = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let pass = s("pass");
    let root = PathBuf::from(s("root"));
    match s("cmd").as_str() {
        // Asking before risky actions (guard.rs); the hook is this program with --lumo-guard.
        "guard_check" => return Ok(json!(guard::guard_check(req["args"].clone(), s("cwd")))),
        "guard_allow" => return guard::guard_allow(req["args"].clone()).map(|_| Value::Null),
        // The own engine's tools (engine.rs).
        "engine_tool" => return engine::run_as(std::path::Path::new(&s("cwd")), &s("name"), &req["args"], !req["preview"].as_bool().unwrap_or(false), &engine::Ctx { id: "", guard: req["guard"].as_bool().unwrap_or(true), on_out: &|_| {} }).map(|o| json!(o)),
        // The own engine's conversations (sessions.rs), in $LUMO_HOME/sessions.
        "engine_sessions" | "engine_session_read" | "engine_session_append" | "engine_session_delete" => {
            let dir = std::path::PathBuf::from(std::env::var("LUMO_HOME").map_err(|_| "LUMO_HOME not set")?).join("sessions");
            let (cwd, id) = (s("cwd"), s("id"));
            return match req["cmd"].as_str().unwrap_or("") {
                "engine_sessions" => Ok(json!(sessions::list(&dir, &cwd))),
                "engine_session_read" => sessions::read_as(&dir, &cwd, &id, req["sizeOnly"].as_bool().unwrap_or(false)).map(|r| json!(r)),
                "engine_session_delete" => sessions::delete(&dir, &cwd, &id).map(|_| Value::Null),
                _ => sessions::append(&dir, &cwd, &id, req["lines"].as_array().map(Vec::as_slice).unwrap_or(&[])).map(|n| json!(n)),
            };
        }
        // The sync folder on a WebDAV server (remote.rs): a mirror round for a local copy.
        "remote_dir" => return Ok(json!(mindbench_lib::remote::copy_in(&PathBuf::from(s("data")), &s("url")))),
        "remote_check" => return tauri::async_runtime::block_on(mindbench_lib::remote::WebDav::new(&s("url"), &s("user"), &s("password"))?.check()).map(|_| Value::Null),
        "remote_mirror" => {
            let seed = Some(s("seed")).filter(|x| !x.is_empty());
            let out = tauri::async_runtime::block_on(mindbench_lib::remote::mirror_at(&s("url"), &s("user"), &s("password"), &root, req["pushOnly"].as_bool().unwrap_or(false), seed.as_deref()))?;
            return serde_json::to_value(out).map_err(|e| e.to_string());
        }
        "engine_context" => return Ok(json!(engine::context(std::path::Path::new(&s("cwd"))))),
        // MCP servers of the own engine (mcp.rs): the list in $LUMO_HOME/mindbench-mcp,
        // secrets in a file there instead of the keyring.
        c if c.starts_with("mcp_") || c.starts_with("local_ai_") || matches!(c, "skill_read" | "web_fetch" | "web_search" | "github_save" | "list_skills" | "plugin_hooks" | "plugins_overview") => return mcp_cmd(c, req),
        "guard_install" => return guard::guard_install(req["on"].as_bool().unwrap_or(false)).map(|_| Value::Null),
        // Several people in one sync folder (people.rs), as share_passphrase_set and sync_people do.
        "choose" => {
            let old = Some(pass.as_str()).filter(|p| !p.is_empty());
            return serde_json::to_value(people::choose(&root, &s("newPass"), old, req.get("newPerson").and_then(Value::as_bool).unwrap_or(false))?).map_err(|e| e.to_string());
        }
        "space" => return Ok(json!(people::space(&root.to_string_lossy(), &pass)?)),
        "people" => {
            let mine = !pass.is_empty() && people::find(&root, &pass).is_some();
            return Ok(json!({ "count": people::spaces(&root).len(), "mine": mine }));
        }
        _ => {}
    }
    // This person's space, as the app's commands use.
    let root = people::space(&root.to_string_lossy(), &pass)?;
    let v = Vault { root, sessions: PathBuf::from(s("sessions")), state_dir: PathBuf::from(s("state")), me: s("device") };
    let pass = move || if pass.is_empty() { Err("sync-no-passphrase".to_string()) } else { Ok(pass.clone()) };
    let out = match s("cmd").as_str() {
        "tick" => {
            let args: TickArgs = serde_json::from_value(req.get("args").cloned().unwrap_or(json!({}))).map_err(|e| e.to_string())?;
            serde_json::to_value(v.tick(&pass, &args)?)
        }
        "delete" => serde_json::to_value(v.delete(&pass, &s("sessionId"))?),
        "busy" => serde_json::to_value(v.busy(&pass, &s("sessionId"), req.get("on").and_then(Value::as_bool).unwrap_or(false))?),
        "browse" => serde_json::to_value(v.browse(&pass)?),
        "read" => serde_json::to_value(v.read(&pass, &s("id"))?),
        "open" => serde_json::to_value(v.open(&pass, &s("id"))?),
        "append" => serde_json::to_value(v.append(&pass, &s("id"), &serde_json::from_value::<Vec<mindbench_lib::vault::Said>>(req.get("said").cloned().unwrap_or_default()).map_err(|e| e.to_string())?)?),
        "start" => serde_json::to_value(v.start(&pass, &s("sessionId"), &serde_json::from_value::<Vec<mindbench_lib::vault::Said>>(req.get("said").cloned().unwrap_or_default()).map_err(|e| e.to_string())?)?),
        "search" => serde_json::to_value(v.search(&pass, &s("query"))?),
        "usage" => serde_json::to_value(v.usage(&pass, req.get("mine").filter(|m| !m.is_null()))?),
        "forkRead" => serde_json::to_value(v.read_fork(&pass, &s("file"))?),
        "forkDelete" => serde_json::to_value(v.delete_fork(&s("file"))?),
        "passChanged" => serde_json::to_value(passphrase_changed(Some(&v.root), &s("newPass"), &v.me)?),
        other => return Err(format!("unknown command {other}")),
    };
    out.map_err(|e| e.to_string())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(guard::FLAG) {
        std::process::exit(guard::hook_main());
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => match run(&req) {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "err": e }),
            },
            Err(e) => json!({ "err": e.to_string() }),
        };
        let _ = writeln!(stdout, "{reply}");
        let _ = stdout.flush();
    }
}
