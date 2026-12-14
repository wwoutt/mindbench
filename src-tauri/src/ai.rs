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

pub(crate) const SERVICE: &str = "io.github.wwoutt.mindbench";

/// The environment variable Lumo Code reads this provider's key from.
pub fn key_var(provider: &str) -> Option<&'static str> {
    match provider {
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "openai" => Some("OPENAI_API_KEY"),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        _ => None,
    }
}

/// The providers whose key Mindbench can keep.
pub(crate) const KEY_PROVIDERS: [&str; 3] = ["anthropic", "openai", "openrouter"];

/// Stores a key in the system keyring, without checking it.
pub(crate) fn store_key(provider: &str, key: &str) -> Result<(), String> {
    key_var(provider).ok_or("no-key-for-provider")?;
    let (p, k) = (provider.to_string(), key.to_string());
    off_thread(move || keyring::Entry::new(SERVICE, &p).and_then(|e| e.set_password(&k))).map_err(|e| e.to_string())
}

/// Runs `f` on a thread of its own: the keyring's D-Bus client brings its own
/// runtime, which mustn't start inside Tauri's.
pub(crate) fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(f).join().expect("keyring thread")
}

pub(crate) fn stored_key(provider: &str) -> Option<String> {
    key_var(provider)?;
    let p = provider.to_string();
    off_thread(move || keyring::Entry::new(SERVICE, &p).ok()?.get_password().ok())
        .filter(|k| !k.is_empty())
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

/// Anthropic's model list (`GET /v1/models`) with this key.
async fn anthropic_models(key: &str) -> Result<Vec<String>, String> {
    // reqwest comes without a TLS crypto provider here (as for the updater): use ring.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let res = reqwest::Client::new()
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
        Err(e) => Err(e),
    }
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
        let p = provider;
        tauri::async_runtime::spawn_blocking(move || {
            off_thread(move || match keyring::Entry::new(SERVICE, &p).map(|e| e.delete_credential()) {
                Ok(Ok(())) | Ok(Err(keyring::Error::NoEntry)) => Ok(()),
                Ok(Err(e)) | Err(e) => Err(e.to_string()),
            })
        })
        .await
        .map_err(|e| e.to_string())??;
        return Ok(Models { models: vec![], note: None });
    }
    let models = fetch_models(provider.clone(), Some(key.clone()), lumo).await?;
    let p = provider.clone();
    tauri::async_runtime::spawn_blocking(move || {
        off_thread(move || keyring::Entry::new(SERVICE, &p).and_then(|e| e.set_password(&key)))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("keyring: {e}"))?;
    Ok(models)
}

/// `lumo login`: Lumo Code opens the browser to sign in to Proton and returns when done.
#[tauri::command]
pub async fn lumo_login(lumo: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let out = crate::lumo_command(lumo.as_deref())?
            .arg("login")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(err.trim().trim_start_matches("Error: ").to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }
}

#[cfg(test)]
mod keyring_check {
    /// Writes, reads and removes a test item in the real keyring: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn keyring_round_trip() {
        let got = super::off_thread(|| {
            let e = keyring::Entry::new("io.github.wwoutt.mindbench.test", "check").unwrap();
            e.set_password("not-a-real-key").unwrap();
            let v = e.get_password().unwrap();
            e.delete_credential().unwrap();
            v
        });
        assert_eq!(got, "not-a-real-key");
    }
}
