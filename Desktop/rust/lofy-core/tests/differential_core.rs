use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::thread;

use lofy_core::image::download_image_with_max;
use lofy_core::media::media_download_with_tools;
#[cfg(windows)]
use lofy_core::{dotnet_split_ext, safe_name, valid_url};
use lofy_core::{CancelToken, Job, ReleaseNote, ToolPaths};
#[cfg(windows)]
use serde_json::Value;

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

fn spawn_http_server(
    routes: Vec<(String, &'static str, Vec<u8>)>,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let expected = routes.len();
    let handle = thread::spawn(move || {
        for _ in 0..expected {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut req_buf = [0u8; 4096];
            let n = stream.read(&mut req_buf).unwrap_or(0);
            let req_text = String::from_utf8_lossy(&req_buf[..n]);
            let path = req_text
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            if let Some((_, ctype, body)) = routes.iter().find(|(p, _, _)| p == path) {
                let status_line = if *ctype == "404" {
                    "HTTP/1.1 404 Not Found"
                } else {
                    "HTTP/1.1 200 OK"
                };
                let header = format!(
                    "{status_line}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}"), handle)
}

#[cfg(windows)]
#[test]
fn dotnet_rsa_sha256_signature_interop() {
    let ps_script = r#"
$rsa = New-Object System.Security.Cryptography.RSACryptoServiceProvider(2048)
try {
    $xml = $rsa.ToXmlString($false)
    $ver = '2.9.0'
    $sha = ('a' * 64)
    $notes = "Line 1`nTurkish: İıŞşĞğÜüÖöÇç"
    $payload = "LofyDownload/Windows/x64`n$ver`n$sha`n$notes"
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($payload)
    $sig = [Convert]::ToBase64String($rsa.SignData($bytes, [System.Security.Cryptography.CryptoConfig]::MapNameToOID('SHA256')))
    @{ xml = $xml; version = $ver; sha256 = $sha; notes = $notes; signature = $sig } | ConvertTo-Json -Compress
} finally {
    $rsa.Dispose()
}
"#;
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", ps_script])
        .output()
        .expect("run powershell RSA test");
    assert!(out.status.success(), "powershell failed: {:?}", out.stderr);
    let parsed: Value = serde_json::from_slice(&out.stdout).expect("json");
    let xml = parsed["xml"].as_str().unwrap();
    let note = ReleaseNote {
        version: parsed["version"].as_str().unwrap().to_owned(),
        sha256: parsed["sha256"].as_str().unwrap().to_owned(),
        signature: parsed["signature"].as_str().unwrap().to_owned(),
        notes: parsed["notes"].as_str().unwrap().to_owned(),
    };
    assert!(note.verify(xml), "valid .NET RSA-SHA256 signature failed");

    let mut bad_ver = note.clone();
    bad_ver.version = "2.9.1".to_owned();
    assert!(!bad_ver.verify(xml));

    let mut bad_notes = note.clone();
    bad_notes.notes.push('!');
    assert!(!bad_notes.verify(xml));

    let mut bad_sig = note.clone();
    let first = if bad_sig.signature.starts_with('A') {
        'B'
    } else {
        'A'
    };
    bad_sig.signature.replace_range(0..1, &first.to_string());
    assert!(!bad_sig.verify(xml));
}

#[cfg(windows)]
#[test]
fn dotnet_safe_name_valid_url_and_valid_repo_differential() {
    let names = [
        "normal video.mp4",
        "İıŞşĞğÜüÖöÇç [abc].mp4",
        "bad<>:\"/\\|?*\x01name...",
        "CON",
        "con.txt",
        "lpt9.mp4",
        "aux.",
        "   ...   ",
        ".bashrc",
        "file.",
        &format!("{}.webm", "x".repeat(165)),
    ];
    let urls = [
        "https://example.com/watch?v=1",
        "http://example.com/",
        "https://@example.com/a",
        "https://:@example.com/a",
        "https://u:p@example.com/a",
        "ftp://example.com/a",
        "not a url",
        "",
    ];
    let repos = [
        "lofyist0/LofyDownload-Releases",
        "a/b.c_d-1",
        "-bad/repo",
        "owner/",
        "owner/repo/extra",
        "owner/.dot",
    ];

    let payload = serde_json::json!({
        "names": names,
        "urls": urls,
        "repos": repos,
    });
    let dir = TempDirGuard::new("lofy-dotnet-diff");
    let in_file = dir.path().join("cases.json");
    fs::write(&in_file, payload.to_string()).unwrap();

    let ps_script = format!(
        r#"
$c = Get-Content -LiteralPath '{}' -Raw -Encoding UTF8 | ConvertFrom-Json
function SafeName([string]$s) {{
    $s = [regex]::Replace($s, '[<>:"/\\|?*\x00-\x1f]', '_').Trim().TrimEnd('.')
    if ([regex]::IsMatch($s, '^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|$)', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)) {{ $s = '_' + $s }}
    if ($s.Length -gt 150) {{
        $ext = [System.IO.Path]::GetExtension($s)
        $s = $s.Substring(0, 120) + $ext.Substring(0, [Math]::Min(20, $ext.Length))
    }}
    if ([string]::IsNullOrWhiteSpace($s)) {{ return 'download' }} else {{ return $s }}
}}
function ValidUrl([string]$s) {{
    $u = $null
    return [Uri]::TryCreate($s, [UriKind]::Absolute, [ref]$u) -and ($u.Scheme -eq 'https' -or $u.Scheme -eq 'http') -and [string]::IsNullOrEmpty($u.UserInfo)
}}
function ValidRepo([string]$r) {{
    return [regex]::IsMatch($r, '\A[A-Za-z0-9][A-Za-z0-9-]{{0,38}}/[A-Za-z0-9_-][A-Za-z0-9_.-]{{0,99}}\z')
}}
$res = @{{
    safe_names = @($c.names | ForEach-Object {{ SafeName $_ }})
    exts = @($c.names | ForEach-Object {{ [System.IO.Path]::GetExtension((SafeName $_)) }})
    valid_urls = @($c.urls | ForEach-Object {{ ValidUrl $_ }})
    valid_repos = @($c.repos | ForEach-Object {{ ValidRepo $_ }})
}}
$res | ConvertTo-Json -Compress
"#,
        in_file.display()
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps_script])
        .output()
        .expect("run powershell diff");
    assert!(out.status.success(), "powershell failed: {:?}", out.stderr);
    let dotnet: Value = serde_json::from_slice(&out.stdout).unwrap();

    for (idx, name) in names.iter().enumerate() {
        assert_eq!(
            safe_name(name),
            dotnet["safe_names"][idx].as_str().unwrap(),
            "SafeName mismatch for {name:?}"
        );
        let sanitized = safe_name(name);
        assert_eq!(
            dotnet_split_ext(&sanitized).1,
            dotnet["exts"][idx].as_str().unwrap(),
            "GetExtension mismatch for {name:?}"
        );
    }
    for (idx, u) in urls.iter().enumerate() {
        assert_eq!(
            valid_url(u),
            dotnet["valid_urls"][idx].as_bool().unwrap(),
            "Valid mismatch for {u:?}"
        );
    }
    for (idx, r) in repos.iter().enumerate() {
        assert_eq!(
            ReleaseNote::valid_repo(r),
            dotnet["valid_repos"][idx].as_bool().unwrap(),
            "ValidRepo mismatch for {r:?}"
        );
    }
}

#[test]
fn loopback_image_and_update_fetch_scenarios() {
    let png = [137u8, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0, 1, 2, 3];
    let jpg = [0xffu8, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0];
    let gif = b"GIF89a000000".to_vec();
    let webp = b"RIFF1234WEBP".to_vec();
    let html_preview =
        br#"<html><head><meta property="og:image" content="/direct.png?a=1&amp;b=2"></head></html>"#
            .to_vec();
    let html_empty = b"<html><head><title>none</title></head></html>".to_vec();
    let bad_magic = b"NOTANIMAGE123456".to_vec();
    let big_body = vec![b'A'; 4096];

    let routes = vec![
        ("/direct.png".to_owned(), "image/png", png.to_vec()),
        ("/direct.jpg".to_owned(), "image/jpeg", jpg.to_vec()),
        ("/direct.gif".to_owned(), "image/gif", gif.clone()),
        ("/direct.webp".to_owned(), "image/webp", webp.clone()),
        ("/post".to_owned(), "text/html; charset=utf-8", html_preview),
        ("/direct.png?a=1&b=2".to_owned(), "image/png", png.to_vec()),
        ("/empty-post".to_owned(), "text/html", html_empty),
        (
            "/bad-magic".to_owned(),
            "application/octet-stream",
            bad_magic,
        ),
        ("/too-big".to_owned(), "image/png", big_body.clone()),
        (
            "/release-ok".to_owned(),
            "application/json",
            b"{\"version\":\"1.0.0\"}".to_vec(),
        ),
        (
            "/release-big".to_owned(),
            "application/octet-stream",
            big_body,
        ),
        ("/release-missing".to_owned(), "404", Vec::new()),
    ];
    let (base, handle) = spawn_http_server(routes);
    let out_dir = TempDirGuard::new("lofy-http-test");
    let cancel = CancelToken::new();

    for (path, ext, expected) in [
        ("/direct.png", "png", png.as_slice()),
        ("/direct.jpg", "jpg", jpg.as_slice()),
        ("/direct.gif", "gif", gif.as_slice()),
        ("/direct.webp", "webp", webp.as_slice()),
    ] {
        let job = Job::new(format!("{base}{path}"), "Image", out_dir.path(), "Best");
        let saved = download_image_with_max(&job, &cancel, 1024 * 1024).expect("direct image");
        assert_eq!(saved.extension().unwrap(), ext);
        assert_eq!(fs::read(&saved).unwrap(), expected);
    }

    let preview_job = Job::new(format!("{base}/post"), "Image", out_dir.path(), "Best");
    let preview_saved =
        download_image_with_max(&preview_job, &cancel, 1024 * 1024).expect("preview image");
    assert_eq!(preview_saved.extension().unwrap(), "png");
    assert_eq!(fs::read(&preview_saved).unwrap(), png);

    let no_preview = Job::new(
        format!("{base}/empty-post"),
        "Image",
        out_dir.path(),
        "Best",
    );
    assert_eq!(
        download_image_with_max(&no_preview, &cancel, 1024 * 1024).unwrap_err(),
        "No public preview found. Paste a direct image link."
    );

    let bad_img = Job::new(format!("{base}/bad-magic"), "Image", out_dir.path(), "Best");
    assert_eq!(
        download_image_with_max(&bad_img, &cancel, 1024 * 1024).unwrap_err(),
        "Use a JPEG, PNG, WebP or GIF link."
    );

    let too_big = Job::new(format!("{base}/too-big"), "Image", out_dir.path(), "Best");
    assert_eq!(
        download_image_with_max(&too_big, &cancel, 1024).unwrap_err(),
        "Image exceeds 50 MB."
    );

    let mut ok_buf = Vec::new();
    ReleaseNote::fetch_with_policy(&format!("{base}/release-ok"), &mut ok_buf, 1024, false)
        .expect("fetch 200");
    assert_eq!(ok_buf, br#"{"version":"1.0.0"}"#);

    let mut big_buf = Vec::new();
    assert_eq!(
        ReleaseNote::fetch_with_policy(&format!("{base}/release-big"), &mut big_buf, 1024, false)
            .unwrap_err(),
        "Unexpected release response."
    );

    let mut err_buf = Vec::new();
    assert_eq!(
        ReleaseNote::fetch_with_policy(
            &format!("{base}/release-missing"),
            &mut err_buf,
            1024,
            false
        )
        .unwrap_err(),
        "Unexpected release response."
    );

    handle.join().expect("http server thread");
}

#[cfg(windows)]
#[test]
fn mock_yt_dlp_progress_collision_and_cleanup() {
    let dir = TempDirGuard::new("lofy-mock-ytdlp");
    let mock_cmd = dir.path().join("mock-yt-dlp.cmd");
    let job = Job::new("https://example.com/v", "Video", dir.path(), "1080");
    let scratch = dir.path().join(format!(".lofy-media-{}", job.id));
    let produced = scratch.join("Sample Video [abc123].mp4");

    // Pre-create an existing destination file to test FinishFile collision (" (1)")
    fs::write(dir.path().join("Sample Video [abc123].mp4"), b"existing").unwrap();

    let cmd_body = format!(
        "@echo off\r\n\
        echo LOFY_PROGRESS: 45.2%%^|1.2MiB/s^|00:12\r\n\
        echo LOFY_PROGRESS: 100.0%%^|NA^|00:00\r\n\
        > \"{}\" echo fake-mp4\r\n\
        echo LOFY_FILE:{}\r\n",
        produced.display(),
        produced.display()
    );
    fs::write(&mock_cmd, cmd_body).unwrap();

    let tools = ToolPaths {
        yt_dlp: Some(mock_cmd),
        ffmpeg: None,
        deno: None,
        node: None,
    };
    let cancel = CancelToken::new();
    let mut progress_events = Vec::new();
    let saved = media_download_with_tools(&job, &cancel, &tools, |pct, msg| {
        progress_events.push((pct, msg.to_owned()));
    })
    .expect("mock media_download");

    assert_eq!(
        progress_events,
        vec![
            (45, "1.2MiB/s  ·  00:12".to_owned()),
            (99, "00:00".to_owned()),
        ]
    );
    assert_eq!(
        saved.file_name().unwrap().to_string_lossy(),
        "Sample Video [abc123] (1).mp4"
    );
    assert!(!scratch.exists(), "empty scratch dir should be removed");
}

#[cfg(windows)]
#[test]
fn mock_yt_dlp_retries_on_403_with_impersonate() {
    let dir = TempDirGuard::new("lofy-mock-ytdlp-403");
    let mock_cmd = dir.path().join("mock-yt-dlp-403.cmd");
    let mut job = Job::new(
        "https://cdn.example.com/stream.m3u8",
        "Video",
        dir.path(),
        "Best",
    );
    job.referrer = Some("https://player.example.com/embed/42".to_owned());
    let scratch = dir.path().join(format!(".lofy-media-{}", job.id));
    let produced = scratch.join("Movie [42].mp4");

    let cmd_body = format!(
        "@echo off\r\n\
        echo %* | findstr /C:\"--impersonate\" >nul\r\n\
        if errorlevel 1 (\r\n\
            >&2 echo ERROR: [generic] clip: Unable to download webpage: HTTP Error 403: Forbidden\r\n\
            exit /b 1\r\n\
        )\r\n\
        > \"{}\" echo fake-mp4\r\n\
        echo LOFY_FILE:{}\r\n",
        produced.display(),
        produced.display()
    );
    fs::write(&mock_cmd, cmd_body).unwrap();

    let tools = ToolPaths {
        yt_dlp: Some(mock_cmd),
        ffmpeg: None,
        deno: None,
        node: None,
    };
    let cancel = CancelToken::new();
    let mut progress_events = Vec::new();
    let saved = media_download_with_tools(&job, &cancel, &tools, |pct, msg| {
        progress_events.push((pct, msg.to_owned()));
    })
    .expect("mock 403 retry should succeed");

    assert!(progress_events
        .iter()
        .any(|(pct, msg)| *pct == -1 && msg == "Retrying with browser profile…"));
    assert_eq!(
        saved.file_name().unwrap().to_string_lossy(),
        "Movie [42].mp4"
    );
    assert!(!scratch.exists(), "empty scratch dir should be removed");
}

#[cfg(unix)]
#[test]
fn unix_mock_yt_dlp_progress_and_403_retry() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDirGuard::new("lofy-unix-mock-ytdlp");
    let mock_sh = dir.path().join("mock-yt-dlp.sh");
    let mut job = Job::new(
        "https://cdn.example.com/stream.m3u8",
        "Video",
        dir.path(),
        "Best",
    );
    job.referrer = Some("https://player.example.com/embed/42".to_owned());
    let scratch = dir.path().join(format!(".lofy-media-{}", job.id));
    let produced = scratch.join("Movie [42].mp4");

    fs::write(dir.path().join("Movie [42].mp4"), b"existing").unwrap();

    let script = format!(
        "#!/bin/sh\n\
        case \" $* \" in\n\
          *\" --impersonate \"*)\n\
            echo 'LOFY_PROGRESS: 45.2%|1.2MiB/s|00:12'\n\
            echo 'LOFY_PROGRESS: 100.0%|NA|00:00'\n\
            echo fake-mp4 > '{}'\n\
            echo 'LOFY_FILE:{}'\n\
            exit 0\n\
            ;;\n\
          *)\n\
            echo 'ERROR: [generic] clip: Unable to download webpage: HTTP Error 403: Forbidden' >&2\n\
            exit 1\n\
            ;;\n\
        esac\n",
        produced.display(),
        produced.display()
    );
    fs::write(&mock_sh, script).unwrap();
    let mut perms = fs::metadata(&mock_sh).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&mock_sh, perms).unwrap();

    let tools = ToolPaths {
        yt_dlp: Some(mock_sh),
        ffmpeg: None,
        deno: None,
        node: None,
    };
    let cancel = CancelToken::new();
    let mut progress_events = Vec::new();
    let saved = media_download_with_tools(&job, &cancel, &tools, |pct, msg| {
        progress_events.push((pct, msg.to_owned()));
    })
    .expect("unix mock 403 retry should succeed");

    assert!(progress_events
        .iter()
        .any(|(pct, msg)| *pct == -1 && msg == "Retrying with browser profile…"));
    assert!(progress_events
        .iter()
        .any(|(pct, msg)| *pct == 45 && msg == "1.2MiB/s  ·  00:12"));
    assert_eq!(
        saved.file_name().unwrap().to_string_lossy(),
        "Movie [42] (1).mp4"
    );
    assert!(!scratch.exists(), "empty scratch dir should be removed");
}
