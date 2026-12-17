// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The sync folder on a WebDAV server (Nextcloud, a NAS, ...) instead of a folder
// that another app (Syncthing) keeps in step. Everything else stays as it is: the
// vault (vault.rs), the shared settings (share.rs) and the people (people.rs) work
// on a local folder, a private copy of the server's folder in Mindbench's own data
// folder, and this keeps that copy and the server in step: one *mirror* round
// before each sync round, a short one after it for what the round wrote.
//
// What is in the folder is already encrypted (vault.rs, share.rs), so the server
// sees no titles, conversations or keys. The password stays in the keyring
// (secrets.rs), never in the folder or the shared settings.
//
// A mirror round:
// 1. Lists the server's folder: PROPFIND, one folder level at a time. A folder
//    holding only files (a conversation's segments) whose tag is unchanged since
//    the last round isn't listed again, so a round costs a few requests; every
//    `FULL_EVERY` rounds all of it is listed, for servers that don't change a
//    folder's tag when a file in it is overwritten.
// 2. Lists the local copy.
// 3. Compares both with what the last round left (`State`): what changed on one
//    side goes to the other, deleted included. Changed on both sides (only the few
//    files that are rewritten, like the shared settings): the newest wins, as with
//    Syncthing. Segments are never rewritten, so they can't clash.
//
// Safety: a local copy that is empty while the last round knew files (thrown
// away), or a server folder that is gone, is never taken as "everything was
// deleted": the state starts over and nothing is deleted anywhere.

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Every this many rounds the whole server folder is listed.
const FULL_EVERY: u64 = 15;
/// The mirror's own file in the local copy (its name starts with a dot: never mirrored).
const STATE: &str = ".mindbench-remote.json";

/// A file or folder on the server, as a listing shows it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub len: u64,
    /// Changes when the content does: the ETag, or size and time without one.
    pub tag: String,
    /// Last change, Unix seconds (0: unknown).
    pub modified: i64,
}

/// Where the mirror keeps its files. Paths are relative, '/'-separated, "" is the
/// folder itself.
pub trait Store {
    /// The folder's entries and the server's time of the listing (Unix seconds);
    /// Ok(None) when the folder doesn't exist.
    fn list(&self, dir: &str) -> impl std::future::Future<Output = Result<Option<(Vec<Entry>, i64)>, String>> + Send;
    fn get(&self, path: &str) -> impl std::future::Future<Output = Result<Vec<u8>, String>> + Send;
    /// Writes the file; returns its entry as the server now has it, if known.
    fn put(&self, path: &str, data: Vec<u8>) -> impl std::future::Future<Output = Result<Option<Entry>, String>> + Send;
    fn delete(&self, path: &str) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn mkdir(&self, path: &str) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

// ------------------------------------------------------------------ WebDAV

/// Path segments are encoded except for what is always safe.
const SEGMENT: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'<').add(b'>').add(b'?').add(b'`').add(b'{').add(b'}').add(b'/').add(b'\\').add(b'[').add(b']').add(b'^').add(b'|');

pub struct WebDav {
    client: reqwest::Client,
    /// The folder's URL, ending in '/'.
    base: url::Url,
    user: String,
    pass: String,
}

const PROPFIND: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getetag/><d:getlastmodified/></d:prop></d:propfind>"#;

impl WebDav {
    pub fn new(url: &str, user: &str, pass: &str) -> Result<Self, String> {
        let mut base = url::Url::parse(url.trim().trim_end_matches(['.', ',', ';'])).map_err(|_| "remote-bad-url".to_string())?;
        if !matches!(base.scheme(), "https" | "http") || base.host_str().is_none() {
            return Err("remote-bad-url".into());
        }
        // "example.org." is the same name, but many servers answer it with a 404.
        if let Some(host) = base.host_str().filter(|h| h.ends_with('.')).map(|h| h.trim_end_matches('.').to_string()) {
            base.set_host(Some(&host)).map_err(|_| "remote-bad-url".to_string())?;
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        base.set_query(None);
        base.set_fragment(None);
        Ok(Self { client: crate::ai::http_client()?, base, user: user.to_string(), pass: pass.to_string() })
    }

    fn url(&self, path: &str) -> url::Url {
        let enc: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(|s| utf8_percent_encode(s, SEGMENT).to_string()).collect();
        let mut u = self.base.clone();
        u.set_path(&format!("{}{}", self.base.path(), enc.join("/")));
        u
    }

    fn req(&self, method: &str, path: &str, dir: bool) -> reqwest::RequestBuilder {
        let mut u = self.url(path);
        if dir && !u.path().ends_with('/') {
            u.set_path(&format!("{}/", u.path()));
        }
        let m = reqwest::Method::from_bytes(method.as_bytes()).expect("method");
        let r = self.client.request(m, u).timeout(std::time::Duration::from_secs(60));
        if self.user.is_empty() && self.pass.is_empty() { r } else { r.basic_auth(&self.user, Some(&self.pass)) }
    }

    async fn propfind(&self, path: &str, depth: &str, dir: bool) -> Result<Option<(Vec<(String, Entry)>, i64)>, String> {
        let res = self
            .req("PROPFIND", path, dir)
            .header("Depth", depth)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(PROPFIND)
            .send()
            .await
            .map_err(|e| format!("network: {e}"))?;
        match res.status().as_u16() {
            404 => return Ok(None),
            401 | 403 => return Err("remote-denied".into()),
            207 => {}
            s => return Err(format!("remote-http-{s}")),
        }
        let at = res.headers().get("date").and_then(|d| d.to_str().ok()).and_then(http_date).unwrap_or_else(now);
        let body = res.text().await.map_err(|e| format!("network: {e}"))?;
        Ok(Some((parse_multistatus(&body)?, at)))
    }

    /// Checks the folder can be reached and written (Settings' "Test").
    pub async fn check(&self) -> Result<(), String> {
        // A server that won't make or write in the folder (500, 405, 409, …) is mostly
        // an address without the folder in it: a NAS shares e.g. …/mindbench/, not its root.
        let not_folder = |e: String| if e.starts_with("remote-http-") { "remote-not-folder".to_string() } else { e };
        if self.propfind("", "0", true).await?.is_none() {
            self.mkdir("").await.map_err(not_folder)?;
        }
        let probe = ".mindbench-check";
        self.put(probe, b"ok".to_vec()).await.map_err(not_folder)?;
        let back = self.get(probe).await?;
        self.delete(probe).await?;
        if back != b"ok" {
            return Err("remote-not-stored".into());
        }
        Ok(())
    }
}

fn status_err(s: reqwest::StatusCode) -> String {
    match s.as_u16() {
        401 | 403 => "remote-denied".into(),
        507 => "remote-full".into(),
        n => format!("remote-http-{n}"),
    }
}

impl Store for WebDav {
    async fn list(&self, dir: &str) -> Result<Option<(Vec<Entry>, i64)>, String> {
        let Some((all, at)) = self.propfind(dir, "1", true).await? else { return Ok(None) };
        // The href of the folder itself, to leave it out.
        let own = decoded_path(self.url(dir).path());
        let own = own.trim_end_matches('/');
        Ok(Some((
            all.into_iter()
                .filter(|(href, _)| href.trim_end_matches('/') != own)
                .filter_map(|(href, mut e)| {
                    let rel = href.trim_end_matches('/').strip_prefix(own)?.trim_start_matches('/').to_string();
                    if rel.is_empty() || rel.contains('/') {
                        return None;
                    }
                    e.name = rel;
                    Some(e)
                })
                .collect(),
            at,
        )))
    }

    async fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let res = self.req("GET", path, false).send().await.map_err(|e| format!("network: {e}"))?;
        if !res.status().is_success() {
            return Err(status_err(res.status()));
        }
        Ok(res.bytes().await.map_err(|e| format!("network: {e}"))?.to_vec())
    }

    async fn put(&self, path: &str, data: Vec<u8>) -> Result<Option<Entry>, String> {
        let res = self.req("PUT", path, false).body(data).send().await.map_err(|e| format!("network: {e}"))?;
        if !res.status().is_success() {
            return Err(status_err(res.status()));
        }
        // The tag as the server keeps it, so the next listing doesn't fetch it back.
        if let Some(found) = self.propfind(path, "0", false).await?.and_then(|(v, _)| v.into_iter().next()) {
            let mut e = found.1;
            e.name = path.rsplit('/').next().unwrap_or(path).to_string();
            return Ok(Some(e));
        }
        Ok(None)
    }

    async fn delete(&self, path: &str) -> Result<(), String> {
        let res = self.req("DELETE", path, false).send().await.map_err(|e| format!("network: {e}"))?;
        if res.status().is_success() || res.status().as_u16() == 404 {
            Ok(())
        } else {
            Err(status_err(res.status()))
        }
    }

    async fn mkdir(&self, path: &str) -> Result<(), String> {
        let res = self.req("MKCOL", path, true).send().await.map_err(|e| format!("network: {e}"))?;
        // 405: it exists already.
        if res.status().is_success() || res.status().as_u16() == 405 {
            Ok(())
        } else {
            Err(status_err(res.status()))
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn decoded_path(p: &str) -> String {
    percent_decode_str(p).decode_utf8_lossy().into_owned()
}

/// A PROPFIND answer: per resource its decoded path and entry (name left empty).
pub fn parse_multistatus(xml: &str) -> Result<Vec<(String, Entry)>, String> {
    use quick_xml::events::Event;
    let bad = |_| "remote-bad-answer".to_string();
    let blank = || Entry { name: String::new(), dir: false, len: 0, tag: String::new(), modified: 0 };
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    // The resource being read, and what the propstat being read says.
    let (mut href, mut entry) = (String::new(), None::<Entry>);
    let (mut props, mut etag, mut lastmod, mut ok) = (blank(), String::new(), String::new(), true);
    loop {
        match r.read_event().map_err(bad)? {
            Event::Start(e) => {
                let name = e.local_name().into_inner().to_ascii_lowercase();
                match name.as_str() {
                    "response" => {
                        href.clear();
                        entry = Some(blank());
                    }
                    "propstat" => {
                        (props, ok) = (blank(), true);
                        etag.clear();
                        lastmod.clear();
                    }
                    "collection" if stack.last().is_some_and(|s| s == "resourcetype") => props.dir = true,
                    _ => {}
                }
                stack.push(name);
                text.clear();
            }
            Event::Empty(e) => {
                let name = e.local_name().into_inner().to_ascii_lowercase();
                if name == "collection" && stack.last().is_some_and(|s| s == "resourcetype") {
                    props.dir = true;
                }
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::CData(t) => text.push_str(&t.xml10_content()),
            Event::GeneralRef(g) => {
                let name = g.xml10_content();
                match g.resolve_char_ref().map_err(bad)? {
                    Some(c) => text.push(c),
                    None => text.push_str(quick_xml::escape::resolve_predefined_entity(&name).unwrap_or("")),
                }
            }
            Event::End(_) => {
                let name = stack.pop().unwrap_or_default();
                let parent = stack.last().map(String::as_str).unwrap_or("");
                let value = text.trim().to_string();
                text.clear();
                match name.as_str() {
                    "href" if parent == "response" => href = value,
                    "getcontentlength" => props.len = value.parse().unwrap_or(0),
                    "getetag" => etag = value,
                    "getlastmodified" => lastmod = value,
                    "status" if parent == "propstat" => ok = value.contains(" 200"),
                    "propstat" if ok => {
                        if let Some(e) = entry.as_mut() {
                            e.dir |= props.dir;
                            if props.len > 0 {
                                e.len = props.len;
                            }
                            if !etag.is_empty() {
                                e.tag = etag.trim_start_matches("W/").trim_matches('"').to_string();
                            }
                            if !lastmod.is_empty() {
                                e.modified = http_date(&lastmod).unwrap_or(0);
                            }
                        }
                    }
                    "response" => {
                        if let Some(mut e) = entry.take() {
                            if e.tag.is_empty() {
                                e.tag = format!("{}:{}", e.len, e.modified);
                            }
                            let path = if href.starts_with("http://") || href.starts_with("https://") {
                                url::Url::parse(&href).map(|u| u.path().to_string()).unwrap_or_default()
                            } else {
                                href.clone()
                            };
                            out.push((decoded_path(&path), e));
                        }
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// An HTTP date ("Tue, 16 Dec 2026 19:17:13 GMT") as Unix seconds.
pub fn http_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    let (day, mon, year, time) = (p.get(1)?.parse::<i64>().ok()?, *p.get(2)?, p.get(3)?.parse::<i64>().ok()?, *p.get(4)?);
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| x.eq_ignore_ascii_case(mon))? as i64 + 1;
    let hms: Vec<i64> = time.split(':').map(|x| x.parse().unwrap_or(0)).collect();
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if m <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hms.first().copied().unwrap_or(0) * 3600 + hms.get(1).copied().unwrap_or(0) * 60 + hms.get(2).copied().unwrap_or(0))
}

// ------------------------------------------------------------------ the mirror

/// A local file as last seen: size and change time (nanoseconds).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Local {
    len: u64,
    mtime: i128,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Known {
    local: Local,
    /// The server's tag after the last round; None: not on the server.
    remote: Option<String>,
    /// The content's hash, kept while the change time is too recent to tell two
    /// writes apart (see `RACY_NS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}

/// A file's change time only moves in steps of a few milliseconds, so a file
/// rewritten with the same size right after it was looked at would seem
/// unchanged. For a file changed this recently the content's hash is kept too,
/// and compared, until its time is old enough to go by (as git does).
const RACY_NS: i128 = 2_000_000_000;

fn now_ns() -> i128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as i128).unwrap_or(0)
}

fn content_hash(p: &Path) -> Option<String> {
    use blake2::{Blake2s256, Digest};
    let h = Blake2s256::digest(std::fs::read(p).ok()?);
    Some(h.iter().take(16).map(|b| format!("{b:02x}")).collect())
}

/// What is known of a file after a round.
fn known(root: &Path, path: &str, local: Local, remote: Option<String>) -> Known {
    let hash = if local.mtime > now_ns() - RACY_NS { content_hash(&root.join(path)) } else { None };
    Known { local, remote, hash }
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    /// The server folder this state is about.
    url: String,
    files: BTreeMap<String, Known>,
    /// Each folder's last listing: its tag then, the server's time of the listing,
    /// and its entries.
    dirs: BTreeMap<String, (String, i64, Vec<Entry>)>,
    rounds: u64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Mirrored {
    pub up: usize,
    pub down: usize,
    pub deleted_here: usize,
    pub deleted_there: usize,
}

fn local_meta(p: &Path) -> Option<Local> {
    let m = std::fs::metadata(p).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as i128).unwrap_or(0);
    Some(Local { len: m.len(), mtime })
}

/// The local copy's files (relative paths), leaving out names that start with a
/// dot: the mirror's state and files being written (`.syncthing.*.tmp`).
fn walk_local(root: &Path, rel: &str, out: &mut BTreeMap<String, Local>) {
    let Ok(rd) = std::fs::read_dir(if rel.is_empty() { root.to_path_buf() } else { root.join(rel) }) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk_local(root, &path, out),
            Ok(t) if t.is_file() => {
                if let Some(m) = local_meta(&e.path()) {
                    out.insert(path, m);
                }
            }
            _ => {}
        }
    }
}

/// The server folder's files. A folder of files only whose tag is still the one
/// of its last listing is taken from the state instead of listed again; but only
/// when that listing was made in a later second than the folder's last change:
/// many servers keep a folder's time in whole seconds, so a file added in the
/// same second as the listing wouldn't change it.
async fn walk_remote<S: Store>(store: &S, st: &mut State, full: bool, files: &mut BTreeMap<String, Entry>, dirs: &mut BTreeSet<String>) -> Result<bool, String> {
    // (path, tag and change time the parent's listing showed)
    let mut todo: Vec<(String, Option<(String, i64)>)> = vec![(String::new(), None)];
    let mut fresh: BTreeMap<String, (String, i64, Vec<Entry>)> = BTreeMap::new();
    while let Some((dir, seen)) = todo.pop() {
        let cached = st.dirs.get(&dir).filter(|(tag, at, entries)| {
            !full && seen.as_ref().is_some_and(|(t, modified)| t == tag && *at > *modified) && entries.iter().all(|e| !e.dir)
        });
        let (entries, at) = match cached {
            Some((_, at, entries)) => (entries.clone(), *at),
            None => match store.list(&dir).await? {
                Some(l) => l,
                None if dir.is_empty() => return Ok(false),
                None => continue, // gone since the parent was listed
            },
        };
        dirs.insert(dir.clone());
        for e in &entries {
            if e.name.starts_with('.') {
                continue;
            }
            let path = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
            if e.dir {
                todo.push((path, Some((e.tag.clone(), e.modified))));
            } else {
                files.insert(path, e.clone());
            }
        }
        fresh.insert(dir, (seen.map(|(t, _)| t).unwrap_or_default(), at, entries));
    }
    st.dirs = fresh;
    Ok(true)
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

async fn ensure_dirs<S: Store>(store: &S, path: &str, have: &mut BTreeSet<String>) -> Result<(), String> {
    let mut at = String::new();
    for seg in parent(path).split('/').filter(|s| !s.is_empty()) {
        at = if at.is_empty() { seg.to_string() } else { format!("{at}/{seg}") };
        if have.insert(at.clone()) {
            store.mkdir(&at).await?;
        }
    }
    Ok(())
}

fn write_local(root: &Path, path: &str, data: &[u8]) -> Result<Local, String> {
    let dest = root.join(path);
    let dir = dest.parent().ok_or("remote-bad-path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".mindbench-remote.{name}.tmp"));
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    local_meta(&dest).ok_or_else(|| "remote-local-gone".to_string())
}

fn safe_rel(path: &str) -> bool {
    !path.is_empty() && path.split('/').all(|s| !s.is_empty() && s != "." && s != ".." && !s.contains('\\') && !s.contains(':'))
}

fn load_state(root: &Path, url: &str) -> State {
    std::fs::read(root.join(STATE))
        .ok()
        .and_then(|b| serde_json::from_slice::<State>(&b).ok())
        .filter(|s| s.url == url)
        .unwrap_or_else(|| State { url: url.to_string(), ..State::default() })
}

fn save_state(root: &Path, st: &State) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let tmp = root.join(format!("{STATE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(st).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, root.join(STATE)).map_err(|e| e.to_string())
}

/// One mirror round between the local copy `root` and `store` (see the top of
/// this file). `push_only`: only send files that are new here, without listing
/// the server (right after a sync round, for the segments it wrote).
pub async fn mirror<S: Store>(store: &S, url: &str, root: &Path, push_only: bool) -> Result<Mirrored, String> {
    let mut st = load_state(root, url);
    let mut out = Mirrored::default();
    let mut local = BTreeMap::new();
    walk_local(root, "", &mut local);

    if push_only {
        let mut have: BTreeSet<String> = st.dirs.keys().cloned().collect();
        let mut changed = false;
        for (path, l) in &local {
            if st.files.contains_key(path) {
                continue;
            }
            ensure_dirs(store, path, &mut have).await?;
            let data = std::fs::read(root.join(path)).map_err(|e| e.to_string())?;
            let e = store.put(path, data).await?;
            st.files.insert(path.clone(), known(root, path, *l, e.map(|e| e.tag)));
            out.up += 1;
            changed = true;
        }
        if changed {
            save_state(root, &st)?;
        }
        return Ok(out);
    }

    st.rounds += 1;
    let full = st.rounds % FULL_EVERY == 1;
    let mut remote = BTreeMap::new();
    let mut have = BTreeSet::new();
    let exists = walk_remote(store, &mut st, full, &mut remote, &mut have).await?;
    if !exists {
        // A new folder, or one that is gone: never "everything was deleted".
        store.mkdir("").await?;
        have.insert(String::new());
        st.files.clear();
        st.dirs.clear();
    }
    if local.is_empty() && !st.files.is_empty() {
        // The local copy was thrown away: take everything from the server again.
        st.files.clear();
    }

    let paths: BTreeSet<String> = remote.keys().chain(local.keys()).chain(st.files.keys()).cloned().collect();
    for path in paths {
        if !safe_rel(&path) {
            continue;
        }
        let (r, l, k) = (remote.get(&path), local.get(&path).copied(), st.files.get(&path).cloned());
        let local_changed = match (&l, &k) {
            (Some(l), Some(k)) => *l != k.local || k.hash.as_ref().is_some_and(|h| content_hash(&root.join(&path)).as_ref() != Some(h)),
            (None, None) => false,
            _ => true,
        };
        let remote_changed = match (r, &k) {
            (Some(r), Some(k)) => k.remote.as_deref() != Some(r.tag.as_str()),
            (Some(_), None) => true,
            (None, Some(k)) => k.remote.is_some(),
            (None, None) => false,
        };
        enum Do {
            Up,
            Down,
            DeleteHere,
            DeleteThere,
            Same,
            Forget,
        }
        let act = match (l, r) {
            (None, None) => Do::Forget,
            (Some(l), Some(r)) => {
                if k.is_none() && l.len == r.len && store.get(&path).await? == std::fs::read(root.join(&path)).unwrap_or_default() {
                    Do::Same // the same file on both sides (e.g. the first round)
                } else if local_changed && remote_changed {
                    // Both changed: the newest wins.
                    if (l.mtime / 1_000_000_000) as i64 >= r.modified { Do::Up } else { Do::Down }
                } else if local_changed {
                    Do::Up
                } else if remote_changed {
                    Do::Down
                } else {
                    continue;
                }
            }
            (Some(_), None) => {
                if k.as_ref().is_some_and(|k| k.remote.is_some()) && !local_changed {
                    Do::DeleteHere // deleted on the server
                } else {
                    Do::Up
                }
            }
            (None, Some(_)) => {
                if k.is_some() && !remote_changed {
                    Do::DeleteThere // deleted here
                } else {
                    Do::Down
                }
            }
        };
        match act {
            Do::Forget => {
                st.files.remove(&path);
            }
            Do::Same => {
                st.files.insert(path.clone(), known(root, &path, l.unwrap(), r.map(|r| r.tag.clone())));
            }
            Do::Up => {
                ensure_dirs(store, &path, &mut have).await?;
                let data = std::fs::read(root.join(&path)).map_err(|e| e.to_string())?;
                let e = store.put(&path, data).await?;
                st.files.insert(path.clone(), known(root, &path, l.unwrap(), e.map(|e| e.tag)));
                out.up += 1;
            }
            Do::Down => {
                let data = store.get(&path).await?;
                let m = write_local(root, &path, &data)?;
                st.files.insert(path.clone(), known(root, &path, m, r.map(|r| r.tag.clone())));
                out.down += 1;
            }
            Do::DeleteHere => {
                let _ = std::fs::remove_file(root.join(&path));
                // An emptied conversation folder goes too.
                let _ = std::fs::remove_dir(root.join(parent(&path)));
                st.files.remove(&path);
                out.deleted_here += 1;
            }
            Do::DeleteThere => {
                store.delete(&path).await?;
                st.files.remove(&path);
                out.deleted_there += 1;
            }
        }
    }
    // Times old enough now: the hashes aren't needed any more.
    let settled = now_ns() - RACY_NS;
    for k in st.files.values_mut() {
        if k.hash.is_some() && k.local.mtime <= settled {
            k.hash = None;
        }
    }
    save_state(root, &st)?;
    Ok(out)
}

// ------------------------------------------------------------------ commands

/// The password's name in the keyring (secrets.rs).
const SECRET: &str = "webdav-password";

/// The local copy of a server folder, in Mindbench's own data folder `data`.
pub fn copy_in(data: &Path, url: &str) -> PathBuf {
    use blake2::{Blake2s256, Digest};
    let h = Blake2s256::digest(url.trim().as_bytes());
    let id: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
    data.join("remote").join(id)
}

fn copy_dir(app: &tauri::AppHandle, url: &str) -> Result<PathBuf, String> {
    Ok(copy_in(&crate::portable::data_dir(app)?, url))
}

/// A mirror round for the local copy `root` (the commands, and tools/dev-bridge.mjs
/// through examples/vault_cli.rs).
pub async fn mirror_at(url: &str, user: &str, pass: &str, root: &Path, push_only: bool, seed: Option<&str>) -> Result<Mirrored, String> {
    let _one = LOCK.lock().await;
    let store = WebDav::new(url, user, pass)?;
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    if let Some(seed) = seed.filter(|s| !s.trim().is_empty()) {
        seed_copy(Path::new(seed), root)?;
    }
    mirror(&store, url, root, push_only).await
}

/// One round at a time: a round and a "push" right after must not overlap.
static LOCK: std::sync::LazyLock<tauri::async_runtime::Mutex<()>> = std::sync::LazyLock::new(Default::default);

/// The local copy for `url` (the sync folder the rest of Mindbench uses).
#[tauri::command]
pub fn remote_dir(app: tauri::AppHandle, url: String) -> Result<String, String> {
    WebDav::new(&url, "", "")?;
    let dir = copy_dir(&app, &url)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Keeps the password (empty: forgets it).
#[tauri::command]
pub fn remote_password_set(password: String) -> Result<(), String> {
    if password.is_empty() { crate::secrets::delete(SECRET) } else { crate::secrets::set(SECRET, &password) }
}

#[tauri::command]
pub fn remote_password_has() -> bool {
    crate::secrets::get(SECRET).is_some()
}

/// Tries the server folder: reachable, signed in, and a file can be written.
#[tauri::command]
pub async fn remote_check(url: String, user: String, password: Option<String>) -> Result<(), String> {
    let pass = password.filter(|p| !p.is_empty()).or_else(|| crate::secrets::get(SECRET)).unwrap_or_default();
    WebDav::new(&url, &user, &pass)?.check().await
}

/// One mirror round (see `mirror`). `seed`: a sync folder used before, whose
/// files go along the first time (moving from Syncthing to the server).
#[tauri::command]
pub async fn remote_mirror(app: tauri::AppHandle, url: String, user: String, push_only: bool, seed: Option<String>) -> Result<Mirrored, String> {
    let pass = crate::secrets::get(SECRET).unwrap_or_default();
    mirror_at(&url, &user, &pass, &copy_dir(&app, &url)?, push_only, seed.as_deref()).await
}

/// Copies an earlier sync folder into an empty local copy, once.
fn seed_copy(from: &Path, root: &Path) -> Result<(), String> {
    let mut have = BTreeMap::new();
    walk_local(root, "", &mut have);
    if !have.is_empty() || !from.is_dir() || from == root {
        return Ok(());
    }
    let mut files = BTreeMap::new();
    walk_local(from, "", &mut files);
    for path in files.keys() {
        let dest = root.join(path);
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::copy(from.join(path), &dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder on disk standing in for the server. A folder's tag is its change
    /// time, as on most servers: it changes when a file in it is added, replaced
    /// or removed, not when a file deeper down changes.
    pub struct DirStore(pub PathBuf);

    fn ns(p: &Path) -> i128 {
        local_meta(p).map(|m| m.mtime).unwrap_or(0)
    }

    impl Store for DirStore {
        async fn list(&self, dir: &str) -> Result<Option<(Vec<Entry>, i64)>, String> {
            let Ok(rd) = std::fs::read_dir(self.0.join(dir)) else { return Ok(None) };
            Ok(Some((
                rd.flatten()
                    .map(|e| {
                        let p = e.path();
                        let m = local_meta(&p).unwrap();
                        let dir = p.is_dir();
                        Entry { name: e.file_name().to_string_lossy().into_owned(), dir, len: if dir { 0 } else { m.len }, tag: format!("{}:{}", m.len, ns(&p)), modified: (m.mtime / 1_000_000_000) as i64 }
                    })
                    .collect(),
                now(),
            )))
        }
        async fn get(&self, path: &str) -> Result<Vec<u8>, String> {
            std::fs::read(self.0.join(path)).map_err(|e| e.to_string())
        }
        async fn put(&self, path: &str, data: Vec<u8>) -> Result<Option<Entry>, String> {
            write_local(&self.0, path, &data)?;
            let p = self.0.join(path);
            let m = local_meta(&p).unwrap();
            Ok(Some(Entry { name: String::new(), dir: false, len: m.len, tag: format!("{}:{}", m.len, ns(&p)), modified: (m.mtime / 1_000_000_000) as i64 }))
        }
        async fn delete(&self, path: &str) -> Result<(), String> {
            let _ = std::fs::remove_file(self.0.join(path));
            Ok(())
        }
        async fn mkdir(&self, path: &str) -> Result<(), String> {
            std::fs::create_dir_all(self.0.join(path)).map_err(|e| e.to_string())
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mb-remote-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(root: &Path, path: &str, text: &str) {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn files(root: &Path) -> Vec<(String, String)> {
        let mut m = BTreeMap::new();
        walk_local(root, "", &mut m);
        m.keys().map(|k| (k.clone(), std::fs::read_to_string(root.join(k)).unwrap())).collect()
    }

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        tauri::async_runtime::block_on(f)
    }

    const URL: &str = "https://nas.example/dav/Mindbench/";

    #[test]
    fn keeps_two_devices_and_the_server_in_step() {
        let base = tmp("step");
        let server = DirStore(base.join("server"));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();

        // Device A had a sync folder already: everything goes up, nothing is lost.
        put(&a, "mindbench-vault.json", "vault");
        put(&a, "mindbench-conversations/c1/s1.seg", "one");
        put(&a, ".syncthing.x.tmp", "being written");
        let m = run(mirror(&server, URL, &a, false)).unwrap();
        assert_eq!((m.up, m.down), (2, 0));
        assert!(!server.0.join(".syncthing.x.tmp").exists(), "files being written stay here");

        // Device C had its own copy of a shared file: same size, other content.
        let c = base.join("c");
        put(&c, "mindbench-vault.json", "VAULT");
        run(mirror(&server, URL, &c, false)).unwrap();
        assert_eq!(std::fs::read_to_string(c.join("mindbench-vault.json")).unwrap(), "VAULT", "the newer one (C's) wins");
        assert_eq!(std::fs::read_to_string(server.0.join("mindbench-vault.json")).unwrap(), "VAULT");
        put(&c, "mindbench-vault.json", "vault");
        run(mirror(&server, URL, &c, false)).unwrap();
        run(mirror(&server, URL, &a, false)).unwrap();

        // Device B is new: it gets everything.
        let m = run(mirror(&server, URL, &b, false)).unwrap();
        assert_eq!((m.up, m.down), (0, 2));
        assert_eq!(files(&a), files(&b));

        // A writes a segment in a sync round; the short push sends it at once.
        put(&a, "mindbench-conversations/c1/s2.seg", "two");
        put(&a, "mindbench-conversations/c2/s1.seg", "other");
        assert_eq!(run(mirror(&server, URL, &a, true)).unwrap().up, 2);
        assert_eq!(run(mirror(&server, URL, &a, false)).unwrap(), Mirrored::default(), "nothing twice");
        assert_eq!(run(mirror(&server, URL, &b, false)).unwrap().down, 2);
        assert_eq!(files(&a), files(&b));

        // B rewrites the shared settings and deletes a conversation's segment.
        std::thread::sleep(std::time::Duration::from_millis(20));
        put(&b, "mindbench-vault.json", "vault 2");
        std::fs::remove_file(b.join("mindbench-conversations/c1/s1.seg")).unwrap();
        put(&b, "mindbench-conversations/c1/deleted.d", "mark");
        let m = run(mirror(&server, URL, &b, false)).unwrap();
        assert_eq!((m.up, m.deleted_there), (2, 1));
        let m = run(mirror(&server, URL, &a, false)).unwrap();
        assert_eq!((m.down, m.deleted_here), (2, 1));
        assert_eq!(files(&a), files(&b));
        assert_eq!(std::fs::read_to_string(a.join("mindbench-vault.json")).unwrap(), "vault 2");

        // Both rewrite the same file: the newest wins on both.
        put(&a, "mindbench-vault.json", "from a");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        put(&b, "mindbench-vault.json", "from b, later");
        run(mirror(&server, URL, &b, false)).unwrap();
        run(mirror(&server, URL, &a, false)).unwrap();
        assert_eq!(std::fs::read_to_string(a.join("mindbench-vault.json")).unwrap(), "from b, later");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn sees_a_file_rewritten_with_the_same_size_and_time() {
        // Rewritten right after a round, within one step of the change time: the
        // size and time are the same, the content isn't.
        let base = tmp("racy");
        let server = DirStore(base.join("server"));
        let a = base.join("a");
        put(&a, "mindbench-settings.enc", "AAAA");
        run(mirror(&server, URL, &a, false)).unwrap();
        let p = a.join("mindbench-settings.enc");
        let before = std::fs::metadata(&p).unwrap().modified().unwrap();
        std::fs::write(&p, "BBBB").unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(before).unwrap();
        assert_eq!(run(mirror(&server, URL, &a, false)).unwrap().up, 1);
        assert_eq!(std::fs::read_to_string(server.0.join("mindbench-settings.enc")).unwrap(), "BBBB");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_thrown_away_copy_or_a_gone_server_folder_deletes_nothing() {
        let base = tmp("safe");
        let server = DirStore(base.join("server"));
        let a = base.join("a");
        put(&a, "mindbench-conversations/c1/s1.seg", "one");
        put(&a, "mindbench-settings.enc", "settings");
        run(mirror(&server, URL, &a, false)).unwrap();

        // The local copy is thrown away (only the state is left): all comes back.
        std::fs::remove_dir_all(a.join("mindbench-conversations")).unwrap();
        std::fs::remove_file(a.join("mindbench-settings.enc")).unwrap();
        let m = run(mirror(&server, URL, &a, false)).unwrap();
        assert_eq!((m.down, m.deleted_there), (2, 0));
        assert!(server.0.join("mindbench-conversations/c1/s1.seg").exists());

        // The server folder is gone (a new server, or emptied): all goes up again.
        std::fs::remove_dir_all(&server.0).unwrap();
        let m = run(mirror(&server, URL, &a, false)).unwrap();
        assert_eq!((m.up, m.deleted_here), (2, 0));
        assert_eq!(files(&a).len(), 2);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn sees_a_rewritten_file_in_a_folder_it_did_not_list() {
        // A server that keeps a folder's tag when a file in it is overwritten:
        // the full listing every FULL_EVERY rounds still finds it.
        let base = tmp("full");
        let server = DirStore(base.join("server"));
        let (a, b) = (base.join("a"), base.join("b"));
        put(&a, "mindbench-conversations/c1/busy-x.b", "1");
        run(mirror(&server, URL, &a, false)).unwrap();
        run(mirror(&server, URL, &b, false)).unwrap();
        // Overwritten in place on the server, the folder's time put back.
        let p = server.0.join("mindbench-conversations/c1");
        let before = std::fs::metadata(&p).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(p.join("busy-x.b"), "22").unwrap();
        std::fs::File::open(&p).unwrap().set_modified(before).unwrap();
        let mut seen = false;
        for _ in 0..FULL_EVERY {
            if run(mirror(&server, URL, &b, false)).unwrap().down == 1 {
                seen = true;
                break;
            }
        }
        assert!(seen);
        assert_eq!(std::fs::read_to_string(b.join("mindbench-conversations/c1/busy-x.b")).unwrap(), "22");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn reads_what_servers_answer() {
        // Nextcloud-like: d: prefix, absolute paths, an encoded name, a 404 propstat.
        let nc = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/me/Mind%20bench/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getetag>"abc"</d:getetag><d:getlastmodified>Tue, 16 Dec 2026 19:17:13 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><d:getcontentlength/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/remote.php/dav/files/me/Mind%20bench/mindbench-vault.json</d:href>
  <d:propstat><d:prop><d:resourcetype/><d:getcontentlength>512</d:getcontentlength><d:getetag>W/"e1&amp;2"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;
        let r = parse_multistatus(nc).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, "/remote.php/dav/files/me/Mind bench/");
        assert!(r[0].1.dir);
        assert_eq!(r[0].1.tag, "abc");
        assert_eq!(r[0].1.modified, 1797448633);
        assert_eq!((r[1].1.dir, r[1].1.len, r[1].1.tag.as_str()), (false, 512, "e1&2"));

        // Apache-like: D: and lp1: prefixes, full URLs, no ETag on a folder.
        let ap = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:"><D:response xmlns:lp1="DAV:">
<D:href>http://nas.local/dav/c1/</D:href><D:propstat><D:prop><lp1:resourcetype><D:collection/></lp1:resourcetype><lp1:getlastmodified>Mon, 01 Jan 2024 00:00:00 GMT</lp1:getlastmodified></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
<D:response xmlns:lp1="DAV:"><D:href>http://nas.local/dav/c1/s1.seg</D:href><D:propstat><D:prop><lp1:resourcetype/><lp1:getcontentlength>7</lp1:getcontentlength><lp1:getlastmodified>Mon, 01 Jan 2024 00:00:00 GMT</lp1:getlastmodified></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
</D:multistatus>"#;
        let r = parse_multistatus(ap).unwrap();
        assert_eq!(r[0].0, "/dav/c1/");
        assert_eq!(r[0].1.tag, "0:1704067200", "no ETag: size and time");
        assert_eq!((r[1].0.as_str(), r[1].1.len), ("/dav/c1/s1.seg", 7));
        assert_eq!(http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    }

    /// Against a real server: MINDBENCH_WEBDAV_TEST="url user password", e.g. a
    /// local WsgiDAV or Nextcloud. Run with `cargo test --lib real_server -- --ignored`.
    #[test]
    #[ignore]
    fn real_server() {
        let conf = std::env::var("MINDBENCH_WEBDAV_TEST").expect("MINDBENCH_WEBDAV_TEST");
        let mut it = conf.split_whitespace();
        let (url, user, pass) = (it.next().unwrap(), it.next().unwrap_or(""), it.next().unwrap_or(""));
        let base = tmp("real");
        let (a, b) = (base.join("a"), base.join("b"));
        let folder = format!("{}/mb-test-{}/", url.trim_end_matches('/'), std::process::id());
        let dav = WebDav::new(&folder, user, pass).unwrap();
        assert_eq!(WebDav::new(&folder, user, "wrong").map(|w| run(w.check())).unwrap(), Err("remote-denied".into()));
        run(dav.check()).unwrap();

        put(&a, "mindbench-vault.json", "vault");
        put(&a, "mindbench-conversations/c1/s1.seg", "one");
        put(&a, "mindbench-conversations/c1/a b%#.seg", "odd name");
        assert_eq!(run(mirror(&dav, &folder, &a, false)).unwrap().up, 3);
        assert_eq!(run(mirror(&dav, &folder, &b, false)).unwrap().down, 3);
        assert_eq!(files(&a), files(&b));
        assert_eq!(run(mirror(&dav, &folder, &a, false)).unwrap(), Mirrored::default(), "nothing twice");

        put(&a, "mindbench-conversations/c1/s2.seg", "two");
        assert_eq!(run(mirror(&dav, &folder, &a, true)).unwrap().up, 1);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        put(&b, "mindbench-vault.json", "vault 2");
        std::fs::remove_file(b.join("mindbench-conversations/c1/s1.seg")).unwrap();
        let m = run(mirror(&dav, &folder, &b, false)).unwrap();
        assert_eq!((m.up, m.down, m.deleted_there), (1, 1, 1));
        let m = run(mirror(&dav, &folder, &a, false)).unwrap();
        assert_eq!((m.down, m.deleted_here), (1, 1));
        assert_eq!(files(&a), files(&b));

        for p in ["mindbench-vault.json", "mindbench-conversations/c1/s2.seg", "mindbench-conversations/c1/a b%#.seg"] {
            run(dav.delete(p)).unwrap();
        }
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn refuses_odd_urls_and_paths() {
        assert!(WebDav::new("ftp://x/", "", "").is_err());
        assert!(WebDav::new("not a url", "", "").is_err());
        let w = WebDav::new("https://nas.example/dav/My Files", "", "").unwrap();
        assert_eq!(w.url("c1/a b.seg").as_str(), "https://nas.example/dav/My%20Files/c1/a%20b.seg");
        assert!(!safe_rel("../x") && !safe_rel("a//b") && !safe_rel("") && safe_rel("a/b.seg"));
        // A dot after the host, or after the whole address pasted from a sentence.
        assert_eq!(WebDav::new("https://dav.example.org./mindbench/", "", "").unwrap().url("x").as_str(), "https://dav.example.org/mindbench/x");
        assert_eq!(WebDav::new("https://dav.example.org/mindbench/.", "", "").unwrap().url("x").as_str(), "https://dav.example.org/mindbench/x");
    }
}
