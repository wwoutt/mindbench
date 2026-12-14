// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Conversations across devices, through a folder the user syncs themselves
// (Syncthing, Nextcloud, a network share). Mindbench copies this computer's
// session files from ~/.lumo/sessions into <sync folder>/<device>/<lumo folder>/,
// and reads the other devices' folders to show their conversations, read only.
// Only session files are copied: nothing else from ~/.lumo (keys, sign-in) ever
// goes into the sync folder. Nothing here talks to a network.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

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
fn head(file: &Path) -> Option<Value> {
    let f = std::fs::File::open(file).ok()?;
    let line = BufReader::new(f).lines().next()?.ok()?;
    let v: Value = serde_json::from_str(&line).ok()?;
    (v.get("kind")?.as_str()? == "session").then(|| v.get("body").cloned())?
}

fn is_session_file(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    // Syncthing's conflict copies and its temporary files are left alone.
    name.ends_with(".jsonl") && !name.contains(".sync-conflict-") && !name.starts_with(".syncthing.")
}

/// Whether `dst` already has everything `src` has. Session files only grow.
fn up_to_date(src: &Path, dst: &Path) -> bool {
    let (Ok(s), Ok(d)) = (src.metadata(), dst.metadata()) else { return false };
    s.len() == d.len() && matches!((s.modified(), d.modified()), (Ok(a), Ok(b)) if a <= b)
}

/// Copies through a temporary name Syncthing ignores, so a half-written file
/// never reaches another device.
fn copy_whole(src: &Path, dst: &Path) -> std::io::Result<()> {
    let dir = dst.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".syncthing.{}.tmp", dst.file_name().and_then(|n| n.to_str()).unwrap_or("session")));
    std::fs::copy(src, &tmp)?;
    std::fs::rename(&tmp, dst)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Pushed {
    /// Files copied this time.
    copied: usize,
    /// This device's conversations in the sync folder.
    total: usize,
}

fn push(sessions: &Path, root: &Path, device: &str, skip_cwd: Option<&str>) -> Result<Pushed, String> {
    let mine = root.join(clean_device(device));
    let mut out = Pushed { copied: 0, total: 0 };
    for dir in std::fs::read_dir(sessions).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let src = f.path();
            if !is_session_file(&src) {
                continue;
            }
            let dst = mine.join(dir.file_name()).join(f.file_name());
            if up_to_date(&src, &dst) {
                out.total += 1;
                continue;
            }
            let cwd = head(&src).and_then(|b| b.get("cwd")?.as_str().map(String::from));
            if cwd.is_none() || cwd.as_deref() == skip_cwd {
                continue;
            }
            copy_whole(&src, &dst).map_err(|e| e.to_string())?;
            out.copied += 1;
            out.total += 1;
        }
    }
    Ok(out)
}

/// Copies this computer's new and grown conversations into the sync folder.
/// `skip_cwd` leaves out a folder (Mindbench's own plan-check sessions).
#[tauri::command]
pub async fn sync_push(dir: String, device: String, skip_cwd: Option<String>) -> Result<Pushed, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = sync_root(&dir)?;
        let sessions = super::lumo_home().ok_or("no-home")?.join("sessions");
        push(&sessions, &root, &device, skip_cwd.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize, Debug)]
pub struct Remote {
    device: String,
    cwd: String,
    #[serde(rename = "sessionId")]
    session_id: String,
    title: String,
    /// Time of the session's last line, in ms.
    ts: u64,
    /// The file, relative to the sync folder, for `sync_read`.
    path: String,
}

fn describe(file: &Path, device: &str, rel: String) -> Option<Remote> {
    let f = std::fs::File::open(file).ok()?;
    let mut lines = BufReader::new(f).lines();
    let first: Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
    let body = first.get("body")?;
    let mut r = Remote {
        device: device.to_string(),
        cwd: body.get("cwd")?.as_str()?.to_string(),
        session_id: body.get("session_id")?.as_str()?.to_string(),
        title: String::new(),
        ts: first.get("ts").and_then(Value::as_u64).unwrap_or(0),
        path: rel,
    };
    for line in lines.map_while(Result::ok) {
        if let Some(ts) = line.find("\"ts\":").and_then(|i| line[i + 5..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()) {
            r.ts = r.ts.max(ts);
        }
        if r.title.is_empty() && line.contains("\"kind\":\"user\"") {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let text = v.pointer("/body/text").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    r.title = super::search::shorten(text, 80);
                }
            }
        }
    }
    Some(r)
}

fn list(root: &Path, device: &str) -> Vec<Remote> {
    let mine = clean_device(device);
    let mut out = Vec::new();
    for dev in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = dev.file_name().to_string_lossy().to_string();
        if name == mine || name.starts_with('.') || !dev.path().is_dir() {
            continue;
        }
        for dir in std::fs::read_dir(dev.path()).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                if is_session_file(&f.path()) {
                    let rel = format!("{}/{}/{}", name, dir.file_name().to_string_lossy(), f.file_name().to_string_lossy());
                    out.extend(describe(&f.path(), &name, rel));
                }
            }
        }
    }
    out.sort_by(|a, b| b.ts.cmp(&a.ts));
    out.truncate(500);
    out
}

/// Conversations of the other devices in the sync folder, newest first.
#[tauri::command]
pub async fn sync_list(dir: String, device: String) -> Result<Vec<Remote>, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(list(&sync_root(&dir)?, &device)))
        .await
        .map_err(|e| e.to_string())?
}

/// One step of a conversation, for reading.
#[derive(Serialize, Debug, PartialEq)]
pub struct Step {
    /// "user", "assistant", "tool" or "compaction".
    kind: String,
    text: String,
    /// Tool names the assistant called, or the tool's name.
    tools: Vec<String>,
    error: bool,
    ts: u64,
}

fn steps(file: &Path) -> Result<Vec<Step>, String> {
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for line in BufReader::new(f).lines().map_while(Result::ok) {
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
    Ok(out)
}

/// A file inside the sync folder, from a relative path; nothing outside it.
fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if !p.components().all(|c| matches!(c, Component::Normal(_))) || !is_session_file(p) {
        return Err("bad-path".into());
    }
    let file = root.join(p).canonicalize().map_err(|_| "sync-gone".to_string())?;
    if !file.starts_with(root) {
        return Err("bad-path".into());
    }
    Ok(file)
}

/// The steps of a conversation from another device, read only.
#[tauri::command]
pub async fn sync_read(dir: String, path: String) -> Result<Vec<Step>, String> {
    tauri::async_runtime::spawn_blocking(move || steps(&inside(&sync_root(&dir)?, &path)?))
        .await
        .map_err(|e| e.to_string())?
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

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mindbench-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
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
    fn pushes_lists_and_reads() {
        let base = temp("flow");
        let sessions = base.join("sessions");
        let root = base.join("sync");
        std::fs::create_dir_all(sessions.join("p-proj")).unwrap();
        std::fs::create_dir_all(sessions.join("p-check")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(sessions.join("p-proj/1_aaa.jsonl"), session("/p/proj", "aaa-1", "Fix the greeting")).unwrap();
        std::fs::write(sessions.join("p-check/2_bbb.jsonl"), session("/p/check", "bbb-2", "plan check")).unwrap();

        let first = push(&sessions, &root, "laptop", Some("/p/check")).unwrap();
        assert_eq!(first, Pushed { copied: 1, total: 1 });
        assert!(root.join("laptop/p-proj/1_aaa.jsonl").exists());
        assert!(!root.join("laptop/p-check").exists(), "plan-check sessions stay home");
        assert_eq!(push(&sessions, &root, "laptop", Some("/p/check")).unwrap(), Pushed { copied: 0, total: 1 });

        // A session that grew is copied again.
        let mut more = session("/p/proj", "aaa-1", "Fix the greeting");
        more.push_str("{\"seq\":6,\"ts\":20,\"kind\":\"user\",\"body\":{\"text\":\"And again\"}}\n");
        std::fs::write(sessions.join("p-proj/1_aaa.jsonl"), more).unwrap();
        assert_eq!(push(&sessions, &root, "laptop", Some("/p/check")).unwrap().copied, 1);

        // Another device's files show up; ours and conflict copies do not.
        std::fs::create_dir_all(root.join("desktop/q-work")).unwrap();
        std::fs::write(root.join("desktop/q-work/3_ccc.jsonl"), session("/q/work", "ccc-3", "Write the docs")).unwrap();
        std::fs::write(root.join("desktop/q-work/3_ccc.sync-conflict-20261214-1.jsonl"), session("/q/work", "ccc-3", "x")).unwrap();
        let remotes = list(&root, "laptop");
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].device, "desktop");
        assert_eq!(remotes[0].cwd, "/q/work");
        assert_eq!(remotes[0].title, "Write the docs");
        assert_eq!(remotes[0].ts, 9);
        assert_eq!(remotes[0].path, "desktop/q-work/3_ccc.jsonl");
        assert_eq!(list(&root, "desktop").len(), 1, "from the desktop, the laptop's one");

        let s = steps(&inside(&root, &remotes[0].path).unwrap()).unwrap();
        let kinds: Vec<&str> = s.iter().map(|x| x.kind.as_str()).collect();
        assert_eq!(kinds, ["user", "assistant", "tool", "assistant"]);
        assert_eq!(s[1].tools, ["fs_search"]);
        assert_eq!(s[2].text, "files *.txt · 1 match");
        assert!(!s.iter().any(|x| x.text.contains("secret.txt")), "tool output is not shown");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reads_only_inside_the_sync_folder() {
        let base = temp("paths");
        let root = base.join("sync");
        std::fs::create_dir_all(root.join("d/f")).unwrap();
        std::fs::write(root.join("d/f/1.jsonl"), "").unwrap();
        std::fs::write(base.join("outside.jsonl"), "").unwrap();
        assert!(inside(&root, "d/f/1.jsonl").is_ok());
        assert_eq!(inside(&root, "../outside.jsonl").unwrap_err(), "bad-path");
        assert_eq!(inside(&root, "/etc/passwd").unwrap_err(), "bad-path");
        assert_eq!(inside(&root, "d/f/notes.txt").unwrap_err(), "bad-path");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(base.join("outside.jsonl"), root.join("d/f/link.jsonl")).unwrap();
            assert_eq!(inside(&root, "d/f/link.jsonl").unwrap_err(), "bad-path");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
