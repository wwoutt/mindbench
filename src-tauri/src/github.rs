// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

//! Signing in to GitHub for its MCP server, with GitHub's device flow: Mindbench
//! shows a short code, you type it in on github.com, and the token goes straight to
//! the keyring as the server's Authorization header. Such a token doesn't expire
//! (you take it back under GitHub → Settings → Applications).

use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Mindbench's OAuth App on GitHub (with device flow on). Not a secret: the device
/// flow is made for apps that can't keep one.
const CLIENT_ID: &str = "Ov23liGhdeG8b5PMXDKz";
const SCOPE: &str = "repo";
pub const MCP_URL: &str = "https://api.githubcopilot.com/mcp/";
const NAME: &str = "github";

/// Bumped by "cancel": a sign-in that is still waiting then stops.
static ATTEMPT: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    pub device_code: String,
    pub interval: u64,
    pub expires_in: u64,
}

async fn post(url: &str, form: &[(&str, &str)]) -> Result<Value, String> {
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
    let res = crate::ai::http_client()?
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let v: Value = res.json().await.map_err(|e| format!("HTTP {status}: {e}"))?;
    if status >= 400 && v.get("error").is_none() {
        return Err(format!("HTTP {status}"));
    }
    Ok(v)
}

#[tauri::command]
pub async fn github_login_start() -> Result<DeviceCode, String> {
    if CLIENT_ID.is_empty() {
        return Err("github-no-app".into());
    }
    let v = post("https://github.com/login/device/code", &[("client_id", CLIENT_ID), ("scope", SCOPE)]).await?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if !s("error").is_empty() {
        return Err(format!("github-refused: {}", s("error")));
    }
    let n = |k: &str, d: u64| v.get(k).and_then(Value::as_u64).unwrap_or(d);
    Ok(DeviceCode { user_code: s("user_code"), verification_uri: s("verification_uri"), device_code: s("device_code"), interval: n("interval", 5), expires_in: n("expires_in", 900) })
}

/// What one answer while waiting means.
#[derive(Debug, PartialEq)]
enum Step {
    Token(String),
    Wait,
    Slower,
    Fail(String),
}

fn step(v: &Value) -> Step {
    if let Some(t) = v.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        return Step::Token(t.to_string());
    }
    match v.get("error").and_then(Value::as_str).unwrap_or("") {
        "authorization_pending" => Step::Wait,
        "slow_down" => Step::Slower,
        "expired_token" => Step::Fail("github-expired".into()),
        "access_denied" => Step::Fail("github-denied".into()),
        e => Step::Fail(format!("github-refused: {e}")),
    }
}

/// Waits until you've typed in the code on github.com, then stores the token: in
/// the GitHub server you have (by its address), or in a new one named "github"
/// that only reads repos, issues and pull requests. Returns the server's name.
#[tauri::command]
pub async fn github_login_finish(app: tauri::AppHandle, device_code: String, interval: u64, expires_in: u64) -> Result<String, String> {
    crate::mcp::ready(&app)?;
    let attempt = ATTEMPT.load(Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(expires_in);
    let mut every = interval.max(1);
    loop {
        let wait = Duration::from_secs(every);
        let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(wait)).await;
        if ATTEMPT.load(Ordering::SeqCst) != attempt {
            return Err("github-cancelled".into());
        }
        if Instant::now() > until {
            return Err("github-expired".into());
        }
        let v = post(
            "https://github.com/login/oauth/access_token",
            &[("client_id", CLIENT_ID), ("device_code", &device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")],
        )
        .await?;
        match step(&v) {
            Step::Token(t) => return save(&t),
            Step::Wait => {}
            Step::Slower => every += 5,
            Step::Fail(e) => return Err(e),
        }
    }
}

#[tauri::command]
pub fn github_login_cancel() {
    ATTEMPT.fetch_add(1, Ordering::SeqCst);
}

/// The GitHub server you have (by its address, with a stored Authorization), or
/// the name for a new one.
fn pick(servers: &[crate::mcp::ServerInfo]) -> (String, bool) {
    let host = |t: &str| url::Url::parse(t).ok().and_then(|u| u.host_str().map(String::from));
    let theirs = host(MCP_URL);
    if let Some(s) = servers.iter().find(|s| s.kind == "url" && host(&s.target) == theirs && s.secrets.iter().any(|k| k == "authorization")) {
        return (s.name.clone(), true);
    }
    let name = (1..).map(|n| if n == 1 { NAME.to_string() } else { format!("{NAME}-{n}") }).find(|n| !servers.iter().any(|s| &s.name == n)).unwrap();
    (name, false)
}

/// Stores the token (also for the dev bridge, without signing in).
pub fn save(token: &str) -> Result<String, String> {
    let (name, have) = pick(&crate::mcp::list()?);
    if have {
        crate::mcp::set_secret(&name, "authorization", token)?;
        return Ok(name);
    }
    let headers = [
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("X-MCP-Toolsets".to_string(), "repos,issues,pull_requests".to_string()),
        ("X-MCP-Readonly".to_string(), "true".to_string()),
    ];
    crate::mcp::add(&name, MCP_URL, "", &headers, &[])?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn waiting_for_the_code() {
        assert_eq!(step(&json!({ "access_token": "gho_x", "token_type": "bearer" })), Step::Token("gho_x".into()));
        assert_eq!(step(&json!({ "error": "authorization_pending" })), Step::Wait);
        assert_eq!(step(&json!({ "error": "slow_down", "interval": 10 })), Step::Slower);
        assert_eq!(step(&json!({ "error": "access_denied" })), Step::Fail("github-denied".into()));
        assert_eq!(step(&json!({ "error": "expired_token" })), Step::Fail("github-expired".into()));
    }

    #[test]
    fn the_token_goes_to_the_github_server() {
        let server = |name: &str, target: &str, secrets: &[&str]| crate::mcp::ServerInfo {
            name: name.into(),
            kind: "url",
            target: target.into(),
            disabled: false,
            missing: vec![],
            secrets: secrets.iter().map(|s| s.to_string()).collect(),
        };
        // The one you added yourself, under any name.
        assert_eq!(pick(&[server("ha", "http://ha:8123/api/mcp", &["authorization"]), server("Github", MCP_URL, &["authorization"])]), ("Github".into(), true));
        // None (or one without a stored token): a new one, with a free name.
        assert_eq!(pick(&[server("github", "https://api.githubcopilot.com/mcp/x/repos", &[])]), ("github-2".into(), false));
        assert_eq!(pick(&[]), ("github".into(), false));
    }
}
