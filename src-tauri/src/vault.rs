// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Conversations shared between devices through the sync folder, encrypted, so a
// conversation can be continued on any device: the same Lumo Code session, not a
// copy.
//
// Lumo Code only appends to a session file. Every few seconds this device writes
// what its session files gained since last time as a new *segment* in
// <sync folder>/mindbench-conversations/<conversation>/<segment>.seg. Each segment
// names the one before it, so the segments of a conversation form a tree; its
// newest branch is the conversation. Segments from other devices are appended to
// the local session file in the matching project folder, where Lumo Code picks the
// conversation up again with `session/load` (tested: the hash chain stays intact,
// the next device's key co-signs). When two devices wrote at the same time, the
// branch with the newest segment wins and the other is kept as a fork.
//
// Everything in the folder is encrypted with XChaCha20-Poly1305 under one random
// vault key. The vault key itself is in mindbench-vault.json, wrapped with a key
// derived from the user's passphrase (Argon2id), so changing the passphrase only
// rewraps that file. Folder names are keyed hashes of the session ids, so the
// sync folder shows no titles, paths, project names or session ids.
//
// The phone has no Lumo Code and no session files: it opens a conversation from
// its segments and adds its turns as a new segment after the newest one (see
// `Vault::append`), in the conversation's own format, so every device simply
// takes them in.
//
// Deleting a conversation leaves a sealed `deleted.d` mark in its folder and takes
// its segments away. Every device that sees the mark removes its own session file
// (keeping it as a fork first if it had turns not written out yet) and never writes
// that conversation out again, so it doesn't come back from a device that was off.

use crate::share::{derive, hex, now_ms, unhex, M_KIB, P, T};
use crate::search::{empty_hit, scan_lines, Hit};
use crate::sync::{clean_device, head, is_session_file, steps_in, Step};
use blake2::digest::consts::U16;
use blake2::digest::Mac;
use blake2::Blake2bMac;
use chacha20poly1305::aead::rand_core::RngCore;
use chacha20poly1305::aead::{Aead, OsRng, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

pub(crate) const VAULT_FILE: &str = "mindbench-vault.json";
pub(crate) const CONVS: &str = "mindbench-conversations";
/// Each device's use of the AIs with free limits (see src/lib/limits.ts), one sealed
/// file per device, so devices never write the same file.
const USAGE: &str = "mindbench-usage";
const STATE_FILE: &str = "vault-state.json";
const FORKS: &str = "forks";
/// The mark of a deleted conversation (see `Vault::delete`).
const DELETED: &str = "deleted.d";
const MAGIC: &[u8; 4] = b"MBV1";
/// How long a "busy on this device" mark holds without being renewed.
const BUSY_MS: u64 = 60_000;
/// While a turn runs here, its session is written out at most this often.
const BUSY_PUSH_MS: u64 = 10_000;
/// A folder time younger than this may still change without its value changing.
const SETTLE_MS: u64 = 3_000;

// ---------------------------------------------------------------- vault key

#[derive(Serialize, Deserialize, Clone, Debug)]
struct VaultFile {
    v: u32,
    kdf: String,
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    nonce: String,
    /// The vault key, encrypted with the key from the passphrase.
    wrapped: String,
    /// The vault key's id, bound to it.
    kid: String,
}

#[derive(Clone)]
pub(crate) struct Key {
    kid: String,
    key: [u8; 32],
}

pub(crate) fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    OsRng.fill_bytes(&mut b);
    hex(&b)
}

fn vault_aad(kid: &str) -> Vec<u8> {
    format!("mindbench-vault:1:{kid}").into_bytes()
}

fn wrap(pass: &str, key: &Key) -> Result<VaultFile, String> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let k = derive(pass, &salt, M_KIB, T, P)?;
    let wrapped = XChaCha20Poly1305::new(&k.into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: &key.key, aad: &vault_aad(&key.kid) })
        .map_err(|_| "sync-encrypt-failed".to_string())?;
    Ok(VaultFile {
        v: 1,
        kdf: "argon2id".into(),
        m: M_KIB,
        t: T,
        p: P,
        salt: hex(&salt),
        nonce: hex(&nonce),
        wrapped: hex(&wrapped),
        kid: key.kid.clone(),
    })
}

fn unwrap(pass: &str, f: &VaultFile) -> Result<Key, String> {
    let bad = || "sync-bad-file".to_string();
    if f.v != 1 || f.kdf != "argon2id" || f.kid.len() != 16 || !f.kid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let (salt, nonce, wrapped) = (unhex(&f.salt).ok_or_else(bad)?, unhex(&f.nonce).ok_or_else(bad)?, unhex(&f.wrapped).ok_or_else(bad)?);
    if salt.len() < 16 || nonce.len() != 24 {
        return Err(bad());
    }
    let k = derive(pass, &salt, f.m, f.t, f.p)?;
    let plain = XChaCha20Poly1305::new(&k.into())
        .decrypt(XNonce::from_slice(&nonce), Payload { msg: &wrapped, aad: &vault_aad(&f.kid) })
        .map_err(|_| "sync-wrong-passphrase".to_string())?;
    Ok(Key { kid: f.kid.clone(), key: plain.try_into().map_err(|_| bad())? })
}

fn read_vault(root: &Path) -> Result<Option<VaultFile>, String> {
    match std::fs::read_to_string(root.join(VAULT_FILE)) {
        Ok(s) => serde_json::from_str(&s).map(Some).map_err(|_| "sync-bad-file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Writes through a temporary name Syncthing ignores, so no device ever sees half a file.
/// Whether `root` has a vault (people.rs: then it is someone's space).
pub(crate) fn has_vault(root: &Path) -> bool {
    root.join(VAULT_FILE).is_file()
}

/// Whether `pass` opens the vault in `root`; None when there is none.
pub(crate) fn opens(root: &Path, pass: &str) -> Option<bool> {
    let f = read_vault(root).ok()??;
    Some(unwrap(pass, &f).is_ok())
}

/// Wraps the vault key in `root` with `new` instead of `old` (people.rs: a new
/// passphrase for your own space, when this device's old one opens it).
pub(crate) fn rewrap(root: &Path, old: &str, new: &str) -> Result<(), String> {
    let f = read_vault(root)?.ok_or("sync-no-vault")?;
    let key = unwrap(old, &f)?;
    write_atomic(&root.join(VAULT_FILE), &serde_json::to_vec(&wrap(new, &key)?).map_err(|e| e.to_string())?)?;
    GEN.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

/// Makes the vault of a new space (people.rs), so it is known as that person's
/// from the start.
pub(crate) fn create(root: &Path, pass: &str) -> Result<(), String> {
    if has_vault(root) {
        return Err("sync-vault-exists".into());
    }
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    let f = wrap(pass, &Key { kid: random_hex(8), key })?;
    write_atomic(&root.join(VAULT_FILE), &serde_json::to_vec(&f).map_err(|e| e.to_string())?)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("bad-path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".syncthing.{name}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

struct Cached {
    stamp: String,
    gen: u64,
    result: Result<Key, String>,
}

/// The opened vault key per sync folder, so the passphrase is stretched once,
/// not every few seconds. A changed vault file or passphrase opens it again.
static KEYS: Mutex<Option<HashMap<(PathBuf, String), Cached>>> = Mutex::new(None);
static GEN: AtomicU64 = AtomicU64::new(0);

fn stamp(f: &VaultFile) -> String {
    format!("{}:{}:{}", f.kid, f.salt, f.nonce)
}

/// The vault key: opened with the passphrase, or made when the folder has none yet.
fn key_for(root: &Path, pass: &dyn Fn() -> Result<String, String>, me: &str) -> Result<Key, String> {
    let file = read_vault(root)?;
    let gen = GEN.load(Ordering::SeqCst);
    if let Some(f) = &file {
        if let Some(c) = KEYS.lock().unwrap().as_ref().and_then(|m| m.get(&(root.to_path_buf(), me.to_string()))) {
            if c.stamp == stamp(f) && c.gen == gen {
                return c.result.clone();
            }
        }
    }
    let pass = pass()?;
    let (result, stamp) = match file {
        Some(f) => (unwrap(&pass, &f), stamp(&f)),
        None => {
            let mut key = [0u8; 32];
            OsRng.fill_bytes(&mut key);
            let key = Key { kid: random_hex(8), key };
            let f = wrap(&pass, &key)?;
            write_atomic(&root.join(VAULT_FILE), &serde_json::to_vec(&f).map_err(|e| e.to_string())?)?;
            (Ok(key), stamp(&f))
        }
    };
    KEYS.lock().unwrap().get_or_insert_with(HashMap::new).insert((root.to_path_buf(), me.to_string()), Cached { stamp, gen, result: result.clone() });
    result
}

/// After the passphrase changed on this device: if the vault file doesn't open
/// with the new one, wrap the vault key this device already has with it. A
/// device that never opened the vault can't, so a typo there changes nothing.
/// Then the next round opens the vault with the new passphrase.
pub fn passphrase_changed(root: Option<&Path>, new_pass: &str, me: &str) -> Result<(), String> {
    let result = (|| {
        let Some(root) = root else { return Ok(()) };
        if new_pass.is_empty() {
            return Ok(());
        }
        let Some(f) = read_vault(root)? else { return Ok(()) };
        let known = KEYS.lock().unwrap().as_ref().and_then(|m| m.get(&(root.to_path_buf(), me.to_string()))).and_then(|c| c.result.clone().ok());
        let Some(key) = known.filter(|k| k.kid == f.kid) else { return Ok(()) };
        if unwrap(new_pass, &f).is_ok() {
            return Ok(());
        }
        write_atomic(&root.join(VAULT_FILE), &serde_json::to_vec(&wrap(new_pass, &key)?).map_err(|e| e.to_string())?)
    })();
    GEN.fetch_add(1, Ordering::SeqCst);
    result
}

/// The folder name of a conversation: a keyed hash of its session id.
fn conv_id(key: &Key, sid: &str) -> String {
    let mut m = <Blake2bMac<U16> as Mac>::new_from_slice(&key.key).expect("32-byte key");
    Mac::update(&mut m, b"mindbench-conv:");
    Mac::update(&mut m, sid.as_bytes());
    hex(&Mac::finalize(m).into_bytes())
}

fn seal_blob(key: &Key, aad: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let ct = XChaCha20Poly1305::new(&key.key.into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: aad.as_bytes() })
        .map_err(|_| "sync-encrypt-failed".to_string())?;
    let mut out = Vec::with_capacity(4 + 24 + ct.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn open_blob(key: &Key, aad: &str, data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 28 || &data[..4] != MAGIC {
        return None;
    }
    XChaCha20Poly1305::new(&key.key.into())
        .decrypt(XNonce::from_slice(&data[4..28]), Payload { msg: &data[28..], aad: aad.as_bytes() })
        .ok()
}

// ---------------------------------------------------------------- state

/// Where a conversation came from: in the first segment only.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Meta {
    sid: String,
    /// The session file's name.
    file: String,
    /// The folder it started in, on the device it started on.
    cwd: String,
    /// What the project is on every device: "chat", "git:<remote>" or "dir:<name>".
    project: String,
    /// The folder's name, to show.
    name: String,
}

#[derive(Serialize, Deserialize)]
struct SegHead {
    parent: Option<String>,
    start: u64,
    ts: u64,
    dev: String,
    #[serde(default)]
    meta: Option<Meta>,
    /// Only bookkeeping lines (see `trivial`).
    #[serde(default)]
    trivial: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Seg {
    parent: Option<String>,
    start: u64,
    len: u64,
    ts: u64,
    dev: String,
    #[serde(default)]
    trivial: bool,
}

/// Whether these lines are only Lumo Code's bookkeeping: a `reload` line (written
/// when a session is loaded in another folder than before, so on every device it
/// moves to), signature checkpoints and meters. A branch of only those holds no
/// turn: it gives way to any other branch and is dropped without a fork.
fn trivial(data: &[u8]) -> bool {
    data.split(|b| *b == b'\n').filter(|l| !l.is_empty()).all(|l| {
        let kind = serde_json::from_slice::<Value>(l).ok().and_then(|v| v.get("kind")?.as_str().map(String::from));
        matches!(kind.as_deref(), Some("reload" | "checkpoint" | "meter"))
    })
}

/// The session file on this device and how far it is in the sync folder.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Local {
    path: PathBuf,
    /// The project folder on this device (the file's first line has the folder
    /// on the device the conversation started on).
    #[serde(default)]
    cwd: String,
    synced: u64,
    /// The last segment that file is up to; "" for none yet.
    head: String,
}

#[derive(Serialize, Deserialize, Default, Debug)]
struct Conv {
    #[serde(default)]
    meta: Option<Meta>,
    /// Its first question.
    #[serde(default)]
    title: String,
    /// The name it was given last (`name_in`), "" for none, and that segment's time.
    #[serde(default)]
    name: String,
    #[serde(default)]
    name_ts: u64,
    /// Deleted on some device: gone everywhere (see `Vault::delete`).
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    segs: BTreeMap<String, Seg>,
    /// Segments that don't open (another vault key): not tried again.
    #[serde(default)]
    bad: BTreeSet<String>,
    #[serde(default)]
    local: Option<Local>,
    /// Other devices working on it now: (device, until).
    #[serde(skip)]
    busy: Vec<(String, u64)>,
    /// The folder's modification time when last read.
    #[serde(skip)]
    seen: Option<SystemTime>,
    #[serde(skip)]
    pushed_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    kid: String,
    /// This device's tag for its busy marks.
    devtag: String,
    convs: BTreeMap<String, Conv>,
    /// Session file → (session id, folder), read once from the file's first line.
    #[serde(skip)]
    heads: HashMap<PathBuf, (String, String)>,
    #[serde(skip)]
    dirty: bool,
}

/// Each device's state by its state folder (one in the app; two in tests).
static STATES: Mutex<Option<HashMap<PathBuf, State>>> = Mutex::new(None);

/// The state and the forks are sealed with the vault key too: they hold titles,
/// project names and (forks) whole conversations, and the state folder can be on
/// a USB stick (portable.rs).
fn state_aad(key: &Key) -> String {
    format!("mindbench-state:1:{}", key.kid)
}

fn fork_aad(key: &Key, file: &str) -> String {
    format!("mindbench-fork:1:{}:{file}", key.kid)
}

/// A fork's text: sealed, or plain from before forks were sealed.
fn open_fork(key: &Key, file: &str, data: Vec<u8>) -> Option<Vec<u8>> {
    if data.starts_with(MAGIC) {
        open_blob(key, &fork_aad(key, file), &data)
    } else {
        Some(data)
    }
}

fn with_state<R>(state_dir: &Path, key: &Key, f: impl FnOnce(&mut State) -> R) -> Result<R, String> {
    let mut all = STATES.lock().unwrap();
    let all = all.get_or_insert_with(HashMap::new);
    let st = all.entry(state_dir.to_path_buf()).or_insert_with(|| {
        let Ok(b) = std::fs::read(state_dir.join(STATE_FILE)) else { return State::default() };
        match open_blob(key, &state_aad(key), &b) {
            Some(plain) => serde_json::from_slice(&plain).unwrap_or_default(),
            // From before it was sealed: taken over once, then written sealed.
            None => serde_json::from_slice::<State>(&b).map(|st| State { dirty: true, ..st }).unwrap_or_default(),
        }
    });
    if st.kid != key.kid {
        // A new vault key: what was known belongs to the old one.
        let devtag = std::mem::take(&mut st.devtag);
        *st = State { kid: key.kid.clone(), devtag, dirty: true, ..State::default() };
    }
    if st.devtag.is_empty() {
        st.devtag = random_hex(4);
        st.dirty = true;
    }
    let r = f(st);
    if st.dirty {
        st.dirty = false;
        let bytes = seal_blob(key, &state_aad(key), &serde_json::to_vec(&*st).map_err(|e| e.to_string())?)?;
        std::fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
        let tmp = state_dir.join(format!("{STATE_FILE}.tmp"));
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, state_dir.join(STATE_FILE)).map_err(|e| e.to_string())?;
    }
    Ok(r)
}

// ---------------------------------------------------------------- projects

/// A project folder on this device; `key` when the user linked it to a project
/// from another device by hand.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Place {
    pub path: String,
    #[serde(default)]
    pub key: Option<String>,
}

/// A git remote as the same text on every device: no scheme, user or `.git`.
fn normalize_remote(url: &str) -> String {
    let mut s = url.trim();
    if let Some(i) = s.find("://") {
        s = &s[i + 3..];
    }
    if let Some(i) = s.find('@') {
        if s[..i].find('/').is_none() {
            s = &s[i + 1..];
        }
    }
    let s = s.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/');
    s.replacen(':', "/", 1).to_lowercase()
}

fn git_remote(dir: &Path) -> Option<String> {
    let config = std::fs::read_to_string(dir.join(".git").join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_origin = l.replace(' ', "") == "[remote\"origin\"]";
        } else if in_origin {
            if let Some(url) = l.strip_prefix("url").map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
                return Some(normalize_remote(url));
            }
        }
    }
    None
}

fn folder_name(cwd: &str) -> String {
    cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(cwd).to_string()
}

/// What a folder is as a project, the same on every device where possible.
fn project_key(cwd: &str, chat: Option<&str>) -> String {
    if Some(cwd) == chat {
        return "chat".into();
    }
    match git_remote(Path::new(cwd)) {
        Some(r) => format!("git:{r}"),
        None => format!("dir:{}", folder_name(cwd).to_lowercase()),
    }
}

/// Lumo Code's folder name for a project: every character other than an ASCII
/// letter, digit, `_`, `.` or `-` becomes `-`, without leading dashes.
pub(crate) fn lumo_dir_name(cwd: &str) -> String {
    let s: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') { c } else { '-' }).collect();
    s.trim_start_matches('-').to_string()
}

fn safe_file_name(name: &str) -> bool {
    !name.starts_with('.') && name.ends_with(".jsonl") && name.len() < 200 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn title_of(data: &[u8]) -> String {
    for line in data.split(|b| *b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
        if v.get("kind").and_then(Value::as_str) == Some("user") {
            let text = v.pointer("/body/text").and_then(Value::as_str).unwrap_or("");
            if !text.trim().is_empty() {
                return crate::search::shorten(text, 80);
            }
        }
    }
    String::new()
}

/// The last name these lines give the conversation: Lumo Code's `/rename` writes a
/// `name` line, the own engine a `mindbench` line with a title. "" (or Lumo Code's
/// "-") goes back to the first question. None when they give none.
fn name_in(data: &[u8]) -> Option<String> {
    let mut name = None;
    for line in data.split(|b| *b == b'\n') {
        if !line.windows(8).any(|w| w == b"\"kind\":\"" ) {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
        let given = match v.get("kind").and_then(Value::as_str) {
            Some("name") => v.pointer("/body/name"),
            Some("mindbench") => v.pointer("/body/title"),
            _ => continue,
        };
        let Some(given) = given else { continue };
        let t = given.as_str().unwrap_or("").trim();
        name = Some(if t == "-" { String::new() } else { t.to_string() });
    }
    name
}

impl Conv {
    /// What the lists show: the name given, else the first question.
    fn shown(&self) -> String {
        if self.name.is_empty() { self.title.clone() } else { self.name.clone() }
    }

    /// Takes in the name a segment of time `ts` gives, if it's the newest.
    fn note_name(&mut self, data: &[u8], ts: u64) {
        if let Some(n) = name_in(data) {
            if ts >= self.name_ts {
                self.name = n;
                self.name_ts = ts;
            }
        }
    }
}

fn deleted_aad(cid: &str) -> String {
    format!("mindbench-deleted:1:{cid}")
}

/// Whether a conversation's folder has a deletion mark made with this vault key.
fn marked_deleted(key: &Key, dir: &Path, cid: &str) -> bool {
    std::fs::read(dir.join(DELETED)).ok().is_some_and(|d| open_blob(key, &deleted_aad(cid), &d).is_some())
}

// ---------------------------------------------------------------- one round

/// One device's view of the sync folder.
pub struct Vault {
    pub root: PathBuf,
    /// Lumo Code's session folder (~/.lumo/sessions).
    pub sessions: PathBuf,
    /// Where this device keeps its vault state and forks (the app's data folder).
    pub state_dir: PathBuf,
    pub me: String,
}

#[derive(Deserialize, Default, Debug)]
pub struct TickArgs {
    #[serde(default)]
    pub places: Vec<Place>,
    /// Mindbench's chat folder on this device.
    #[serde(default)]
    pub chat: Option<String>,
    /// A folder whose sessions stay home (the plan check).
    #[serde(default)]
    pub skip: Option<String>,
    /// Sessions a turn runs in here right now: their files are not touched.
    #[serde(default)]
    pub locked: Vec<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Changed {
    #[serde(rename = "sessionId")]
    pub sid: String,
    pub cwd: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Elsewhere {
    #[serde(rename = "sessionId")]
    pub sid: String,
    pub device: String,
}

/// A conversation from a project that has no folder on this device yet.
#[derive(Serialize, Debug, Clone)]
pub struct Remote {
    pub id: String,
    #[serde(rename = "sessionId")]
    pub sid: String,
    pub device: String,
    pub project: String,
    pub name: String,
    pub cwd: String,
    pub title: String,
    pub ts: u64,
}

#[derive(Serialize, Debug, Clone)]
pub struct Fork {
    pub file: String,
    pub title: String,
    pub ts: u64,
}

#[derive(Serialize, Debug, Default)]
pub struct Tick {
    /// Segments written this round.
    pub pushed: usize,
    /// This device's conversations.
    pub total: usize,
    /// Session files that got turns from another device: load them again.
    pub changed: Vec<Changed>,
    /// Conversations another device is working on now.
    pub busy: Vec<Elsewhere>,
    /// Conversations whose last turn was on another device.
    pub others: Vec<Elsewhere>,
    pub unmapped: Vec<Remote>,
    pub forks: Vec<Fork>,
    /// Conversations that split this round.
    pub forked: usize,
    /// Session files taken away: their conversation was deleted on some device.
    pub deleted: Vec<Changed>,
}

/// A conversation as the phone opens it: its newest branch.
#[derive(Serialize, Debug)]
pub struct Opened {
    pub steps: Vec<Step>,
    /// Another device running a turn in it right now.
    pub busy: Option<String>,
}

/// A message the phone adds to a conversation.
#[derive(Deserialize, Debug, Clone, Default)]
pub struct Said {
    /// "user" or "assistant".
    pub kind: String,
    pub text: String,
    /// The AI that answered (assistant).
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    /// Tokens, as the AI counted them (some APIs send fractions).
    #[serde(default)]
    pub input: f64,
    #[serde(default)]
    pub output: f64,
}

/// JSON with its keys sorted, without spaces: what Lumo Code hashes.
fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys.iter().map(|k| format!("{}:{}", Value::String((*k).clone()), canonical(&m[*k]))).collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        _ => v.to_string(),
    }
}

/// The lines for `said`, to go after `bytes` (a whole session file), in its own
/// format. Lumo Code's files are a hash chain: each line has `prev`, the hash of
/// the line before, and `hash`, the SHA-256 of the line's sorted JSON without
/// `hash` (checked with `lumo verify` and by loading it in Lumo Code, which then
/// goes on and signs these lines too). The own engine's files have no chain.
fn lines_after(bytes: &[u8], said: &[Said], device: &str, now: u64) -> Result<Vec<u8>, String> {
    let lines: Vec<Value> = bytes.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect();
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else { return Err("sync-gone".into()) };
    let own = first.pointer("/body/engine").and_then(Value::as_str) == Some("mindbench");
    let mut seq = lines.iter().filter_map(|l| l.get("seq").and_then(Value::as_u64)).max().unwrap_or(0);
    let mut prev = last.get("hash").and_then(Value::as_str).map(String::from);
    let mut out = Vec::new();
    for s in said {
        let body = match (s.kind.as_str(), own) {
            ("user", true) => serde_json::json!({ "text": s.text }),
            ("user", false) => serde_json::json!({ "text": s.text, "context": [], "steer": false }),
            ("assistant", true) => serde_json::json!({ "text": s.text, "served_by": s.model, "provider": s.provider, "device": device }),
            ("assistant", false) => serde_json::json!({
                "text": s.text,
                "tool_calls": [],
                "finish": "stop",
                "served_by": format!("{} · {device}", s.model),
                "usage": { "prompt_tokens": s.input.round() as u64, "completion_tokens": s.output.round() as u64, "other": {} },
            }),
            _ => return Err("bad-turn".into()),
        };
        seq += 1;
        let line = match &prev {
            Some(p) => {
                let mut v = serde_json::json!({ "seq": seq, "ts": now, "prev": p, "kind": s.kind, "body": body });
                let hash = hex(&Sha256::digest(canonical(&v).as_bytes()));
                v["hash"] = Value::String(hash.clone());
                prev = Some(hash);
                v
            }
            None => serde_json::json!({ "seq": seq, "ts": now, "kind": s.kind, "body": body }),
        };
        out.extend(serde_json::to_vec(&line).map_err(|e| e.to_string())?);
        out.push(b'\n');
    }
    Ok(out)
}

/// Another device working in this conversation now (this device's own marks are
/// left out by their tag when they're read, so two phones may share a name).
fn busy_elsewhere(conv: &Conv) -> Option<String> {
    let now = now_ms();
    conv.busy.iter().find(|(_, until)| *until > now).map(|(dev, _)| dev.clone())
}

struct Round<'a> {
    v: &'a Vault,
    key: &'a Key,
    args: &'a TickArgs,
    convs_dir: PathBuf,
}

impl Round<'_> {
    fn seg_path(&self, cid: &str, id: &str) -> PathBuf {
        self.convs_dir.join(cid).join(format!("{id}.seg"))
    }

    fn open_seg(&self, cid: &str, id: &str) -> Option<(SegHead, Vec<u8>)> {
        let data = std::fs::read(self.seg_path(cid, id)).ok()?;
        let plain = open_blob(self.key, &format!("mindbench-seg:1:{cid}:{id}"), &data)?;
        let nl = plain.iter().position(|b| *b == b'\n')?;
        let head: SegHead = serde_json::from_slice(&plain[..nl]).ok()?;
        Some((head, plain[nl + 1..].to_vec()))
    }

    fn write_seg(&self, cid: &str, head: &SegHead, data: &[u8]) -> Result<String, String> {
        let id = random_hex(8);
        let mut plain = serde_json::to_vec(head).map_err(|e| e.to_string())?;
        plain.push(b'\n');
        plain.extend_from_slice(data);
        write_atomic(&self.seg_path(cid, &id), &seal_blob(self.key, &format!("mindbench-seg:1:{cid}:{id}"), &plain)?)?;
        Ok(id)
    }

    /// The bytes of a chain of segments, in order; None if one doesn't open.
    fn chain_bytes(&self, cid: &str, chain: &[String]) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for id in chain {
            out.extend(self.open_seg(cid, id)?.1);
        }
        Some(out)
    }

    fn place_for(&self, project: &str) -> Option<String> {
        if project == "chat" {
            return self.args.chat.clone();
        }
        let pick = |p: &&Place| p.key.as_deref() == Some(project);
        let linked = self.args.places.iter().find(pick);
        linked
            .or_else(|| self.args.places.iter().find(|p| p.key.is_none() && project_key(&p.path, self.args.chat.as_deref()) == project))
            .map(|p| p.path.clone())
    }

    /// The project folder a session file belongs to here: the one in its first
    /// line if Lumo Code's folder name matches, else the project whose does.
    fn local_cwd(&self, path: &Path, head_cwd: &str) -> String {
        let dir = path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if lumo_dir_name(head_cwd) == dir {
            return head_cwd.into();
        }
        let mut places = self.args.places.iter().map(|p| p.path.clone()).chain(self.args.chat.clone());
        places.find(|p| lumo_dir_name(p) == dir).unwrap_or_else(|| head_cwd.into())
    }

    fn dir_for(&self, st: &State, cwd: &str) -> PathBuf {
        st.convs
            .values()
            .filter_map(|c| c.local.as_ref())
            .find(|l| l.cwd == cwd)
            .and_then(|l| l.path.parent().map(Path::to_path_buf))
            .or_else(|| st.heads.iter().find(|(p, (_, c))| c == cwd && lumo_dir_name(c) == p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).and_then(|(p, _)| p.parent().map(Path::to_path_buf)))
            .unwrap_or_else(|| self.v.sessions.join(lumo_dir_name(cwd)))
    }

    // -------------------------------------------------- push

    fn push(&self, st: &mut State, out: &mut Tick) -> Result<(), String> {
        let mut files = Vec::new();
        for dir in std::fs::read_dir(&self.v.sessions).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                if is_session_file(&f.path()) {
                    files.push(f.path());
                }
            }
        }
        let mut seen_sids = HashSet::new();
        for path in files {
            if !st.heads.contains_key(&path) {
                let Some(body) = head(&path) else { continue };
                let (Some(sid), Some(cwd)) = (body.get("session_id").and_then(Value::as_str), body.get("cwd").and_then(Value::as_str)) else { continue };
                st.heads.insert(path.clone(), (sid.to_string(), cwd.to_string()));
            }
            let (sid, cwd) = st.heads[&path].clone();
            if Some(cwd.as_str()) == self.args.skip.as_deref() || !seen_sids.insert(sid.clone()) {
                continue;
            }
            let cid = conv_id(self.key, &sid);
            // Deleted (maybe on another device just now): write nothing more of it;
            // `resolve` takes the file away, keeping turns not written out as a fork.
            if st.convs.get(&cid).is_some_and(|c| c.deleted) {
                continue;
            }
            if marked_deleted(self.key, &self.convs_dir.join(&cid), &cid) {
                st.convs.entry(cid).or_default().deleted = true;
                st.dirty = true;
                continue;
            }
            out.total += 1;
            let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let locked = self.args.locked.contains(&sid);
            let conv = st.convs.entry(cid.clone()).or_default();
            match &conv.local {
                Some(l) if l.path == path && len == l.synced => continue,
                Some(l) if l.path == path && len > l.synced => {}
                Some(l) if l.path != path && l.path.exists() => continue, // the same session twice here: keep the first
                _ => {
                    self.link(&cid, conv, &path, &sid, &cwd)?;
                    st.dirty = true;
                }
            }
            if locked && now_ms() < conv.pushed_at + BUSY_PUSH_MS {
                continue;
            }
            if self.push_from(&cid, conv, &sid, &cwd)? {
                out.pushed += 1;
                st.dirty = true;
            }
        }
        Ok(())
    }

    /// Ties a local session file to its conversation: up to the last segment of
    /// the newest branch that it matches byte for byte.
    fn link(&self, cid: &str, conv: &mut Conv, path: &Path, sid: &str, cwd: &str) -> Result<(), String> {
        let local = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut at = (String::new(), 0u64);
        if let Some(leaf) = main_leaf(conv) {
            for id in chain_to(conv, &leaf).unwrap_or_default() {
                let seg = &conv.segs[&id];
                let end = (seg.start + seg.len) as usize;
                match self.open_seg(cid, &id) {
                    Some((_, data)) if end <= local.len() && local[seg.start as usize..end] == data[..] => at = (id, end as u64),
                    _ => break,
                }
            }
        }
        if conv.meta.is_none() && at.0.is_empty() {
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            conv.meta = Some(Meta {
                sid: sid.into(),
                file,
                cwd: cwd.into(),
                project: project_key(cwd, self.args.chat.as_deref()),
                name: if Some(cwd) == self.args.chat.as_deref() { "Chat".into() } else { folder_name(cwd) },
            });
        }
        conv.local = Some(Local { path: path.to_path_buf(), cwd: self.local_cwd(path, cwd), synced: at.1, head: at.0 });
        Ok(())
    }

    /// Writes what the file gained since the last segment, whole lines only.
    fn push_from(&self, cid: &str, conv: &mut Conv, sid: &str, cwd: &str) -> Result<bool, String> {
        let Some(l) = conv.local.clone() else { return Ok(false) };
        let mut f = std::fs::File::open(&l.path).map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(l.synced)).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|e| e.to_string())?;
        let Some(end) = data.iter().rposition(|b| *b == b'\n') else { return Ok(false) };
        data.truncate(end + 1);
        let parent = (!l.head.is_empty()).then(|| l.head.clone());
        let ts = now_ms().max(parent.as_ref().and_then(|p| conv.segs.get(p)).map_or(0, |s| s.ts + 1));
        let meta = if parent.is_none() {
            let mut m = conv.meta.clone().unwrap_or_default();
            if m.sid.is_empty() {
                m = Meta { sid: sid.into(), file: l.path.file_name().and_then(|n| n.to_str()).unwrap_or("").into(), cwd: cwd.into(), ..m };
            }
            Some(m)
        } else {
            None
        };
        let small = trivial(&data);
        let head = SegHead { parent: parent.clone(), start: l.synced, ts, dev: self.v.me.clone(), meta, trivial: small };
        let id = self.write_seg(cid, &head, &data)?;
        if l.synced == 0 && conv.title.is_empty() {
            conv.title = title_of(&data);
        }
        conv.note_name(&data, ts);
        conv.segs.insert(id.clone(), Seg { parent, start: l.synced, len: data.len() as u64, ts, dev: self.v.me.clone(), trivial: small });
        conv.local = Some(Local { synced: l.synced + data.len() as u64, head: id, ..l });
        conv.pushed_at = now_ms();
        Ok(true)
    }

    // -------------------------------------------------- pull

    fn pull(&self, st: &mut State, out: &mut Tick) -> Result<(), String> {
        let now = now_ms();
        for entry in std::fs::read_dir(&self.convs_dir).into_iter().flatten().flatten() {
            let cid = entry.file_name().to_string_lossy().to_string();
            if cid.len() != 32 || !cid.chars().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let mtime = entry.metadata().and_then(|m| m.modified()).ok();
            let conv = st.convs.entry(cid.clone()).or_default();
            if !conv.deleted && marked_deleted(self.key, &entry.path(), &cid) {
                conv.deleted = true;
                st.dirty = true;
            }
            if conv.deleted {
                continue;
            }
            if conv.seen.is_none() || conv.seen != mtime {
                conv.busy.clear();
                for f in std::fs::read_dir(entry.path()).into_iter().flatten().flatten() {
                    let name = f.file_name().to_string_lossy().to_string();
                    if let Some(id) = name.strip_suffix(".seg") {
                        if conv.segs.contains_key(id) || conv.bad.contains(id) || id.starts_with('.') {
                            continue;
                        }
                        match self.open_seg(&cid, id) {
                            Some((h, data)) => {
                                if let (Some(m), None) = (&h.meta, &conv.meta) {
                                    conv.meta = Some(m.clone());
                                }
                                if h.start == 0 && conv.title.is_empty() {
                                    conv.title = title_of(&data);
                                }
                                conv.note_name(&data, h.ts);
                                conv.segs.insert(id.into(), Seg { parent: h.parent, start: h.start, len: data.len() as u64, ts: h.ts, dev: h.dev, trivial: h.trivial });
                            }
                            None => {
                                conv.bad.insert(id.into());
                            }
                        }
                        st.dirty = true;
                    } else if let Some(tag) = name.strip_prefix("busy-").and_then(|n| n.strip_suffix(".b")) {
                        if tag == st.devtag {
                            continue;
                        }
                        let Ok(data) = std::fs::read(f.path()) else { continue };
                        let Some(plain) = open_blob(self.key, &format!("mindbench-busy:1:{cid}:{tag}"), &data) else { continue };
                        let Ok(v) = serde_json::from_slice::<Value>(&plain) else { continue };
                        if let (Some(dev), Some(until)) = (v.get("dev").and_then(Value::as_str), v.get("until").and_then(Value::as_u64)) {
                            conv.busy.push((dev.to_string(), until));
                        }
                    }
                }
                // File times can be coarse (a clock tick, or two seconds on FAT): a file
                // added in the same tick as this scan leaves the folder's time as it
                // is. So only trust a time that is a few seconds old.
                let settled = mtime.and_then(|m| m.elapsed().ok()).is_some_and(|age| age.as_millis() >= SETTLE_MS as u128);
                conv.seen = if settled { mtime } else { None };
            }
            if let Some(sid) = conv.meta.as_ref().map(|m| m.sid.clone()) {
                for (dev, until) in &conv.busy {
                    if *until > now && *dev != self.v.me {
                        out.busy.push(Elsewhere { sid: sid.clone(), device: dev.clone() });
                    }
                }
            }
        }

        let cids: Vec<String> = st.convs.keys().cloned().collect();
        for cid in cids {
            self.resolve(st, &cid, out)?;
        }
        Ok(())
    }

    /// Brings this device's session file up to the conversation's newest branch.
    fn resolve(&self, st: &mut State, cid: &str, out: &mut Tick) -> Result<(), String> {
        if st.convs[cid].deleted {
            return self.forget(st, cid, out);
        }
        let conv = &st.convs[cid];
        let (Some(meta), Some(leaf)) = (conv.meta.clone(), main_leaf(conv)) else { return Ok(()) };
        let Some(chain) = chain_to(conv, &leaf) else { return Ok(()) };
        let leaf_seg = conv.segs[&leaf].clone();
        let last_dev = last_dev(conv, &chain);

        let Some(l) = conv.local.clone() else {
            let Some(cwd) = self.place_for(&meta.project) else {
                out.unmapped.push(Remote {
                    id: cid.into(),
                    sid: meta.sid.clone(),
                    device: leaf_seg.dev.clone(),
                    project: meta.project.clone(),
                    name: meta.name.clone(),
                    cwd: meta.cwd.clone(),
                    title: conv.shown(),
                    ts: leaf_seg.ts,
                });
                return Ok(());
            };
            if Some(cwd.as_str()) == self.args.skip.as_deref() || !safe_file_name(&meta.file) {
                return Ok(());
            }
            let path = self.dir_for(st, &cwd).join(&meta.file);
            if path.exists() {
                return Ok(()); // a file of our own that isn't tied yet: the next push ties it
            }
            let Some(bytes) = self.chain_bytes(cid, &chain) else { return Ok(()) };
            let dir = path.parent().ok_or("bad-path")?;
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let tmp = dir.join(format!(".mindbench-{}.tmp", meta.file));
            std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
            st.heads.insert(path.clone(), (meta.sid.clone(), cwd.clone()));
            let conv = st.convs.get_mut(cid).unwrap();
            conv.local = Some(Local { path, cwd: cwd.clone(), synced: bytes.len() as u64, head: leaf.clone() });
            st.dirty = true;
            out.changed.push(Changed { sid: meta.sid, cwd });
            if last_dev != self.v.me {
                out.others.push(Elsewhere { sid: conv.meta.as_ref().unwrap().sid.clone(), device: last_dev });
            }
            return Ok(());
        };

        let cwd = if l.cwd.is_empty() { self.local_cwd(&l.path, &st.heads.get(&l.path).map(|h| h.1.clone()).unwrap_or_default()) } else { l.cwd.clone() };
        if l.head == leaf {
            if last_dev != self.v.me {
                out.others.push(Elsewhere { sid: meta.sid, device: last_dev });
            }
            return Ok(());
        }
        if self.args.locked.contains(&meta.sid) {
            return Ok(());
        }
        let len = std::fs::metadata(&l.path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len != l.synced {
            return Ok(()); // something here isn't written out yet (half a line): next round
        }
        let from = if l.head.is_empty() { Some(0) } else { chain.iter().position(|id| *id == l.head).map(|i| i + 1) };
        let conv = st.convs.get_mut(cid).unwrap();
        if let Some(from) = from {
            // Fast-forward: append what the other device added.
            let rest = &chain[from..];
            if rest.first().map(|id| conv.segs[id].start) != Some(l.synced) && !rest.is_empty() {
                return Ok(());
            }
            let Some(bytes) = self.chain_bytes(cid, rest) else { return Ok(()) };
            let mut f = std::fs::OpenOptions::new().append(true).open(&l.path).map_err(|e| e.to_string())?;
            f.write_all(&bytes).map_err(|e| e.to_string())?;
            conv.local = Some(Local { synced: l.synced + bytes.len() as u64, head: leaf.clone(), ..l });
        } else {
            // Both devices went on: the newest branch wins. This one is kept as a
            // fork, unless it holds no turn (only a reload line from opening it).
            let Some(bytes) = self.chain_bytes(cid, &chain) else { return Ok(()) };
            let in_main: HashSet<&String> = chain.iter().collect();
            let mut own = Vec::new();
            let mut cur = Some(l.head.clone());
            while let Some(id) = cur.filter(|id| !in_main.contains(id)) {
                let Some(seg) = conv.segs.get(&id) else { break };
                own.push(seg.trivial);
                cur = seg.parent.clone();
            }
            if own.iter().any(|t| !t) {
                let forks = self.v.state_dir.join(FORKS);
                std::fs::create_dir_all(&forks).map_err(|e| e.to_string())?;
                let stem = meta.file.trim_end_matches(".jsonl");
                let name = format!("{stem}-{}.jsonl", now_ms());
                let old = std::fs::read(&l.path).map_err(|e| e.to_string())?;
                write_atomic(&forks.join(&name), &seal_blob(self.key, &fork_aad(self.key, &name), &old)?)?;
                out.forked += 1;
            }
            // In place, so a Lumo Code process holding the file sees the same file.
            let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(&l.path).map_err(|e| e.to_string())?;
            f.write_all(&bytes).map_err(|e| e.to_string())?;
            conv.local = Some(Local { synced: bytes.len() as u64, head: leaf.clone(), ..l });
        }
        st.dirty = true;
        if last_dev != self.v.me {
            out.others.push(Elsewhere { sid: meta.sid.clone(), device: last_dev });
        }
        out.changed.push(Changed { sid: meta.sid, cwd });
        Ok(())
    }
}

impl Round<'_> {
    /// A conversation deleted on some device: takes this device's session file away
    /// (kept as a fork if it holds turns not written out yet) and what's known of it.
    fn forget(&self, st: &mut State, cid: &str, out: &mut Tick) -> Result<(), String> {
        let conv = st.convs.get_mut(cid).unwrap();
        if conv.segs.is_empty() && conv.local.is_none() {
            return Ok(());
        }
        let sid = conv.meta.as_ref().map(|m| m.sid.clone()).unwrap_or_default();
        if let Some(l) = conv.local.take() {
            if let Ok(data) = std::fs::read(&l.path) {
                if data.len() as u64 > l.synced {
                    let forks = self.v.state_dir.join(FORKS);
                    std::fs::create_dir_all(&forks).map_err(|e| e.to_string())?;
                    let stem = l.path.file_stem().and_then(|n| n.to_str()).unwrap_or("session");
                    let name = format!("{stem}-{}.jsonl", now_ms());
                    write_atomic(&forks.join(&name), &seal_blob(self.key, &fork_aad(self.key, &name), &data)?)?;
                    out.forked += 1;
                }
                std::fs::remove_file(&l.path).map_err(|e| e.to_string())?;
            }
            st.heads.remove(&l.path);
            out.deleted.push(Changed { sid: sid.clone(), cwd: l.cwd.clone() });
        }
        let conv = st.convs.get_mut(cid).unwrap();
        conv.segs.clear();
        conv.bad.clear();
        conv.busy.clear();
        (conv.title, conv.name) = (String::new(), String::new());
        st.dirty = true;
        Ok(())
    }
}

/// The tip of the conversation: of the complete branches, the newest one that
/// holds a turn of its own; a branch of only bookkeeping lines gives way.
fn main_leaf(conv: &Conv) -> Option<String> {
    let parents: HashSet<&str> = conv.segs.values().filter_map(|s| s.parent.as_deref()).collect();
    let leaves: Vec<(&String, Vec<String>)> = conv
        .segs
        .keys()
        .filter(|id| !parents.contains(id.as_str()))
        .filter_map(|id| Some((id, chain_to(conv, id)?)))
        .collect();
    let mut shared: HashMap<&str, usize> = HashMap::new();
    for (_, chain) in &leaves {
        for id in chain {
            *shared.entry(id.as_str()).or_default() += 1;
        }
    }
    leaves
        .iter()
        .max_by_key(|(id, chain)| {
            let own_turn = chain.iter().any(|s| shared[s.as_str()] == 1 && !conv.segs[s].trivial);
            (own_turn, conv.segs[*id].ts, *id)
        })
        .map(|(id, _)| (*id).clone())
}

/// Who made the last turn (not counting reload lines from just opening it).
fn last_dev(conv: &Conv, chain: &[String]) -> String {
    let segs = chain.iter().rev().map(|id| &conv.segs[id]);
    segs.clone().find(|s| !s.trivial).or_else(|| segs.clone().next()).map(|s| s.dev.clone()).unwrap_or_default()
}

/// The segments from the first to `leaf`; None while one is missing or they don't line up.
fn chain_to(conv: &Conv, leaf: &str) -> Option<Vec<String>> {
    let mut chain = vec![leaf.to_string()];
    let mut cur = conv.segs.get(leaf)?;
    while let Some(p) = &cur.parent {
        let prev = conv.segs.get(p)?;
        if prev.start + prev.len != cur.start || chain.len() > conv.segs.len() {
            return None;
        }
        chain.push(p.clone());
        cur = prev;
    }
    if cur.start != 0 {
        return None;
    }
    chain.reverse();
    Some(chain)
}

fn list_forks(state_dir: &Path, key: &Key) -> Vec<Fork> {
    let mut out: Vec<Fork> = std::fs::read_dir(state_dir.join(FORKS))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let file = f.file_name().to_string_lossy().to_string();
            if !safe_file_name(&file) {
                return None;
            }
            let ts = f.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
            let raw = std::fs::read(f.path()).ok()?;
            let sealed = raw.starts_with(MAGIC);
            let data = open_fork(key, &file, raw)?;
            if !sealed {
                // From before forks were sealed: seal it now, keeping its time.
                let _ = seal_blob(key, &fork_aad(key, &file), &data).and_then(|b| write_atomic(&f.path(), &b));
                let _ = std::fs::File::options().write(true).open(f.path()).and_then(|h| h.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ts)));
            }
            Some(Fork { file, title: title_of(&data), ts })
        })
        .collect();
    out.sort_by(|a, b| b.ts.cmp(&a.ts));
    out
}

/// Removes this device's plain copies from Mindbench 0.4 (<folder>/<device>/<lumo folder>/*.jsonl).
fn remove_old_copies(root: &Path, me: &str) {
    let dir = root.join(clean_device(me));
    if dir == root.join(CONVS) || !dir.is_dir() {
        return;
    }
    for sub in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(sub.path()).into_iter().flatten().flatten() {
            if is_session_file(&f.path()) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let _ = std::fs::remove_dir(sub.path());
    }
    let _ = std::fs::remove_dir(&dir);
}

impl Vault {
    fn key(&self, pass: &dyn Fn() -> Result<String, String>) -> Result<Key, String> {
        key_for(&self.root, pass, &self.me)
    }

    /// One round: write out what changed here, take in what changed elsewhere.
    pub fn tick(&self, pass: &dyn Fn() -> Result<String, String>, args: &TickArgs) -> Result<Tick, String> {
        let key = self.key(pass)?;
        let round = Round { v: self, key: &key, args, convs_dir: self.root.join(CONVS) };
        let mut out = with_state(&self.state_dir, &key, |st| -> Result<Tick, String> {
            let mut out = Tick::default();
            round.push(st, &mut out)?;
            round.pull(st, &mut out)?;
            Ok(out)
        })??;
        remove_old_copies(&self.root, &self.me);
        out.forks = list_forks(&self.state_dir, &key);
        Ok(out)
    }

    /// Marks a conversation as busy on this device (a turn runs), or not any more.
    pub fn busy(&self, pass: &dyn Fn() -> Result<String, String>, sid: &str, on: bool) -> Result<(), String> {
        let key = self.key(pass)?;
        let devtag = with_state(&self.state_dir, &key, |st| st.devtag.clone())?;
        let cid = conv_id(&key, sid);
        let path = self.root.join(CONVS).join(&cid).join(format!("busy-{devtag}.b"));
        if on {
            let plain = serde_json::json!({ "dev": self.me, "until": now_ms() + BUSY_MS }).to_string();
            write_atomic(&path, &seal_blob(&key, &format!("mindbench-busy:1:{cid}:{devtag}"), plain.as_bytes())?)
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }

    /// Deletes a conversation on every device: a sealed mark in its folder (which
    /// stays, so a device that was off doesn't bring it back), and its segments and
    /// busy marks go. This device's session file goes in the same round as on the
    /// others (`Round::forget`).
    pub fn delete(&self, pass: &dyn Fn() -> Result<String, String>, sid: &str) -> Result<(), String> {
        let key = self.key(pass)?;
        let cid = conv_id(&key, sid);
        let dir = self.root.join(CONVS).join(&cid);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let plain = serde_json::json!({ "dev": self.me, "ts": now_ms() }).to_string();
        write_atomic(&dir.join(DELETED), &seal_blob(&key, &deleted_aad(&cid), plain.as_bytes())?)?;
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if name.ends_with(".seg") || (name.starts_with("busy-") && name.ends_with(".b")) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        with_state(&self.state_dir, &key, |st| {
            let conv = st.convs.entry(cid).or_default();
            conv.deleted = true;
            st.dirty = true;
        })
    }

    /// Shares this device's AI use (`mine`, when it changed) and returns the other
    /// devices' (what they last wrote). Opaque JSON for the app; sealed here.
    pub fn usage(&self, pass: &dyn Fn() -> Result<String, String>, mine: Option<&Value>) -> Result<Vec<Value>, String> {
        let key = self.key(pass)?;
        let devtag = with_state(&self.state_dir, &key, |st| st.devtag.clone())?;
        let dir = self.root.join(USAGE);
        let aad = |tag: &str| format!("mindbench-usage:1:{tag}");
        if let Some(mine) = mine {
            let plain = serde_json::json!({ "dev": self.me, "data": mine }).to_string();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            write_atomic(&dir.join(format!("{devtag}.u")), &seal_blob(&key, &aad(&devtag), plain.as_bytes())?)?;
        }
        let mut out = Vec::new();
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(tag) = name.strip_suffix(".u") else { continue };
            if tag == devtag || tag.len() > 16 || !tag.chars().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let Some(plain) = std::fs::read(f.path()).ok().and_then(|d| open_blob(&key, &aad(tag), &d)) else { continue };
            if let Ok(v) = serde_json::from_slice::<Value>(&plain) {
                out.push(v);
            }
        }
        Ok(out)
    }

    /// A conversation from the sync folder, to read: its newest branch.
    pub fn read(&self, pass: &dyn Fn() -> Result<String, String>, cid: &str) -> Result<Vec<Step>, String> {
        let key = self.key(pass)?;
        if cid.len() != 32 || !cid.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("bad-path".into());
        }
        let args = TickArgs::default();
        let round = Round { v: self, key: &key, args: &args, convs_dir: self.root.join(CONVS) };
        let bytes = with_state(&self.state_dir, &key, |st| {
            let conv = st.convs.get(cid)?;
            round.chain_bytes(cid, &chain_to(conv, &main_leaf(conv)?)?)
        })?
        .ok_or("sync-gone")?;
        Ok(steps_in(&bytes[..]))
    }

    /// Searches the conversations of projects that have no folder here (the others
    /// are in Lumo Code's folder, where `search_sessions` finds them).
    pub fn search(&self, pass: &dyn Fn() -> Result<String, String>, query: &str) -> Result<Vec<Hit>, String> {
        let needle = query.trim().to_lowercase();
        if needle.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let key = self.key(pass)?;
        let args = TickArgs::default();
        let round = Round { v: self, key: &key, args: &args, convs_dir: self.root.join(CONVS) };
        let mut hits = with_state(&self.state_dir, &key, |st| {
            let mut out = Vec::new();
            for (cid, conv) in &st.convs {
                let (None, Some(meta), false) = (&conv.local, &conv.meta, conv.deleted) else { continue };
                let Some(chain) = main_leaf(conv).and_then(|leaf| chain_to(conv, &leaf)) else { continue };
                let Some(bytes) = round.chain_bytes(cid, &chain) else { continue };
                let mut hit = empty_hit(meta.cwd.clone(), meta.sid.clone());
                scan_lines(String::from_utf8_lossy(&bytes).lines().skip(1).map(String::from), &needle, &mut hit);
                if hit.matches > 0 {
                    hit.remote = Some(serde_json::json!({ "id": cid, "device": last_dev(conv, &chain), "name": meta.name }));
                    out.push(hit);
                }
            }
            out
        })?;
        hits.sort_by(|a, b| b.ts.cmp(&a.ts));
        hits.truncate(100);
        Ok(hits)
    }

    /// The conversations in the sync folder, newest first, without writing there:
    /// for the phone, which reads the computer's conversations but has no Lumo Code
    /// to continue them in (it continues them as its own chats). No vault yet is an
    /// error here, not a reason to make one.
    pub fn browse(&self, pass: &dyn Fn() -> Result<String, String>) -> Result<Vec<Remote>, String> {
        if read_vault(&self.root)?.is_none() {
            return Err("sync-no-vault".into());
        }
        let key = self.key(pass)?;
        let args = TickArgs::default();
        let round = Round { v: self, key: &key, args: &args, convs_dir: self.root.join(CONVS) };
        let mut out = with_state(&self.state_dir, &key, |st| -> Result<Tick, String> {
            let mut out = Tick::default();
            round.pull(st, &mut out)?;
            Ok(out)
        })??;
        out.unmapped.sort_by(|a, b| b.ts.cmp(&a.ts));
        Ok(out.unmapped)
    }

    /// A conversation for the phone, read fresh from the sync folder.
    pub fn open(&self, pass: &dyn Fn() -> Result<String, String>, cid: &str) -> Result<Opened, String> {
        self.at_tip(pass, cid, |_, conv, _, bytes| Ok(Opened { steps: steps_in(bytes), busy: busy_elsewhere(conv) }))
    }

    /// Adds the phone's turn to a conversation: a new segment after the newest one,
    /// which the other devices append to their session file. Refused while another
    /// device runs a turn in it ("sync-busy:<device>").
    pub fn append(&self, pass: &dyn Fn() -> Result<String, String>, cid: &str, said: &[Said]) -> Result<Opened, String> {
        self.at_tip(pass, cid, |round, conv, leaf, bytes| {
            if let Some(dev) = busy_elsewhere(conv) {
                return Err(format!("sync-busy:{dev}"));
            }
            let now = now_ms();
            let data = lines_after(bytes, said, &self.me, now)?;
            let start = bytes.len() as u64;
            let ts = now.max(conv.segs[leaf].ts + 1);
            let head = SegHead { parent: Some(leaf.to_string()), start, ts, dev: self.me.clone(), meta: None, trivial: false };
            let id = round.write_seg(cid, &head, &data)?;
            conv.segs.insert(id, Seg { parent: Some(leaf.to_string()), start, len: data.len() as u64, ts, dev: self.me.clone(), trivial: false });
            let mut all = bytes.to_vec();
            all.extend(data);
            Ok(Opened { steps: steps_in(&all[..]), busy: None })
        })
    }

    /// A conversation begun on the phone, with its turns so far: its first segment,
    /// written as a chat of the own engine (project "chat"), so the computer puts it
    /// with its chats and can go on with it. Later turns go in with `append`.
    /// Returns the conversation's id; one that is already there is left as it is.
    pub fn start(&self, pass: &dyn Fn() -> Result<String, String>, sid: &str, said: &[Said]) -> Result<String, String> {
        if sid.is_empty() || sid.len() > 64 || !sid.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
            return Err("bad-path".into());
        }
        if read_vault(&self.root)?.is_none() {
            return Err("sync-no-vault".into());
        }
        let key = self.key(pass)?;
        let args = TickArgs::default();
        let round = Round { v: self, key: &key, args: &args, convs_dir: self.root.join(CONVS) };
        let cid = conv_id(&key, sid);
        with_state(&self.state_dir, &key, |st| {
            round.pull(st, &mut Tick::default())?;
            match st.convs.get(&cid) {
                Some(c) if c.deleted => return Err("sync-gone".to_string()),
                Some(c) if !c.segs.is_empty() => return Ok(cid.clone()),
                _ => {}
            }
            let now = now_ms();
            let ai = said.iter().find(|s| s.kind == "assistant");
            let first = serde_json::json!({ "kind": "session", "ts": now, "body": {
                "cwd": "", "session_id": sid, "engine": "mindbench",
                "provider": ai.map_or("", |a| a.provider.as_str()), "model": ai.map_or("", |a| a.model.as_str()),
            }});
            let mut data = serde_json::to_vec(&first).map_err(|e| e.to_string())?;
            data.push(b'\n');
            let turns = lines_after(&data, said, &self.me, now)?;
            data.extend(turns);
            let meta = Meta { sid: sid.into(), file: format!("{now}_{sid}.jsonl"), cwd: String::new(), project: "chat".into(), name: "Chat".into() };
            let head = SegHead { parent: None, start: 0, ts: now, dev: self.me.clone(), meta: Some(meta.clone()), trivial: false };
            let id = round.write_seg(&cid, &head, &data)?;
            let conv = st.convs.entry(cid.clone()).or_default();
            conv.meta = Some(meta);
            conv.title = title_of(&data);
            conv.note_name(&data, now);
            conv.segs.insert(id, Seg { parent: None, start: 0, len: data.len() as u64, ts: now, dev: self.me.clone(), trivial: false });
            st.dirty = true;
            Ok(cid.clone())
        })?
    }

    /// Runs `f` on a conversation's newest branch (its last segment and its bytes),
    /// after reading what's new in the sync folder. Writes nothing of this device's
    /// own: the phone has no session files.
    fn at_tip<R>(&self, pass: &dyn Fn() -> Result<String, String>, cid: &str, f: impl FnOnce(&Round, &mut Conv, &str, &[u8]) -> Result<R, String>) -> Result<R, String> {
        if cid.len() != 32 || !cid.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("bad-path".into());
        }
        if read_vault(&self.root)?.is_none() {
            return Err("sync-no-vault".into());
        }
        let key = self.key(pass)?;
        let args = TickArgs::default();
        let round = Round { v: self, key: &key, args: &args, convs_dir: self.root.join(CONVS) };
        with_state(&self.state_dir, &key, |st| {
            round.pull(st, &mut Tick::default())?;
            let conv = st.convs.get_mut(cid).ok_or("sync-gone")?;
            let leaf = main_leaf(conv).ok_or("sync-gone")?;
            let bytes = chain_to(conv, &leaf).and_then(|chain| round.chain_bytes(cid, &chain)).ok_or("sync-gone")?;
            let r = f(&round, conv, &leaf, &bytes);
            st.dirty = true;
            r
        })?
    }

    pub fn read_fork(&self, pass: &dyn Fn() -> Result<String, String>, file: &str) -> Result<Vec<Step>, String> {
        if !safe_file_name(file) {
            return Err("bad-path".into());
        }
        let key = self.key(pass)?;
        let data = std::fs::read(self.state_dir.join(FORKS).join(file)).map_err(|_| "sync-gone".to_string())?;
        let data = open_fork(&key, file, data).ok_or("sync-gone")?;
        Ok(steps_in(&data[..]))
    }

    pub fn delete_fork(&self, file: &str) -> Result<(), String> {
        if !safe_file_name(file) {
            return Err("bad-path".into());
        }
        std::fs::remove_file(self.state_dir.join(FORKS).join(file)).map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------- commands

fn vault(app: &tauri::AppHandle, dir: &str, device: &str) -> Result<Vault, String> {
    Ok(Vault {
        // This person's space in the sync folder (people.rs).
        root: crate::people::my_space(dir)?,
        // The phone has no Lumo Code, so no sessions folder: it only browses.
        sessions: crate::lumo_home().unwrap_or_default().join("sessions"),
        state_dir: crate::portable::data_dir(app)?.join("sync"),
        me: clean_device(device),
    })
}

async fn blocking<R: Send + 'static>(f: impl FnOnce() -> Result<R, String> + Send + 'static) -> Result<R, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// One sync round (see `Vault::tick`); the app calls it every few seconds.
#[tauri::command]
pub async fn vault_tick(app: tauri::AppHandle, dir: String, device: String, args: TickArgs) -> Result<Tick, String> {
    blocking(move || vault(&app, &dir, &device)?.tick(&crate::share::passphrase, &args)).await
}

/// The sync folder's conversations, read only (see `Vault::browse`).
#[tauri::command]
pub async fn vault_browse(app: tauri::AppHandle, dir: String, device: String) -> Result<Vec<Remote>, String> {
    blocking(move || vault(&app, &dir, &device)?.browse(&crate::share::passphrase)).await
}

/// A conversation for the phone (see `Vault::open`).
#[tauri::command]
pub async fn vault_open(app: tauri::AppHandle, dir: String, device: String, id: String) -> Result<Opened, String> {
    blocking(move || vault(&app, &dir, &device)?.open(&crate::share::passphrase, &id)).await
}

/// The phone's turn in a conversation (see `Vault::append`).
#[tauri::command]
pub async fn vault_append(app: tauri::AppHandle, dir: String, device: String, id: String, said: Vec<Said>) -> Result<Opened, String> {
    blocking(move || vault(&app, &dir, &device)?.append(&crate::share::passphrase, &id, &said)).await
}

#[tauri::command]
pub async fn vault_delete(app: tauri::AppHandle, dir: String, device: String, session_id: String) -> Result<(), String> {
    blocking(move || vault(&app, &dir, &device)?.delete(&crate::share::passphrase, &session_id)).await
}

#[tauri::command]
pub async fn vault_busy(app: tauri::AppHandle, dir: String, device: String, session_id: String, on: bool) -> Result<(), String> {
    blocking(move || vault(&app, &dir, &device)?.busy(&crate::share::passphrase, &session_id, on)).await
}

#[tauri::command]
pub async fn vault_start(app: tauri::AppHandle, dir: String, device: String, session_id: String, said: Vec<Said>) -> Result<String, String> {
    blocking(move || vault(&app, &dir, &device)?.start(&crate::share::passphrase, &session_id, &said)).await
}

#[tauri::command]
pub async fn vault_read(app: tauri::AppHandle, dir: String, device: String, id: String) -> Result<Vec<Step>, String> {
    blocking(move || vault(&app, &dir, &device)?.read(&crate::share::passphrase, &id)).await
}

#[tauri::command]
pub async fn vault_search(app: tauri::AppHandle, dir: String, device: String, query: String) -> Result<Vec<Hit>, String> {
    blocking(move || vault(&app, &dir, &device)?.search(&crate::share::passphrase, &query)).await
}

#[tauri::command]
pub async fn vault_usage(app: tauri::AppHandle, dir: String, device: String, mine: Option<Value>) -> Result<Vec<Value>, String> {
    blocking(move || vault(&app, &dir, &device)?.usage(&crate::share::passphrase, mine.as_ref())).await
}

#[tauri::command]
pub async fn vault_fork_read(app: tauri::AppHandle, dir: String, device: String, file: String) -> Result<Vec<Step>, String> {
    blocking(move || vault(&app, &dir, &device)?.read_fork(&crate::share::passphrase, &file)).await
}

#[tauri::command]
pub async fn vault_fork_delete(app: tauri::AppHandle, dir: String, device: String, file: String) -> Result<(), String> {
    blocking(move || vault(&app, &dir, &device)?.delete_fork(&file)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASS: &str = "correct horse battery";

    fn pass() -> Result<String, String> {
        Ok(PASS.into())
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mindbench-vault-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    fn line(seq: u32, kind: &str, text: &str) -> String {
        format!("{{\"seq\":{seq},\"ts\":{},\"kind\":\"{kind}\",\"body\":{{\"text\":\"{text}\"}}}}\n", 1000 + seq)
    }

    fn start(cwd: &str, sid: &str, first: &str) -> String {
        format!("{{\"seq\":0,\"ts\":1000,\"kind\":\"session\",\"body\":{{\"cwd\":\"{cwd}\",\"session_id\":\"{sid}\"}}}}\n") + &line(1, "user", first)
    }

    struct Dev {
        v: Vault,
        project: PathBuf,
    }

    impl Dev {
        fn new(base: &Path, name: &str) -> Dev {
            let project = base.join(name).join("work").join("app");
            std::fs::create_dir_all(&project).unwrap();
            std::fs::create_dir_all(base.join(name).join("lumo/sessions")).unwrap();
            Dev {
                v: Vault { root: base.join("sync"), sessions: base.join(name).join("lumo/sessions"), state_dir: base.join(name).join("state"), me: name.into() },
                project,
            }
        }
        fn tick(&self, locked: &[&str]) -> Tick {
            let args = TickArgs {
                places: vec![Place { path: self.project.to_string_lossy().into(), key: None }],
                locked: locked.iter().map(|s| s.to_string()).collect(),
                ..TickArgs::default()
            };
            self.v.tick(&pass, &args).unwrap()
        }
        fn file(&self, name: &str) -> PathBuf {
            self.v.sessions.join(lumo_dir_name(&self.project.to_string_lossy())).join(name)
        }
        fn append(&self, name: &str, text: &str) {
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(self.file(name)).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        }
        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.file(name)).unwrap_or_default()
        }
    }

    #[test]
    fn remotes_normalize() {
        assert_eq!(normalize_remote("git@github.com:wwoutt/mindbench.git"), "github.com/wwoutt/mindbench");
        assert_eq!(normalize_remote("https://user:token@github.com/wwoutt/Mindbench/"), "github.com/wwoutt/mindbench");
        assert_eq!(normalize_remote("ssh://git@github.com/wwoutt/mindbench"), "github.com/wwoutt/mindbench");
        assert_eq!(lumo_dir_name("/home/a b/proj X.v2"), "home-a-b-proj-X.v2");
        assert_eq!(lumo_dir_name("/n/ü é"), "n----");
        assert_eq!(lumo_dir_name("C:\\Users\\x"), "C--Users-x");
        assert!(safe_file_name("1797266572207_4dbd6626.jsonl"));
        assert!(!safe_file_name("../x.jsonl") && !safe_file_name(".x.jsonl") && !safe_file_name("a/b.jsonl"));
    }

    #[test]
    fn a_new_segment_is_seen_when_the_folder_time_stays_the_same() {
        // File times can be coarse: a segment added in the same clock tick as the
        // last scan leaves the folder's time unchanged.
        let base = temp("coarse");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"));
        let f = "1797_coarse12.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "coarse12-0000", "Hi"));
        a.tick(&[]);
        b.tick(&[]);
        let dir = walk(&base.join("sync")).into_iter().find(|p| p.extension().is_some_and(|e| e == "seg")).unwrap().parent().unwrap().to_path_buf();
        let then = std::fs::metadata(&dir).unwrap().modified().unwrap();
        a.append(f, &line(2, "assistant", "Hello"));
        assert_eq!(a.tick(&[]).pushed, 1);
        std::fs::File::open(&dir).unwrap().set_modified(then).unwrap();
        assert_eq!(b.tick(&[]).changed.len(), 1);
        assert_eq!(b.read(f), a.read(f));
    }

    #[test]
    fn the_own_engines_conversations_go_between_devices_too() {
        // sessions.rs writes them as Lumo Code does; nothing else is needed here.
        use crate::sessions;
        use serde_json::json;
        let base = temp("own-engine");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"));
        let (ca, cb) = (a.project.to_string_lossy().to_string(), b.project.to_string_lossy().to_string());
        let start = json!({"kind":"session","body":{"cwd":ca,"session_id":"own1","engine":"mindbench"}});
        sessions::append(&a.v.sessions, &ca, "own1", &[start, json!({"kind":"user","body":{"text":"Fix the build"}})]).unwrap();
        sessions::append(&a.v.sessions, &ca, "own1", &[json!({"kind":"assistant","body":{"text":"Done."}})]).unwrap();
        a.tick(&[]);
        b.tick(&[]);
        // The other device lists it in its own folder for the project and goes on.
        let listed = sessions::list(&b.v.sessions, &cb);
        assert_eq!((listed.len(), listed[0].own, listed[0].title.as_deref()), (1, true, Some("Fix the build")));
        sessions::append(&b.v.sessions, &cb, "own1", &[json!({"kind":"user","body":{"text":"And the tests?"}})]).unwrap();
        b.tick(&[]);
        assert_eq!(a.tick(&[]).changed.len(), 1);
        let lines = sessions::read(&a.v.sessions, &ca, "own1").unwrap().lines;
        let texts: Vec<_> = lines.iter().filter_map(|l| l.pointer("/body/text")?.as_str()).collect();
        assert_eq!(texts, ["Fix the build", "Done.", "And the tests?"]);
        assert_eq!(lines.iter().map(|l| l["seq"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 1, 2, 3]);
        // And search finds it the way it finds Lumo Code's.
        let file = std::fs::read_dir(a.file("")).unwrap().next().unwrap().unwrap().path();
        let mut hit = crate::search::empty_hit(ca.clone(), "own1".into());
        crate::search::scan_lines(std::fs::read_to_string(file).unwrap().lines().skip(1).map(String::from), "tests", &mut hit);
        assert_eq!(hit.matches, 1);
    }

    #[test]
    fn hands_over_between_devices() {
        let base = temp("handover");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"));
        let f = "1797_abcd1234.jsonl";
        let sid = "abcd1234-0000";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), sid, "Fix the greeting"));
        a.append(f, &line(2, "assistant", "Done."));

        let t = a.tick(&[]);
        assert_eq!((t.pushed, t.total), (1, 1));
        // Nothing readable in the sync folder: no titles, ids, paths or text.
        for entry in walk(&base.join("sync")) {
            let bytes = std::fs::read(&entry).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            for secret in ["greeting", sid, "laptop", "work/app", "Done."] {
                assert!(!text.contains(secret), "{secret} readable in {}", entry.display());
            }
        }

        // The desktop has the same project (same folder name): it gets the conversation.
        let t = b.tick(&[]);
        assert_eq!(t.changed, vec![Changed { sid: sid.into(), cwd: b.project.to_string_lossy().into() }]);
        assert_eq!(b.read(f), a.read(f));
        assert_eq!(t.others, vec![Elsewhere { sid: sid.into(), device: "laptop".into() }]);

        // The desktop goes on; the laptop gets the new turn appended.
        b.append(f, &line(3, "user", "And the docs"));
        assert_eq!(b.tick(&[]).pushed, 1);
        let t = a.tick(&[]);
        assert_eq!(t.changed.len(), 1);
        assert_eq!(a.read(f), b.read(f));
        assert!(a.tick(&[]).changed.is_empty(), "nothing more to do");

        // Busy marks show on the other device, and go away.
        b.v.busy(&pass, sid, true).unwrap();
        assert_eq!(a.tick(&[]).busy, vec![Elsewhere { sid: sid.into(), device: "desktop".into() }]);
        b.v.busy(&pass, sid, false).unwrap();
        assert!(a.tick(&[]).busy.is_empty());

        // A locked session (a turn runs here) is not touched.
        b.append(f, &line(4, "assistant", "Docs written."));
        b.tick(&[]);
        let before = a.read(f);
        assert!(a.tick(&[sid]).changed.is_empty());
        assert_eq!(a.read(f), before);
        assert_eq!(a.tick(&[]).changed.len(), 1);
        assert_eq!(a.read(f), b.read(f));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_name_given_shows_and_a_deleted_conversation_goes_everywhere() {
        let base = temp("delete");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b, phone) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"), Dev::new(&base, "phone"));
        let f = "1797_dddd1234.jsonl";
        let sid = "dddd1234-0000";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), sid, "Fix the greeting"));
        a.tick(&[]);
        b.tick(&[]);
        assert_eq!(b.read(f), a.read(f));

        // Renamed with Lumo Code's /rename: the lists in the sync folder show the name.
        a.append(f, "{\"seq\":2,\"ts\":1002,\"kind\":\"name\",\"body\":{\"name\":\"Greeting\"}}\n");
        a.tick(&[]);
        assert_eq!(phone.v.browse(&pass).unwrap()[0].title, "Greeting");
        a.append(f, "{\"seq\":3,\"ts\":1003,\"kind\":\"name\",\"body\":{\"name\":\"-\"}}\n");
        a.tick(&[]);
        assert_eq!(phone.v.browse(&pass).unwrap()[0].title, "Fix the greeting");
        b.tick(&[]);

        // The laptop goes on without syncing yet; the desktop deletes the conversation.
        a.append(f, &line(4, "assistant", "Not written out yet."));
        b.v.delete(&pass, sid).unwrap();
        let t = b.tick(&[]);
        assert_eq!(t.deleted, vec![Changed { sid: sid.into(), cwd: b.project.to_string_lossy().into() }]);
        assert!(!b.file(f).exists());
        // The laptop's file goes too, its unsent turn kept as a fork.
        let t = a.tick(&[]);
        assert_eq!((t.deleted.len(), t.forked, t.total), (1, 1, 0));
        assert!(!a.file(f).exists());
        assert!(phone.v.browse(&pass).unwrap().is_empty());
        // Only the mark is left in the sync folder, and it doesn't come back.
        let left: Vec<String> = walk(&base.join("sync").join(CONVS)).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(left, vec![DELETED.to_string()]);
        a.append(f, &start(&a.project.to_string_lossy(), sid, "Fix the greeting"));
        assert_eq!(a.tick(&[]).pushed, 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn both_went_on_newest_wins_and_the_other_is_kept() {
        let base = temp("fork");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"));
        let f = "1_aaaa.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "aaaa-1", "Plan it"));
        a.tick(&[]);
        b.tick(&[]);

        // Both continue offline.
        a.append(f, &line(2, "user", "laptop turn"));
        a.tick(&[]);
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.append(f, &line(2, "user", "desktop turn"));
        b.tick(&[]);

        // The desktop's is newer: the laptop takes it and keeps its own as a fork.
        let t = a.tick(&[]);
        assert_eq!(t.forked, 1);
        assert_eq!(a.read(f), b.read(f));
        assert!(a.read(f).contains("desktop turn"));
        assert_eq!(t.forks.len(), 1);
        let fork = a.v.read_fork(&pass, &t.forks[0].file).unwrap();
        assert!(fork.iter().any(|s| s.text == "laptop turn"));
        assert_eq!(t.forks[0].title, "Plan it");
        // On disk, the fork and the state are sealed: no titles, no turns.
        for file in walk(&a.v.state_dir) {
            let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
            assert!(!text.contains("Plan it") && !text.contains("laptop turn"), "{} is readable", file.display());
        }
        // The desktop keeps its own.
        assert_eq!(b.tick(&[]).forked, 0);
        a.v.delete_fork(&t.forks[0].file).unwrap();
        assert!(a.tick(&[]).forks.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn opening_elsewhere_never_beats_a_turn() {
        let base = temp("reload");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let (a, b) = (Dev::new(&base, "laptop"), Dev::new(&base, "desktop"));
        let f = "1_cccc.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "cccc-1", "Go"));
        a.tick(&[]);
        b.tick(&[]);
        // The laptop works on; meanwhile the desktop opens it, which writes a reload line, later.
        a.append(f, &line(2, "assistant", "real work"));
        a.tick(&[]);
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.append(f, &line(2, "reload", ""));
        b.tick(&[]);
        // The real turn wins on both, and no fork is kept for the reload line.
        let t = b.tick(&[]);
        assert_eq!(t.forked, 0);
        assert!(t.forks.is_empty());
        assert!(b.read(f).contains("real work"));
        assert_eq!(a.tick(&[]).changed.len(), 0, "the laptop keeps its own");
        assert_eq!(a.read(f), b.read(f));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn devices_share_their_ai_use() {
        let base = temp("usage");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let a = Dev::new(&base, "laptop");
        let b = Dev::new(&base, "desktop");
        assert!(a.v.usage(&pass, Some(&serde_json::json!({ "n": 1 }))).unwrap().is_empty());
        let seen = b.v.usage(&pass, None).unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["dev"], "laptop");
        assert_eq!(seen[0]["data"]["n"], 1);
        // Sealed: the plain numbers aren't in the file.
        let file = walk(&base.join("sync")).into_iter().find(|p| p.extension().is_some_and(|e| e == "u")).unwrap();
        assert!(!String::from_utf8_lossy(&std::fs::read(file).unwrap()).contains("laptop"));
        b.v.usage(&pass, Some(&serde_json::json!({ "n": 2 }))).unwrap();
        assert_eq!(a.v.usage(&pass, None).unwrap()[0]["data"]["n"], 2);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn two_people_in_one_sync_folder_see_only_their_own() {
        let base = temp("people");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let root = base.join("sync").canonicalize().unwrap();
        let dir = root.to_string_lossy().into_owned();
        let (pa, pb) = ("wachtzin van anna 1", "wachtzin van bram 2");
        let person = |name: &str, pass: &str| Vault {
            root: crate::people::space(&dir, pass).unwrap(),
            sessions: base.join(name).join("lumo/sessions"),
            state_dir: base.join(name).join("state"),
            me: name.into(),
        };

        // Anna was first: her space is the folder itself.
        let anna = person("anna", pa);
        assert_eq!(anna.root, root);
        let project = base.join("anna/work/app");
        let f = anna.sessions.join(lumo_dir_name(&project.to_string_lossy())).join("1_ffff.jsonl");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(&f, start(&project.to_string_lossy(), "ffff-1", "Annas geheim")).unwrap();
        let places = TickArgs { places: vec![Place { path: project.to_string_lossy().into(), key: None }], ..TickArgs::default() };
        assert_eq!(anna.tick(&|| Ok(pa.into()), &places).unwrap().pushed, 1);

        // Bram is new: a space of his own, under a random name.
        assert_eq!(crate::people::space(&dir, pb).unwrap_err(), "sync-wrong-passphrase");
        crate::people::create(&root, pb).unwrap();
        let bram = person("bram", pb);
        assert_ne!(bram.root, root);
        let t = bram.tick(&|| Ok(pb.into()), &TickArgs::default()).unwrap();
        assert!(t.unmapped.is_empty() && t.changed.is_empty(), "Bram sees none of Anna's");
        assert!(bram.search(&|| Ok(pb.into()), "geheim").unwrap().is_empty());
        assert!(bram.browse(&|| Ok(pb.into())).unwrap().is_empty());
        // Anna still has hers, and doesn't see Bram's space as a conversation.
        assert_eq!(anna.tick(&|| Ok(pa.into()), &places).unwrap().total, 1);
        assert_eq!(crate::people::spaces(&root).len(), 2);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn plain_state_and_forks_from_before_get_sealed() {
        let base = temp("reseal");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let a = Dev::new(&base, "laptop");
        let f = "1_eeee.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "eeee-1", "Geheime titel"));
        a.tick(&[]);
        let key = key_for(&a.v.root, &pass, "laptop").unwrap();

        // As an older version left them: the state and a fork in plain text.
        let plain = with_state(&a.v.state_dir, &key, |st| serde_json::to_vec(&*st).unwrap()).unwrap();
        STATES.lock().unwrap().as_mut().unwrap().remove(&a.v.state_dir);
        std::fs::write(a.v.state_dir.join(STATE_FILE), &plain).unwrap();
        std::fs::create_dir_all(a.v.state_dir.join(FORKS)).unwrap();
        let fork = a.v.state_dir.join(FORKS).join("1_eeee-5.jsonl");
        std::fs::write(&fork, start("/x", "eeee-1", "Oude fork")).unwrap();

        // The next round takes them over and seals them.
        let t = a.tick(&[]);
        assert_eq!((t.total, t.forks.len(), t.forks[0].title.as_str()), (1, 1, "Oude fork"));
        for file in [a.v.state_dir.join(STATE_FILE), fork.clone()] {
            let data = std::fs::read(&file).unwrap();
            assert!(data.starts_with(MAGIC), "{} is sealed", file.display());
        }
        assert_eq!(a.v.read_fork(&pass, "1_eeee-5.jsonl").unwrap()[0].text, "Oude fork");
        // And they open again after a restart (state read from disk).
        STATES.lock().unwrap().as_mut().unwrap().remove(&a.v.state_dir);
        assert_eq!(a.tick(&[]).total, 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_phone_browses_without_writing() {
        let base = temp("browse");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let phone = Vault { root: base.join("sync"), sessions: base.join("none"), state_dir: base.join("phone"), me: "phone".into() };
        assert_eq!(phone.browse(&pass).unwrap_err(), "sync-no-vault");
        assert!(walk(&base.join("sync")).is_empty(), "no vault is made");

        let a = Dev::new(&base, "laptop");
        let f = "1_cccc.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "cccc-1", "Hoi telefoon"));
        a.tick(&[]);
        let snapshot = |d: &Path| walk(d).into_iter().map(|p| (p.clone(), std::fs::read(&p).unwrap())).collect::<Vec<_>>();
        let before = snapshot(&base.join("sync"));

        let list = phone.browse(&pass).unwrap();
        assert_eq!((list.len(), list[0].title.as_str(), list[0].device.as_str()), (1, "Hoi telefoon", "laptop"));
        assert_eq!(phone.read(&pass, &list[0].id).unwrap()[0].text, "Hoi telefoon");
        assert_eq!(phone.search(&pass, "telefoon").unwrap().len(), 1);
        assert_eq!(snapshot(&base.join("sync")), before, "the phone wrote nothing in the sync folder");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_phone_goes_on_in_the_same_conversation() {
        let base = temp("phoneturn");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let a = Dev::new(&base, "laptop");
        let phone = Vault { root: base.join("sync"), sessions: base.join("none"), state_dir: base.join("phone"), me: "Telefoon".into() };
        let f = "1_dddd.jsonl";
        let sid = "dddd-1";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), sid, "Hoi"));
        a.append(f, &line(2, "assistant", "Hallo."));
        a.tick(&[]);

        let id = phone.browse(&pass).unwrap()[0].id.clone();
        let opened = phone.open(&pass, &id).unwrap();
        assert_eq!((opened.steps.len(), opened.busy), (2, None));
        let said = [
            Said { kind: "user".into(), text: "En nu?".into(), ..Said::default() },
            Said { kind: "assistant".into(), text: "Zo verder.".into(), provider: "groq".into(), model: "m".into(), ..Said::default() },
        ];
        let after = phone.append(&pass, &id, &said).unwrap();
        assert_eq!(after.steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Hoi", "Hallo.", "En nu?", "Zo verder."]);

        // The laptop takes the phone's turn into its own file and goes on after it.
        let t = a.tick(&[]);
        assert_eq!(t.changed.len(), 1);
        assert_eq!(t.others, vec![Elsewhere { sid: sid.into(), device: "Telefoon".into() }]);
        let text = a.read(f);
        let seqs: Vec<u64> = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["seq"].as_u64().unwrap()).collect();
        assert_eq!(seqs, [0, 1, 2, 3, 4]);
        assert!(text.ends_with("\n") && text.contains("Zo verder."));
        a.append(f, &line(5, "user", "Terug op de laptop"));
        assert_eq!(a.tick(&[]).pushed, 1);
        assert_eq!(phone.open(&pass, &id).unwrap().steps.len(), 5);

        // While the laptop runs a turn, the phone waits.
        a.v.busy(&pass, sid, true).unwrap();
        assert_eq!(phone.open(&pass, &id).unwrap().busy.as_deref(), Some("laptop"));
        assert_eq!(phone.append(&pass, &id, &said[..1]).unwrap_err(), "sync-busy:laptop");
        a.v.busy(&pass, sid, false).unwrap();
        assert!(phone.append(&pass, &id, &said[..1]).is_ok());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_conversation_begun_on_the_phone_lands_in_the_computers_chats() {
        let base = temp("phonestart");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let a = Dev::new(&base, "laptop");
        a.tick(&[]); // makes the vault
        let phone = Vault { root: base.join("sync"), sessions: base.join("none"), state_dir: base.join("phone"), me: "Telefoon".into() };
        let said = [
            Said { kind: "user".into(), text: "Wat eten we?".into(), ..Said::default() },
            Said { kind: "assistant".into(), text: "Pasta.".into(), provider: "groq".into(), model: "m".into(), ..Said::default() },
        ];
        let sid = "0123456789abcdef";
        let id = phone.start(&pass, sid, &said).unwrap();
        assert_eq!(phone.start(&pass, sid, &said[..1]).unwrap(), id, "a second start leaves it as it is");
        assert_eq!(phone.open(&pass, &id).unwrap().steps.len(), 2);
        assert_eq!(phone.start(&pass, "../x", &said).unwrap_err(), "bad-path");

        // The laptop puts it with its chats, as a conversation of the own engine.
        let chat = base.join("laptop").join("chat");
        std::fs::create_dir_all(&chat).unwrap();
        let args = TickArgs { chat: Some(chat.to_string_lossy().into()), ..TickArgs::default() };
        let t = a.v.tick(&pass, &args).unwrap();
        assert_eq!(t.changed, vec![Changed { sid: sid.into(), cwd: chat.to_string_lossy().into() }]);
        let dir = a.v.sessions.join(lumo_dir_name(&chat.to_string_lossy()));
        let file = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap().path();
        assert!(file.file_name().unwrap().to_string_lossy().ends_with(&format!("_{sid}.jsonl")));
        let text = std::fs::read_to_string(&file).unwrap();
        let first: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!((first["body"]["engine"].as_str(), first["body"]["session_id"].as_str()), (Some("mindbench"), Some(sid)));
        assert!(text.contains("Pasta."));

        // Going on there comes back to the phone, and the other way round.
        let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        f.write_all(b"{\"kind\":\"user\",\"body\":{\"text\":\"En toe?\"}}\n").unwrap();
        assert_eq!(a.v.tick(&pass, &args).unwrap().pushed, 1);
        assert_eq!(phone.open(&pass, &id).unwrap().steps.len(), 3);
        phone.append(&pass, &id, &said[1..]).unwrap();
        a.v.tick(&pass, &args).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 5);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_phone_keeps_lumo_codes_hash_chain() {
        // A Lumo Code file: each line's hash is over its sorted JSON without `hash`.
        let mut first = serde_json::json!({ "seq": 0, "ts": 1, "prev": "0".repeat(64), "kind": "session", "body": { "cwd": "/w", "session_id": "s" } });
        first["hash"] = Value::String(hex(&Sha256::digest(canonical(&first).as_bytes())));
        let bytes = format!("{first}\n");
        let said = [
            Said { kind: "user".into(), text: "Vraag é \"x\"".into(), ..Said::default() },
            Said { kind: "assistant".into(), text: "Antwoord".into(), provider: "groq".into(), model: "m".into(), input: 3.0, output: 4.25 },
        ];
        let out = lines_after(bytes.as_bytes(), &said, "Telefoon", 50).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let mut prev = first["hash"].as_str().unwrap().to_string();
        for (i, l) in lines.iter().enumerate() {
            assert_eq!((l["seq"].as_u64(), l["prev"].as_str()), (Some(i as u64 + 1), Some(prev.as_str())));
            let mut without = l.clone();
            without.as_object_mut().unwrap().remove("hash");
            assert_eq!(l["hash"].as_str().unwrap(), hex(&Sha256::digest(canonical(&without).as_bytes())));
            prev = l["hash"].as_str().unwrap().to_string();
        }
        assert_eq!(lines[0]["body"], serde_json::json!({ "text": "Vraag é \"x\"", "context": [], "steer": false }));
        assert_eq!(lines[1]["body"]["served_by"], "m · Telefoon");
        assert_eq!(lines[1]["body"]["usage"]["completion_tokens"], 4);
        // Sorted keys, no spaces, characters as they are (as Lumo Code hashes them).
        assert_eq!(canonical(&serde_json::json!({ "b": [1, { "d": "é", "c": null }], "a": true })), r#"{"a":true,"b":[1,{"c":null,"d":"é"}]}"#);
        // The own engine's files: no chain, its own message format.
        let own = "{\"seq\":0,\"ts\":1,\"kind\":\"session\",\"body\":{\"cwd\":\"/w\",\"session_id\":\"s\",\"engine\":\"mindbench\"}}\n";
        let out: Value = serde_json::from_slice(lines_after(own.as_bytes(), &said[1..], "Telefoon", 50).unwrap().trim_ascii_end()).unwrap();
        assert_eq!(out, serde_json::json!({ "seq": 1, "ts": 50, "kind": "assistant", "body": { "text": "Antwoord", "served_by": "m", "provider": "groq", "device": "Telefoon" } }));
        assert_eq!(lines_after(own.as_bytes(), &[Said { kind: "tool".into(), ..Said::default() }], "T", 1).unwrap_err(), "bad-turn");
    }

    #[test]
    fn unknown_projects_wait_and_the_passphrase_can_change() {
        let base = temp("unmapped");
        std::fs::create_dir_all(base.join("sync")).unwrap();
        let a = Dev::new(&base, "laptop");
        let mut b = Dev::new(&base, "desktop");
        b.project = base.join("desktop/elsewhere/other");
        std::fs::create_dir_all(&b.project).unwrap();
        let f = "1_bbbb.jsonl";
        std::fs::create_dir_all(a.file(f).parent().unwrap()).unwrap();
        a.append(f, &start(&a.project.to_string_lossy(), "bbbb-1", "Hello"));
        a.tick(&[]);

        let t = b.tick(&[]);
        assert!(t.changed.is_empty());
        assert_eq!(t.unmapped.len(), 1);
        assert_eq!((t.unmapped[0].name.as_str(), t.unmapped[0].title.as_str()), ("app", "Hello"));
        let steps = b.v.read(&pass, &t.unmapped[0].id).unwrap();
        assert_eq!(steps[0].text, "Hello");
        // Searchable before it is linked, with where it is.
        let found = b.v.search(&pass, "hell").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].remote.as_ref().unwrap()["device"], "laptop");
        assert_eq!(found[0].remote.as_ref().unwrap()["id"], t.unmapped[0].id.as_str());
        assert!(b.v.search(&pass, "nothing like it").unwrap().is_empty());

        // Linked by hand: it lands in that folder.
        let args = TickArgs { places: vec![Place { path: b.project.to_string_lossy().into(), key: Some(t.unmapped[0].project.clone()) }], ..TickArgs::default() };
        let t = b.v.tick(&pass, &args).unwrap();
        assert_eq!(t.changed.len(), 1);
        assert!(t.unmapped.is_empty());

        // A new passphrase on the laptop rewraps the key; the old one stops working.
        passphrase_changed(Some(&a.v.root), "a brand new passphrase", "laptop").unwrap();
        let new = || Ok::<_, String>("a brand new passphrase".to_string());
        assert!(a.v.tick(&new, &TickArgs::default()).is_ok());
        assert_eq!(b.v.tick(&pass, &args).unwrap_err(), "sync-wrong-passphrase");
        passphrase_changed(Some(&b.v.root), "a brand new passphrase", "desktop").unwrap(); // the user types it there
        assert!(b.v.tick(&new, &args).is_ok());
        // A device that never opened the vault can't rewrap it with a typo.
        let base2 = temp("typo");
        let c = Vault { root: a.v.root.clone(), sessions: base2.join("s"), state_dir: base2.join("st"), me: "c".into() };
        passphrase_changed(Some(&a.v.root), "typo typo typo", "c").unwrap();
        assert_eq!(c.tick(&|| Ok("typo typo typo".into()), &TickArgs::default()).unwrap_err(), "sync-wrong-passphrase");
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&base2);
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                out.extend(walk(&e.path()));
            } else {
                out.push(e.path());
            }
        }
        out
    }
}
