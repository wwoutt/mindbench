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

use mindbench_lib::vault::{passphrase_changed, TickArgs, Vault};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

fn run(req: &Value) -> Result<Value, String> {
    let s = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let v = Vault { root: PathBuf::from(s("root")), sessions: PathBuf::from(s("sessions")), state_dir: PathBuf::from(s("state")), me: s("device") };
    let pass = s("pass");
    let pass = move || if pass.is_empty() { Err("sync-no-passphrase".to_string()) } else { Ok(pass.clone()) };
    let out = match s("cmd").as_str() {
        "tick" => {
            let args: TickArgs = serde_json::from_value(req.get("args").cloned().unwrap_or(json!({}))).map_err(|e| e.to_string())?;
            serde_json::to_value(v.tick(&pass, &args)?)
        }
        "busy" => serde_json::to_value(v.busy(&pass, &s("sessionId"), req.get("on").and_then(Value::as_bool).unwrap_or(false))?),
        "read" => serde_json::to_value(v.read(&pass, &s("id"))?),
        "search" => serde_json::to_value(v.search(&pass, &s("query"))?),
        "forkRead" => serde_json::to_value(v.read_fork(&s("file"))?),
        "forkDelete" => serde_json::to_value(v.delete_fork(&s("file"))?),
        "passChanged" => serde_json::to_value(passphrase_changed(Some(&v.root), &s("newPass"), &v.me)?),
        other => return Err(format!("unknown command {other}")),
    };
    out.map_err(|e| e.to_string())
}

fn main() {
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
