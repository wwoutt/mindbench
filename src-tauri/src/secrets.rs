// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Where Mindbench keeps secrets (API keys, the sync passphrase).
// - Computer: the system keyring (GNOME Keyring/KWallet, macOS Keychain, Windows
//   Credential Manager), on a thread of its own: the keyring's D-Bus client brings
//   its own runtime, which mustn't start inside Tauri's.
// - Phone (Android): a file in the app's private folder, which other apps can't read
//   (Android keeps each app's files apart). Nothing of it goes to the sync folder
//   unencrypted, the same as on the computer.

#[cfg_attr(mobile, allow(dead_code))]
pub(crate) const SERVICE: &str = "io.github.wwoutt.mindbench";

#[cfg(desktop)]
mod imp {
    /// The keyring service: tests use a throwaway one, never the app's.
    fn service() -> String {
        #[cfg(test)]
        if let Ok(s) = std::env::var("MINDBENCH_TEST_KEYRING") {
            return s;
        }
        super::SERVICE.to_string()
    }

    fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(f).join().expect("keyring thread")
    }

    pub fn get(user: &str) -> Option<String> {
        let u = user.to_string();
        let s = service();
        off_thread(move || keyring::Entry::new(&s, &u).ok()?.get_password().ok())
    }

    pub fn set(user: &str, value: &str) -> Result<(), String> {
        let (u, v) = (user.to_string(), value.to_string());
        let s = service();
        off_thread(move || keyring::Entry::new(&s, &u).and_then(|e| e.set_password(&v))).map_err(|e| format!("keyring: {e}"))
    }

    pub fn delete(user: &str) -> Result<(), String> {
        let u = user.to_string();
        let s = service();
        off_thread(move || match keyring::Entry::new(&s, &u).map(|e| e.delete_credential()) {
            Ok(Ok(())) | Ok(Err(keyring::Error::NoEntry)) => Ok(()),
            Ok(Err(e)) | Err(e) => Err(e.to_string()),
        })
    }
}

#[cfg(mobile)]
mod imp {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    static FILE: OnceLock<PathBuf> = OnceLock::new();
    static LOCK: Mutex<()> = Mutex::new(());

    /// Called once at start with the app's private data folder.
    pub fn init(dir: PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = FILE.set(dir.join("secrets.json"));
    }

    fn read() -> BTreeMap<String, String> {
        FILE.get().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write(map: &BTreeMap<String, String>) -> Result<(), String> {
        let file = FILE.get().ok_or("secrets-not-ready")?;
        let tmp = file.with_extension("json.new");
        std::fs::write(&tmp, serde_json::to_vec(map).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, file).map_err(|e| e.to_string())
    }

    pub fn get(user: &str) -> Option<String> {
        let _g = LOCK.lock().unwrap();
        read().remove(user)
    }

    pub fn set(user: &str, value: &str) -> Result<(), String> {
        let _g = LOCK.lock().unwrap();
        let mut map = read();
        map.insert(user.to_string(), value.to_string());
        write(&map)
    }

    pub fn delete(user: &str) -> Result<(), String> {
        let _g = LOCK.lock().unwrap();
        let mut map = read();
        if map.remove(user).is_some() {
            write(&map)?;
        }
        Ok(())
    }
}

#[cfg(mobile)]
pub(crate) use imp::init;

/// Secrets read before, so a question to an AI doesn't wait for the keyring (a D-Bus
/// round trip with its own key exchange on Linux) each time. Only this app changes
/// them, through `set` and `delete` below. Not in tests, which switch keyrings.
static CACHE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

/// The secret stored under `user`, if any (empty counts as none).
pub(crate) fn get(user: &str) -> Option<String> {
    if let Some(v) = CACHE.lock().unwrap().get(user).filter(|_| !cfg!(test)) {
        return Some(v.clone());
    }
    let v = imp::get(user).filter(|v| !v.is_empty())?;
    CACHE.lock().unwrap().insert(user.to_string(), v.clone());
    Some(v)
}

pub(crate) fn set(user: &str, value: &str) -> Result<(), String> {
    CACHE.lock().unwrap().remove(user);
    imp::set(user, value)
}

/// Removes it; fine when there was none.
pub(crate) fn delete(user: &str) -> Result<(), String> {
    CACHE.lock().unwrap().remove(user);
    imp::delete(user)
}
