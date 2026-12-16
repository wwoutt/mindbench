// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Updates for the phone app (Android) from Mindbench's own GitHub releases, without
// an app store or a cable. The desktop has Tauri's updater; it doesn't do Android.
//
// Only Mindbench's own builds are installed, never a fork's:
// 1. The APK must carry a valid signature of Mindbench's update key: the same
//    minisign key as the desktop updates (`plugins.updater.pubkey` in
//    tauri.conf.json, built into the app). The release workflow signs the APK with
//    it; a fork doesn't have that key.
// 2. The APK must be signed with the same Android certificate as the app installed
//    now, be this app (same package) and be newer. Android checks the certificate
//    too when it installs over the app; this checks it first, so a wrong file is
//    refused with a clear reason.
// Where releases come from is built in as well (the updater endpoint in
// tauri.conf.json), and only published releases count: GitHub serves
// /releases/latest only for those. Android always asks the user to confirm the
// install.

use serde::Serialize;
use serde_json::Value;
#[cfg(target_os = "android")]
use tauri::{Emitter, Manager};

/// The asset name of the phone app in a release, as the release workflow names it.
pub fn apk_name(version: &str) -> String {
    format!("Mindbench_{version}_android-arm64.apk")
}

/// Whether version `b` is newer than `a` ("0.10.0" > "0.9.3").
pub fn is_newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim().trim_start_matches('v').split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect() };
    parse(b) > parse(a)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
/// Checks `data` against a signature made with the update key. Both come as Tauri
/// writes them: base64 of minisign's text files.
pub fn verify(pubkey_b64: &str, data: &[u8], sig_b64: &str) -> Result<(), String> {
    use base64::Engine;
    let b64 = |s: &str| -> Result<String, String> {
        let bytes = base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|_| "update-bad-signature".to_string())?;
        String::from_utf8(bytes).map_err(|_| "update-bad-signature".to_string())
    };
    let key = minisign_verify::PublicKey::decode(&b64(pubkey_b64)?).map_err(|_| "update-bad-key".to_string())?;
    let sig = minisign_verify::Signature::decode(&b64(sig_b64)?).map_err(|_| "update-bad-signature".to_string())?;
    key.verify(data, &sig, false).map_err(|_| "update-bad-signature".to_string())
}

/// The update key and where releases are, from the app's built-in configuration.
fn source(app: &tauri::AppHandle) -> Result<(String, String), String> {
    let cfg = app.config().plugins.0.get("updater").cloned().unwrap_or(Value::Null);
    let key = cfg.get("pubkey").and_then(Value::as_str).ok_or("update-no-key")?.to_string();
    let latest = cfg.pointer("/endpoints/0").and_then(Value::as_str).ok_or("update-no-source")?;
    let releases = latest.strip_suffix("/latest/download/latest.json").ok_or("update-no-source")?;
    Ok((key, releases.to_string()))
}

#[derive(Serialize, Debug)]
pub struct AndroidUpdate {
    /// The version installed now.
    pub current: String,
    /// The newest published release.
    pub version: String,
    /// Its "What's new" text.
    pub notes: String,
    /// Newer, with a phone app in it.
    pub available: bool,
}

/// Looks for a newer release with a phone app in it.
#[tauri::command]
pub async fn android_update_check(app: tauri::AppHandle) -> Result<AndroidUpdate, String> {
    let current = app.package_info().version.to_string();
    let (_, releases) = source(&app)?;
    let client = crate::ai::http_client()?;
    let latest: Value = client
        .get(format!("{releases}/latest/download/latest.json"))
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?
        .error_for_status()
        .map_err(|e| format!("network: {e}"))?
        .json()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let version = latest.get("version").and_then(Value::as_str).unwrap_or("").trim_start_matches('v').to_string();
    let notes = latest.get("notes").and_then(Value::as_str).unwrap_or("").to_string();
    let mut available = false;
    if is_newer(&current, &version) {
        // Releases from before the phone app was in them have none.
        let head = client.head(format!("{releases}/download/v{version}/{}", apk_name(&version))).timeout(std::time::Duration::from_secs(20)).send().await;
        available = head.is_ok_and(|r| r.status().is_success());
    }
    Ok(AndroidUpdate { current, version, notes, available })
}

#[cfg(target_os = "android")]
#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: u64,
}

/// Downloads release `version`'s phone app, checks it (see the top of this file)
/// and hands it to Android's installer. Returns "started", or "needs-permission"
/// when Android's "Install unknown apps" isn't allowed for Mindbench yet (its
/// settings page is opened; try again after).
#[tauri::command]
pub async fn android_update_install(app: tauri::AppHandle, version: String) -> Result<String, String> {
    let current = app.package_info().version.to_string();
    if !is_newer(&current, &version) || !version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err("update-not-newer".into());
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("update-not-android".into())
    }
    #[cfg(target_os = "android")]
    {
        let (key, releases) = source(&app)?;
        let url = format!("{releases}/download/v{version}/{}", apk_name(&version));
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
            let _ = app.emit("apk-update-progress", Progress { done: data.len() as u64, total });
        }
        verify(&key, &data, &sig)?;
        let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("updates");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(apk_name(&version));
        std::fs::write(&path, &data).map_err(|e| e.to_string())?;
        drop(data);
        let path = path.to_string_lossy().into_owned();
        tauri::async_runtime::spawn_blocking(move || android::install(&path)).await.map_err(|e| e.to_string())?.map(String::from)
    }
}

#[cfg(target_os = "android")]
mod android {
    use crate::phone::android::with_java;
    use jni::objects::{JClass, JObject, JObjectArray, JValue};
    use jni::JNIEnv;

    /// PackageManager.GET_SIGNING_CERTIFICATES (Android 9 and up).
    const GET_SIGNING_CERTIFICATES: i32 = 0x0800_0000;

    /// The certificates an app or APK is signed with.
    fn certs(env: &mut JNIEnv, info: &JObject) -> jni::errors::Result<Vec<Vec<u8>>> {
        let signing = env.get_field(info, "signingInfo", "Landroid/content/pm/SigningInfo;")?.l()?;
        if signing.is_null() {
            return Ok(vec![]);
        }
        let arr = JObjectArray::from(env.call_method(&signing, "getApkContentsSigners", "()[Landroid/content/pm/Signature;", &[])?.l()?);
        let mut out = Vec::new();
        for i in 0..env.get_array_length(&arr)? {
            let s = env.get_object_array_element(&arr, i)?;
            let bytes = env.call_method(&s, "toByteArray", "()[B", &[])?.l()?;
            out.push(env.convert_byte_array(jni::objects::JByteArray::from(bytes))?);
        }
        out.sort();
        Ok(out)
    }

    fn text(env: &mut JNIEnv, s: &JObject) -> jni::errors::Result<String> {
        Ok(env.get_string(&jni::objects::JString::from(env.new_local_ref(s)?))?.into())
    }

    pub fn install(path: &str) -> Result<&'static str, String> {
        with_java(|env, activity| -> jni::errors::Result<Result<&'static str, String>> {
            let pm = env.call_method(activity, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
            let pkg = env.call_method(activity, "getPackageName", "()Ljava/lang/String;", &[])?.l()?;
            let own = env
                .call_method(&pm, "getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;", &[JValue::Object(&pkg), JValue::Int(GET_SIGNING_CERTIFICATES)])?
                .l()?;
            let jpath = env.new_string(path)?;
            let apk = env
                .call_method(&pm, "getPackageArchiveInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;", &[JValue::Object(&jpath), JValue::Int(GET_SIGNING_CERTIFICATES)])?
                .l()?;
            if apk.is_null() {
                return Ok(Err("update-unreadable".into()));
            }
            // This app, newer, and signed with the certificate of the app installed now.
            let apk_pkg = env.get_field(&apk, "packageName", "Ljava/lang/String;")?.l()?;
            if text(env, &apk_pkg)? != text(env, &pkg)? {
                return Ok(Err("update-other-app".into()));
            }
            let mine = certs(env, &own)?;
            if mine.is_empty() || certs(env, &apk)? != mine {
                return Ok(Err("update-other-signer".into()));
            }
            let code = |env: &mut JNIEnv, info: &JObject| env.call_method(info, "getLongVersionCode", "()J", &[]).and_then(|v| v.j());
            if code(env, &apk)? <= code(env, &own)? {
                return Ok(Err("update-not-newer".into()));
            }
            // FLAG_ACTIVITY_NEW_TASK
            const NEW_TASK: i32 = 0x1000_0000;
            if !env.call_method(&pm, "canRequestPackageInstalls", "()Z", &[])?.z()? {
                let prefix = env.new_string("package:")?;
                let uri_text = env.call_method(&prefix, "concat", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&pkg)])?.l()?;
                let uri = env.call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&uri_text)])?.l()?;
                let action = env.new_string("android.settings.MANAGE_UNKNOWN_APP_SOURCES")?;
                let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;Landroid/net/Uri;)V", &[JValue::Object(&action), JValue::Object(&uri)])?;
                env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(NEW_TASK)])?;
                env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
                return Ok(Ok("needs-permission"));
            }
            // The file through the app's FileProvider (AndroidManifest.xml, cache-path),
            // a class of the app: loaded with the app's class loader.
            let loader = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string("androidx.core.content.FileProvider")?;
            let provider = JClass::from(env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?.l()?);
            let file = env.new_object("java/io/File", "(Ljava/lang/String;)V", &[JValue::Object(&jpath)])?;
            let suffix = env.new_string(".fileprovider")?;
            let authority = env.call_method(&pkg, "concat", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&suffix)])?.l()?;
            let uri = env
                .call_static_method(
                    &provider,
                    "getUriForFile",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/io/File;)Landroid/net/Uri;",
                    &[JValue::Object(activity), JValue::Object(&authority), JValue::Object(&file)],
                )?
                .l()?;
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
            let mime = env.new_string("application/vnd.android.package-archive")?;
            env.call_method(&intent, "setDataAndType", "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&uri), JValue::Object(&mime)])?;
            // FLAG_GRANT_READ_URI_PERMISSION
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1 | NEW_TASK)])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
            Ok(Ok("started"))
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.7.0", "0.8.0"));
        assert!(is_newer("0.9.3", "0.10.0"));
        assert!(is_newer("0.7.0", "v0.7.1"));
        assert!(!is_newer("0.7.0", "0.7.0"));
        assert!(!is_newer("0.8.0", "0.7.9"));
        assert!(!is_newer("0.7.0", ""));
        assert_eq!(apk_name("0.8.0"), "Mindbench_0.8.0_android-arm64.apk");
    }

    // Throwaway keys made for this test only (`tauri signer generate`); the
    // private keys were not kept.
    const KEY_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZDMzU5NEE5ODQ4QjA5NTIKUldSU0NZdUVxWlExYkdVSG1IU0VDRWdrbWJQQUJDbjlrQktOVXVZR3RweTIvcUJsdytHV3V5d0wK";
    const KEY_B: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDc5OTc3NTQ1RTlDQTg1NTkKUldSWmhjcnBSWFdYZVJKdVRFOGFWUEE2dDlncFFWdlJ5UnAwcS9IQVlyVWZnRHBQMjhyOXVGRTYK";
    const SIG_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSU0NZdUVxWlExYkU2MzJ4cktrU2NqNE44YU1YdnY4N0cvWStXNDNNeXR6V0lwL1I3V0JFNGdRWXFCTVUxbkx0b0FRM3llMjUzZHpXNDR5WVdtU2JMalJ4Q3hLV3Q3N0F3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3NDQ0MDA3CWZpbGU6ZGF0YS5iaW4KS08rWlNXOFluNUp4ZGE4aWdnRjBKbmd3NG9jNTFZb0pmQURlK3ZwVWU4N09jMDVJWTR5Ykt3M3k2Q0VXdVNwQmdPY0pkNkJQd3dpczI2NVErZzJyQVE9PQo=";

    #[test]
    fn only_takes_a_file_signed_with_the_update_key() {
        let data = b"mindbench test apk";
        assert_eq!(verify(KEY_A, data, SIG_A), Ok(()));
        assert_eq!(verify(KEY_A, b"mindbench test apK", SIG_A).unwrap_err(), "update-bad-signature", "a changed file");
        assert_eq!(verify(KEY_B, data, SIG_A).unwrap_err(), "update-bad-signature", "signed with another key, e.g. a fork's");
        assert_eq!(verify(KEY_A, data, "").unwrap_err(), "update-bad-signature", "no signature");
        assert_eq!(verify(KEY_A, data, "not base64!").unwrap_err(), "update-bad-signature");
    }

    #[test]
    fn the_real_update_key_reads() {
        let cfg: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = cfg.pointer("/plugins/updater/pubkey").and_then(Value::as_str).unwrap();
        assert_eq!(verify(key, b"x", SIG_A).unwrap_err(), "update-bad-signature", "decodes, and refuses another key's signature");
    }
}
