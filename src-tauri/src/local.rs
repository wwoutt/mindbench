// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Local models: finds Ollama and LM Studio on this computer (at the addresses Lumo
// Code's `ollama` and `lmstudio` providers use), lists their models, and downloads
// a model through Ollama. Only 127.0.0.1 is contacted; nothing leaves the computer
// except Ollama's own download of the model you ask for.

use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const OLLAMA: &str = "http://127.0.0.1:11434";
const LMSTUDIO: &str = "http://127.0.0.1:1234";

#[derive(Serialize)]
pub struct LocalModel {
    name: String,
    /// Bytes on disk, when the server says.
    size: Option<u64>,
    /// e.g. "8.2B · Q4_K_M".
    detail: Option<String>,
}

#[derive(Serialize)]
pub struct LocalServer {
    /// The Lumo Code provider name: `ollama` or `lmstudio`.
    provider: String,
    running: bool,
    models: Vec<LocalModel>,
}

#[derive(Deserialize)]
struct OllamaTags {
    #[serde(default)]
    models: Vec<OllamaModel>,
}

#[derive(Deserialize)]
struct OllamaModel {
    name: String,
    size: Option<u64>,
    details: Option<OllamaDetails>,
}

#[derive(Deserialize)]
struct OllamaDetails {
    parameter_size: Option<String>,
    quantization_level: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiModels {
    #[serde(default)]
    data: Vec<OpenAiModel>,
}

#[derive(Deserialize)]
struct OpenAiModel {
    id: String,
}

fn client(timeout: Option<Duration>) -> Result<reqwest::Client, String> {
    let mut b = reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_millis(800));
    if let Some(t) = timeout {
        b = b.timeout(t);
    }
    b.build().map_err(|e| e.to_string())
}

async fn ollama(c: &reqwest::Client) -> LocalServer {
    let tags = match c.get(format!("{OLLAMA}/api/tags")).send().await {
        Ok(r) => r.json::<OllamaTags>().await.ok(),
        Err(_) => None,
    };
    LocalServer {
        provider: "ollama".into(),
        running: tags.is_some(),
        models: tags
            .map(|t| t.models)
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let detail = m.details.map(|d| {
                    [d.parameter_size, d.quantization_level]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                });
                LocalModel { name: m.name, size: m.size, detail: detail.filter(|d| !d.is_empty()) }
            })
            .collect(),
    }
}

async fn lmstudio(c: &reqwest::Client) -> LocalServer {
    let list = match c.get(format!("{LMSTUDIO}/v1/models")).send().await {
        Ok(r) => r.json::<OpenAiModels>().await.ok(),
        Err(_) => None,
    };
    LocalServer {
        provider: "lmstudio".into(),
        running: list.is_some(),
        models: list
            .map(|l| l.data)
            .unwrap_or_default()
            .into_iter()
            // Embedding models can't chat.
            .filter(|m| !m.id.to_lowercase().contains("embed"))
            .map(|m| LocalModel { name: m.id, size: None, detail: None })
            .collect(),
    }
}

/// Which local model servers are running, and their models.
#[tauri::command]
pub async fn local_models() -> Result<Vec<LocalServer>, String> {
    let c = client(Some(Duration::from_secs(3)))?;
    Ok(vec![ollama(&c).await, lmstudio(&c).await])
}

#[derive(Clone, Serialize)]
struct PullProgress {
    model: String,
    status: String,
    completed: Option<u64>,
    total: Option<u64>,
}

#[derive(Deserialize)]
struct PullLine {
    status: Option<String>,
    error: Option<String>,
    completed: Option<u64>,
    total: Option<u64>,
}

/// Downloads `model` with Ollama (`ollama pull`), reporting progress as
/// `local://pull` events. Returns when the download is done.
#[tauri::command]
pub async fn ollama_pull(app: AppHandle, model: String) -> Result<(), String> {
    let model = model.trim().to_string();
    if model.is_empty() || model.chars().any(|c| c.is_whitespace()) {
        return Err("bad-model-name".into());
    }
    let c = client(None)?;
    let mut res = c
        .post(format!("{OLLAMA}/api/pull"))
        .json(&serde_json::json!({ "model": model, "stream": true }))
        .send()
        .await
        .map_err(|_| "ollama-not-running".to_string())?;
    if !res.status().is_success() {
        return Err(format!("Ollama: HTTP {}", res.status()));
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut done = false;
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        buf.extend_from_slice(&chunk);
        while let Some(i) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let Ok(p) = serde_json::from_slice::<PullLine>(&line) else { continue };
            if let Some(err) = p.error {
                return Err(err);
            }
            let status = p.status.unwrap_or_default();
            done |= status == "success";
            let _ = app.emit(
                "local://pull",
                PullProgress { model: model.clone(), status, completed: p.completed, total: p.total },
            );
        }
    }
    if done {
        Ok(())
    } else {
        Err("download-stopped".into())
    }
}
