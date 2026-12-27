#![cfg(windows)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use lofy_bridge_core::{Order, ORIGIN_VALUE};
use serde_json::Value;

fn desktop_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("Desktop root")
        .to_path_buf()
}

fn ensure_rust_bridge_binary() -> PathBuf {
    let app_dir = desktop_root().join("rust").join("app");
    let release_bin = app_dir.join("target").join("release").join("bridge.exe");
    if release_bin.exists() {
        return release_bin;
    }
    let status = Command::new("cargo")
        .args(["build", "--release"])
        .current_dir(&app_dir)
        .status()
        .expect("invoke cargo build --release for rust/app");
    assert!(status.success(), "cargo build --release failed");
    assert!(release_bin.exists(), "missing built release bridge.exe");
    release_bin
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut buf = (payload.len() as u32).to_le_bytes().to_vec();
    buf.extend_from_slice(payload);
    buf
}

fn run_binary(exe: &Path, args: &[&str], stdin_bytes: Option<&[u8]>) -> (i32, Vec<u8>, Vec<u8>) {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn bridge binary");
    if let Some(input) = stdin_bytes {
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(input).expect("write stdin");
        }
    }
    let out = child.wait_with_output().expect("wait bridge binary");
    (out.status.code().unwrap_or(-1), out.stdout, out.stderr)
}

fn decode_reply(stdout: &[u8]) -> Value {
    assert!(stdout.len() >= 4, "stdout shorter than 4 bytes: {stdout:?}");
    let len = u32::from_le_bytes(stdout[..4].try_into().unwrap()) as usize;
    assert_eq!(len, stdout.len() - 4, "frame length mismatch");
    serde_json::from_slice(&stdout[4..]).expect("valid JSON reply")
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pipe_matches_dotnet_identity_and_session() {
    let rust_pipe = Order::pipe().expect("rust Order::pipe()");
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "'LofyChrome22-' + [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value + '-' + [System.Diagnostics.Process]::GetCurrentProcess().SessionId",
        ])
        .output()
        .expect("run powershell identity check");
    assert!(output.status.success());
    let dotnet_pipe = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    assert_eq!(rust_pipe, dotnet_pipe);
}

#[test]
fn differential_bridge_against_original() {
    let orig_src = desktop_root().join("Bridge.exe");
    if !orig_src.exists() {
        eprintln!(
            "skipping differential_bridge_against_original: legacy C# Bridge.exe not present"
        );
        return;
    }
    let rust_src = ensure_rust_bridge_binary();

    let orig_dir = TempDirGuard::new("lofy-diff-orig");
    let rust_dir = TempDirGuard::new("lofy-diff-rust");
    let orig_exe = orig_dir.path().join("Bridge.exe");
    let rust_exe = rust_dir.path().join("Bridge.exe");
    fs::copy(&orig_src, &orig_exe).expect("copy original Bridge.exe");
    fs::copy(&rust_src, &rust_exe).expect("copy rust Bridge.exe");

    // 1. CLI & framing cases without LofyDownloader.exe present
    type DiffCase<'a> = (&'a str, Vec<&'a str>, Option<Vec<u8>>);
    let exact_cases: Vec<DiffCase<'_>> = vec![
        ("no-args", vec![], None),
        ("wrong-origin", vec!["chrome-extension://wrong/"], None),
        ("unknown-cmd", vec!["status"], None),
        ("empty-stdin", vec![ORIGIN_VALUE], Some(vec![])),
        (
            "len-zero",
            vec![ORIGIN_VALUE],
            Some(0i32.to_le_bytes().to_vec()),
        ),
        (
            "len-negative",
            vec![ORIGIN_VALUE],
            Some((-1i32).to_le_bytes().to_vec()),
        ),
        (
            "len-too-large",
            vec![ORIGIN_VALUE],
            Some(70_000i32.to_le_bytes().to_vec()),
        ),
        (
            "truncated-payload",
            vec![ORIGIN_VALUE],
            Some(vec![10, 0, 0, 0, b'{', b'"', b'x']),
        ),
        (
            "ping-no-desktop",
            vec![ORIGIN_VALUE],
            Some(frame(br#""ping""#)),
        ),
        (
            "appearance-no-desktop",
            vec![ORIGIN_VALUE],
            Some(frame(br#"{"type":"appearance"}"#)),
        ),
        (
            "appearance-whitespace",
            vec![ORIGIN_VALUE],
            Some(frame(b" \t { \"type\" : \"appearance\" } \n")),
        ),
        ("null-json", vec![ORIGIN_VALUE], Some(frame(b"null"))),
        (
            "missing-url",
            vec![ORIGIN_VALUE],
            Some(frame(br#"{"kind":"Video","option":"Best"}"#)),
        ),
        (
            "empty-url",
            vec![ORIGIN_VALUE],
            Some(frame(br#"{"url":"","kind":"Video","option":"Best"}"#)),
        ),
        (
            "ftp-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"ftp://example.com/a","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "userinfo-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://u:p@example.com/a","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "empty-password-userinfo",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://:@example.com/a","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "whitespace-in-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/a b","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "quote-in-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/a\"b","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "backslash-in-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/a\\b","kind":"Video","option":"Best"}"#,
            )),
        ),
        (
            "too-long-url",
            vec![ORIGIN_VALUE],
            Some(frame(
                format!(
                    r#"{{"url":"https://example.com/{}","kind":"Video","option":"Best"}}"#,
                    "a".repeat(16_000)
                )
                .as_bytes(),
            )),
        ),
        (
            "invalid-video-option",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/v","kind":"Video","option":"999"}"#,
            )),
        ),
        (
            "invalid-audio-option",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/a","kind":"Audio","option":"AAC"}"#,
            )),
        ),
        (
            "invalid-image-option",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/i","kind":"Image","option":"Best"}"#,
            )),
        ),
        (
            "invalid-kind",
            vec![ORIGIN_VALUE],
            Some(frame(
                br#"{"url":"https://example.com/x","kind":"Other","option":"Best"}"#,
            )),
        ),
    ];

    for (name, args, stdin) in exact_cases {
        let orig = run_binary(&orig_exe, &args, stdin.as_deref());
        let rust = run_binary(&rust_exe, &args, stdin.as_deref());
        assert_eq!(orig.0, rust.0, "exit code mismatch on {name}");
        assert_eq!(
            orig.1,
            rust.1,
            "stdout mismatch on {name}:\norig: {:?}\nrust: {:?}",
            String::from_utf8_lossy(&orig.1),
            String::from_utf8_lossy(&rust.1)
        );
        assert_eq!(orig.2, rust.2, "stderr mismatch on {name}");
    }

    // 2. Invalid JSON syntax / non-object JSON: both reply ok=false with same appearance
    for (name, payload) in [
        ("invalid-json", b"not-json".as_slice()),
        ("json-array", b"[]".as_slice()),
    ] {
        let orig = run_binary(&orig_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        let rust = run_binary(&rust_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        assert_eq!(orig.0, rust.0, "exit code mismatch on {name}");
        let ov = decode_reply(&orig.1);
        let rv = decode_reply(&rust.1);
        assert_eq!(ov["ok"], false);
        assert_eq!(rv["ok"], false);
        assert_eq!(ov["appearance"], rv["appearance"]);
    }

    // 3. With dummy LofyDownloader.exe present + mock inbox responder for valid orders
    fs::write(orig_dir.path().join("LofyDownloader.exe"), b"").unwrap();
    fs::write(rust_dir.path().join("LofyDownloader.exe"), b"").unwrap();

    for (name, payload) in [
        ("ping-with-desktop", br#""ping""#.as_slice()),
        (
            "appearance-with-desktop",
            br#"{"type":"appearance"}"#.as_slice(),
        ),
    ] {
        let orig = run_binary(&orig_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        let rust = run_binary(&rust_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        assert_eq!(orig, rust, "mismatch on {name}");
        let reply = decode_reply(&rust.1);
        assert_eq!(reply["ok"], true);
    }

    // Mock desktop inbox responder: acknowledges any .job immediately so LofyDownloader.exe is never launched
    let inbox = Order::inbox().expect("Order::inbox()");
    fs::create_dir_all(&inbox).expect("create inbox");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let inbox_clone = inbox.clone();
    let responder = thread::spawn(move || {
        while !stop_clone.load(Ordering::Relaxed) {
            Order::poll(&inbox_clone, |_| true);
            thread::sleep(Duration::from_millis(10));
        }
    });

    let order_cases = [
        (
            "order-video",
            br#"{"url":"https://example.com/v","kind":"Video","option":"Best"}"#.as_slice(),
        ),
        (
            "order-audio-wav",
            br#"{"url":"https://example.com/a","kind":"Audio","option":"WAV"}"#.as_slice(),
        ),
        (
            "order-image",
            br#"{"url":"https://example.com/i.png","kind":"Image","option":"Original"}"#.as_slice(),
        ),
        (
            "order-at-only-userinfo",
            br#"{"url":"https://@example.com/a","kind":"Video","option":"1080"}"#.as_slice(),
        ),
    ];

    for (name, payload) in order_cases {
        let orig = run_binary(&orig_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        let rust = run_binary(&rust_exe, &[ORIGIN_VALUE], Some(&frame(payload)));
        assert_eq!(orig, rust, "order mismatch on {name}");
        let reply = decode_reply(&rust.1);
        assert_eq!(reply["ok"], true, "expected ok=true on {name}");
        assert_eq!(reply["message"], "Sent to LofyDownloader");
    }

    stop.store(true, Ordering::Relaxed);
    responder.join().expect("join mock inbox responder");
}
