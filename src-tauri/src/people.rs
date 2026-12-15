// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Several people in one sync folder, each seeing only their own conversations.
//
// Each person has a *space*: a folder with their own vault (vault.rs), shared
// settings (share.rs) and use (limits), all encrypted with their own passphrase.
// The first person's space is the sync folder itself, as it was before there were
// people; anyone after that gets <sync folder>/mindbench-people/<random id>. The
// folder names are random, so the sync folder shows no names, only how many people
// there are. Which space is yours follows from your passphrase: the one it opens.
// Nobody can open another's space, and nothing in one space points to another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub(crate) const PEOPLE: &str = "mindbench-people";

/// The spaces in a sync folder: the folder itself when someone uses it, then the
/// ones under mindbench-people.
pub fn spaces(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if crate::vault::has_vault(root) || crate::share::has_settings(root) {
        out.push(root.to_path_buf());
    }
    let mut others: Vec<PathBuf> = std::fs::read_dir(root.join(PEOPLE))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit()) && e.path().is_dir()
        })
        .map(|e| e.path())
        .collect();
    others.sort();
    out.extend(others);
    out
}

/// Whether `pass` opens this space (its vault, or else its shared settings).
fn opens(space: &Path, pass: &str) -> bool {
    crate::vault::opens(space, pass).or_else(|| crate::share::opens(space, pass)).unwrap_or(false)
}

/// What the spaces are now, so a cached answer is dropped when one is added or a
/// passphrase changes (the vault file is rewritten then).
fn signature(spaces: &[PathBuf]) -> String {
    spaces
        .iter()
        .map(|s| {
            let t = |f: &str| std::fs::metadata(s.join(f)).and_then(|m| m.modified()).ok().map(|t| format!("{t:?}")).unwrap_or_default();
            format!("{}|{}|{}", s.display(), t(crate::vault::VAULT_FILE), t(crate::share::FILE))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Answers per (sync folder, passphrase), so the passphrase isn't stretched for
/// every space every few seconds. The passphrase is kept only as a hash, in memory.
static FOUND: Mutex<Option<HashMap<(PathBuf, u64), (String, Option<PathBuf>)>>> = Mutex::new(None);

fn pass_hash(pass: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    pass.hash(&mut h);
    h.finish()
}

/// The space `pass` opens, if any.
pub fn find(root: &Path, pass: &str) -> Option<PathBuf> {
    let all = spaces(root);
    let sig = signature(&all);
    let k = (root.to_path_buf(), pass_hash(pass));
    if let Some((s, found)) = FOUND.lock().unwrap().as_ref().and_then(|m| m.get(&k)) {
        if *s == sig {
            return found.clone();
        }
    }
    let found = all.into_iter().find(|s| opens(s, pass));
    FOUND.lock().unwrap().get_or_insert_with(HashMap::new).insert(k, (sig, found.clone()));
    found
}

/// The space to work in, for the sync folder `dir` and this passphrase. A sync
/// folder nobody uses yet: the folder itself (the first person).
pub fn space(dir: &str, pass: &str) -> Result<PathBuf, String> {
    let root = crate::sync::sync_root(dir)?;
    if spaces(&root).is_empty() {
        return Ok(root);
    }
    find(&root, pass).ok_or_else(|| "sync-wrong-passphrase".to_string())
}

/// `space` with the passphrase kept on this device.
pub(crate) fn my_space(dir: &str) -> Result<PathBuf, String> {
    space(dir, &crate::share::passphrase()?)
}

/// A new space for someone new, with a vault that opens with their passphrase only.
pub(crate) fn create(root: &Path, pass: &str) -> Result<PathBuf, String> {
    let mut id = [0u8; 8];
    use chacha20poly1305::aead::rand_core::RngCore;
    chacha20poly1305::aead::OsRng.fill_bytes(&mut id);
    let space = root.join(PEOPLE).join(crate::share::hex(&id));
    std::fs::create_dir_all(&space).map_err(|e| e.to_string())?;
    crate::vault::create(&space, pass)?;
    Ok(space)
}

/// Which space a passphrase being set means (see share.rs `share_passphrase_set`):
/// - an empty folder, or a passphrase that opens a space: that one, nothing to do;
/// - `new_person`: someone new gets a space of their own;
/// - else a new passphrase for this device's own space (`old` opens it): the vault
///   key is wrapped with the new one;
/// - else "sync-not-yours", so a typo doesn't quietly make a space.
pub fn choose(root: &Path, new: &str, old: Option<&str>, new_person: bool) -> Result<(), String> {
    if spaces(root).is_empty() || find(root, new).is_some() {
        return Ok(());
    }
    if new_person {
        return create(root, new).map(|_| ());
    }
    if let Some((old, space)) = old.and_then(|o| Some((o, find(root, o)?))) {
        if !crate::vault::has_vault(&space) {
            // Only shared settings so far: a vault makes the space open with the new one.
            return crate::vault::create(&space, new);
        }
        return crate::vault::rewrap(&space, old, new);
    }
    Err("sync-not-yours".into())
}

/// Keyring entry with whose space this device works in (see `current_person`).
const PERSON_USER: &str = "person";

/// The person this device works for: "" for the first person of the sync folder (or
/// without one), else the name of their space. API keys in the keyring are kept per
/// person with it (ai.rs `key_account`). Set when a passphrase is chosen or used.
pub fn current_person() -> String {
    let mut cached = PERSON.lock().unwrap();
    cached.get_or_insert_with(|| crate::secrets::get(PERSON_USER).unwrap_or_default()).clone()
}

/// `current_person`, read from the keyring once.
static PERSON: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The person whose space this is.
pub fn person_of(root: &Path, space: &Path) -> String {
    if space == root {
        String::new()
    } else {
        space.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Remembers whose space `pass` opens in this sync folder, if it opens one.
pub fn remember_person(root: &Path, pass: &str) -> Result<(), String> {
    let Some(space) = (if spaces(root).is_empty() { Some(root.to_path_buf()) } else { find(root, pass) }) else { return Ok(()) };
    remember_space(root, &space)
}

/// Remembers that this device works in `space` of the sync folder `root`.
pub fn remember_space(root: &Path, space: &Path) -> Result<(), String> {
    let person = person_of(root, space);
    if person == current_person() {
        return Ok(());
    }
    if person.is_empty() {
        crate::secrets::delete(PERSON_USER)?;
    } else {
        crate::secrets::set(PERSON_USER, &person)?;
    }
    *PERSON.lock().unwrap() = Some(person);
    Ok(())
}

#[derive(serde::Serialize)]
pub struct People {
    /// How many people use this sync folder.
    count: usize,
    /// Whether this device's passphrase opens one of the spaces (its own).
    mine: bool,
}

/// How many people use the sync folder, and whether this device found its space.
#[tauri::command]
pub async fn sync_people(dir: String) -> Result<People, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = crate::sync::sync_root(&dir)?;
        let count = spaces(&root).len();
        let mine = crate::share::passphrase().ok().is_some_and(|p| find(&root, &p).is_some());
        Ok(People { count, mine })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_passphrase_opens_its_own_space() {
        let root = std::env::temp_dir().join(format!("mb-people-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let d = root.to_string_lossy().into_owned();

        // Nobody yet: the first person works in the folder itself.
        assert_eq!(space(&d, "eerste persoon 1").unwrap(), root.canonicalize().unwrap());
        crate::vault::create(&root, "eerste persoon 1").unwrap();
        assert_eq!(spaces(&root).len(), 1);

        // Someone else: their passphrase opens nothing until they get a space.
        assert_eq!(space(&d, "tweede persoon 2").unwrap_err(), "sync-wrong-passphrase");
        let second = create(&root.canonicalize().unwrap(), "tweede persoon 2").unwrap();
        assert_eq!(space(&d, "tweede persoon 2").unwrap(), second);
        assert_eq!(space(&d, "eerste persoon 1").unwrap(), root.canonicalize().unwrap());
        assert_eq!(spaces(&root).len(), 2);
        // The folder name says nothing about who it is.
        let name = second.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit()));
        std::fs::remove_dir_all(&root).ok();
    }
}
