// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The sync folder the user syncs between devices themselves (Syncthing,
// Nextcloud, a network share), the device name, and reading a session file as
// steps. What goes into the folder is in vault.rs (conversations) and share.rs
// (settings and keys), all encrypted. Nothing here talks to a network.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// A device name that is safe as a folder name: letters, digits, space, `-`, `_`
/// and `.`, at most 40 characters, never empty or only dots.
pub fn clean_device(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .take(40)
        .collect();
    let s = s.trim().trim_matches('.').trim().to_string();
    if s.is_empty() { "computer".into() } else { s }
}

/// This computer's name, as a suggestion for the device name.
#[tauri::command]
pub fn device_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .or_else(|| {
            let out = std::process::Command::new("hostname").output().ok()?;
            String::from_utf8(out.stdout).ok()
        })
        .unwrap_or_default();
    clean_device(name.trim().split('.').next().unwrap_or(""))
}

/// The sync folder, checked: it must exist and must not overlap Lumo's own folder.
pub(crate) fn sync_root(dir: &str) -> Result<PathBuf, String> {
    let root = PathBuf::from(dir.trim());
    if !root.is_absolute() {
        return Err("sync-not-absolute".into());
    }
    let root = root.canonicalize().map_err(|_| "sync-missing".to_string())?;
    if let Some(home) = super::lumo_home().and_then(|h| h.canonicalize().ok()) {
        if root.starts_with(&home) || home.starts_with(&root) {
            return Err("sync-overlaps-lumo".into());
        }
    }
    Ok(root)
}

/// The first line of a session file: its `session` record's body.
pub(crate) fn head(file: &Path) -> Option<Value> {
    let f = std::fs::File::open(file).ok()?;
    let line = BufReader::new(f).lines().next()?.ok()?;
    let v: Value = serde_json::from_str(&line).ok()?;
    (v.get("kind")?.as_str()? == "session").then(|| v.get("body").cloned())?
}

pub(crate) fn is_session_file(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    // Syncthing's conflict copies and its temporary files are left alone.
    name.ends_with(".jsonl") && !name.contains(".sync-conflict-") && !name.starts_with(".syncthing.")
}

/// One step of a conversation, for reading.
#[derive(Serialize, Debug, PartialEq)]
pub struct Step {
    /// "user", "assistant", "tool" or "compaction".
    pub(crate) kind: String,
    pub(crate) text: String,
    /// Tool names the assistant called, or the tool's name.
    pub(crate) tools: Vec<String>,
    pub(crate) error: bool,
    pub(crate) ts: u64,
}

/// The steps of a session file's lines: messages, tool names and their one-line
/// summaries. Tool output itself is left out.
pub(crate) fn steps_in(data: impl BufRead) -> Vec<Step> {
    let mut out = Vec::new();
    for line in data.lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let kind = v.get("kind").and_then(Value::as_str).unwrap_or("");
        let body = v.get("body").cloned().unwrap_or(Value::Null);
        let ts = v.get("ts").and_then(Value::as_u64).unwrap_or(0);
        let s = |k: &str| body.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let step = match kind {
            "user" | "assistant" => {
                let tools = body
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|c| c.get("name")?.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                Step { kind: kind.into(), text: s("text"), tools, error: false, ts }
            }
            "tool_result" => {
                let label = [s("title"), s("summary")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
                Step { kind: "tool".into(), text: label, tools: vec![s("name")], error: body.get("is_error").and_then(Value::as_bool).unwrap_or(false), ts }
            }
            "compaction" => Step { kind: "compaction".into(), text: String::new(), tools: vec![], error: false, ts },
            _ => continue,
        };
        out.push(step);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(cwd: &str, id: &str, user: &str) -> String {
        format!(
            concat!(
                r#"{{"seq":0,"ts":1,"kind":"session","body":{{"cwd":"{}","session_id":"{}"}}}}"#, "\n",
                r#"{{"seq":1,"ts":2,"kind":"user","body":{{"text":"{}"}}}}"#, "\n",
                r#"{{"seq":2,"ts":3,"kind":"assistant","body":{{"text":"Let me look.","tool_calls":[{{"name":"fs_search","id":"a"}}]}}}}"#, "\n",
                r#"{{"seq":3,"ts":4,"kind":"tool_result","body":{{"name":"fs_search","title":"files *.txt","summary":"1 match","content":"secret.txt","is_error":false}}}}"#, "\n",
                r#"{{"seq":4,"ts":5,"kind":"meter","body":{{"text":"Context"}}}}"#, "\n",
                r#"{{"seq":5,"ts":9,"kind":"assistant","body":{{"text":"Done."}}}}"#, "\n",
            ),
            cwd, id, user
        )
    }

    #[test]
    fn cleans_device_names() {
        assert_eq!(clean_device("My Laptop"), "My Laptop");
        assert_eq!(clean_device("../../etc"), "etc");
        assert_eq!(clean_device("a/b\\c:d"), "abcd");
        assert_eq!(clean_device(".."), "computer");
        assert_eq!(clean_device(""), "computer");
        assert_eq!(clean_device(&"x".repeat(60)).len(), 40);
    }

    #[test]
    fn reads_steps() {
        let s = steps_in(session("/q/work", "ccc-3", "Write the docs").as_bytes());
        let kinds: Vec<&str> = s.iter().map(|x| x.kind.as_str()).collect();
        assert_eq!(kinds, ["user", "assistant", "tool", "assistant"]);
        assert_eq!(s[0].text, "Write the docs");
        assert_eq!(s[1].tools, ["fs_search"]);
        assert_eq!(s[2].text, "files *.txt · 1 match");
        assert!(!s.iter().any(|x| x.text.contains("secret.txt")), "tool output is not shown");
    }
}
