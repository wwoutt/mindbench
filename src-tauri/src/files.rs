// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// Files in a project, relative to it, for `@` mentions in the message box.
/// Skips hidden folders and the usual build and dependency folders.
#[tauri::command]
pub fn project_files(cwd: String) -> Vec<String> {
    const SKIP: &[&str] = &["node_modules", "target", "dist", "build", "__pycache__", "venv", "vendor"];
    const MAX: usize = 20_000;
    let root = PathBuf::from(&cwd);
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !(name.starts_with('.') && name != ".github") && !SKIP.contains(&name.as_str()) {
                    stack.push(e.path());
                }
            } else if ft.is_file() {
                if let Ok(rel) = e.path().strip_prefix(&root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
                if out.len() >= MAX {
                    out.sort();
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// `path` resolved, if it lies inside `root`. The file itself may not exist yet.
fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let parent = path.parent()?.canonicalize().ok()?;
    let full = parent.join(path.file_name()?);
    full.starts_with(&root).then_some(full)
}

/// Puts a file back the way it was before Lumo changed it in a session:
/// writes `original` back, or removes the file when Lumo created it (`original`
/// is None). Only for files inside the project, and only while the file is still
/// exactly as Lumo left it (`expected`), so later changes are never lost.
#[tauri::command]
pub fn revert_file(cwd: String, path: String, expected: String, original: Option<String>) -> Result<(), String> {
    let file = inside(Path::new(&cwd), Path::new(&path)).ok_or("outside-project")?;
    let current = std::fs::read_to_string(&file).map_err(|_| "changed-since".to_string())?;
    if current != expected {
        return Err("changed-since".into());
    }
    match original {
        Some(text) => std::fs::write(&file, text).map_err(|e| e.to_string()),
        None => std::fs::remove_file(&file).map_err(|e| e.to_string()),
    }
}

/// Files that would run as a program when "opened": those are shown in their
/// folder instead.
const RUNNABLE: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "lnk", "jar", "sh", "bash", "desktop", "appimage", "app",
    "command", "run", "bin",
];
/// On Windows also scripts Windows Script Host runs on a double click (`.js`,
/// `.wsf`, …) and files that change settings (`.reg`, `.cpl`, `.msc`). Elsewhere
/// these open in an editor.
const RUNNABLE_ON_WINDOWS: &[&str] = &[
    "js", "jse", "vbe", "wsf", "wsh", "hta", "reg", "cpl", "msc", "msp", "pif", "scf", "url", "psm1", "application",
    "appref-ms",
];

/// Whether opening `path` could run it (`windows`: as on Windows).
fn runnable(path: &Path, windows: bool) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    RUNNABLE.contains(&ext.as_str()) || (windows && RUNNABLE_ON_WINDOWS.contains(&ext.as_str()))
}

/// Opens a file with its default program (an editor for code), or shows it in
/// its folder when it is a program or script.
#[tauri::command]
pub fn open_path(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("not-found".into());
    }
    if p.is_dir() || !runnable(&p, cfg!(windows)) {
        app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
    } else {
        app.opener().reveal_item_in_dir(p).map_err(|e| e.to_string())
    }
}

/// Asks where to save, then writes `contents` there (an exported conversation).
/// Returns the path, or None when the dialog was cancelled.
#[tauri::command]
pub async fn save_text_file(app: AppHandle, name: String, contents: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(target) = app
            .dialog()
            .file()
            .set_file_name(&name)
            .add_filter("Markdown", &["md"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = target.into_path().map_err(|e| e.to_string())?;
        std::fs::write(&path, contents).map_err(|e| e.to_string())?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_project_files_without_dependencies() {
        let root = std::env::temp_dir().join(format!("mindbench-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for f in ["src/main.rs", "node_modules/x/index.js", ".git/HEAD", ".github/ci.yml", "README.md"] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let files = project_files(root.to_string_lossy().into_owned());
        assert_eq!(files, [".github/ci.yml", "README.md", "src/main.rs"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scripts_and_programs_are_not_opened() {
        for f in ["app.js", "SETUP.EXE", "x.jse", "a.wsf", "b.hta", "c.reg", "d.cpl", "run.sh", "t.vbs", "my.desktop"] {
            assert!(runnable(Path::new(f), true), "{f}");
        }
        for f in ["main.rs", "README.md", "app.ts", "page.html", "data.json", "Makefile"] {
            assert!(!runnable(Path::new(f), true), "{f}");
        }
        // Elsewhere a .js file is code to read, not a script the system runs.
        assert!(!runnable(Path::new("app.js"), false));
        assert!(runnable(Path::new("run.sh"), false));
    }

    #[test]
    fn reverts_only_unchanged_files_inside_the_project() {
        let root = std::env::temp_dir().join(format!("mindbench-revert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        let cwd = root.to_string_lossy().into_owned();
        let file = root.join("src/a.rs");
        let path = file.to_string_lossy().into_owned();
        std::fs::write(&file, "new").unwrap();
        // Changed since Lumo's edit: refused, file untouched.
        assert_eq!(revert_file(cwd.clone(), path.clone(), "other".into(), Some("old".into())), Err("changed-since".into()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        revert_file(cwd.clone(), path.clone(), "new".into(), Some("old".into())).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        // A file Lumo created goes away.
        revert_file(cwd.clone(), path.clone(), "old".into(), None).unwrap();
        assert!(!file.exists());
        // Outside the project: refused.
        let outside = std::env::temp_dir().join("x.rs").to_string_lossy().into_owned();
        assert_eq!(revert_file(cwd, outside, "".into(), None), Err("outside-project".into()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
