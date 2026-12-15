// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Usage data that Lumo Code keeps on this machine: which provider it is set to, and
// the tokens of every model reply in its session files (~/.lumo/sessions/*/*.jsonl).
// Nothing here reads Lumo Code's credentials or secrets.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

use crate::lumo_home;

#[derive(Serialize, Default)]
pub struct LumoConfig {
    pub(crate) provider: Option<String>,
    model: Option<String>,
}

/// The provider and model Lumo Code uses when none is given (its config.json).
/// Only these two fields are read.
#[tauri::command]
pub fn lumo_config() -> LumoConfig {
    let Some(file) = lumo_home().map(|h| h.join("config.json")) else { return LumoConfig::default() };
    let Ok(text) = std::fs::read_to_string(file) else { return LumoConfig::default() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return LumoConfig::default() };
    let get = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    LumoConfig { provider: get("provider"), model: get("model") }
}

/// One model reply: when, which provider, and its tokens.
#[derive(Serialize)]
pub struct UsageRecord {
    /// "<session id>:<seq>", the same on every device, to count a reply once.
    id: String,
    ts: i64,
    provider: String,
    model: String,
    input: u64,
    output: u64,
}

#[derive(Serialize, Default)]
pub struct UsageScan {
    records: Vec<UsageRecord>,
    /// The newest `remaining_limits` object any reply carried, if Lumo sent one.
    limits: Option<Value>,
    limits_ts: Option<i64>,
}

fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|x| find_key(x, key))),
        Value::Array(items) => items.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}

fn scan_file(path: &Path, since_ms: i64, out: &mut UsageScan) {
    let Ok(file) = std::fs::File::open(path) else { return };
    let mut provider = String::from("?");
    let mut model = String::new();
    let mut sid = String::new();
    for (i, line) in BufReader::new(file).lines().enumerate() {
        let Ok(line) = line else { break };
        let first = i == 0;
        let wanted = first || line.contains("\"usage\"") || line.contains("remaining_limits");
        if !wanted {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let ts = v.get("ts").and_then(Value::as_i64).unwrap_or(0);
        let body = v.get("body").unwrap_or(&Value::Null);
        if first {
            let get = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
            provider = get("provider").unwrap_or(provider);
            model = get("model").unwrap_or_default();
            sid = get("session_id").unwrap_or_default();
            continue;
        }
        if let Some(limits) = find_key(body, "remaining_limits") {
            if out.limits_ts.map_or(true, |t| ts >= t) {
                out.limits = Some(limits.clone());
                out.limits_ts = Some(ts);
            }
        }
        if ts < since_ms {
            continue;
        }
        if let Some(u) = body.get("usage").filter(|u| u.is_object()) {
            let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
            let seq = v.get("seq").and_then(Value::as_u64).unwrap_or(i as u64);
            out.records.push(UsageRecord {
                id: format!("{sid}:{seq}"),
                ts,
                provider: provider.clone(),
                // The model that answered, when the reply says (it may differ from the start).
                model: body.get("served_by").and_then(Value::as_str).map_or_else(|| model.clone(), str::to_string),
                input: n("prompt_tokens"),
                output: n("completion_tokens"),
            });
        }
    }
}

/// Every model reply since `since_ms` (milliseconds since 1970) in Lumo Code's
/// session files, for the usage screen to add up by day and provider.
#[tauri::command]
pub async fn usage_records(since_ms: i64) -> Result<UsageScan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = UsageScan::default();
        let Some(root) = lumo_home().map(|h| h.join("sessions")) else { return out };
        let Ok(dirs) = std::fs::read_dir(root) else { return out };
        let since_secs = std::time::Duration::from_millis(since_ms.max(0) as u64);
        let cutoff = std::time::UNIX_EPOCH + since_secs;
        for dir in dirs.flatten() {
            let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
            for f in files.flatten() {
                let path = f.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                // Files untouched since the cutoff can't hold newer replies.
                let fresh = f.metadata().and_then(|m| m.modified()).map_or(true, |t| t >= cutoff);
                if fresh {
                    scan_file(&path, since_ms, &mut out);
                }
            }
        }
        out.records.sort_by_key(|r| r.ts);
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// A folder of Mindbench's own where the plan check opens its throwaway session, so
/// it never shows up in a real project's session list.
#[tauri::command]
pub fn plan_check_dir(app: AppHandle) -> Result<String, String> {
    let dir: PathBuf = crate::portable::cache_dir(&app)?.join("plan-check");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Deletes the session file the plan check made. Only a file whose header says it
/// belongs to `cwd` (the plan-check folder) and whose name carries `session_id`.
#[tauri::command]
pub fn remove_check_session(app: AppHandle, cwd: String, session_id: String) -> Result<u32, String> {
    if cwd != plan_check_dir(app)? {
        return Err("not the plan-check folder".into());
    }
    let short: String = session_id.chars().take(8).collect();
    let Some(root) = lumo_home().map(|h| h.join("sessions")) else { return Ok(0) };
    let mut removed = 0;
    for dir in std::fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
        let before = removed;
        for f in files.flatten() {
            let path = f.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.ends_with(&format!("_{short}.jsonl")) {
                continue;
            }
            let header = std::fs::File::open(&path)
                .ok()
                .and_then(|file| BufReader::new(file).lines().next())
                .and_then(Result::ok)
                .and_then(|l| serde_json::from_str::<Value>(&l).ok());
            let file_cwd = header.as_ref().and_then(|h| h.pointer("/body/cwd")).and_then(Value::as_str);
            let file_id = header.as_ref().and_then(|h| h.pointer("/body/session_id")).and_then(Value::as_str);
            if file_cwd == Some(cwd.as_str()) && file_id.map_or(true, |id| id == session_id) {
                std::fs::remove_file(&path).map_err(|e| e.to_string())?;
                removed += 1;
            }
        }
        // Leave no empty folder behind for the plan-check folder (remove_dir only
        // removes an empty one).
        if removed > before {
            let _ = std::fs::remove_dir(dir.path());
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_usage_and_limits() {
        let dir = std::env::temp_dir().join(format!("mindbench-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("1_abcdef12.jsonl");
        std::fs::write(
            &file,
            [
                r#"{"seq":0,"kind":"session","ts":1000,"body":{"provider":"lumo","model":"m1","session_id":"s1","cwd":"/x"}}"#,
                r#"{"kind":"user","ts":2000,"body":{"text":"hi"}}"#,
                r#"{"seq":2,"kind":"assistant","ts":3000,"body":{"served_by":"m2","usage":{"prompt_tokens":10,"completion_tokens":5}}}"#,
                r#"{"kind":"assistant","ts":500,"body":{"usage":{"prompt_tokens":1,"completion_tokens":1}}}"#,
                r#"{"kind":"assistant","ts":4000,"body":{"usage":{"prompt_tokens":2,"completion_tokens":3,"remaining_limits":{"max":7}}}}"#,
            ]
            .join("\n"),
        )
        .unwrap();
        let mut out = UsageScan::default();
        scan_file(&file, 1000, &mut out);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(out.records.len(), 2);
        assert_eq!(out.records[0].provider, "lumo");
        assert_eq!(out.records[0].input, 10);
        assert_eq!(out.records[0].id, "s1:2");
        assert_eq!(out.records[0].model, "m2");
        assert_eq!(out.records[1].model, "m1");
        assert_eq!(out.limits_ts, Some(4000));
        assert_eq!(out.limits.unwrap()["max"], 7);
    }
}
