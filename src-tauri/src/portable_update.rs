// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Updates for the portable Windows version (portable.rs), from the program itself.
// Tauri's updater would install Mindbench next to it; this replaces mindbench.exe
// in its own folder instead, so the stick keeps one Mindbench and its data folder.
//
// Only Mindbench's own builds are taken, as for the phone (apk_update.rs): the
// release zip must carry a valid signature of Mindbench's update key (the minisign
// key of the desktop updates, built into the app); the release workflow signs it.
//
// Windows won't overwrite a running program, but it will rename it: the running
// mindbench.exe becomes mindbench.exe.old, the new one takes its name, and the new
// one is started. It removes the .old file once the old one has quit (`tidy`).

use crate::apk_update::{is_newer, verify};
use serde::Serialize;
use std::io::Read;
use std::path::Path;
use tauri::Emitter;

/// The asset name of the portable version in a release, as the release workflow names it.
pub fn zip_name(version: &str) -> String {
    format!("Mindbench_{version}_x64-portable.zip")
}

/// Set for the new program when an update starts it (see `tidy`).
const UPDATED: &str = "MINDBENCH_UPDATED";

/// The program out of the release zip: Mindbench/mindbench.exe.
fn exe_from_zip(zip: &[u8], exe_name: &str) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|_| "update-bad-zip".to_string())?;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|_| "update-bad-zip".to_string())?;
        let name = f.name().map_err(|_| "update-bad-zip".to_string())?.replace('\\', "/");
        if f.is_file() && name.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(exe_name)) {
            let mut out = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut out).map_err(|_| "update-bad-zip".to_string())?;
            return Ok(out);
        }
    }
    Err("update-bad-zip".into())
}

/// Puts `new` in the place of the program `exe`; the old one stays as `<exe>.old`
/// until it has quit. Puts everything back when a step fails.
fn swap(exe: &Path, new: &[u8]) -> Result<(), String> {
    let name = exe.file_name().ok_or("bad-path")?.to_string_lossy().into_owned();
    let dir = exe.parent().ok_or("bad-path")?;
    let (fresh, old) = (dir.join(format!("{name}.new")), dir.join(format!("{name}.old")));
    // A folder Mindbench may not write in (Program Files, a read-only stick).
    std::fs::write(&fresh, new).map_err(|_| "update-no-write".to_string())?;
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&fresh);
        return Err(format!("update-no-write: {e}"));
    }
    if let Err(e) = std::fs::rename(&fresh, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&fresh);
        return Err(format!("update-no-write: {e}"));
    }
    Ok(())
}

/// At start: after an update, waits (at most 10 s) until the old program has quit,
/// then removes it. Windows keeps a running program's file, so its going is the sign.
pub(crate) fn tidy() {
    if crate::portable::data().is_none() {
        return;
    }
    let Some(exe) = std::env::current_exe().ok() else { return };
    let old = exe.with_file_name(format!("{}.old", exe.file_name().unwrap_or_default().to_string_lossy()));
    if !old.exists() {
        return;
    }
    let tries = if std::env::var_os(UPDATED).is_some() { 50 } else { 1 };
    for _ in 0..tries {
        if std::fs::remove_file(&old).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    std::env::remove_var(UPDATED);
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: u64,
}

/// Downloads release `version`'s portable zip, checks its signature, puts its
/// mindbench.exe in the place of this one and starts it; this one then quits.
#[tauri::command]
pub async fn portable_update_install(app: tauri::AppHandle, version: String) -> Result<(), String> {
    let current = app.package_info().version.to_string();
    if !is_newer(&current, &version) || !version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err("update-not-newer".into());
    }
    if !crate::portable::is_portable() {
        return Err("update-not-portable".into());
    }
    let (key, releases) = crate::apk_update::source(&app)?;
    let url = format!("{releases}/download/v{version}/{}", zip_name(&version));
    let client = crate::ai::http_client()?;
    let sig = client
        .get(format!("{url}.sig"))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("network: {e}"))?
        .text()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let mut res = client.get(&url).send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("network: {e}"))?;
    let total = res.content_length().unwrap_or(0);
    let mut data = Vec::with_capacity(total as usize);
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("network: {e}"))? {
        data.extend_from_slice(&chunk);
        let _ = app.emit("portable-update-progress", Progress { done: data.len() as u64, total });
    }
    verify(&key, &data, &sig)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = exe.file_name().ok_or("bad-path")?.to_string_lossy().into_owned();
    let new = exe_from_zip(&data, &name)?;
    drop(data);
    swap(&exe, &new)?;
    std::process::Command::new(&exe)
        .current_dir(exe.parent().ok_or("bad-path")?)
        .env(UPDATED, "1")
        .spawn()
        .map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(&mut out);
        for (name, data) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn takes_the_program_out_of_the_release_zip() {
        let z = zip_with(&[("Mindbench/mindbench-portable.txt", b"mark"), ("Mindbench/mindbench.exe", b"MZ new"), ("Mindbench/LICENSE.txt", b"GPL")]);
        assert_eq!(exe_from_zip(&z, "mindbench.exe").unwrap(), b"MZ new");
        assert_eq!(exe_from_zip(&z, "other.exe").unwrap_err(), "update-bad-zip");
        assert_eq!(exe_from_zip(b"not a zip", "mindbench.exe").unwrap_err(), "update-bad-zip");
    }

    #[test]
    fn swaps_the_program_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("mb-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/settings"), "mine").unwrap();
        let exe = dir.join("mindbench.exe");
        std::fs::write(&exe, "old").unwrap();
        swap(&exe, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(dir.join("mindbench.exe.old")).unwrap(), "old");
        assert!(!dir.join("mindbench.exe.new").exists());
        assert_eq!(std::fs::read_to_string(dir.join("data/settings")).unwrap(), "mine");
        // Again: an .old from last time makes room.
        swap(&exe, b"newer").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("mindbench.exe.old")).unwrap(), "new");
        // A program that isn't there: nothing changes.
        assert!(swap(&dir.join("gone.exe"), b"x").unwrap_err().starts_with("update-no-write"));
        assert!(!dir.join("gone.exe.new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_the_release_zip_as_the_workflow_does() {
        assert_eq!(zip_name("0.8.3"), "Mindbench_0.8.3_x64-portable.zip");
    }
}
