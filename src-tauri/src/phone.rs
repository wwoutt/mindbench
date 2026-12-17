// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The phone reaching the sync folder (phase 4, step 6c). Syncthing (Syncthing-Fork
// on Android) puts the folder in the phone's shared storage; Android lets an app
// read files there that aren't photos or music only with "All files access", which
// the user grants in Android's settings. Here: whether it is granted, opening that
// settings page, and finding the folders that hold Mindbench's shared file.
// On a computer every folder can be read already: access is always "yes".

use std::path::{Path, PathBuf};

/// The file a folder needs for being Mindbench's sync folder (see share.rs).
const MARK: &str = "mindbench-settings.enc";

/// Folders under `root` (to `depth` levels down) with Mindbench's shared file in
/// them. Hidden folders and Android's own app folders are skipped.
fn find_sync(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    // Someone's settings, or the spaces of several people (people.rs).
    if root.join(MARK).is_file() || root.join(crate::people::PEOPLE).is_dir() {
        out.push(root.to_path_buf());
    }
    if depth == 0 || out.len() >= 20 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && name != "Android" && name != crate::people::PEOPLE
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for d in dirs {
        find_sync(&d, depth - 1, out);
    }
}

/// The phone's shared storage (what a file manager shows as "Internal storage").
#[cfg(target_os = "android")]
fn storage_root() -> PathBuf {
    PathBuf::from("/storage/emulated/0")
}

#[cfg(not(target_os = "android"))]
fn storage_root() -> PathBuf {
    crate::home_dir().unwrap_or_default()
}

/// Folders that look like Mindbench's sync folder.
#[tauri::command]
pub async fn phone_find_sync() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut out = Vec::new();
        find_sync(&storage_root(), 3, &mut out);
        out.into_iter().map(|p| p.to_string_lossy().into_owned()).collect()
    })
    .await
    .unwrap_or_default()
}

/// Whether this app may read the shared storage.
#[tauri::command]
pub fn phone_files_access() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    return android::has_all_files();
    #[cfg(not(target_os = "android"))]
    Ok(true)
}

/// Opens Android's page where the user allows "All files access" for this app.
#[tauri::command]
pub fn phone_files_ask() -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::ask_all_files();
    #[cfg(not(target_os = "android"))]
    Ok(())
}

/// The phone's back button on the first screen: the app goes to the background,
/// as other Android apps do, instead of being closed.
#[tauri::command]
pub fn phone_background() -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::with_java(|env, activity| env.call_method(activity, "moveTaskToBack", "(Z)Z", &[jni::objects::JValue::Bool(1)]).map(|_| ()));
    #[cfg(not(target_os = "android"))]
    Ok(())
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use jni::objects::{JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    /// Runs `f` with Java, on this thread; a Java exception becomes an error.
    pub(crate) fn with_java<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Result<T, String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        let out = f(&mut env, &activity);
        // Say which Java exception it was, not only that there was one.
        let mut thrown = None;
        if env.exception_check().unwrap_or(false) {
            if let Ok(ex) = env.exception_occurred() {
                let _ = env.exception_clear();
                thrown = env
                    .call_method(&ex, "toString", "()Ljava/lang/String;", &[])
                    .and_then(|v| v.l())
                    .and_then(|s| env.get_string(&jni::objects::JString::from(s)).map(String::from))
                    .ok();
            }
            let _ = env.exception_clear();
        }
        out.map_err(|e| match thrown {
            Some(t) => format!("{e}: {t}"),
            None => e.to_string(),
        })
    }

    pub fn has_all_files() -> Result<bool, String> {
        with_java(|env, _| env.call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?.z())
    }

    pub fn ask_all_files() -> Result<(), String> {
        with_java(|env, activity| {
            let pkg = env.call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let prefix = env.new_string("package:")?;
            let uri_text = env.call_method(&prefix, "concat", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&pkg)])?.l()?;
            let uri = env.call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&uri_text)])?.l()?;
            let action = env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;Landroid/net/Uri;)V", &[JValue::Object(&action), JValue::Object(&uri)])?;
            // FLAG_ACTIVITY_NEW_TASK, in case the context is not an activity.
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1000_0000)])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sync_folder() {
        let root = std::env::temp_dir().join(format!("mb-find-{}", std::process::id()));
        for d in ["Sync/mindbench", "Download", ".hidden/x", "Android/data/y", "a/b/c/d"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for d in ["Sync/mindbench", ".hidden/x", "Android/data/y", "a/b/c/d"] {
            std::fs::write(root.join(d).join(MARK), "{}").unwrap();
        }
        // A folder only others have settings in yet (people.rs): found once, not per space.
        let space = root.join("Gedeeld").join(crate::people::PEOPLE).join("0123456789abcdef");
        std::fs::create_dir_all(&space).unwrap();
        std::fs::write(space.join(MARK), "{}").unwrap();
        let mut out = Vec::new();
        find_sync(&root, 3, &mut out);
        out.sort();
        assert_eq!(out, vec![root.join("Gedeeld"), root.join("Sync/mindbench")], "hidden, Android's and too deep are skipped");
        std::fs::remove_dir_all(&root).ok();
    }
}
