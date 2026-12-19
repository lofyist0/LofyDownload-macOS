use std::fs;
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use url::Url;

use crate::fs_util::{find_tool, finish_file, safe_name, valid_url};
use crate::job::{CancelToken, Job};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Parsed output event from `yt-dlp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YtDlpEvent {
    File(String),
    Progress(i32, String),
}

/// Resolved external binaries used by `media_download`.
#[derive(Debug, Clone, Default)]
pub struct ToolPaths {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub deno: Option<PathBuf>,
    pub node: Option<PathBuf>,
}

impl ToolPaths {
    pub fn discover() -> Self {
        Self {
            yt_dlp: find_tool("yt-dlp.exe"),
            ffmpeg: find_tool("ffmpeg.exe"),
            deno: find_tool("deno.exe"),
            node: find_tool("node.exe"),
        }
    }
}

/// Parses one line of `yt-dlp` stdout matching `Core.MediaDownload`.
pub fn parse_yt_dlp_line(line: &str) -> Option<YtDlpEvent> {
    let trimmed_line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = trimmed_line.strip_prefix("LOFY_FILE:") {
        return Some(YtDlpEvent::File(rest.trim().to_owned()));
    }
    let rest = trimmed_line.strip_prefix("LOFY_PROGRESS:")?;
    let parts: Vec<&str> = rest.split('|').collect();
    let pct_raw = parts
        .first()
        .copied()
        .unwrap_or("")
        .trim()
        .trim_end_matches('%');
    let pct = match pct_raw.parse::<f64>() {
        Ok(val) if val.is_finite() => {
            if val < 0.0 {
                -1
            } else {
                val.min(99.0) as i32
            }
        }
        _ => -1,
    };
    let detail = parts
        .iter()
        .skip(1)
        .map(|p| p.trim())
        .filter(|p| !p.is_empty() && *p != "NA")
        .collect::<Vec<_>>()
        .join("  ·  ");
    Some(YtDlpEvent::Progress(pct, detail))
}

/// Builds the exact `yt-dlp` argument vector matching `Core.MediaDownload`.
pub fn build_yt_dlp_args(
    job: &Job,
    scratch: &Path,
    ffmpeg: Option<&Path>,
    deno: Option<&Path>,
    node: Option<&Path>,
) -> Vec<String> {
    let escaped_scratch = scratch.to_string_lossy().replace('%', "%%");
    let filename_template = match job.title.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => {
            let escaped_title = safe_name(t).replace('%', "%%");
            format!("{escaped_title}.%(ext)s")
        }
        _ => "%(title)s [%(id)s].%(ext)s".to_owned(),
    };
    let output_template = Path::new(&escaped_scratch)
        .join(filename_template)
        .to_string_lossy()
        .into_owned();

    let mut args = vec![
        "--ignore-config".to_owned(),
        "--encoding".to_owned(),
        "utf-8".to_owned(),
        "--no-overwrites".to_owned(),
        "--no-playlist".to_owned(),
        "--continue".to_owned(),
        "--newline".to_owned(),
        "--progress".to_owned(),
        "--no-colors".to_owned(),
        "--socket-timeout".to_owned(),
        "20".to_owned(),
        "--windows-filenames".to_owned(),
        "--trim-filenames".to_owned(),
        "140".to_owned(),
        "-N".to_owned(),
        "4".to_owned(),
        "--progress-template".to_owned(),
        "download:LOFY_PROGRESS:%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s".to_owned(),
        "--print".to_owned(),
        "after_move:LOFY_FILE:%(filepath)s".to_owned(),
        "-o".to_owned(),
        output_template,
    ];

    let effective_referer = job
        .referrer
        .as_deref()
        .filter(|r| valid_url(r))
        .or_else(|| {
            job.headers
                .get("Referer")
                .map(String::as_str)
                .filter(|r| valid_url(r))
        });
    if let Some(ref_url) = effective_referer {
        args.push("--referer".to_owned());
        args.push(ref_url.to_owned());
    }
    for (name, raw_val) in &job.headers {
        let val = raw_val.trim();
        if val.is_empty() || val.contains(['\r', '\n', '\0']) {
            continue;
        }
        match name.as_str() {
            "User-Agent" => {
                args.push("--user-agent".to_owned());
                args.push(val.to_owned());
            }
            "Origin" | "Cookie" | "Accept-Language" => {
                args.push("--add-headers".to_owned());
                args.push(format!("{name}:{val}"));
            }
            _ => {}
        }
    }
    if let Some(ffmpeg_path) = ffmpeg {
        args.push("--ffmpeg-location".to_owned());
        args.push(ffmpeg_path.to_string_lossy().into_owned());
    }
    if let Some(deno_path) = deno {
        args.push("--js-runtimes".to_owned());
        args.push(format!("deno:{}", deno_path.display()));
    } else if let Some(node_path) = node {
        args.push("--js-runtimes".to_owned());
        args.push(format!("node:{}", node_path.display()));
    }

    let height = if job.quality == "Best" || job.quality.is_empty() {
        String::new()
    } else {
        format!("[height<=?{}]", job.quality)
    };
    if job.mode != "Video" {
        args.push("-x".to_owned());
        args.push("--audio-quality".to_owned());
        args.push("0".to_owned());
        args.push("--audio-format".to_owned());
        args.push(job.mode.to_ascii_lowercase());
    } else {
        let format = if ffmpeg.is_none() {
            format!("b{height}")
        } else {
            format!("bv*{height}+ba/b{height}")
        };
        args.push("-f".to_owned());
        args.push(format);
        args.push("-S".to_owned());
        args.push("res,vcodec:h264,acodec:aac".to_owned());
        args.push("--remux-video".to_owned());
        args.push("mp4".to_owned());
    }
    args.push("--".to_owned());
    args.push(job.url.clone());
    args
}

/// Builds retry `yt-dlp` arguments with browser TLS impersonation and `Origin` header for HTTP 403 responses.
pub fn build_yt_dlp_retry_args(
    job: &Job,
    scratch: &Path,
    ffmpeg: Option<&Path>,
    deno: Option<&Path>,
    node: Option<&Path>,
) -> Vec<String> {
    let mut args = build_yt_dlp_args(job, scratch, ffmpeg, deno, node);
    let insert_pos = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());

    let mut extra = vec![
        "--impersonate".to_owned(),
        "chrome".to_owned(),
        "--extractor-args".to_owned(),
        "generic:impersonate".to_owned(),
    ];

    let has_origin_header = args
        .windows(2)
        .any(|w| w[0] == "--add-headers" && w[1].to_ascii_lowercase().starts_with("origin:"));
    if !has_origin_header {
        if let Some(ref_url) = &job.referrer {
            if let Ok(parsed) = Url::parse(ref_url) {
                if matches!(parsed.scheme(), "http" | "https") {
                    let origin = parsed.origin().ascii_serialization();
                    if origin != "null" {
                        extra.push("--add-headers".to_owned());
                        extra.push(format!("Origin:{origin}"));
                    }
                }
            }
        }
    }

    args.splice(insert_pos..insert_pos, extra);
    args
}

/// Returns `true` when an error message from `yt-dlp` indicates an HTTP 403 Forbidden response.
pub fn is_http_403_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("http error 403")
        || lower.contains("403: forbidden")
        || lower.contains("403 forbidden")
}

fn is_impersonate_unsupported(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("impersonate")
        && (lower.contains("unavailable")
            || lower.contains("no such option")
            || lower.contains("not supported")
            || lower.contains("is not available"))
}

/// Formats `yt-dlp` failures into actionable user-facing messages when a site blocks direct fetching.
pub fn format_download_error(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("[generic]")
        && lower.contains("unable to download webpage")
        && is_http_403_error(err)
    {
        return "HTTP 403 (site blocked direct fetch). Play the video in Chrome, then pick the detected stream in the LofyDownloader extension.".to_owned();
    }
    err.to_owned()
}

/// Terminates a child process tree (`taskkill` on Windows, `pkill`/`SIGTERM`/`SIGKILL` on Unix).
pub fn stop_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        let sys_dir = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join("System32").join("taskkill.exe"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\taskkill.exe"));
        if let Ok(mut killer) = Command::new(sys_dir)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            for _ in 0..60 {
                if let Ok(Some(_)) = killer.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
            let _ = killer.kill();
        }
    }
    #[cfg(unix)]
    {
        let pid_str = pid.to_string();
        let _ = Command::new("pkill")
            .args(["-TERM", "-P", &pid_str])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        // SAFETY: Sending SIGTERM to a known child process PID we spawned.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        thread::sleep(Duration::from_millis(150));
        let _ = Command::new("pkill")
            .args(["-KILL", "-P", &pid_str])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        // SAFETY: Sending SIGKILL as fallback to ensure child termination.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }
}

/// Runs `Core.MediaDownload` using auto-discovered external tools (`yt-dlp.exe`, `ffmpeg.exe`, etc.).
pub fn media_download<F>(job: &Job, cancel: &CancelToken, report: F) -> Result<PathBuf, String>
where
    F: FnMut(i32, &str) + Send,
{
    media_download_with_tools(job, cancel, &ToolPaths::discover(), report)
}

/// Runs `Core.MediaDownload` with explicit tool paths (enables deterministic mock tests).
pub fn media_download_with_tools<F>(
    job: &Job,
    cancel: &CancelToken,
    tools: &ToolPaths,
    mut report: F,
) -> Result<PathBuf, String>
where
    F: FnMut(i32, &str) + Send,
{
    let missing_msg = if cfg!(target_os = "macos") {
        "yt-dlp is missing. Run Setup-Tools.command or: brew install yt-dlp ffmpeg"
    } else {
        "yt-dlp is missing. See README for the setup commands."
    };
    let binary = tools
        .yt_dlp
        .as_deref()
        .ok_or_else(|| missing_msg.to_owned())?;
    if tools.ffmpeg.is_none() && job.mode != "Video" {
        return Err("FFmpeg is required for audio conversion.".to_owned());
    }
    if cancel.is_cancelled() {
        return Err("Cancelled".to_owned());
    }

    let scratch = job.folder.join(format!(".lofy-media-{}", job.id));
    fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let args = build_yt_dlp_args(
        job,
        &scratch,
        tools.ffmpeg.as_deref(),
        tools.deno.as_deref(),
        tools.node.as_deref(),
    );

    let path_str = match run_yt_dlp_once(binary, &args, cancel, &mut report) {
        Ok(path) => path,
        Err(first_err) => {
            if cancel.is_cancelled() {
                let _ = fs::remove_dir(&scratch);
                return Err("Cancelled".to_owned());
            }
            if is_http_403_error(&first_err) {
                report(-1, "Retrying with browser profile…");
                let retry_args = build_yt_dlp_retry_args(
                    job,
                    &scratch,
                    tools.ffmpeg.as_deref(),
                    tools.deno.as_deref(),
                    tools.node.as_deref(),
                );
                match run_yt_dlp_once(binary, &retry_args, cancel, &mut report) {
                    Ok(path) => path,
                    Err(retry_err) => {
                        let _ = fs::remove_dir(&scratch);
                        if cancel.is_cancelled() {
                            return Err("Cancelled".to_owned());
                        }
                        let effective = if is_impersonate_unsupported(&retry_err) {
                            &first_err
                        } else {
                            &retry_err
                        };
                        return Err(format_download_error(effective));
                    }
                }
            } else {
                let _ = fs::remove_dir(&scratch);
                return Err(format_download_error(&first_err));
            }
        }
    };

    let completed = PathBuf::from(&path_str);
    if path_str.is_empty() || !completed.is_file() || !is_inside_dir(&completed, &scratch) {
        let _ = fs::remove_dir(&scratch);
        return Err("The video engine did not return a completed file.".to_owned());
    }

    let file_name = completed
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_owned());
    let result =
        finish_file(&completed, &job.folder, &safe_name(&file_name)).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir(&scratch);
    Ok(result)
}

fn run_yt_dlp_once<F>(
    binary: &Path,
    args: &[String],
    cancel: &CancelToken,
    report: &mut F,
) -> Result<String, String>
where
    F: FnMut(i32, &str) + Send,
{
    let mut cmd = Command::new(binary);
    cmd.args(args)
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;

    let stdout_pipe = child.stdout.take().expect("piped stdout");
    let stderr_pipe = child.stderr.take().expect("piped stderr");

    let recorded_path: Mutex<Option<String>> = Mutex::new(None);
    let recorded_failure: Mutex<Option<String>> = Mutex::new(None);
    let report_cb = Mutex::new(report);

    let exit_status = thread::scope(|scope| {
        scope.spawn(|| {
            let reader = BufReader::new(stdout_pipe);
            for line in reader.lines().map_while(Result::ok) {
                match parse_yt_dlp_line(&line) {
                    Some(YtDlpEvent::File(file)) => {
                        if let Ok(mut guard) = recorded_path.lock() {
                            *guard = Some(file);
                        }
                    }
                    Some(YtDlpEvent::Progress(pct, msg)) => {
                        if let Ok(mut cb) = report_cb.lock() {
                            (*cb)(pct, &msg);
                        }
                    }
                    None => {}
                }
            }
        });

        scope.spawn(|| {
            let reader = BufReader::new(stderr_pipe);
            for line in reader.lines().map_while(Result::ok) {
                if line.starts_with("Deprecated Feature:") || line.starts_with("WARNING:") {
                    continue;
                }
                if let Ok(mut guard) = recorded_failure.lock() {
                    if guard.is_none() || line.starts_with("ERROR:") {
                        *guard = Some(line);
                    }
                }
            }
        });

        loop {
            if cancel.is_cancelled() {
                stop_process_tree(child.id());
                let _ = child.kill();
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => thread::sleep(CANCEL_POLL_INTERVAL),
                Err(err) => break Err(err.to_string()),
            }
        }
    })?;

    if cancel.is_cancelled() {
        return Err("Cancelled".to_owned());
    }

    if !exit_status.success() {
        let msg = recorded_failure
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| "The video engine could not download this URL.".to_owned());
        return Err(msg);
    }

    Ok(recorded_path
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default())
}

fn is_inside_dir(candidate: &Path, dir: &Path) -> bool {
    let abs_candidate = std::path::absolute(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    let abs_dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    #[cfg(windows)]
    {
        let cand_s = abs_candidate.to_string_lossy().to_ascii_lowercase();
        let mut dir_s = abs_dir.to_string_lossy().to_ascii_lowercase();
        if !dir_s.ends_with('\\') && !dir_s.ends_with('/') {
            dir_s.push('\\');
        }
        cand_s.starts_with(&dir_s)
    }
    #[cfg(not(windows))]
    {
        abs_candidate.starts_with(&abs_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_and_file_lines() {
        assert_eq!(
            parse_yt_dlp_line("LOFY_FILE:  C:\\tmp\\clip.mp4 \r\n"),
            Some(YtDlpEvent::File(r"C:\tmp\clip.mp4".to_owned()))
        );
        assert_eq!(
            parse_yt_dlp_line("LOFY_PROGRESS: 45.7% | 1.2MiB/s | 00:12 "),
            Some(YtDlpEvent::Progress(45, "1.2MiB/s  ·  00:12".to_owned()))
        );
        assert_eq!(
            parse_yt_dlp_line("LOFY_PROGRESS: 100.0%|NA|00:00"),
            Some(YtDlpEvent::Progress(99, "00:00".to_owned()))
        );
        assert_eq!(
            parse_yt_dlp_line("LOFY_PROGRESS: NA | NA | NA"),
            Some(YtDlpEvent::Progress(-1, String::new()))
        );
        assert_eq!(parse_yt_dlp_line("other output"), None);
    }

    #[test]
    fn builds_expected_video_and_audio_args() {
        let mut job = Job::new("https://example.com/v", "Video", r"C:\Out", "1080");
        job.referrer = Some("https://ref.example.com".to_owned());
        let args = build_yt_dlp_args(
            &job,
            Path::new(r"C:\Out\100%dir"),
            Some(Path::new(r"C:\bin\ffmpeg.exe")),
            None,
            Some(Path::new(r"C:\nodejs\node.exe")),
        );
        assert!(args
            .windows(2)
            .any(|w| w == ["--referer", "https://ref.example.com"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--js-runtimes", r"node:C:\nodejs\node.exe"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-f", "bv*[height<=?1080]+ba/b[height<=?1080]"]));
        assert!(args.iter().any(|a| a.starts_with(r"C:\Out\100%%dir")));

        let audio_job = Job::new("https://example.com/a", "WAV", r"C:\Out", "Best");
        let audio_args = build_yt_dlp_args(
            &audio_job,
            Path::new(r"C:\Out\s"),
            Some(Path::new(r"C:\bin\ffmpeg.exe")),
            None,
            None,
        );
        assert!(audio_args
            .windows(2)
            .any(|w| w == ["--audio-format", "wav"]));
    }

    #[test]
    fn builds_retry_args_with_impersonate_and_origin() {
        let mut job = Job::new(
            "https://cdn.example.com/master.m3u8",
            "Video",
            r"C:\Out",
            "Best",
        );
        job.referrer = Some("https://player.example.com:8443/embed/123".to_owned());
        let args = build_yt_dlp_retry_args(&job, Path::new(r"C:\Out\s"), None, None, None);

        assert!(args.windows(2).any(|w| w == ["--impersonate", "chrome"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--extractor-args", "generic:impersonate"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--add-headers", "Origin:https://player.example.com:8443"]));
        let dash_dash_idx = args.iter().position(|a| a == "--").unwrap();
        let imp_idx = args.iter().position(|a| a == "--impersonate").unwrap();
        assert!(imp_idx < dash_dash_idx);
        assert_eq!(args.last().unwrap(), "https://cdn.example.com/master.m3u8");
    }

    #[test]
    fn detects_403_and_formats_generic_block_error() {
        let err = "ERROR: [generic] you-cant-leave-2026: Unable to download webpage: HTTP Error 403: Forbidden";
        assert!(is_http_403_error(err));
        assert!(is_http_403_error("403: Forbidden"));
        assert!(!is_http_403_error("HTTP Error 404: Not Found"));

        assert!(is_impersonate_unsupported(
            "ERROR: Impersonate target \"chrome\" is not available"
        ));
        assert!(is_impersonate_unsupported(
            "yt-dlp.exe: error: no such option: --impersonate"
        ));
        assert!(!is_impersonate_unsupported(err));

        let formatted = format_download_error(err);
        assert!(formatted.contains("detected stream in the LofyDownloader extension"));
        assert_eq!(
            format_download_error("ERROR: Video unavailable"),
            "ERROR: Video unavailable"
        );
    }

    #[test]
    fn builds_args_with_title_and_headers_without_duplicate_origin() {
        let mut job = Job::new(
            "https://cdn.example.com/playlist.txt",
            "Video",
            r"C:\Out",
            "Best",
        );
        job.title = Some("My Movie (2026): 100%".to_owned());
        job.headers.insert(
            "Referer".to_owned(),
            "https://player.example.com/v/1".to_owned(),
        );
        job.headers
            .insert("Origin".to_owned(), "https://player.example.com".to_owned());
        job.headers
            .insert("User-Agent".to_owned(), "Mozilla/5.0 Test".to_owned());
        job.headers
            .insert("Cookie".to_owned(), "tok=123".to_owned());
        job.headers
            .insert("Accept-Language".to_owned(), "tr-TR".to_owned());

        let args = build_yt_dlp_args(&job, Path::new(r"C:\Out\s"), None, None, None);
        assert!(args
            .iter()
            .any(|a| a.ends_with("My Movie (2026)_ 100%%.%(ext)s")));
        assert!(args
            .windows(2)
            .any(|w| w == ["--referer", "https://player.example.com/v/1"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--user-agent", "Mozilla/5.0 Test"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--add-headers", "Origin:https://player.example.com"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--add-headers", "Cookie:tok=123"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["--add-headers", "Accept-Language:tr-TR"]));

        job.referrer = Some("https://player.example.com/v/1".to_owned());
        let retry_args = build_yt_dlp_retry_args(&job, Path::new(r"C:\Out\s"), None, None, None);
        let origin_count = retry_args
            .windows(2)
            .filter(|w| w[0] == "--add-headers" && w[1].to_ascii_lowercase().starts_with("origin:"))
            .count();
        assert_eq!(origin_count, 1);
    }
}
