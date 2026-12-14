// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Settings and API keys shared between devices, through the sync folder, encrypted.
// The file <sync folder>/mindbench-settings.enc holds the shared settings and the
// keys from the system keyring, sealed with XChaCha20-Poly1305 under a key derived
// from the user's passphrase with Argon2id. The passphrase stays in each device's
// system keyring and never goes into the sync folder; the keys never go to the
// web view: they move between the keyring and the file here, in Rust.
// Lumo Code's own sign-in (`lumo login`, ~/.lumo) is not touched.

use crate::ai::{off_thread, store_key, stored_key, KEY_PROVIDERS, SERVICE};
use crate::sync::clean_device;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::rand_core::RngCore;
use chacha20poly1305::aead::{Aead, OsRng, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "mindbench-settings.enc";
const PASS_USER: &str = "sync-passphrase";
/// Argon2id cost: 64 MiB, 3 passes. Files may ask for more, within bounds.
pub(crate) const M_KIB: u32 = 65536;
pub(crate) const T: u32 = 3;
pub(crate) const P: u32 = 1;

#[derive(Serialize, Deserialize, Debug, Clone)]
struct Envelope {
    v: u32,
    kdf: String,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    nonce: String,
    data: String,
    /// The device that wrote it, and when (ms). Not secret, but bound to the data.
    from: String,
    ts: u64,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Bundle {
    settings: Value,
    keys: BTreeMap<String, String>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

pub(crate) fn derive(pass: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<[u8; 32], String> {
    if !(8192..=262_144).contains(&m) || !(1..=10).contains(&t) || !(1..=4).contains(&p) {
        return Err("sync-bad-file".into());
    }
    let params = Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

fn aad(v: u32, from: &str, ts: u64) -> Vec<u8> {
    format!("mindbench-settings:{v}:{from}:{ts}").into_bytes()
}

fn seal(pass: &str, plain: &[u8], from: &str, ts: u64) -> Result<Envelope, String> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let key = derive(pass, &salt, M_KIB, T, P)?;
    let data = XChaCha20Poly1305::new(&key.into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: &aad(1, from, ts) })
        .map_err(|_| "sync-encrypt-failed".to_string())?;
    Ok(Envelope {
        v: 1,
        kdf: "argon2id".into(),
        m: M_KIB,
        t: T,
        p: P,
        salt: hex(&salt),
        nonce: hex(&nonce),
        data: hex(&data),
        from: from.into(),
        ts,
    })
}

fn open(pass: &str, e: &Envelope) -> Result<Vec<u8>, String> {
    let bad = || "sync-bad-file".to_string();
    if e.v != 1 || e.kdf != "argon2id" {
        return Err(bad());
    }
    let (salt, nonce, data) = (unhex(&e.salt).ok_or_else(bad)?, unhex(&e.nonce).ok_or_else(bad)?, unhex(&e.data).ok_or_else(bad)?);
    if salt.len() < 16 || nonce.len() != 24 {
        return Err(bad());
    }
    let key = derive(pass, &salt, e.m, e.t, e.p)?;
    XChaCha20Poly1305::new(&key.into())
        .decrypt(XNonce::from_slice(&nonce), Payload { msg: &data, aad: &aad(e.v, &e.from, e.ts) })
        .map_err(|_| "sync-wrong-passphrase".to_string())
}

/// What was last written or taken over, so an unchanged state is not written
/// again and settings taken from another device are not sent straight back.
static LAST: Mutex<Option<u64>> = Mutex::new(None);

fn fingerprint(b: &Bundle) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(b).unwrap_or_default().hash(&mut h);
    h.finish()
}

pub(crate) fn passphrase() -> Result<String, String> {
    off_thread(|| keyring::Entry::new(SERVICE, PASS_USER).ok()?.get_password().ok())
        .filter(|p| !p.is_empty())
        .ok_or_else(|| "sync-no-passphrase".to_string())
}

fn read_envelope(root: &Path) -> Result<Option<Envelope>, String> {
    match std::fs::read_to_string(root.join(FILE)) {
        Ok(s) => serde_json::from_str(&s).map(Some).map_err(|_| "sync-bad-file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn write_envelope(root: &Path, e: &Envelope) -> Result<(), String> {
    let tmp = root.join(format!(".syncthing.{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(e).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, root.join(FILE)).map_err(|e| e.to_string())
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Sets the passphrase in this device's keyring; empty: forget it (stop sharing).
#[tauri::command]
pub async fn share_passphrase_set(passphrase: String, dir: Option<String>, device: Option<String>) -> Result<(), String> {
    if !passphrase.is_empty() && passphrase.chars().count() < 10 {
        return Err("sync-passphrase-short".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        *LAST.lock().unwrap() = None;
        // Conversations: wrap the vault key with the new passphrase, if this device has it.
        let root = dir.as_deref().and_then(|d| crate::sync::sync_root(d).ok());
        crate::vault::passphrase_changed(root.as_deref(), &passphrase, &clean_device(device.as_deref().unwrap_or("")))?;
        off_thread(move || {
            let e = keyring::Entry::new(SERVICE, PASS_USER).map_err(|e| e.to_string())?;
            if passphrase.is_empty() {
                match e.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                    Err(e) => Err(e.to_string()),
                }
            } else {
                e.set_password(&passphrase).map_err(|e| e.to_string())
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn share_passphrase_has() -> bool {
    tauri::async_runtime::spawn_blocking(|| passphrase().is_ok()).await.unwrap_or(false)
}

#[derive(Serialize, Debug)]
pub struct Shared {
    /// The settings, when they came from another device and were taken over.
    settings: Option<Value>,
    /// Who wrote the file in the sync folder last, and when.
    from: Option<String>,
    ts: u64,
    /// Whether this device wrote its settings just now.
    wrote: bool,
}

/// Where a round gets and puts API keys: the system keyring in the app, a map in tests.
struct KeyStore<'a> {
    get: &'a dyn Fn(&str) -> Option<String>,
    set: &'a dyn Fn(&str, &str) -> Result<(), String>,
}

/// One round: take over newer settings and keys from another device, then write
/// this device's settings and keys if they changed. `since` is the time of the
/// last settings taken over. `force` skips taking over and writes at once: after
/// a deliberate passphrase change, when the file still has the old passphrase.
#[allow(clippy::too_many_arguments)]
fn round(
    root: &Path,
    pass: &str,
    me: &str,
    settings: Value,
    since: u64,
    force: bool,
    last: &Mutex<Option<u64>>,
    keys: &KeyStore,
) -> Result<Shared, String> {
    let mut out = Shared { settings: None, from: None, ts: 0, wrote: false };

    if let Some(env) = read_envelope(root)? {
        out.from = Some(env.from.clone());
        out.ts = env.ts;
        if !force && env.from != me && env.ts > since {
            let plain = open(pass, &env)?;
            let b: Bundle = serde_json::from_slice(&plain).map_err(|_| "sync-bad-file".to_string())?;
            for (provider, key) in &b.keys {
                if KEY_PROVIDERS.contains(&provider.as_str()) && (keys.get)(provider).as_deref() != Some(key) {
                    (keys.set)(provider, key)?;
                }
            }
            *last.lock().unwrap() = Some(fingerprint(&b));
            out.settings = Some(b.settings);
            return Ok(out); // write next round, with the settings applied
        }
    }

    let b = Bundle { settings, keys: KEY_PROVIDERS.iter().filter_map(|p| Some((p.to_string(), (keys.get)(p)?))).collect() };
    let fp = fingerprint(&b);
    if force || *last.lock().unwrap() != Some(fp) {
        let ts = now_ms().max(out.ts + 1);
        let plain = serde_json::to_vec(&b).map_err(|e| e.to_string())?;
        write_envelope(root, &seal(pass, &plain, me, ts)?)?;
        *last.lock().unwrap() = Some(fp);
        (out.from, out.ts, out.wrote) = (Some(me.to_string()), ts, true);
    }
    Ok(out)
}

/// One round with the keyring (see `round`).
#[tauri::command]
pub async fn share_sync(dir: String, device: String, settings: Value, since: u64, force: Option<bool>) -> Result<Shared, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = crate::sync::sync_root(&dir)?;
        let keys = KeyStore { get: &stored_key, set: &store_key };
        round(&root, &passphrase()?, &clean_device(&device), settings, since, force.unwrap_or(false), &LAST, &keys)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens() {
        let plain = br#"{"settings":{"provider":"anthropic"},"keys":{"anthropic":"not-a-real-key"}}"#;
        let e = seal("correct horse battery", plain, "laptop", 42).unwrap();
        assert_eq!(open("correct horse battery", &e).unwrap(), plain);
        let text = serde_json::to_string(&e).unwrap();
        assert!(!text.contains("not-a-real-key") && !text.contains("anthropic"), "nothing readable in the file");
        assert_eq!(open("wrong passphrase!", &e).unwrap_err(), "sync-wrong-passphrase");

        // Changing who wrote it, when, or a byte of the data is noticed.
        let mut moved = e.clone();
        moved.from = "desktop".into();
        assert_eq!(open("correct horse battery", &moved).unwrap_err(), "sync-wrong-passphrase");
        let mut later = e.clone();
        later.ts = 43;
        assert!(open("correct horse battery", &later).is_err());
        let mut flipped = e.clone();
        flipped.data.replace_range(0..2, if &e.data[0..2] == "00" { "01" } else { "00" });
        assert!(open("correct horse battery", &flipped).is_err());

        // A file asking for an absurd cost is refused before any work.
        let mut greedy = e.clone();
        greedy.m = 4_000_000;
        assert_eq!(open("correct horse battery", &greedy).unwrap_err(), "sync-bad-file");
        // Two seals of the same data differ (fresh salt and nonce).
        assert_ne!(seal("correct horse battery", plain, "laptop", 42).unwrap().data, e.data);
    }

    /// Two devices sharing one folder, each with its own keys and memory.
    struct Device {
        name: &'static str,
        keys: std::cell::RefCell<BTreeMap<String, String>>,
        last: Mutex<Option<u64>>,
        since: std::cell::Cell<u64>,
    }

    impl Device {
        fn new(name: &'static str, keys: &[(&str, &str)]) -> Self {
            let keys = keys.iter().map(|(p, k)| (p.to_string(), k.to_string())).collect();
            Device { name, keys: std::cell::RefCell::new(keys), last: Mutex::new(None), since: std::cell::Cell::new(0) }
        }

        fn round(&self, root: &Path, pass: &str, settings: Value, force: bool) -> Result<Shared, String> {
            let get = |p: &str| self.keys.borrow().get(p).cloned();
            let set = |p: &str, k: &str| {
                self.keys.borrow_mut().insert(p.into(), k.into());
                Ok(())
            };
            let r = round(root, pass, self.name, settings, self.since.get(), force, &self.last, &KeyStore { get: &get, set: &set })?;
            if r.settings.is_some() || r.wrote {
                self.since.set(r.ts); // as the app does after each round
            }
            Ok(r)
        }
    }

    #[test]
    fn devices_take_over_and_do_not_bounce() {
        let root = std::env::temp_dir().join(format!("mindbench-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = || std::fs::read_to_string(root.join(FILE)).unwrap();
        let pass = "correct horse battery";
        let laptop = Device::new("laptop", &[("anthropic", "key-from-laptop")]);
        let desktop = Device::new("desktop", &[("openai", "key-from-desktop")]);
        let a = serde_json::json!({"provider": "anthropic"});
        let b = serde_json::json!({"provider": "openai"});

        // The laptop shares first; doing it again changes nothing.
        assert!(laptop.round(&root, pass, a.clone(), false).unwrap().wrote);
        let written = file();
        assert!(!laptop.round(&root, pass, a.clone(), false).unwrap().wrote);
        assert_eq!(file(), written);

        // The desktop joins: it takes the laptop's settings and key, keeps its own key.
        let r = desktop.round(&root, pass, b.clone(), false).unwrap();
        assert_eq!(r.settings, Some(a.clone()));
        assert_eq!(desktop.keys.borrow().get("anthropic").map(String::as_str), Some("key-from-laptop"));
        // With the settings applied, it shares only what the laptop lacks: its own key.
        assert!(desktop.round(&root, pass, a.clone(), false).unwrap().wrote);
        let r = laptop.round(&root, pass, a.clone(), false).unwrap();
        assert_eq!(r.settings, Some(a.clone()));
        assert_eq!(laptop.keys.borrow().get("openai").map(String::as_str), Some("key-from-desktop"));
        // Now both agree: nobody writes, nothing bounces back and forth.
        let settled = file();
        assert!(!laptop.round(&root, pass, a.clone(), false).unwrap().wrote);
        assert!(!desktop.round(&root, pass, a.clone(), false).unwrap().wrote);
        assert_eq!(file(), settled);

        // A wrong passphrase reads nothing and writes nothing.
        let stranger = Device::new("tablet", &[]);
        assert_eq!(stranger.round(&root, "a wrong passphrase", b.clone(), false).unwrap_err(), "sync-wrong-passphrase");
        assert_eq!(file(), settled);

        // Changing the passphrase on the laptop: it writes at once (force)...
        assert!(laptop.round(&root, "a brand new passphrase", a.clone(), true).unwrap().wrote);
        // ...the desktop with the old one can't read it until it changes too.
        assert_eq!(desktop.round(&root, pass, a.clone(), false).unwrap_err(), "sync-wrong-passphrase");
        assert!(desktop.round(&root, "a brand new passphrase", a.clone(), false).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(unhex(&hex(&[0, 1, 254, 255])).unwrap(), [0, 1, 254, 255]);
        assert!(unhex("abc").is_none() && unhex("zz").is_none());
    }

    #[test]
    fn same_bundle_same_fingerprint() {
        let a = Bundle { settings: serde_json::json!({"b": 1, "a": [1, 2]}), keys: BTreeMap::new() };
        let b = Bundle { settings: serde_json::json!({"a": [1, 2], "b": 1}), keys: BTreeMap::new() };
        assert_eq!(fingerprint(&a), fingerprint(&b));
    }
}
