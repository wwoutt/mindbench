// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

//! Memory across conversations: short facts about the user that the own engine's
//! AI gets with every conversation (memory.ts). Shared between devices through the
//! sync folder, encrypted like the shared settings (share.rs), in
//! <your space>/mindbench-memory.enc. Each fact has an id and a time; devices merge
//! them fact by fact (the newer wins), and a forgotten fact stays as an empty
//! "deleted" one so it doesn't come back from another device.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const FILE: &str = "mindbench-memory.enc";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Fact {
    id: String,
    text: String,
    ts: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Synced {
    /// All facts after merging; None when nothing changed since `known`.
    facts: Option<Vec<Fact>>,
    /// When the file was written (give it back as `known` next time).
    ts: u64,
}

fn merge(a: Vec<Fact>, b: Vec<Fact>) -> Vec<Fact> {
    let mut by: BTreeMap<String, Fact> = BTreeMap::new();
    for f in a.into_iter().chain(b) {
        if f.id.is_empty() {
            continue;
        }
        match by.get(&f.id) {
            Some(old) if (old.ts, old.deleted) >= (f.ts, f.deleted) => {}
            _ => {
                by.insert(f.id.clone(), f);
            }
        }
    }
    let mut out: Vec<Fact> = by.into_values().map(|mut f| {
        if f.deleted {
            f.text.clear();
        }
        f
    }).collect();
    out.sort_by(|x, y| (x.ts, &x.id).cmp(&(y.ts, &y.id)));
    out
}

/// One round in `root`: `mine` (None: nothing changed here) merged with the file,
/// written back when that adds something.
fn round(root: &Path, pass: &str, me: &str, mine: Option<Vec<Fact>>, known: u64) -> Result<Synced, String> {
    let file_ts = crate::share::sealed_ts(root, FILE)?.unwrap_or(0);
    if mine.is_none() && file_ts == known {
        return Ok(Synced { facts: None, ts: file_ts });
    }
    let theirs: Vec<Fact> = match crate::share::read_sealed(root, FILE, pass)? {
        Some((plain, _)) => serde_json::from_slice(&plain).map_err(|_| "sync-bad-file".to_string())?,
        None => Vec::new(),
    };
    let theirs = merge(theirs, Vec::new());
    let Some(mine) = mine else {
        return Ok(Synced { facts: Some(theirs), ts: file_ts });
    };
    let merged = merge(theirs.clone(), mine);
    if merged == theirs {
        return Ok(Synced { facts: Some(merged), ts: file_ts });
    }
    let plain = serde_json::to_vec(&merged).map_err(|e| e.to_string())?;
    let ts = crate::share::write_sealed(root, FILE, pass, &plain, me, file_ts)?;
    Ok(Synced { facts: Some(merged), ts })
}

/// One round with this device's passphrase, in its space of the sync folder.
#[tauri::command]
pub async fn memory_sync(dir: String, device: String, facts: Option<Vec<Fact>>, known: u64) -> Result<Synced, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = crate::people::my_space(&dir)?;
        round(&root, &crate::share::passphrase()?, &crate::sync::clean_device(&device), facts, known)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, text: &str, ts: u64) -> Fact {
        Fact { id: id.into(), text: text.into(), ts, deleted: false }
    }

    #[test]
    fn merges_fact_by_fact() {
        let gone = Fact { id: "b".into(), text: "x".into(), ts: 5, deleted: true };
        let out = merge(vec![fact("a", "old", 1), fact("b", "x", 2)], vec![fact("a", "new", 3), gone, fact("c", "c", 4)]);
        assert_eq!(out.iter().map(|f| (f.id.as_str(), f.text.as_str(), f.deleted)).collect::<Vec<_>>(), vec![("a", "new", false), ("c", "c", false), ("b", "", true)]);
    }

    #[test]
    fn two_devices_share_their_memory() {
        let root = std::env::temp_dir().join(format!("mindbench-memory-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let pass = "test passphrase";
        let a = round(&root, pass, "laptop", Some(vec![fact("1", "Likes tea", 10)]), 0).unwrap();
        assert_eq!(a.facts.as_ref().unwrap().len(), 1);
        assert!(a.ts > 0);
        // Nothing new: the file isn't opened or written.
        assert_eq!(round(&root, pass, "laptop", None, a.ts).unwrap(), Synced { facts: None, ts: a.ts });
        // The other device adds one and gets both.
        let b = round(&root, pass, "desktop", Some(vec![fact("2", "Lives in Utrecht", 20)]), 0).unwrap();
        assert_eq!(b.facts.as_ref().unwrap().iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), vec!["1", "2"]);
        // The first device sees the change.
        let again = round(&root, pass, "laptop", None, a.ts).unwrap();
        assert_eq!(again.facts.unwrap().len(), 2);
        assert!(round(&root, "wrong", "laptop", Some(vec![]), 0).unwrap_err().contains("sync-wrong-passphrase"));
        assert!(!std::fs::read_to_string(root.join(FILE)).unwrap().contains("Utrecht"), "sealed");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
