// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Search in all conversations. Lumo Code keeps each session as a JSONL file in
// ~/.lumo/sessions/<folder>/; the first line holds the session's folder and id,
// `user` and `assistant` lines hold the messages. Read only, on this computer.
// Conversations from other devices that are not in a project here yet are
// searched in the sync folder (vault.rs) with the same `scan_lines`.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};

#[derive(Serialize, Debug)]
pub struct Hit {
    pub(crate) cwd: String,
    #[serde(rename = "sessionId")]
    pub(crate) session_id: String,
    /// The session's first message, shortened.
    pub(crate) title: String,
    /// Text around the first match.
    pub(crate) snippet: String,
    /// "user" or "assistant", for the snippet.
    pub(crate) role: String,
    pub(crate) matches: usize,
    /// Time of the session's last line, in ms.
    pub(crate) ts: u64,
    /// For a conversation from a project with no folder here: where it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) remote: Option<Value>,
}

pub(crate) fn shorten(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        one
    } else {
        one.chars().take(max).collect::<String>() + "…"
    }
}

/// About `width` characters of `text` around the first `needle` (lowercase).
fn snippet(text: &str, needle: &str, width: usize) -> String {
    let flat: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    let lower: Vec<char> = flat.iter().flat_map(|c| c.to_lowercase()).collect();
    let n: Vec<char> = needle.chars().collect();
    // to_lowercase can change lengths for a few characters; fall back to the start then.
    let at = if lower.len() == flat.len() {
        lower.windows(n.len().max(1)).position(|w| w == n.as_slice()).unwrap_or(0)
    } else {
        0
    };
    let start = at.saturating_sub(width / 3);
    let end = (start + width).min(flat.len());
    let mut s: String = flat[start..end].iter().collect();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < flat.len() {
        s.push('…');
    }
    s
}

/// The matches of `needle` (lowercase) in a session's lines after the first one.
pub(crate) fn scan_lines(lines: impl Iterator<Item = String>, needle: &str, hit: &mut Hit) {
    for line in lines {
        let is_msg = line.contains("\"kind\":\"user\"") || line.contains("\"kind\":\"assistant\"");
        let quick = is_msg && (hit.title.is_empty() || line.to_lowercase().contains(needle));
        if !quick {
            if let Some(ts) = line.find("\"ts\":").and_then(|i| line[i + 5..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()) {
                hit.ts = hit.ts.max(ts);
            }
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        hit.ts = hit.ts.max(v.get("ts").and_then(Value::as_u64).unwrap_or(0));
        let kind = v.get("kind").and_then(Value::as_str).unwrap_or("");
        let text = v.pointer("/body/text").and_then(Value::as_str).unwrap_or("");
        if kind == "user" && hit.title.is_empty() && !text.trim().is_empty() {
            hit.title = shorten(text, 80);
        }
        if text.to_lowercase().contains(needle) {
            hit.matches += 1;
            if hit.snippet.is_empty() {
                hit.snippet = snippet(text, needle, 160);
                hit.role = kind.to_string();
            }
        }
    }
}

pub(crate) fn empty_hit(cwd: String, session_id: String) -> Hit {
    Hit { cwd, session_id, title: String::new(), snippet: String::new(), role: String::new(), matches: 0, ts: 0, remote: None }
}

/// `places`: the project folders here and the chat folder. A conversation that
/// came from another device names that device's folder in its first line; the
/// folder Lumo Code keeps it in here tells which project it is in on this one.
fn scan(file: &std::path::Path, needle: &str, skip_cwd: Option<&str>, places: &[String]) -> Option<Hit> {
    let f = std::fs::File::open(file).ok()?;
    let mut lines = BufReader::new(f).lines();
    let head: Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
    let body = head.get("body")?;
    let mut cwd = body.get("cwd")?.as_str()?.to_string();
    if skip_cwd == Some(cwd.as_str()) {
        return None;
    }
    let dir = file.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if crate::vault::lumo_dir_name(&cwd) != dir {
        if let Some(here) = places.iter().find(|p| crate::vault::lumo_dir_name(p) == dir) {
            cwd = here.clone();
        }
    }
    let mut hit = empty_hit(cwd, body.get("session_id")?.as_str()?.to_string());
    scan_lines(lines.map_while(Result::ok), needle, &mut hit);
    (hit.matches > 0).then_some(hit)
}

/// Sessions whose messages contain `query` (case does not matter), newest first.
/// `skip_cwd` leaves out a folder (Mindbench's own plan-check sessions).
#[tauri::command]
pub async fn search_sessions(query: String, skip_cwd: Option<String>, places: Option<Vec<String>>) -> Result<Vec<Hit>, String> {
    let places = places.unwrap_or_default();
    let needle = query.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Ok(Vec::new());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let root = super::lumo_home().ok_or("no-home")?.join("sessions");
        let mut hits = Vec::new();
        for dir in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                if f.path().extension().is_some_and(|e| e == "jsonl") {
                    hits.extend(scan(&f.path(), &needle, skip_cwd.as_deref(), &places));
                }
            }
        }
        hits.sort_by(|a, b| b.ts.cmp(&a.ts));
        hits.truncate(100);
        Ok(hits)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_messages_and_makes_a_snippet() {
        let dir = std::env::temp_dir().join(format!("mindbench-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("1_abc.jsonl");
        std::fs::write(
            &file,
            concat!(
                r#"{"seq":0,"ts":1,"kind":"session","body":{"cwd":"/p","session_id":"abc-123"}}"#, "\n",
                r#"{"seq":1,"ts":2,"kind":"user","body":{"text":"Make the greeting friendlier"}}"#, "\n",
                r#"{"seq":2,"ts":3,"kind":"assistant","body":{"text":"I changed the Greeting in src/greet.rs."}}"#, "\n",
                r#"{"seq":3,"ts":9,"kind":"meter","body":{"text":"greeting"}}"#, "\n",
            ),
        )
        .unwrap();
        let hit = scan(&file, "greeting", None, &[]).unwrap();
        assert_eq!(hit.session_id, "abc-123");
        assert_eq!(hit.title, "Make the greeting friendlier");
        assert_eq!(hit.matches, 2);
        assert_eq!(hit.role, "user");
        assert_eq!(hit.ts, 9);
        assert!(scan(&file, "nothing here", None, &[]).is_none());
        assert!(scan(&file, "greeting", Some("/p"), &[]).is_none());
        // Kept here in the folder of another project than its first line says: that one.
        let here = dir.join("home-me-work-app");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::copy(&file, here.join("1_abc.jsonl")).unwrap();
        let hit = scan(&here.join("1_abc.jsonl"), "greeting", None, &["/home/me/work/app".into()]).unwrap();
        assert_eq!(hit.cwd, "/home/me/work/app");
        let s = snippet("one two three four five needle six seven eight nine ten", "needle", 20);
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("needle"), "{s}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
