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

use serde_json::Value;
use std::process::Stdio;

const SERVICE: &str = "io.github.wwoutt.mindbench";

/// The environment variable Lumo Code reads this provider's key from.
pub fn key_var(provider: &str) -> Option<&'static str> {
    match provider {
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "openai" => Some("OPENAI_API_KEY"),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        _ => None,
    }
}

/// Runs `f` on a thread of its own: the keyring's D-Bus client brings its own
/// runtime, which mustn't start inside Tauri's.
fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(f).join().expect("keyring thread")
}

fn stored_key(provider: &str) -> Option<String> {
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

/// The key variable and its stored key for the provider in `args`, if there is one.
pub fn key_env(args: &[String]) -> Option<(&'static str, String)> {
    let provider = provider_in(args)?;
    Some((key_var(provider)?, stored_key(provider)?))
}

/// `lumo models --json` for `provider` ("" = Lumo Code's own setting), with
/// `key` (or the stored key) as the provider's key.
fn list_models(provider: &str, key: Option<String>, lumo: Option<&str>) -> Result<Vec<String>, String> {
    let mut cmd = crate::lumo_command(lumo)?;
    cmd.args(["models", "--json"]).stdin(Stdio::null());
    if !provider.is_empty() {
        cmd.args(["--provider", provider]);
    }
    if let (Some(var), Some(key)) = (key_var(provider), key.or_else(|| stored_key(provider))) {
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
pub async fn ai_models(provider: String, lumo: Option<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || list_models(&provider, None, lumo.as_deref()))
        .await
        .map_err(|e| e.to_string())?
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
pub async fn ai_set_key(provider: String, key: String, lumo: Option<String>) -> Result<Vec<String>, String> {
    if key_var(&provider).is_none() {
        return Err("no-key-for-provider".into());
    }
    let key = key.trim().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        if key.is_empty() {
            let p = provider.clone();
            off_thread(move || match keyring::Entry::new(SERVICE, &p).map(|e| e.delete_credential()) {
                Ok(Ok(())) | Ok(Err(keyring::Error::NoEntry)) => Ok(()),
                Ok(Err(e)) | Err(e) => Err(e.to_string()),
            })?;
            return Ok(vec![]);
        }
        let models = list_models(&provider, Some(key.clone()), lumo.as_deref())?;
        let p = provider.clone();
        off_thread(move || keyring::Entry::new(SERVICE, &p).and_then(|e| e.set_password(&key)))
            .map_err(|e| format!("keyring: {e}"))?;
        Ok(models)
    })
    .await
    .map_err(|e| e.to_string())?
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
