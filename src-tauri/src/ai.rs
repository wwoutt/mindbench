// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// AIs: the models a provider offers, API keys and signing in to Proton.
//
// - Models come from `lumo models --json --provider <p>`, which asks the provider
//   itself, so the list is always the one that provider has for you.
// - API keys you enter in Mindbench go into the system keyring (GNOME Keyring or
//   KWallet, the macOS keychain, the Windows credential manager), never into a file.
//   Mindbench only hands a key to Lumo Code, as the environment variable it reads
//   (`ANTHROPIC_API_KEY`, ...), when it starts Lumo Code with that provider. Keys
//   never leave this computer except to that provider, by Lumo Code.
// - A key is checked (by listing the provider's models with it) before it's saved.
// - Signing in to Proton is `lumo login`: Lumo Code opens the browser.
// - Anthropic: `lumo models` (Lumo Code 0.6.6) asks Anthropic without the required
//   `anthropic-version` header and gets HTTP 400. Mindbench then asks Anthropic
//   itself when it has a key in the keyring, and otherwise offers the current Claude
//   models (Lumo Code's own key stays unread).

use serde::Serialize;
use serde_json::Value;
use std::process::Stdio;


/// Free AIs Lumo Code has no provider of its own for: (id, OpenAI-compatible base
/// URL, key variable). Mindbench adds them to $LUMO_HOME/providers.json when they are
/// used (see `ensure_provider`; limits and sources are in src/lib/freeAis.ts).
const EXTRA_PROVIDERS: [(&str, &str, &str); 3] = [
    ("groq", "https://api.groq.com/openai/v1", "GROQ_API_KEY"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "GEMINI_API_KEY"),
    // Proton's Lumo API with a key of your own (`lumo keys create`, or the API page
    // in Lumo): Lumo without Lumo Code, so in the own engine and on the phone too.
    // Lumo Code's own "lumo" provider is your Lumo account (browser sign-in); it
    // reads the same variable, but Mindbench only sets it for this provider.
    ("lumoapi", "https://lumo-api.proton.me/v1", "LUMO_API_KEY"),
];

/// The environment variable Lumo Code reads this provider's key from.
pub fn key_var(provider: &str) -> Option<&'static str> {
    match provider {
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "openai" => Some("OPENAI_API_KEY"),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        "magnitude" => Some("MAGNITUDE_API_KEY"),
        _ => EXTRA_PROVIDERS.iter().find(|p| p.0 == provider).map(|p| p.2),
    }
}

/// The providers whose key Mindbench can keep.
pub(crate) const KEY_PROVIDERS: [&str; 7] = ["anthropic", "openai", "openrouter", "groq", "gemini", "magnitude", "lumoapi"];

/// Magnitude: a model server of your own (for example on a NAS), reached on your
/// network or through a tunnel. Its address is yours, so it is set in Mindbench
/// (`ai_set_url`), and its network key is kept like the other keys.
/// "http://nas:10100", "https://ai.example.org/" or one with /inference/v1 already
/// all become the OpenAI-compatible base: "<address>/inference/v1".
pub(crate) fn magnitude_base(url: &str) -> Result<String, String> {
    // Pasted from a sentence, an address can end in a full stop; and a host name
    // with a dot at the end ("example.org.") gets a 404 from Cloudflare and others.
    let u = url.trim().trim_end_matches(['.', ',', ';']).trim_end_matches('/');
    let u = u.strip_suffix("/inference/v1").unwrap_or(u).trim_end_matches('/');
    let (scheme, rest) = u.split_once("://").filter(|(s, _)| matches!(*s, "https" | "http")).ok_or("magnitude-bad-url")?;
    if rest.is_empty() || rest.contains(|c: char| c.is_whitespace() || matches!(c, '?' | '#' | '@')) {
        return Err("magnitude-bad-url".into());
    }
    let (host, after) = rest.find([':', '/']).map_or((rest, ""), |i| rest.split_at(i));
    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return Err("magnitude-bad-url".into());
    }
    Ok(format!("{scheme}://{host}{after}/inference/v1"))
}

/// Makes sure Lumo Code knows `provider` when it is one Mindbench adds itself.
pub(crate) fn ensure_provider(provider: &str) -> Result<(), String> {
    let Some(&(id, url, var)) = EXTRA_PROVIDERS.iter().find(|p| p.0 == provider) else { return Ok(()) };
    add_provider(&crate::lumo_home().ok_or("no-home")?.join("providers.json"), id, url, var)
}

/// Adds `id` to a providers.json when it isn't there. Never changes or removes what
/// is in the file: a provider you set up yourself under that name stays yours, and a
/// file that isn't valid JSON is left alone.
fn add_provider(file: &std::path::Path, id: &str, url: &str, var: &str) -> Result<(), String> {
    let mut v: Value = match std::fs::read_to_string(file) {
        Ok(text) if !text.trim().is_empty() => serde_json::from_str(&text).map_err(|_| "providers-json-invalid")?,
        Ok(_) => serde_json::json!({}),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(e.to_string()),
    };
    let root = v.as_object_mut().ok_or("providers-json-invalid")?;
    let providers = root.entry("providers").or_insert_with(|| serde_json::json!({})).as_object_mut().ok_or("providers-json-invalid")?;
    if providers.contains_key(id) {
        return Ok(());
    }
    providers.insert(id.into(), serde_json::json!({ "base_url": url, "api_key_env": var }));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = file.with_extension("json.mindbench-new");
    std::fs::write(&tmp, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    // Keep the file's permissions: it may hold keys someone put there.
    if let Ok(meta) = std::fs::metadata(file) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, file).map_err(|e| e.to_string())
}

/// Sets the address of a provider whose address is yours (Magnitude) in a
/// providers.json. An entry under that name that Mindbench didn't make (another key
/// variable) is left alone, like `add_provider` does.
fn set_provider_url(file: &std::path::Path, id: &str, url: &str, var: &str) -> Result<(), String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if !text.trim().is_empty() {
        let v: Value = serde_json::from_str(&text).map_err(|_| "providers-json-invalid")?;
        if let Some(p) = v.get("providers").and_then(|p| p.get(id)) {
            if p.get("api_key_env").and_then(Value::as_str) != Some(var) {
                return Ok(());
            }
            if p.get("base_url").and_then(Value::as_str) == Some(url) {
                return Ok(());
            }
            // Ours, with another address: take it out, then add it anew below.
            let mut v = v;
            v["providers"].as_object_mut().ok_or("providers-json-invalid")?.remove(id);
            let tmp = file.with_extension("json.mindbench-new");
            std::fs::write(&tmp, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
            if let Ok(meta) = std::fs::metadata(file) {
                let _ = std::fs::set_permissions(&tmp, meta.permissions());
            }
            std::fs::rename(&tmp, file).map_err(|e| e.to_string())?;
        }
    }
    add_provider(file, id, url, var)
}

/// Sets Magnitude's address for Lumo Code (in $LUMO_HOME/providers.json).
#[tauri::command]
pub async fn ai_set_url(provider: String, url: String) -> Result<(), String> {
    if provider != "magnitude" {
        return Err("no-url-for-provider".into());
    }
    let base = magnitude_base(&url)?;
    tauri::async_runtime::spawn_blocking(move || {
        set_provider_url(&crate::lumo_home().ok_or("no-home")?.join("providers.json"), "magnitude", &base, "MAGNITUDE_API_KEY")
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The keyring entry of a provider's key for a person (people.rs). The first
/// person of a sync folder (and everyone without one) keeps the plain name, so keys
/// saved before stay theirs; the others get their space's name added. On one
/// computer login, someone else's keys are then never used by mistake.
pub(crate) fn key_account(provider: &str, person: &str) -> String {
    if person.is_empty() {
        provider.to_string()
    } else {
        format!("{provider}@{person}")
    }
}

fn my_key_account(provider: &str) -> String {
    key_account(provider, &crate::people::current_person())
}

/// Stores a key in the system keyring, without checking it.
pub(crate) fn store_key(provider: &str, key: &str) -> Result<(), String> {
    key_var(provider).ok_or("no-key-for-provider")?;
    crate::secrets::set(&my_key_account(provider), key)
}

pub(crate) fn stored_key(provider: &str) -> Option<String> {
    key_var(provider)?;
    crate::secrets::get(&my_key_account(provider))
}

fn forget_key(provider: &str) -> Result<(), String> {
    crate::secrets::delete(&my_key_account(provider))
}

/// The provider given with `--provider` in these `lumo` options, if any.
pub fn provider_in(args: &[String]) -> Option<&str> {
    let i = args.iter().position(|a| a == "--provider")?;
    args.get(i + 1).map(String::as_str)
}

/// `provider`, or for "" the one Lumo Code uses by itself (its config.json).
fn effective(provider: &str) -> String {
    if provider.is_empty() {
        crate::usage::lumo_config().provider.unwrap_or_default()
    } else {
        provider.to_string()
    }
}

/// The key variable and its stored key for the provider in `args` (or Lumo Code's
/// own provider when `args` names none), if there is one.
pub fn key_env(args: &[String]) -> Option<(&'static str, String)> {
    let provider = effective(provider_in(args).unwrap_or(""));
    Some((key_var(&provider)?, stored_key(&provider)?))
}

/// Current Claude models, offered when Anthropic's own list can't be fetched.
const KNOWN_CLAUDE: &[&str] = &[
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
    "claude-fable-5-2",
    "claude-opus-5",
    "claude-sonnet-5",
    "claude-opus-4-8",
    "claude-sonnet-4-6",
    "claude-haiku-4-5",
];

/// A model list, and `note` when it isn't the provider's own: "known-claude".
#[derive(Serialize)]
pub struct Models {
    models: Vec<String>,
    note: Option<&'static str>,
}

/// reqwest comes without a TLS crypto provider here (as for the updater): use ring.
fn tls() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// An https client. On the computer it trusts the system's certificates; on the
/// phone (Android) it uses Mozilla's list built into the app, since reaching the
/// system's there needs Android's own Java side.
///
/// One client for the whole app: it keeps connections open, so the next request to
/// the same AI (each tool step of a turn) skips the TCP and TLS handshakes, and the
/// certificates are read once instead of per request.
pub(crate) fn http_client() -> Result<reqwest::Client, String> {
    static CLIENT: std::sync::LazyLock<Result<reqwest::Client, String>> = std::sync::LazyLock::new(|| http_builder().build().map_err(|e| e.to_string()));
    CLIENT.clone()
}

/// The same, to set up further first (web.rs).
pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    tls();
    let b = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let b = b.tls_certs_only(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|c| reqwest::Certificate::from_der(c).ok()));
    b
}

/// Anthropic's model list (`GET /v1/models`) with this key.
async fn anthropic_models(key: &str) -> Result<Vec<String>, String> {
    let res = http_client()?
        .get("https://api.anthropic.com/v1/models?limit=1000")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = res.status();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
        return Err(format!("HTTP {}: {msg}", status.as_u16()));
    }
    let mut ids: Vec<String> = body["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    ids.sort();
    Ok(ids)
}

/// Whether the stored OpenRouter key's account is on the free tier (never bought
/// credits): its free models then allow 50 requests a day instead of 1,000.
/// OpenRouter's own `GET /api/v1/key`; costs no request of the daily limit.
/// None when there is no key or the answer doesn't say.
#[tauri::command]
pub async fn openrouter_free_tier() -> Result<Option<bool>, String> {
    let Some(key) = tauri::async_runtime::spawn_blocking(|| stored_key("openrouter")).await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let res = http_client()?
        .get("https://openrouter.ai/api/v1/key")
        .bearer_auth(key)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = res.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let body: Value = res.json().await.unwrap_or(Value::Null);
    Ok(body.pointer("/data/is_free_tier").and_then(Value::as_bool))
}

/// The models for `provider`, with `key` (or the stored key), and Mindbench's own
/// way round for Anthropic (see the top of this file).
async fn fetch_models(provider: String, key: Option<String>, lumo: Option<String>) -> Result<Models, String> {
    let (p, k) = (provider.clone(), key.clone());
    let out = tauri::async_runtime::spawn_blocking(move || list_models(&p, k, lumo.as_deref()))
        .await
        .map_err(|e| e.to_string())?;
    match out {
        Ok(models) => Ok(Models { models, note: None }),
        Err(e) if e.contains("anthropic-version") => {
            let key = match key {
                Some(k) => Some(k),
                None => tauri::async_runtime::spawn_blocking(|| stored_key("anthropic")).await.ok().flatten(),
            };
            match key {
                Some(k) => Ok(Models { models: anthropic_models(&k).await?, note: None }),
                None => Ok(Models { models: KNOWN_CLAUDE.iter().map(|m| m.to_string()).collect(), note: Some("known-claude") }),
            }
        }
        // No Lumo Code on this computer: ask the provider itself (chat.rs).
        Err(e) if e == "lumo-not-found" && crate::chat::direct(&provider) => {
            Ok(Models { models: crate::chat::direct_models(&provider, key).await?, note: None })
        }
        Err(e) => Err(e),
    }
}

/// The address of a provider in Lumo Code's providers.json (Magnitude's, set with
/// `ai_set_url`).
pub(crate) fn provider_base(id: &str) -> Option<String> {
    let text = std::fs::read_to_string(crate::lumo_home()?.join("providers.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("providers")?.get(id)?.get("base_url")?.as_str().map(str::to_string)
}

/// `lumo models --json` for `provider` ("" = Lumo Code's own setting), with
/// `key` (or the stored key) as the provider's key.
fn list_models(provider: &str, key: Option<String>, lumo: Option<&str>) -> Result<Vec<String>, String> {
    let mut cmd = crate::lumo_command(lumo)?;
    cmd.args(["models", "--json"]).stdin(Stdio::null());
    if !provider.is_empty() {
        cmd.args(["--provider", provider]);
    }
    let real = effective(provider);
    ensure_provider(&real)?;
    if let (Some(var), Some(key)) = (key_var(&real), key.or_else(|| stored_key(&real))) {
        cmd.env(var, key);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        return Err(err.strip_prefix("Error: ").unwrap_or(err).to_string());
    }
    parse_models(&String::from_utf8_lossy(&out.stdout))
}

/// The model ids from `lumo models --json`: `[{"id": "..."}, ...]`.
fn parse_models(json: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(json.trim()).map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = v
        .as_array()
        .map(|a| a.iter().filter_map(|m| m.get("id")?.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The models `provider` offers ("" = Lumo Code's own provider).
#[tauri::command]
pub async fn ai_models(provider: String, lumo: Option<String>) -> Result<Models, String> {
    fetch_models(provider, None, lumo).await
}

/// Whether a key for `provider` is saved in the keyring.
#[tauri::command]
pub async fn ai_has_key(provider: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || stored_key(&provider).is_some())
        .await
        .unwrap_or(false)
}

/// Checks `key` with the provider and saves it in the keyring; returns the models
/// it gives access to. An empty key removes the saved one.
#[tauri::command]
pub async fn ai_set_key(provider: String, key: String, lumo: Option<String>) -> Result<Models, String> {
    if key_var(&provider).is_none() {
        return Err("no-key-for-provider".into());
    }
    let key = key.trim().to_string();
    if key.is_empty() {
        tauri::async_runtime::spawn_blocking(move || forget_key(&provider))
            .await
            .map_err(|e| e.to_string())??;
        return Ok(Models { models: vec![], note: None });
    }
    let models = fetch_models(provider.clone(), Some(key.clone()), lumo).await?;
    let p = provider.clone();
    tauri::async_runtime::spawn_blocking(move || store_key(&p, &key))
        .await
        .map_err(|e| e.to_string())??;
    Ok(models)
}

/// `lumo login`: Lumo Code opens the browser to sign in to Proton and returns when done.
#[tauri::command]
pub async fn lumo_login(app: tauri::AppHandle, lumo: Option<String>) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Read};
    use tauri_plugin_opener::OpenerExt;
    tauri::async_runtime::spawn_blocking(move || {
        // Lumo Code prints the sign-in link and Mindbench opens it, the way it opens
        // other links. Lumo Code opening the browser itself hung in the AppImage.
        let mut child = crate::lumo_command(lumo.as_deref())?
            .args(["login", "--no-browser"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut stderr = child.stderr.take().expect("piped");
        let errs = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        let mut opened = false;
        for line in BufReader::new(child.stdout.take().expect("piped")).lines().map_while(Result::ok) {
            if let Some(url) = sign_in_link(&line).filter(|_| !opened) {
                opened = true;
                app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())?;
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let err = errs.join().unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(err.trim().trim_start_matches("Error: ").to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The first https link in a line of `lumo login --no-browser`.
fn sign_in_link(line: &str) -> Option<&str> {
    let start = line.find("https://")?;
    let url = line[start..].split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')).next()?;
    let url = url.trim_end_matches(['.', ',', ')', ']']);
    (url.len() > "https://".len()).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_providers_without_touching_the_rest() {
        let dir = std::env::temp_dir().join(format!("mindbench-providers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("providers.json");
        // No file yet: made.
        add_provider(&file, "groq", "https://g/v1", "GROQ_API_KEY").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["providers"]["groq"]["api_key_env"], "GROQ_API_KEY");
        // Someone's own entries and settings stay as they are, also one named like ours.
        std::fs::write(&file, r#"{"providers":{"groq":{"base_url":"https://mine/v1","api_key":"x"},"work":{"base_url":"https://w/v1"}},"other":1}"#).unwrap();
        add_provider(&file, "groq", "https://g/v1", "GROQ_API_KEY").unwrap();
        add_provider(&file, "gemini", "https://ge/v1", "GEMINI_API_KEY").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["providers"]["groq"]["base_url"], "https://mine/v1");
        assert_eq!(v["providers"]["work"]["base_url"], "https://w/v1");
        assert_eq!(v["providers"]["gemini"]["base_url"], "https://ge/v1");
        assert_eq!(v["other"], 1);
        // A broken file is left alone.
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(add_provider(&file, "gemini", "https://ge/v1", "GEMINI_API_KEY").unwrap_err(), "providers-json-invalid");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Anthropic without a key answers 401: the request and TLS work.
    /// `cargo test anthropic_reachable -- --ignored` (needs the network).
    #[test]
    #[ignore]
    fn anthropic_reachable() {
        let err = tauri::async_runtime::block_on(anthropic_models("not-a-key")).unwrap_err();
        assert!(err.starts_with("HTTP 401"), "{err}");
    }

    #[test]
    fn reads_model_lists_and_providers() {
        assert_eq!(parse_models(r#"[{"id":"b"},{"id":"a","name":"A"},{"id":"a"}]"#).unwrap(), vec!["a", "b"]);
        assert_eq!(parse_models("[]\n").unwrap(), Vec::<String>::new());
        let args: Vec<String> = ["--provider", "openai", "--model", "gpt-5"].map(String::from).into();
        assert_eq!(provider_in(&args), Some("openai"));
        assert_eq!(key_var("openai"), Some("OPENAI_API_KEY"));
        assert_eq!(key_var("ollama"), None);
        assert_eq!(key_var("groq"), Some("GROQ_API_KEY"));
        assert_eq!(key_var("gemini"), Some("GEMINI_API_KEY"));
        for p in KEY_PROVIDERS {
            assert!(key_var(p).is_some(), "{p}");
        }
    }

    #[test]
    fn keys_are_kept_per_person() {
        assert_eq!(key_account("groq", ""), "groq", "the first person keeps the keys saved before");
        assert_eq!(key_account("groq", "a1b2c3d4e5f60718"), "groq@a1b2c3d4e5f60718");
        let root = std::path::Path::new("/sync");
        assert_eq!(crate::people::person_of(root, root), "");
        assert_eq!(crate::people::person_of(root, &root.join("mindbench-people").join("a1b2c3d4e5f60718")), "a1b2c3d4e5f60718");
    }

    /// Two people on one computer login, with the real keyring but a throwaway
    /// service name: run with `MINDBENCH_TEST_KEYRING=mindbench-test cargo test -- --ignored keys_per_person`.
    #[test]
    #[ignore]
    fn keys_per_person_in_the_keyring() {
        assert!(std::env::var("MINDBENCH_TEST_KEYRING").is_ok_and(|s| s != crate::secrets::SERVICE), "needs a throwaway keyring service");
        let root = std::env::temp_dir().join(format!("mindbench-keys-{}", std::process::id()));
        let anna = root.clone();
        let bram = root.join("mindbench-people").join("0123456789abcdef");
        crate::people::remember_space(&root, &anna).unwrap();
        store_key("groq", "gsk_test_anna_not_real").unwrap();
        crate::people::remember_space(&root, &bram).unwrap();
        assert_eq!(stored_key("groq"), None, "Bram doesn't get Anna's key");
        store_key("groq", "gsk_test_bram_not_real").unwrap();
        assert_eq!(stored_key("groq").as_deref(), Some("gsk_test_bram_not_real"));
        crate::people::remember_space(&root, &anna).unwrap();
        assert_eq!(stored_key("groq").as_deref(), Some("gsk_test_anna_not_real"));
        forget_key("groq").unwrap();
        crate::people::remember_space(&root, &bram).unwrap();
        forget_key("groq").unwrap();
        crate::people::remember_space(&root, &anna).unwrap();
        assert_eq!(crate::secrets::get("person"), None);
    }

    #[test]
    fn finds_the_sign_in_link() {
        assert_eq!(sign_in_link("Open https://account.proton.me/lumo?x=1 to sign in."), Some("https://account.proton.me/lumo?x=1"));
        assert_eq!(sign_in_link("  <https://a.example/b>"), Some("https://a.example/b"));
        assert_eq!(sign_in_link("Waiting for you to sign in…"), None);
        assert_eq!(sign_in_link("http://insecure.example"), None);
    }

    #[test]
    fn magnitude_addresses() {
        for (given, base) in [
            ("http://192.168.1.10:10100", "http://192.168.1.10:10100/inference/v1"),
            (" https://ai.example.org/ ", "https://ai.example.org/inference/v1"),
            ("https://ai.example.org/inference/v1/", "https://ai.example.org/inference/v1"),
            ("https://ai.example.org.", "https://ai.example.org/inference/v1"),
            ("https://ai.example.org./", "https://ai.example.org/inference/v1"),
            ("http://nas.:10100/", "http://nas:10100/inference/v1"),
        ] {
            assert_eq!(magnitude_base(given).unwrap(), base);
        }
        for bad in ["", "192.168.1.10:10100", "ftp://x", "http://", "http://a b", "https://user@host"] {
            assert_eq!(magnitude_base(bad).unwrap_err(), "magnitude-bad-url", "{bad}");
        }
        let dir = std::env::temp_dir().join(format!("mb-mag-{}", std::process::id()));
        let file = dir.join("providers.json");
        let _ = std::fs::remove_dir_all(&dir);
        set_provider_url(&file, "magnitude", "http://a/inference/v1", "MAGNITUDE_API_KEY").unwrap();
        set_provider_url(&file, "magnitude", "https://b/inference/v1", "MAGNITUDE_API_KEY").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["providers"]["magnitude"]["base_url"], "https://b/inference/v1");
        // One set up by hand (its own key, headers) stays as it is.
        std::fs::write(&file, r#"{"providers":{"magnitude":{"base_url":"https://mine/inference/v1","api_key":"x"}}}"#).unwrap();
        set_provider_url(&file, "magnitude", "http://c/inference/v1", "MAGNITUDE_API_KEY").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["providers"]["magnitude"]["base_url"], "https://mine/inference/v1");
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod keyring_check {
    /// Writes, reads and removes a test item in the real keyring: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn keyring_round_trip() {
        crate::secrets::set("test-check", "not-a-real-key").unwrap();
        let got = crate::secrets::get("test-check");
        crate::secrets::delete("test-check").unwrap();
        assert_eq!(got.as_deref(), Some("not-a-real-key"));
        assert_eq!(crate::secrets::get("test-check"), None);
    }
}
