use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use crate::appearance::read_appearance;
use crate::order::Order;
use crate::protocol::{is_ping_or_appearance, is_version_query, read_frame, write_reply};
use crate::registry::{install_host, remove_host, DEFAULT_REG_KEYS};
use crate::{FIREFOX_EXTENSION_ID, ORIGIN_VALUE};

const POLL_ATTEMPTS: usize = 200;
const POLL_LAUNCH_ITERATION: usize = 6;
const POLL_INTERVAL: Duration = Duration::from_millis(75);

fn desktop_binary_name() -> &'static str {
    if cfg!(windows) {
        "LofyDownloader.exe"
    } else {
        "LofyDownloader"
    }
}

/// Launches the desktop app from `root` (`.exe` on Windows, `.app` bundle via `open -a` on macOS).
pub fn spawn_desktop_app(root: &Path) {
    #[cfg(target_os = "macos")]
    {
        if root.file_name().and_then(|n| n.to_str()) == Some("MacOS") {
            if let Some(contents) = root.parent() {
                if contents.file_name().and_then(|n| n.to_str()) == Some("Contents") {
                    if let Some(app_bundle) = contents.parent() {
                        if app_bundle
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
                        {
                            let _ = Command::new("open").arg("-a").arg(app_bundle).spawn();
                            return;
                        }
                    }
                }
            }
        }
    }
    let exe = root.join(desktop_binary_name());
    let _ = Command::new(exe).current_dir(root).spawn();
}

/// Convenience entry point for CLI binaries using process stdin/stdout and `spawn_desktop_app`.
pub fn run_host_cli(args: &[String], root: &Path) -> i32 {
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    let mut launcher = |dir: &Path| spawn_desktop_app(dir);
    run_host(args, root, &mut stdin, &mut stdout, &mut launcher)
}

/// Pure Rust equivalent of `Host.Main` in `Bridge.cs`.
pub fn run_host(
    args: &[String],
    root: &Path,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    launch_desktop: &mut dyn FnMut(&Path),
) -> i32 {
    if args.len() == 1 && (args[0] == "install" || args[0] == "remove") {
        let result = if args[0] == "remove" {
            remove_host(root, &DEFAULT_REG_KEYS)
        } else {
            install_host(root, &DEFAULT_REG_KEYS).map(|()| {
                let _ = writeln!(stdout, "Chrome bridge registered for this user.");
                let _ = stdout.flush();
            })
        };
        return match result {
            Ok(()) => 0,
            Err(err) => {
                let _ = writeln!(std::io::stderr(), "{err}");
                1
            }
        };
    }

    let is_chrome = args.first().is_some_and(|a| a == ORIGIN_VALUE);
    let is_firefox = args.get(1).is_some_and(|a| a == FIREFOX_EXTENSION_ID);
    if !is_chrome && !is_firefox {
        return 0;
    }

    match handle_native_message(root, stdin, stdout, launch_desktop) {
        Ok(()) => 0,
        Err(err) => {
            let _ = write_reply(stdout, false, &err, read_appearance());
            0
        }
    }
}

fn handle_native_message(
    root: &Path,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    launch_desktop: &mut dyn FnMut(&Path),
) -> Result<(), String> {
    let bytes = read_frame(stdin)?;
    let json = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    if is_ping_or_appearance(json) {
        let has_desktop = root.join(desktop_binary_name()).exists();
        let _ = write_reply(stdout, has_desktop, "Bridge connected", read_appearance());
        return Ok(());
    }
    if is_version_query(json) {
        let ver = installed_extension_version(root);
        let _ = write_reply(stdout, true, &ver, read_appearance());
        return Ok(());
    }

    Order::parse(json)?;
    let inbox = Order::inbox()?;
    fs::create_dir_all(&inbox).map_err(|e| e.to_string())?;
    let job_path = inbox.join(format!("{}.job", uuid::Uuid::new_v4().simple()));
    let _cleanup = JobCleanup::new(job_path.clone());

    let mut tmp_path = job_path.as_os_str().to_os_string();
    tmp_path.push(".tmp");
    let tmp_path = PathBuf::from(tmp_path);

    let mut ok_path = job_path.as_os_str().to_os_string();
    ok_path.push(".ok");
    let ok_path = PathBuf::from(ok_path);

    fs::write(&tmp_path, &bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp_path, &job_path).map_err(|e| e.to_string())?;

    for i in 0..POLL_ATTEMPTS {
        if ok_path.exists() {
            let _ = write_reply(stdout, true, "Sent to LofyDownloader", read_appearance());
            return Ok(());
        }
        if i == POLL_LAUNCH_ITERATION && job_path.exists() {
            launch_desktop(root);
        }
        thread::sleep(POLL_INTERVAL);
    }

    Err("No response. Open LofyDownloader and try again.".to_owned())
}

fn installed_extension_version(root: &Path) -> String {
    if let Some(parent) = root.parent() {
        let candidates = [
            parent
                .join("Resources")
                .join("Extension")
                .join("manifest.json"),
            parent.join("Extension").join("manifest.json"),
        ];
        for manifest_path in candidates {
            if let Ok(raw) = fs::read_to_string(manifest_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(ver) = val.get("version").and_then(serde_json::Value::as_str) {
                        let trimmed = ver.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_owned();
                        }
                    }
                }
            }
        }
    }
    env!("CARGO_PKG_VERSION").to_owned()
}

struct JobCleanup {
    job_path: PathBuf,
}

impl JobCleanup {
    fn new(job_path: PathBuf) -> Self {
        Self { job_path }
    }
}

impl Drop for JobCleanup {
    fn drop(&mut self) {
        let mut tmp_path = self.job_path.as_os_str().to_os_string();
        tmp_path.push(".tmp");
        let mut ok_path = self.job_path.as_os_str().to_os_string();
        ok_path.push(".ok");
        let _ = fs::remove_file(&self.job_path);
        let _ = fs::remove_file(PathBuf::from(tmp_path));
        let _ = fs::remove_file(PathBuf::from(ok_path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(payload: &[u8]) -> Vec<u8> {
        let mut buf = (payload.len() as u32).to_le_bytes().to_vec();
        buf.extend_from_slice(payload);
        buf
    }

    fn decode_reply(bytes: &[u8]) -> serde_json::Value {
        let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        serde_json::from_slice(&bytes[4..4 + len]).unwrap()
    }

    #[test]
    fn ignores_missing_or_wrong_origin() {
        let mut out = Vec::new();
        let mut launched = false;
        let code = run_host(
            &[],
            Path::new("."),
            &mut Cursor::new(Vec::<u8>::new()),
            &mut out,
            &mut |_| launched = true,
        );
        assert_eq!(code, 0);
        assert!(out.is_empty());
        assert!(!launched);

        let code = run_host(
            &["chrome-extension://wrong/".to_owned()],
            Path::new("."),
            &mut Cursor::new(Vec::<u8>::new()),
            &mut out,
            &mut |_| launched = true,
        );
        assert_eq!(code, 0);
        assert!(out.is_empty());
    }

    #[test]
    fn handles_ping_depending_on_desktop_exe() {
        let temp = std::env::temp_dir().join(format!("lofy-host-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp).unwrap();

        let mut out_missing = Vec::new();
        run_host(
            &[ORIGIN_VALUE.to_owned()],
            &temp,
            &mut Cursor::new(frame(br#""ping""#)),
            &mut out_missing,
            &mut |_| {},
        );
        let reply = decode_reply(&out_missing);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["message"], "Bridge connected");

        fs::write(temp.join(desktop_binary_name()), b"").unwrap();
        let mut out_present = Vec::new();
        run_host(
            &[ORIGIN_VALUE.to_owned()],
            &temp,
            &mut Cursor::new(frame(br#"{"type":"appearance"}"#)),
            &mut out_present,
            &mut |_| {},
        );
        let reply = decode_reply(&out_present);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["message"], "Bridge connected");

        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn handles_version_query_from_extension_manifest() {
        let base = std::env::temp_dir().join(format!("lofy-ver-test-{}", uuid::Uuid::new_v4()));
        let desktop = base.join("Desktop");
        let ext = base.join("Extension");
        fs::create_dir_all(&desktop).unwrap();
        fs::create_dir_all(&ext).unwrap();
        fs::write(ext.join("manifest.json"), r#"{"version":"3.2.0"}"#).unwrap();

        let mut out = Vec::new();
        run_host(
            &[ORIGIN_VALUE.to_owned()],
            &desktop,
            &mut Cursor::new(frame(br#"{"type":"version"}"#)),
            &mut out,
            &mut |_| {},
        );
        let reply = decode_reply(&out);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["message"], "3.2.0");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn handles_firefox_invocation_args() {
        let base = std::env::temp_dir().join(format!("lofy-ff-host-test-{}", uuid::Uuid::new_v4()));
        let desktop = base.join("MacOS");
        let ext = base.join("Resources").join("Extension");
        fs::create_dir_all(&desktop).unwrap();
        fs::create_dir_all(&ext).unwrap();
        fs::write(desktop.join(desktop_binary_name()), b"").unwrap();
        fs::write(ext.join("manifest.json"), r#"{"version":"3.3.0"}"#).unwrap();

        let manifest_arg = "/tmp/Mozilla/NativeMessagingHosts/com.lofy.download.json".to_owned();

        let mut wrong_out = Vec::new();
        run_host(
            &[manifest_arg.clone(), "wrong@id".to_owned()],
            &desktop,
            &mut Cursor::new(frame(br#""ping""#)),
            &mut wrong_out,
            &mut |_| {},
        );
        assert!(wrong_out.is_empty());

        let mut ping_out = Vec::new();
        run_host(
            &[manifest_arg.clone(), FIREFOX_EXTENSION_ID.to_owned()],
            &desktop,
            &mut Cursor::new(frame(br#""ping""#)),
            &mut ping_out,
            &mut |_| {},
        );
        let ping_reply = decode_reply(&ping_out);
        assert_eq!(ping_reply["ok"], true);
        assert_eq!(ping_reply["message"], "Bridge connected");

        let mut ver_out = Vec::new();
        run_host(
            &[manifest_arg, FIREFOX_EXTENSION_ID.to_owned()],
            &desktop,
            &mut Cursor::new(frame(br#"{"type":"version"}"#)),
            &mut ver_out,
            &mut |_| {},
        );
        let ver_reply = decode_reply(&ver_out);
        assert_eq!(ver_reply["ok"], true);
        assert_eq!(ver_reply["message"], "3.3.0");

        let _ = fs::remove_dir_all(&base);
    }
}
