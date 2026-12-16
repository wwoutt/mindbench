// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Chatting with an AI directly, without Lumo Code: for the phone app (phase 4,
// step 6b), where Lumo Code doesn't run, and for chats on a computer without Lumo
// Code (src/lib/direct.ts). Groq, Gemini and OpenRouter all speak the
// OpenAI chat API. The key stays on the Rust side (secrets.rs); the web view only
// gets the reply, piece by piece as the "chat-delta" event, and the token counts.

use crate::ai::{http_client, store_key, stored_key};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

/// The AIs the phone can chat with, and where their OpenAI-compatible API is.
/// Magnitude is at an address of your own (`url`, see ai.rs `magnitude_base`).
fn base_url(provider: &str, url: Option<&str>) -> Result<String, String> {
    match provider {
        "groq" => Ok("https://api.groq.com/openai/v1".into()),
        "gemini" => Ok("https://generativelanguage.googleapis.com/v1beta/openai".into()),
        "openrouter" => Ok("https://openrouter.ai/api/v1".into()),
        "openai" => Ok("https://api.openai.com/v1".into()),
        "magnitude" => crate::ai::magnitude_base(url.ok_or("magnitude-bad-url")?),
        "ollama" => Ok("http://127.0.0.1:11434/v1".into()),
        "lmstudio" => Ok("http://127.0.0.1:1234/v1".into()),
        _ => Err("unknown provider".into()),
    }
}

/// Whether Mindbench can talk to this provider itself, without Lumo Code.
pub(crate) fn direct(provider: &str) -> bool {
    base_url(provider, Some("http://x")).is_ok()
}

/// Local models need no key.
fn local(provider: &str) -> bool {
    matches!(provider, "ollama" | "lmstudio")
}

/// The stored key for `provider` ("" for a local model).
async fn key_for(provider: &str) -> Result<String, String> {
    if local(provider) {
        return Ok(String::new());
    }
    let p = provider.to_string();
    tauri::async_runtime::spawn_blocking(move || stored_key(&p)).await.map_err(|e| e.to_string())?.ok_or_else(|| "no API key stored".into())
}

/// A request with the key, when there is one.
fn auth(req: reqwest::RequestBuilder, key: &str) -> reqwest::RequestBuilder {
    if key.is_empty() {
        req
    } else {
        req.bearer_auth(key)
    }
}

/// OpenRouter shows its models without a key, so a new key is checked on its own page.
async fn check_key(provider: &str, key: &str) -> Result<(), String> {
    if provider != "openrouter" {
        return Ok(());
    }
    let res = http_client()?
        .get("https://openrouter.ai/api/v1/key")
        .bearer_auth(key)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(http_error(status, &res.text().await.unwrap_or_default()));
    }
    Ok(())
}

/// The models of `provider` without Lumo Code, with `key` or the stored one. For
/// Magnitude, its address as it is in Lumo Code's providers.json (ai.rs ai_set_url).
pub(crate) async fn direct_models(provider: &str, key: Option<String>) -> Result<Vec<String>, String> {
    let key = match key {
        Some(k) => {
            check_key(provider, &k).await?;
            k
        }
        None => key_for(provider).await?,
    };
    let url = (provider == "magnitude").then(|| crate::ai::provider_base("magnitude")).flatten();
    models_with(provider, url.as_deref(), &key).await
}

/// "HTTP 429: …" with the provider's own message. For a limit error the whole body
/// too (cut short): limits.ts reads the limit from it (Gemini's quota details).
fn http_error(status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let err = if v.is_array() { &v[0]["error"] } else { &v["error"] };
    let msg = err["message"].as_str().or(v["message"].as_str()).unwrap_or("").trim();
    let raw: String = body.chars().take(2000).collect();
    match (msg.is_empty(), status == 429) {
        (true, _) => format!("HTTP {status}: {raw}"),
        (false, true) => format!("HTTP {status}: {msg} {raw}"),
        (false, false) => format!("HTTP {status}: {msg}"),
    }
}

async fn models_with(provider: &str, url: Option<&str>, key: &str) -> Result<Vec<String>, String> {
    let res = auth(http_client()?.get(format!("{}/models", base_url(provider, url)?)), key)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = res.status().as_u16();
    let body = res.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(http_error(status, &body));
    }
    let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str()).map(|id| id.trim_start_matches("models/").to_string()).collect())
        .unwrap_or_default();
    ids.sort();
    Ok(ids)
}

/// The models of `provider` with the stored key.
#[tauri::command]
pub async fn chat_models(provider: String, url: Option<String>) -> Result<Vec<String>, String> {
    let p = provider.clone();
    let key = tauri::async_runtime::spawn_blocking(move || stored_key(&p)).await.map_err(|e| e.to_string())?.ok_or("no API key stored")?;
    models_with(&provider, url.as_deref(), &key).await
}

/// Checks `key` with the provider (its model list) and stores it; returns the models.
/// OpenRouter shows its models without a key, so there the key's own page checks it.
#[tauri::command]
pub async fn chat_set_key(provider: String, key: String, url: Option<String>) -> Result<Vec<String>, String> {
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("no API key stored".into());
    }
    check_key(&provider, &key).await?;
    let models = models_with(&provider, url.as_deref(), &key).await?;
    let p = provider.clone();
    tauri::async_runtime::spawn_blocking(move || store_key(&p, &key)).await.map_err(|e| e.to_string())??;
    Ok(models)
}

/// One message of the conversation, as the OpenAI chat API has it. Besides user and
/// assistant text: an assistant turn that asks for tools (`tool_calls`, maybe without
/// text) and a tool's result (`role: "tool"` with the `tool_call_id` it answers).
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct ChatMessage {
    role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

/// A tool the AI asked for: its name and arguments (a JSON text, as the AI wrote it;
/// the engine checks it, as it may be broken).
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
pub struct ToolCall {
    id: String,
    name: String,
    arguments: String,
    /// The position the provider streams it under.
    #[serde(skip)]
    index: Option<u64>,
}

/// The API's own form of a tool call in the history.
impl ToolCall {
    fn api(&self) -> Value {
        json!({ "id": self.id, "type": "function", "function": { "name": self.name, "arguments": self.arguments } })
    }
}

#[derive(Serialize, Default, Debug)]
pub struct ChatDone {
    /// The model that answered, as the provider names it.
    model: String,
    input: u64,
    output: u64,
    /// Stopped by `chat_cancel`.
    cancelled: bool,
    /// The tools the AI asks for (empty: the answer is done).
    tool_calls: Vec<ToolCall>,
    /// Why the AI stopped, as the provider says it ("stop", "tool_calls", "length").
    finish: String,
}

#[derive(Serialize, Clone)]
struct Delta<'a> {
    id: &'a str,
    text: &'a str,
}

static CANCELLED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn take_cancel(id: &str) -> bool {
    CANCELLED.lock().unwrap().as_mut().is_some_and(|s| s.remove(id))
}

/// Stops the reply `id` that is coming in.
#[tauri::command]
pub fn chat_cancel(id: String) {
    CANCELLED.lock().unwrap().get_or_insert_with(HashSet::new).insert(id);
}

/// Reads one server-sent-events line of a streamed reply: the text it adds, and
/// the model and token counts when it carries them.
fn read_event(line: &str, done: &mut ChatDone) -> Option<String> {
    let data = line.strip_prefix("data:")?.trim();
    if data == "[DONE]" {
        return None;
    }
    let v: Value = serde_json::from_str(data).ok()?;
    if let Some(m) = v["model"].as_str() {
        done.model = m.trim_start_matches("models/").to_string();
    }
    if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
        done.input = u["prompt_tokens"].as_u64().unwrap_or(done.input);
        done.output = u["completion_tokens"].as_u64().unwrap_or(done.output);
    }
    let choice = &v["choices"][0];
    if let Some(f) = choice["finish_reason"].as_str() {
        done.finish = f.to_string();
    }
    for part in choice["delta"]["tool_calls"].as_array().into_iter().flatten() {
        add_tool_part(&mut done.tool_calls, part);
    }
    choice["delta"]["content"].as_str().filter(|t| !t.is_empty()).map(str::to_string)
}

/// Adds a streamed piece of a tool call. Most providers send the id and name first and
/// then the arguments in pieces, all under one `index`; Gemini sends each call whole,
/// sometimes without an index or id.
fn add_tool_part(calls: &mut Vec<ToolCall>, part: &Value) {
    let index = part["index"].as_u64();
    let id = part["id"].as_str().unwrap_or("");
    let same = |c: &ToolCall| match index {
        Some(i) => c.index == Some(i) && (id.is_empty() || c.id.is_empty() || c.id == id),
        None => id.is_empty() || c.id == id,
    };
    // Without index and id, a piece with a name starts a new call.
    let starts = index.is_none() && id.is_empty() && part["function"]["name"].as_str().is_some_and(|n| !n.is_empty());
    let call = match calls.iter().rposition(same).filter(|_| !starts) {
        Some(at) => &mut calls[at],
        None => {
            calls.push(ToolCall { index, ..ToolCall::default() });
            calls.last_mut().unwrap()
        }
    };
    if !id.is_empty() {
        call.id = id.to_string();
    }
    if let Some(name) = part["function"]["name"].as_str().filter(|n| !n.is_empty()) {
        call.name = name.to_string();
    }
    match &part["function"]["arguments"] {
        // A whole object after a whole object (Gemini: `{}`, then the real arguments)
        // takes its place instead of making `{}{...}`; an empty one adds nothing.
        Value::String(s) if is_object(&call.arguments) && is_object(s) => {
            if s.trim() != "{}" {
                call.arguments = s.clone();
            }
        }
        Value::String(s) => call.arguments.push_str(s),
        Value::Null => {}
        // Some servers send the arguments as an object.
        other => call.arguments.push_str(&other.to_string()),
    }
}

/// Whether `text` is a whole JSON object.
fn is_object(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|v| v.is_object())
}

/// Gives calls without an id one (the reply to a tool needs it).
fn finish_tool_calls(calls: &mut [ToolCall]) {
    for (n, c) in calls.iter_mut().enumerate() {
        if c.id.is_empty() {
            c.id = format!("call_{n}");
        }
        if c.arguments.trim().is_empty() {
            c.arguments = "{}".into();
        }
    }
}

/// The request body: the conversation, and the tools when there are any.
fn request_body(model: &str, messages: &[ChatMessage], tools: Option<&Value>) -> Value {
    let messages: Vec<Value> = messages
        .iter()
        .map(|m| {
            let mut v = json!({ "role": m.role });
            if let Some(c) = &m.content {
                v["content"] = json!(c);
            } else if m.tool_calls.is_none() {
                v["content"] = json!("");
            }
            if let Some(calls) = m.tool_calls.as_ref().filter(|c| !c.is_empty()) {
                v["tool_calls"] = Value::Array(calls.iter().map(ToolCall::api).collect());
            }
            if let Some(id) = &m.tool_call_id {
                v["tool_call_id"] = json!(id);
            }
            v
        })
        .collect();
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(tools) = tools.filter(|t| t.as_array().is_some_and(|a| !a.is_empty())) {
        body["tools"] = tools.clone();
    }
    body
}

/// A refusal because the model can't use tools, as "model-no-tools: …" (so the app
/// says so and moves on to an AI that can). Other errors stay as they are.
fn tools_error(error: String, with_tools: bool) -> String {
    let lower = error.to_lowercase();
    let no_tools = with_tools
        && (lower.contains("does not support tool")
            || lower.contains("doesn't support tool")
            || lower.contains("support tool use")
            || lower.contains("tools are not supported")
            || lower.contains("tool use is not supported")
            || lower.contains("function calling is not enabled")
            || lower.contains("does not support function"));
    if no_tools {
        format!("model-no-tools: {error}")
    } else {
        error
    }
}

/// Sends the conversation to `provider`/`model` and streams the reply as
/// "chat-delta" events {id, text}. Errors come back as "HTTP 429: …" and the like,
/// so the app can count limits and move on to the next AI.
#[tauri::command]
pub async fn chat_send(
    app: AppHandle,
    id: String,
    provider: String,
    model: String,
    messages: Vec<ChatMessage>,
    url: Option<String>,
    tools: Option<Value>,
) -> Result<ChatDone, String> {
    take_cancel(&id);
    let key = key_for(&provider).await?;
    let base = base_url(&provider, url.as_deref())?;
    let on_text = |text: &str| {
        let _ = app.emit("chat-delta", Delta { id: &id, text });
    };
    send(&base, &key, &model, &messages, tools.as_ref(), &|| take_cancel(&id), &on_text).await
}

/// Sends the conversation to the chat API at `base` and reads the streamed reply:
/// text goes to `on_text` piece by piece, tool calls and token counts come back.
async fn send(
    base: &str,
    key: &str,
    model: &str,
    messages: &[ChatMessage],
    tools: Option<&Value>,
    cancelled: &(dyn Fn() -> bool + Sync),
    on_text: &(dyn Fn(&str) + Sync),
) -> Result<ChatDone, String> {
    let body = request_body(model, messages, tools);
    let with_tools = body.get("tools").is_some();
    let mut res = auth(http_client()?.post(format!("{base}/chat/completions")), key)
        .json(&body)
        .timeout(std::time::Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(tools_error(http_error(status, &res.text().await.unwrap_or_default()), with_tools));
    }
    let mut done = ChatDone { model: model.to_string(), ..ChatDone::default() };
    // Bytes, not text: a letter can be split over two pieces.
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("network: {e}"))? {
        if cancelled() {
            done.cancelled = true;
            break;
        }
        buf.extend_from_slice(&chunk);
        while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=nl).collect();
            if let Some(text) = read_event(String::from_utf8_lossy(&line).trim_end(), &mut done) {
                on_text(&text);
            }
        }
    }
    if let Some(text) = read_event(String::from_utf8_lossy(&buf).trim_end(), &mut done) {
        on_text(&text);
    }
    finish_tool_calls(&mut done.tool_calls);
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnitude_at_its_own_address() {
        // A one-request stand-in for Magnitude on this computer.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let seen = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = server.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = c.read(&mut buf).unwrap();
            let body = r#"{"data":[{"id":"qwen3-4b-q4"}]}"#;
            write!(c, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8_lossy(&buf[..n]).to_string()
        });
        let url = format!("http://127.0.0.1:{port}/");
        let models = tauri::async_runtime::block_on(models_with("magnitude", Some(&url), "mag_test_not_a_real_key")).unwrap();
        assert_eq!(models, vec!["qwen3-4b-q4"]);
        let req = seen.join().unwrap().to_lowercase();
        assert!(req.starts_with("get /inference/v1/models "), "{req}");
        assert!(req.contains("authorization: bearer mag_test_not_a_real_key"));
        assert_eq!(base_url("magnitude", None).unwrap_err(), "magnitude-bad-url");
    }

    #[test]
    fn reads_streamed_replies() {
        let mut d = ChatDone::default();
        assert_eq!(read_event(r#"data: {"model":"openai/gpt-oss-20b","choices":[{"delta":{"content":"Hoi"}}]}"#, &mut d).as_deref(), Some("Hoi"));
        assert_eq!(d.model, "openai/gpt-oss-20b");
        assert_eq!(read_event(r#"data: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3}}"#, &mut d), None);
        assert_eq!((d.input, d.output), (12, 3));
        assert_eq!(read_event("data: [DONE]", &mut d), None);
        assert_eq!(read_event(": keep-alive", &mut d), None);
        assert_eq!(read_event(r#"data: {"model":"models/gemini-2.5-flash","choices":[{"delta":{}}]}"#, &mut d), None);
        assert_eq!(d.model, "gemini-2.5-flash");
    }

    /// The tool calls of a whole streamed reply.
    fn calls_in(stream: &str) -> ChatDone {
        let mut d = ChatDone::default();
        for line in stream.lines() {
            read_event(line.trim(), &mut d);
        }
        finish_tool_calls(&mut d.tool_calls);
        d
    }

    fn call(id: &str, name: &str, arguments: &str) -> (String, String, String) {
        (id.into(), name.into(), arguments.into())
    }

    fn plain(d: &ChatDone) -> Vec<(String, String, String)> {
        d.tool_calls.iter().map(|c| (c.id.clone(), c.name.clone(), c.arguments.clone())).collect()
    }

    // The streams below follow each provider's documented form of a streamed tool
    // call; they are not recordings, so step 9 checks them against the real thing.

    #[test]
    fn tool_calls_in_pieces_openai_style() {
        // OpenAI, OpenRouter, Groq, LM Studio: id and name first, arguments in pieces.
        let d = calls_in(
            r#"data: {"model":"openai/gpt-oss-120b","choices":[{"index":0,"delta":{"role":"assistant","content":null,"tool_calls":[{"index":0,"id":"call_a1","type":"function","function":{"name":"read_file","arguments":""}}]},"finish_reason":null}]}
            data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}
            data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"src/main.rs\"}"}}]}}]}
            data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"call_b2","type":"function","function":{"name":"list_dir","arguments":"{\"path\":\".\"}"}}]}}]}
            data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}
            data: {"choices":[],"usage":{"prompt_tokens":40,"completion_tokens":9}}
            data: [DONE]"#,
        );
        assert_eq!(plain(&d), vec![call("call_a1", "read_file", r#"{"path":"src/main.rs"}"#), call("call_b2", "list_dir", r#"{"path":"."}"#)]);
        assert_eq!((d.finish.as_str(), d.input, d.output), ("tool_calls", 40, 9));
    }

    #[test]
    fn tool_calls_interleaved_with_text() {
        // Text before the call, and two calls whose pieces take turns.
        let mut d = ChatDone::default();
        let text: Vec<String> = [
            r#"data: {"choices":[{"delta":{"content":"Ik kijk even. "}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c0","function":{"name":"search","arguments":"{\"q\":"}},{"index":1,"id":"c1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"arguments":"\"a.ts\"}"}},{"index":0,"function":{"arguments":"\"todo\"}"}}]}}]}"#,
        ]
        .iter()
        .filter_map(|l| read_event(l, &mut d))
        .collect();
        finish_tool_calls(&mut d.tool_calls);
        assert_eq!(text, vec!["Ik kijk even. "]);
        assert_eq!(plain(&d), vec![call("c0", "search", r#"{"q":"todo"}"#), call("c1", "read_file", r#"{"path":"a.ts"}"#)]);
    }

    #[test]
    fn tool_calls_whole_after_an_empty_object() {
        // Gemini sometimes sends `{}` first and then the whole arguments, under one index and id.
        let mut d = ChatDone::default();
        for l in [
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"g1","function":{"name":"read_file","arguments":"{}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"g1","function":{"arguments":"{\"path\":\".\"}"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"g1","function":{"arguments":"{}"}}]}}]}"#,
        ] {
            read_event(l, &mut d);
        }
        finish_tool_calls(&mut d.tool_calls);
        assert_eq!(plain(&d), vec![call("g1", "read_file", r#"{"path":"."}"#)]);
        assert!(is_object("{}") && !is_object(r#"{"path":"#) && !is_object("[1]"));
    }

    #[test]
    fn tool_calls_whole_gemini_style() {
        // Gemini's OpenAI layer: each call whole, maybe without index or id.
        let d = calls_in(
            r#"data: {"model":"models/gemini-2.5-flash","choices":[{"index":0,"delta":{"role":"assistant","tool_calls":[{"id":"","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a.txt\"}"}},{"type":"function","function":{"name":"read_file","arguments":"{\"path\":\"b.txt\"}"}}]},"finish_reason":"tool_calls"}]}
            data: [DONE]"#,
        );
        assert_eq!(plain(&d), vec![call("call_0", "read_file", r#"{"path":"a.txt"}"#), call("call_1", "read_file", r#"{"path":"b.txt"}"#)]);
        assert_eq!(d.model, "gemini-2.5-flash");
    }

    #[test]
    fn tool_calls_ollama_style() {
        // Ollama: whole calls with an index; arguments sometimes an object, or none.
        let d = calls_in(
            r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"","tool_calls":[{"id":"call_x","index":0,"type":"function","function":{"name":"list_dir","arguments":{"path":"src"}}}]},"finish_reason":null}]}
            data: {"choices":[{"index":0,"delta":{"tool_calls":[{"id":"call_y","index":1,"type":"function","function":{"name":"run_tests"}}]}}]}
            data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
        );
        assert_eq!(plain(&d), vec![call("call_x", "list_dir", r#"{"path":"src"}"#), call("call_y", "run_tests", "{}")]);
    }

    #[test]
    fn plain_answer_has_no_tool_calls() {
        let d = calls_in(
            r#"data: {"choices":[{"delta":{"content":"Klaar."},"finish_reason":null}]}
            data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
        );
        assert!(d.tool_calls.is_empty());
        assert_eq!(d.finish, "stop");
    }

    #[test]
    fn the_history_goes_out_in_the_api_form() {
        let history: Vec<ChatMessage> = serde_json::from_value(json!([
            { "role": "system", "content": "Je bent een programmeerhulp." },
            { "role": "user", "content": "Wat staat in a.txt?" },
            { "role": "assistant", "tool_calls": [{ "id": "c0", "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" }] },
            { "role": "tool", "tool_call_id": "c0", "content": "hallo" },
            { "role": "assistant", "content": "Er staat hallo in." },
        ]))
        .unwrap();
        let tools = json!([{ "type": "function", "function": { "name": "read_file", "parameters": { "type": "object" } } }]);
        let body = request_body("m", &history, Some(&tools));
        let m = &body["messages"];
        assert_eq!(m[2], json!({ "role": "assistant", "tool_calls": [{ "id": "c0", "type": "function", "function": { "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" } }] }));
        assert_eq!(m[3], json!({ "role": "tool", "tool_call_id": "c0", "content": "hallo" }));
        assert_eq!(m[4], json!({ "role": "assistant", "content": "Er staat hallo in." }));
        assert_eq!(body["tools"], tools);
        // The phone's messages (role and text only) and no tools: as before.
        let phone: Vec<ChatMessage> = serde_json::from_value(json!([{ "role": "user", "content": "hoi" }])).unwrap();
        let body = request_body("m", &phone, Some(&json!([])));
        assert_eq!(body["messages"], json!([{ "role": "user", "content": "hoi" }]));
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn a_model_without_tools_is_named() {
        let groq = http_error(400, r#"{"error":{"message":"`llama-guard` does not support tool use"}}"#);
        assert!(tools_error(groq.clone(), true).starts_with("model-no-tools: HTTP 400"));
        assert_eq!(tools_error(groq, false), "HTTP 400: `llama-guard` does not support tool use");
        let openrouter = http_error(404, r#"{"error":{"message":"No endpoints found that support tool use."}}"#);
        assert!(tools_error(openrouter, true).starts_with("model-no-tools: "));
        let limit = http_error(429, r#"{"error":{"message":"Rate limit reached"}}"#);
        assert!(!tools_error(limit, true).starts_with("model-no-tools"));
    }

    #[test]
    fn a_whole_round_with_a_stand_in_server() {
        // A chat API on this computer that answers with a tool call, the stream cut in
        // the middle of a letter.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let seen = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = server.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 8192];
            while !String::from_utf8_lossy(&req).contains("\"stream\"") {
                let n = c.read(&mut buf).unwrap();
                req.extend_from_slice(&buf[..n]);
            }
            let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Even kijken ☕ \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c9\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n";
            let bytes = sse.as_bytes();
            let cut = sse.find('☕').unwrap() + 1;
            write!(c, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n").unwrap();
            for part in [&bytes[..cut], &bytes[cut..]] {
                write!(c, "{:x}\r\n", part.len()).unwrap();
                c.write_all(part).unwrap();
                write!(c, "\r\n").unwrap();
                c.flush().unwrap();
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            write!(c, "0\r\n\r\n").unwrap();
            String::from_utf8_lossy(&req).to_string()
        });
        let base = base_url("magnitude", Some(&format!("http://127.0.0.1:{port}/"))).unwrap();
        let tools = json!([{ "type": "function", "function": { "name": "read_file" } }]);
        let user: Vec<ChatMessage> = serde_json::from_value(json!([{ "role": "user", "content": "Wat staat in a.txt?" }])).unwrap();
        let text = std::sync::Mutex::new(String::new());
        let on_text = |t: &str| text.lock().unwrap().push_str(t);
        let done = tauri::async_runtime::block_on(send(&base, "", "m", &user, Some(&tools), &|| false, &on_text)).unwrap();
        assert_eq!(text.into_inner().unwrap(), "Even kijken ☕ ");
        assert_eq!(plain(&done), vec![call("c9", "read_file", r#"{"path":"a.txt"}"#)]);
        let req = seen.join().unwrap();
        assert!(req.contains("\"tools\":[{\"function\":{\"name\":\"read_file\"}"), "{req}");
        assert!(!req.to_lowercase().contains("authorization:"), "no key, no header");
    }

    #[test]
    fn errors_keep_what_limits_need() {
        let groq = r#"{"error":{"message":"Rate limit reached ... on requests per day (RPD): Limit 1000, Used 1000","type":"tokens"}}"#;
        assert!(http_error(429, groq).starts_with("HTTP 429: Rate limit reached"));
        let gemini = r#"[{"error":{"code":429,"message":"Quota exceeded","details":[{"violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier","quotaValue":"250"}]}]}}]"#;
        let e = http_error(429, gemini);
        assert!(e.starts_with("HTTP 429: Quota exceeded") && e.contains("quotaValue"));
        assert_eq!(http_error(401, r#"{"error":{"message":"Invalid API Key"}}"#), "HTTP 401: Invalid API Key");
        assert_eq!(http_error(500, "oops"), "HTTP 500: oops");
    }
}
