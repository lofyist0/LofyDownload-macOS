use std::fs;
use std::path::Path;

use serde::Serialize;
#[cfg(windows)]
use winreg::enums::HKEY_CURRENT_USER;
#[cfg(windows)]
use winreg::RegKey;

use crate::{FIREFOX_EXTENSION_ID, ORIGIN_VALUE};

#[cfg(windows)]
pub const CHROME_REG_KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts\com.lofy.download";
#[cfg(windows)]
pub const CHROMIUM_REG_KEY: &str = r"Software\Chromium\NativeMessagingHosts\com.lofy.download";
#[cfg(windows)]
pub const FIREFOX_REG_KEY: &str = r"Software\Mozilla\NativeMessagingHosts\com.lofy.download";
#[cfg(windows)]
pub const DEFAULT_REG_KEYS: [&str; 3] = [CHROME_REG_KEY, CHROMIUM_REG_KEY, FIREFOX_REG_KEY];

#[cfg(target_os = "macos")]
pub const CHROME_REG_KEY: &str = "Library/Application Support/Google/Chrome/NativeMessagingHosts";
#[cfg(target_os = "macos")]
pub const CHROMIUM_REG_KEY: &str = "Library/Application Support/Chromium/NativeMessagingHosts";
#[cfg(target_os = "macos")]
pub const FIREFOX_REG_KEY: &str = "Library/Application Support/Mozilla/NativeMessagingHosts";
#[cfg(target_os = "macos")]
pub const DEFAULT_REG_KEYS: [&str; 6] = [
    CHROME_REG_KEY,
    CHROMIUM_REG_KEY,
    FIREFOX_REG_KEY,
    "Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts",
    "Library/Application Support/Microsoft Edge/NativeMessagingHosts",
    "Library/Application Support/Arc/User Data/NativeMessagingHosts",
];

#[cfg(all(not(windows), not(target_os = "macos")))]
pub const CHROME_REG_KEY: &str = ".config/google-chrome/NativeMessagingHosts";
#[cfg(all(not(windows), not(target_os = "macos")))]
pub const CHROMIUM_REG_KEY: &str = ".config/chromium/NativeMessagingHosts";
#[cfg(all(not(windows), not(target_os = "macos")))]
pub const FIREFOX_REG_KEY: &str = ".mozilla/native-messaging-hosts";
#[cfg(all(not(windows), not(target_os = "macos")))]
pub const DEFAULT_REG_KEYS: [&str; 3] = [CHROME_REG_KEY, CHROMIUM_REG_KEY, FIREFOX_REG_KEY];

#[derive(Serialize)]
struct NativeHostManifest<'a> {
    name: &'static str,
    description: &'static str,
    path: String,
    #[serde(rename = "type")]
    host_type: &'static str,
    allowed_origins: [&'a str; 1],
}

#[derive(Serialize)]
struct FirefoxNativeHostManifest<'a> {
    name: &'static str,
    description: &'static str,
    path: String,
    #[serde(rename = "type")]
    host_type: &'static str,
    allowed_extensions: [&'a str; 1],
}

#[cfg(not(windows))]
fn bridge_binary_path(root: &Path) -> std::path::PathBuf {
    let preferred = root.join("LofyBridge");
    if preferred.exists() {
        return preferred;
    }
    let alt = root.join("bridge");
    if alt.exists() {
        return alt;
    }
    preferred
}

#[cfg(windows)]
/// Writes Chrome & Firefox native messaging manifests under `root` and registers each HKCU subkey in `reg_keys`.
pub fn install_host(root: &Path, reg_keys: &[&str]) -> Result<(), String> {
    let manifest_path = root.join("com.lofy.download.json");
    let firefox_manifest_path = root.join("com.lofy.download.firefox.json");
    let bridge_exe = root.join("Bridge.exe");
    let bridge_str = bridge_exe.to_string_lossy().into_owned();

    let chrome_manifest = NativeHostManifest {
        name: "com.lofy.download",
        description: "LofyDownloader desktop bridge",
        path: bridge_str.clone(),
        host_type: "stdio",
        allowed_origins: [ORIGIN_VALUE],
    };
    let chrome_json = serde_json::to_string(&chrome_manifest).map_err(|e| e.to_string())?;
    fs::write(&manifest_path, chrome_json.as_bytes()).map_err(|e| e.to_string())?;

    let firefox_manifest = FirefoxNativeHostManifest {
        name: "com.lofy.download",
        description: "LofyDownloader desktop bridge",
        path: bridge_str,
        host_type: "stdio",
        allowed_extensions: [FIREFOX_EXTENSION_ID],
    };
    let firefox_json = serde_json::to_string(&firefox_manifest).map_err(|e| e.to_string())?;
    fs::write(&firefox_manifest_path, firefox_json.as_bytes()).map_err(|e| e.to_string())?;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let chrome_str = manifest_path.to_string_lossy().into_owned();
    let firefox_str = firefox_manifest_path.to_string_lossy().into_owned();
    for key_path in reg_keys {
        let is_firefox =
            *key_path == FIREFOX_REG_KEY || key_path.to_ascii_lowercase().contains("mozilla");
        let target_manifest = if is_firefox {
            &firefox_str
        } else {
            &chrome_str
        };
        let (key, _) = hkcu
            .create_subkey(key_path)
            .map_err(|e| format!("Failed to create registry key {key_path}: {e}"))?;
        key.set_value("", target_manifest)
            .map_err(|e| format!("Failed to write registry value {key_path}: {e}"))?;
    }
    Ok(())
}

#[cfg(not(windows))]
/// Writes `com.lofy.download.json` into each browser `NativeMessagingHosts` directory in `reg_keys`.
pub fn install_host(root: &Path, reg_keys: &[&str]) -> Result<(), String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let bridge_bin = bridge_binary_path(root);
    let chrome_manifest = NativeHostManifest {
        name: "com.lofy.download",
        description: "LofyDownloader desktop bridge",
        path: bridge_bin.to_string_lossy().into_owned(),
        host_type: "stdio",
        allowed_origins: [ORIGIN_VALUE],
    };
    let chrome_json = serde_json::to_string_pretty(&chrome_manifest).map_err(|e| e.to_string())?;
    let firefox_manifest = FirefoxNativeHostManifest {
        name: "com.lofy.download",
        description: "LofyDownloader desktop bridge",
        path: bridge_bin.to_string_lossy().into_owned(),
        host_type: "stdio",
        allowed_extensions: [FIREFOX_EXTENSION_ID],
    };
    let firefox_json =
        serde_json::to_string_pretty(&firefox_manifest).map_err(|e| e.to_string())?;

    for target in reg_keys {
        let target_path = Path::new(target);
        let is_abs = target_path.is_absolute();
        let host_dir = if is_abs {
            target_path.to_path_buf()
        } else if let Some(ref home_dir) = home {
            home_dir.join(target_path)
        } else {
            return Err("HOME environment variable is not set.".to_owned());
        };
        let is_firefox =
            *target == FIREFOX_REG_KEY || target.to_ascii_lowercase().contains("mozilla");
        let is_primary = *target == CHROME_REG_KEY || *target == FIREFOX_REG_KEY || is_abs;
        let browser_dir_exists = host_dir.parent().is_some_and(Path::exists);
        if !is_primary && !browser_dir_exists {
            continue;
        }
        fs::create_dir_all(&host_dir)
            .map_err(|e| format!("Failed to create {}: {e}", host_dir.display()))?;
        let manifest_path = host_dir.join("com.lofy.download.json");
        let payload = if is_firefox {
            &firefox_json
        } else {
            &chrome_json
        };
        fs::write(&manifest_path, payload.as_bytes())
            .map_err(|e| format!("Failed to write {}: {e}", manifest_path.display()))?;
    }
    Ok(())
}

#[cfg(windows)]
/// Removes matching HKCU subkeys in `reg_keys` and deletes native messaging manifests under `root`.
pub fn remove_host(root: &Path, reg_keys: &[&str]) -> Result<(), String> {
    let manifest_path = root.join("com.lofy.download.json");
    let firefox_manifest_path = root.join("com.lofy.download.firefox.json");
    let manifest_str = manifest_path.to_string_lossy();
    let firefox_manifest_str = firefox_manifest_path.to_string_lossy();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    for key_path in reg_keys {
        let Ok(existing) = hkcu.open_subkey(key_path) else {
            continue;
        };
        let current: Result<String, _> = existing.get_value("");
        drop(existing);
        let matches = current.ok().is_some_and(|val| {
            val.eq_ignore_ascii_case(&manifest_str)
                || val.eq_ignore_ascii_case(&firefox_manifest_str)
        });
        if matches {
            let _ = hkcu.delete_subkey(key_path);
        }
    }

    if manifest_path.exists() {
        fs::remove_file(&manifest_path).map_err(|e| e.to_string())?;
    }
    if firefox_manifest_path.exists() {
        fs::remove_file(&firefox_manifest_path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(windows))]
/// Removes `com.lofy.download.json` from `reg_keys` dirs whose `"path"` matches `root`'s bridge binary.
pub fn remove_host(root: &Path, reg_keys: &[&str]) -> Result<(), String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let expected = bridge_binary_path(root).to_string_lossy().into_owned();
    let expected_alt = root.join("bridge").to_string_lossy().into_owned();
    let expected_pref = root.join("LofyBridge").to_string_lossy().into_owned();

    for target in reg_keys {
        let target_path = Path::new(target);
        let host_dir = if target_path.is_absolute() {
            target_path.to_path_buf()
        } else if let Some(ref home_dir) = home {
            home_dir.join(target_path)
        } else {
            continue;
        };
        let manifest_path = host_dir.join("com.lofy.download.json");
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let path_val = val
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if path_val == expected || path_val == expected_alt || path_val == expected_pref {
            let _ = fs::remove_file(&manifest_path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn install_and_remove_isolated_test_registry_key() {
        let uuid = uuid::Uuid::new_v4();
        let temp_root = std::env::temp_dir().join(format!("lofy-reg-test-{uuid}"));
        fs::create_dir_all(&temp_root).expect("create temp dir");
        let test_key = format!(r"Software\LofyDownloadTest\{uuid}\com.lofy.download");
        let parent_key = format!(r"Software\LofyDownloadTest\{uuid}");

        install_host(&temp_root, &[&test_key]).expect("install_host");
        let manifest_path = temp_root.join("com.lofy.download.json");
        assert!(manifest_path.exists());

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        {
            let opened = hkcu.open_subkey(&test_key).expect("registry key exists");
            let val: String = opened.get_value("").expect("default value");
            assert_eq!(val, manifest_path.to_string_lossy());
        }

        remove_host(&temp_root, &[&test_key]).expect("remove_host");
        assert!(!manifest_path.exists());
        assert!(hkcu.open_subkey(&test_key).is_err());

        let _ = hkcu.delete_subkey_all(&parent_key);
        let _ = hkcu.delete_subkey(r"Software\LofyDownloadTest");
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[cfg(not(windows))]
    #[test]
    fn install_and_remove_isolated_unix_native_host() {
        let uuid = uuid::Uuid::new_v4();
        let base = std::env::temp_dir().join(format!("lofy-unix-reg-test-{uuid}"));
        let app_root = base.join("MacOS");
        let hosts_dir = base.join("NativeMessagingHosts");
        fs::create_dir_all(&app_root).expect("create app_root");
        fs::write(app_root.join("LofyBridge"), b"").expect("create fake bridge");

        let host_dir_str = hosts_dir.to_string_lossy().into_owned();
        install_host(&app_root, &[&host_dir_str]).expect("install_host");

        let manifest_path = hosts_dir.join("com.lofy.download.json");
        assert!(manifest_path.exists());
        let raw = fs::read_to_string(&manifest_path).expect("read manifest");
        let val: serde_json::Value = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(
            val["path"].as_str().unwrap(),
            app_root.join("LofyBridge").to_string_lossy()
        );
        assert_eq!(val["allowed_origins"][0].as_str().unwrap(), ORIGIN_VALUE);

        remove_host(&app_root, &[&host_dir_str]).expect("remove_host");
        assert!(!manifest_path.exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(not(windows))]
    #[test]
    fn install_and_remove_isolated_firefox_native_host() {
        let uuid = uuid::Uuid::new_v4();
        let base = std::env::temp_dir().join(format!("lofy-ff-reg-test-{uuid}"));
        let app_root = base.join("MacOS");
        let hosts_dir = base.join("Mozilla").join("NativeMessagingHosts");
        fs::create_dir_all(&app_root).expect("create app_root");
        fs::write(app_root.join("LofyBridge"), b"").expect("create fake bridge");

        let host_dir_str = hosts_dir.to_string_lossy().into_owned();
        install_host(&app_root, &[&host_dir_str]).expect("install_host");

        let manifest_path = hosts_dir.join("com.lofy.download.json");
        assert!(manifest_path.exists());
        let raw = fs::read_to_string(&manifest_path).expect("read manifest");
        let val: serde_json::Value = serde_json::from_str(&raw).expect("parse manifest");
        assert_eq!(
            val["path"].as_str().unwrap(),
            app_root.join("LofyBridge").to_string_lossy()
        );
        assert_eq!(
            val["allowed_extensions"][0].as_str().unwrap(),
            FIREFOX_EXTENSION_ID
        );
        assert!(val.get("allowed_origins").is_none());

        remove_host(&app_root, &[&host_dir_str]).expect("remove_host");
        assert!(!manifest_path.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
