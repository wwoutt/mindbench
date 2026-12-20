// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Conversations of Mindbench's own engine (src/lib/direct.ts), kept the way Lumo
// Code keeps its sessions: one JSONL file per conversation in
// $LUMO_HOME/sessions/<project folder name>/, a `session` line first, then
// `user`, `assistant` and `tool_result` lines, only ever appended to. So the
// vault (vault.rs) takes them to other devices, search (search.rs) and the phone
// (sync.rs `steps_in`) read them, without knowing which engine wrote them. The
// `session` line says `"engine":"mindbench"`; files without it are Lumo Code's,
// which the own engine only shows.

use crate::sync::{head, is_session_file};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// The folder with the session files of a project.
fn folder(sessions: &Path, cwd: &str) -> PathBuf {
    sessions.join(crate::vault::lumo_dir_name(cwd))
}

fn sessions_dir() -> Result<PathBuf, String> {
    crate::lumo_home().map(|h| h.join("sessions")).ok_or_else(|| "no home folder".into())
}

/// The file of session `id` in a project folder: by its first line.
fn find(dir: &Path, id: &str) -> Option<PathBuf> {
    // The own engine names its files after the id; Lumo Code's need their first line.
    let quick = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        is_session_file(p) && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(&format!("_{id}.jsonl")))
    });
    quick.or_else(|| {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
            is_session_file(p) && head(p).and_then(|h| h.get("session_id")?.as_str().map(|s| s == id)).unwrap_or(false)
        })
    })
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub session_id: String,
    pub title: Option<String>,
    /// The file's last change, ms.
    pub updated_at: u64,
    /// Written by the own engine (else by Lumo Code: shown, not continued).
    pub own: bool,
}

/// The conversations of a project folder, newest first. Also those the vault put
/// there from other devices (their first line has the folder over there).
pub fn list(sessions: &Path, cwd: &str) -> Vec<Listed> {
    let Ok(rd) = std::fs::read_dir(folder(sessions, cwd)) else { return vec![] };
    let mut out: Vec<Listed> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_session_file(p))
        .filter_map(|p| {
            let h = head(&p)?;
            let id = h.get("session_id")?.as_str()?.to_string();
            let updated_at = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            Some(Listed { session_id: id, title: title(&p), updated_at, own: h.get("engine").and_then(Value::as_str) == Some("mindbench") })
        })
        .collect();
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

/// A conversation's title: the last name given (Lumo Code's `/rename` writes a
/// `name` line, the own engine a `mindbench` line with a title), else its first
/// question. An empty name goes back to the first question.
fn title(file: &Path) -> Option<String> {
    let f = std::fs::File::open(file).ok()?;
    let (mut set, mut first) = (None, None);
    for line in BufReader::new(f).lines().map_while(Result::ok) {
        let quick_user = first.is_none() && line.contains("\"kind\":\"user\"");
        if !quick_user && !line.contains("\"kind\":\"mindbench\"") && !line.contains("\"kind\":\"name\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v.get("kind").and_then(Value::as_str) {
            Some("user") => first = v.pointer("/body/text").and_then(Value::as_str).map(|t| crate::search::shorten(t, 80)).filter(|t| !t.is_empty()),
            Some("mindbench") => {
                if let Some(t) = v.pointer("/body/title").and_then(Value::as_str) {
                    set = Some(t.to_string());
                }
            }
            Some("name") => set = v.pointer("/body/name").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && *t != "-").map(String::from),
            _ => {}
        }
    }
    set.or(first)
}

#[derive(Serialize, Debug)]
pub struct Read {
    pub lines: Vec<Value>,
    /// The file's size, to see later whether something else (the vault) changed it.
    pub size: u64,
}

pub fn read(sessions: &Path, cwd: &str, id: &str) -> Result<Read, String> {
    read_as(sessions, cwd, id, false)
}

/// `read`, or with `size_only` only the file's size (no lines): before each turn the
/// app only wants to know whether another device added to it.
pub fn read_as(sessions: &Path, cwd: &str, id: &str, size_only: bool) -> Result<Read, String> {
    let file = find(&folder(sessions, cwd), id).ok_or("session-not-found")?;
    if size_only {
        return Ok(Read { lines: Vec::new(), size: std::fs::metadata(&file).map_err(|e| e.to_string())?.len() });
    }
    let data = std::fs::read(&file).map_err(|e| e.to_string())?;
    let lines = data.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice::<Value>(l).ok()).collect();
    Ok(Read { lines, size: data.len() as u64 })
}

/// Appends lines to a conversation, a new file for a new one (its first line must
/// be the `session` line). Fills in `seq` and `ts`. Returns the file's new size.
pub fn append(sessions: &Path, cwd: &str, id: &str, lines: &[Value]) -> Result<u64, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad session id".into());
    }
    let dir = folder(sessions, cwd);
    let (file, mut seq) = match find(&dir, id) {
        Some(f) => {
            // The lines counted at the last append, while the file is still that size
            // (else counted again): a long conversation isn't read for each step.
            let size = std::fs::metadata(&f).map_err(|e| e.to_string())?.len();
            let known = COUNTED.lock().unwrap().get(&f).filter(|(s, _)| *s == size).map(|(_, n)| *n);
            let n = match known {
                Some(n) => n,
                None => BufReader::new(std::fs::File::open(&f).map_err(|e| e.to_string())?).lines().count() as u64,
            };
            (f, n)
        }
        None => {
            if lines.first().and_then(|l| l.get("kind")?.as_str()) != Some("session") {
                return Err("session-not-found".into());
            }
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            (dir.join(format!("{}_{id}.jsonl", crate::share::now_ms())), 0)
        }
    };
    let mut out = Vec::new();
    for l in lines {
        let mut l = l.clone();
        let Some(o) = l.as_object_mut() else { continue };
        o.insert("seq".into(), json!(seq));
        o.entry("ts").or_insert(json!(crate::share::now_ms()));
        seq += 1;
        serde_json::to_writer(&mut out, &l).map_err(|e| e.to_string())?;
        out.push(b'\n');
    }
    // One write, so the vault never reads half a line of ours for long.
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&file).map_err(|e| e.to_string())?;
    f.write_all(&out).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())?;
    let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
    COUNTED.lock().unwrap().insert(file, (size, seq));
    Ok(size)
}

/// Per conversation file: its size and number of lines after our last append.
static COUNTED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<PathBuf, (u64, u64)>>> = std::sync::LazyLock::new(Default::default);

/// Removes a conversation's file from this device (the vault takes it out of the
/// sync folder, see `Vault::delete`). A file that is already gone is fine.
pub fn delete(sessions: &Path, cwd: &str, id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad session id".into());
    }
    match find(&folder(sessions, cwd), id) {
        Some(f) => std::fs::remove_file(f).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn session_delete(cwd: String, id: String) -> Result<(), String> {
    delete(&sessions_dir()?, &cwd, &id)
}

#[tauri::command]
pub fn engine_sessions(cwd: String) -> Result<Vec<Listed>, String> {
    Ok(list(&sessions_dir()?, &cwd))
}

#[tauri::command]
pub fn engine_session_read(cwd: String, id: String, size_only: Option<bool>) -> Result<Read, String> {
    read_as(&sessions_dir()?, &cwd, &id, size_only.unwrap_or(false))
}

#[tauri::command]
pub fn engine_session_append(cwd: String, id: String, lines: Vec<Value>) -> Result<u64, String> {
    append(&sessions_dir()?, &cwd, &id, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("mindbench-sessions-{}-{}", std::process::id(), crate::share::now_ms() ^ rand_tag()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn rand_tag() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed) << 32
    }

    #[test]
    fn keeps_conversations_as_lumo_code_does() {
        let s = tmp();
        let cwd = "/home/me/my project";
        let start = json!({"kind":"session","body":{"cwd":cwd,"session_id":"ab12","engine":"mindbench"}});
        assert_eq!(append(&s, cwd, "ab12", &[json!({"kind":"user","body":{"text":"x"}})]), Err("session-not-found".into()));
        append(&s, cwd, "ab12", &[start, json!({"kind":"user","body":{"text":"Fix   the\ntests"}})]).unwrap();
        let size = append(
            &s,
            cwd,
            "ab12",
            &[
                json!({"kind":"assistant","body":{"text":"Looking.","tool_calls":[{"id":"c1","name":"read_file","arguments":"{}"}]}}),
                json!({"kind":"tool_result","body":{"id":"c1","name":"read_file","title":"Read a.rs","summary":"ok","content":"fn a() {}","is_error":false}}),
            ],
        )
        .unwrap();
        // Where Lumo Code would put it, readable by the vault and the phone.
        let files: Vec<_> = std::fs::read_dir(s.join("home-me-my-project")).unwrap().flatten().collect();
        assert_eq!(files.len(), 1);
        let r = read(&s, cwd, "ab12").unwrap();
        assert_eq!(r.size, size);
        assert_eq!(r.lines.iter().map(|l| l["seq"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert!(r.lines.iter().all(|l| l["ts"].as_u64().unwrap() > 0));
        let steps = crate::sync::steps_in(std::io::Cursor::new(std::fs::read(files[0].path()).unwrap()));
        assert_eq!(steps.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["user", "assistant", "tool"]);
        assert_eq!(steps[2].text, "Read a.rs · ok");
        let listed = list(&s, cwd);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title.as_deref(), Some("Fix the tests"));
        assert!(listed[0].own);
        // A title the user gave wins.
        append(&s, cwd, "ab12", &[json!({"kind":"mindbench","body":{"title":"Tests"}})]).unwrap();
        assert_eq!(list(&s, cwd)[0].title.as_deref(), Some("Tests"));
        // So does a name given later (Lumo Code's `/rename`); an empty one goes back.
        append(&s, cwd, "ab12", &[json!({"kind":"name","body":{"name":"Login"}})]).unwrap();
        assert_eq!(list(&s, cwd)[0].title.as_deref(), Some("Login"));
        append(&s, cwd, "ab12", &[json!({"kind":"name","body":{"name":""}})]).unwrap();
        assert_eq!(list(&s, cwd)[0].title.as_deref(), Some("Fix the tests"));
        // Lines another program added (the vault, from another device) are counted.
        let file = files[0].path();
        let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        writeln!(f, "{}", json!({"kind":"user","seq":7,"body":{"text":"from the phone"}})).unwrap();
        drop(f);
        append(&s, cwd, "ab12", &[json!({"kind":"name","body":{"name":"x"}})]).unwrap();
        let r = read(&s, cwd, "ab12").unwrap();
        assert_eq!(r.lines.last().unwrap()["seq"], 8);
        let quick = read_as(&s, cwd, "ab12", true).unwrap();
        assert_eq!((quick.size, quick.lines.len()), (std::fs::metadata(&file).unwrap().len(), 0));
        // Deleting takes the file away; again is fine.
        delete(&s, cwd, "ab12").unwrap();
        assert!(list(&s, cwd).is_empty());
        delete(&s, cwd, "ab12").unwrap();
        assert!(delete(&s, cwd, "../x").is_err());
        assert!(append(&s, cwd, "../x", &[json!({"kind":"session"})]).is_err());
    }

    #[test]
    fn shows_lumo_codes_sessions_and_those_from_other_devices() {
        let s = tmp();
        let dir = s.join("p");
        std::fs::create_dir_all(&dir).unwrap();
        // Lumo Code's own name, and a first line with the folder on another device.
        std::fs::write(
            dir.join("1797161064113_47450e6d.jsonl"),
            "{\"seq\":0,\"ts\":1,\"kind\":\"session\",\"body\":{\"cwd\":\"/elsewhere/p\",\"session_id\":\"uuid-1\"}}\n{\"seq\":1,\"ts\":2,\"kind\":\"user\",\"body\":{\"text\":\"hoi\"}}\n",
        )
        .unwrap();
        std::fs::write(dir.join("x.jsonl.sync-conflict-1.jsonl"), "").unwrap();
        let listed = list(&s, "/p");
        assert_eq!(listed, vec![Listed { session_id: "uuid-1".into(), title: Some("hoi".into()), updated_at: listed[0].updated_at, own: false }]);
        assert_eq!(read(&s, "/p", "uuid-1").unwrap().lines.len(), 2);
        assert_eq!(read(&s, "/p", "nope").unwrap_err(), "session-not-found");
    }
}
