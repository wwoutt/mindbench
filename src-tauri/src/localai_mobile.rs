// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The phone app has no small local AI (localai.rs, desktop only): the same
// commands, saying so.

use serde::Serialize;

#[derive(Serialize)]
pub struct Status {
    pub available: bool,
    pub ready: bool,
    pub bytes: u64,
    pub downloading: bool,
}

const NONE: &str = "local-ai-desktop-only";

#[tauri::command]
pub fn local_ai_status() -> Result<Status, String> {
    Ok(Status { available: false, ready: false, bytes: 0, downloading: false })
}

#[tauri::command]
pub async fn local_ai_sort(question: String) -> Result<f32, String> {
    let _ = question;
    Err(NONE.into())
}

#[tauri::command]
pub async fn local_ai_download() -> Result<(), String> {
    Err(NONE.into())
}

#[tauri::command]
pub fn local_ai_cancel() {}

#[tauri::command]
pub fn local_ai_remove() -> Result<(), String> {
    Ok(())
}

#[tauri::command]
pub async fn local_ai_measure() -> Result<(), String> {
    Err(NONE.into())
}
