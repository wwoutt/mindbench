// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The portable Windows version (phase 4, step 7): Mindbench run from a folder or a
// USB stick, without installing. It is the same program; the file
// mindbench-portable.txt next to mindbench.exe switches it on. Then what Mindbench
// keeps goes into the folder `data` next to it: its settings and chats (the web
// view's storage), the conversation-sync state and the chat folder.
//
// Not on the stick, on purpose: API keys and the sync passphrase stay in each
// computer's Windows Credential Manager (secrets.rs), and Lumo Code's own sign-in
// stays in that computer's ~/.lumo. A lost stick gives away no keys; on another
// computer the sync passphrase brings the keys over (share.rs).
//
// Only on Windows: elsewhere the web view's storage can't be moved this simply,
// and a half-portable app would be confusing.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

/// The file next to the program that makes it portable.
pub(crate) const MARK: &str = "mindbench-portable.txt";

/// The data folder for a program in `exe_dir`, when the mark is there.
fn data_in(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir.join(MARK).is_file().then(|| exe_dir.join("data"))
}

/// The folder the program is in.
pub(crate) fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// The portable data folder, when Mindbench runs portable.
pub(crate) fn data() -> Option<&'static Path> {
    static DATA: OnceLock<Option<PathBuf>> = OnceLock::new();
    DATA.get_or_init(|| if cfg!(windows) { exe_dir().and_then(|d| data_in(&d)) } else { None }).as_deref()
}

/// Where Mindbench keeps its own files: the portable folder, or the app data folder.
pub(crate) fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match data() {
        Some(d) => Ok(d.to_path_buf()),
        None => app.path().app_data_dir().map_err(|e| e.to_string()),
    }
}

/// Like `data_dir`, for files that may be thrown away.
pub(crate) fn cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    match data() {
        Some(d) => Ok(d.join("cache")),
        None => app.path().app_cache_dir().map_err(|e| e.to_string()),
    }
}

/// Before the window opens: the web view (WebView2) keeps its storage, with the
/// settings and chats, in the portable folder.
pub(crate) fn prepare() {
    #[cfg(windows)]
    if let Some(d) = data() {
        // Before any other thread runs: the window isn't made yet.
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", d.join("webview"));
    }
}

/// Whether Mindbench runs portable. The app then doesn't install updates itself
/// (that would install a second copy), but points to the new zip.
#[tauri::command]
pub fn is_portable() -> bool {
    data().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_makes_it_portable() {
        let dir = std::env::temp_dir().join(format!("mb-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(data_in(&dir), None);
        std::fs::write(dir.join(MARK), "").unwrap();
        assert_eq!(data_in(&dir), Some(dir.join("data")));
        std::fs::remove_dir_all(&dir).ok();
        // Not on Linux, where the tests run.
        assert_eq!(is_portable(), cfg!(windows) && exe_dir().is_some_and(|d| d.join(MARK).is_file()));
    }
}
