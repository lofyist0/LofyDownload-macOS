use std::collections::BTreeMap;
#[cfg(windows)]
use std::ffi::OsString;
use std::fs;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
#[cfg(windows)]
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenSessionId, TokenUser, TOKEN_QUERY, TOKEN_USER,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const MAX_JOB_BYTES: u64 = 65_536;
const MAX_JOB_AGE: Duration = Duration::from_secs(25);
const MAX_TITLE_CHARS: usize = 160;
const MAX_HEADER_VALUE_BYTES: usize = 8_192;
const MAX_TOTAL_HEADER_BYTES: usize = 16_384;

/// Download request sent from the Chrome extension (`LofyDownload.Order`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub url: String,
    pub kind: String,
    pub option: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

impl Order {
    /// Parses and validates a JSON `Order` matching `Bridge.cs` (`JavaScriptSerializer` + `Uri.TryCreate`).
    pub fn parse(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|e| format!("Invalid JSON: {e}"))?;
        if value.is_null() {
            return Err("Invalid media URL.".to_owned());
        }
        let obj = value
            .as_object()
            .ok_or_else(|| "Invalid JSON object.".to_owned())?;

        // JavaScriptSerializer binds properties case-insensitively.
        let url_str = find_string_ci(obj, "url");
        let kind_str = find_string_ci(obj, "kind").unwrap_or_default();
        let option_str = find_string_ci(obj, "option").unwrap_or_default();

        let Some(url_val) = url_str else {
            return Err("Invalid media URL.".to_owned());
        };
        if !is_valid_order_url(&url_val) {
            return Err("Invalid media URL.".to_owned());
        }

        let allowed: &[&str] = match kind_str.as_str() {
            "Video" => &["Best", "2160", "1440", "1080", "720", "480"],
            "Audio" => &["MP3", "WAV", "M4A", "FLAC", "Opus"],
            "Image" => &["Original"],
            _ => &[],
        };
        if allowed.is_empty() || !allowed.contains(&option_str.as_str()) {
            return Err("Invalid format.".to_owned());
        }

        let mut referrer = find_string_ci(obj, "referrer")
            .or_else(|| find_string_ci(obj, "referer"))
            .filter(|r| is_valid_order_url(r));
        let title = find_string_ci(obj, "title").and_then(|t| sanitize_title(&t));
        let headers = parse_allowed_headers(obj);
        if referrer.is_none() {
            if let Some(ref_header) = headers.get("Referer") {
                if is_valid_order_url(ref_header) {
                    referrer = Some(ref_header.clone());
                }
            }
        }

        Ok(Self {
            url: url_val,
            kind: kind_str,
            option: option_str,
            referrer,
            title,
            headers,
        })
    }

    /// Returns `LofyChrome22-<UserSID>-<SessionId>` on Windows or `LofyChrome22-<uid>` on Unix.
    pub fn pipe() -> Result<String, String> {
        #[cfg(windows)]
        {
            let mut token: HANDLE = std::ptr::null_mut();
            // SAFETY: GetCurrentProcess returns a pseudo-handle; token is a valid out-pointer.
            let opened =
                unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) };
            if opened == 0 {
                return Err("Failed to open current process token.".to_owned());
            }
            let sid = read_sid_from_token(token);
            let session_id = read_session_id_from_token(token);
            // SAFETY: token was successfully opened by OpenProcessToken above.
            unsafe {
                CloseHandle(token);
            }
            Ok(format!("LofyChrome22-{}-{}", sid?, session_id?))
        }
        #[cfg(unix)]
        {
            // SAFETY: getuid takes no arguments and cannot fail.
            let uid = unsafe { libc::getuid() };
            Ok(format!("LofyChrome22-{uid}"))
        }
    }

    /// Returns `%TEMP%\LofyChrome22-<UserSID>-<SessionId>` matching `Order.Inbox`.
    pub fn inbox() -> Result<PathBuf, String> {
        Ok(std::env::temp_dir().join(Self::pipe()?))
    }

    /// Polls `inbox` for `*.job` files, matching `Order.Poll`.
    pub fn poll<F>(inbox: &Path, mut accept: F)
    where
        F: FnMut(Order) -> bool,
    {
        if !inbox.exists() {
            return;
        }
        let Ok(entries) = fs::read_dir(inbox) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_job = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("job"));
            if !is_job {
                continue;
            }
            let _ = process_job_file(&path, now, &mut accept);
        }
    }
}

fn process_job_file<F>(path: &Path, now: SystemTime, accept: &mut F) -> Result<(), ()>
where
    F: FnMut(Order) -> bool,
{
    let meta = fs::metadata(path).map_err(|_| ())?;
    let stale = meta
        .modified()
        .ok()
        .and_then(|m| now.duration_since(m).ok())
        .is_some_and(|age| age > MAX_JOB_AGE);
    if meta.len() > MAX_JOB_BYTES || stale {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    let body = fs::read_to_string(path).map_err(|_| ())?;
    let order = Order::parse(&body).map_err(|_| ())?;
    let _ = fs::remove_file(path);
    if accept(order) {
        let mut ok_path = path.as_os_str().to_os_string();
        ok_path.push(".ok");
        let _ = fs::write(PathBuf::from(ok_path), b"ok");
    }
    Ok(())
}

fn find_string_ci(obj: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    for (k, v) in obj {
        if k.eq_ignore_ascii_case(key) {
            return v.as_str().map(ToOwned::to_owned);
        }
    }
    None
}

fn find_value_ci<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a Value> {
    for (k, v) in obj {
        if k.eq_ignore_ascii_case(key) {
            return Some(v);
        }
    }
    None
}

fn sanitize_title(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn canonical_header_name(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "referer" | "referrer" => Some("Referer"),
        "origin" => Some("Origin"),
        "user-agent" => Some("User-Agent"),
        "cookie" => Some("Cookie"),
        "accept-language" => Some("Accept-Language"),
        _ => None,
    }
}

fn parse_allowed_headers(obj: &serde_json::Map<String, Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(header_obj) = find_value_ci(obj, "headers").and_then(Value::as_object) else {
        return out;
    };
    let mut total_bytes = 0usize;
    for (k, v) in header_obj {
        let Some(canon) = canonical_header_name(k) else {
            continue;
        };
        let Some(raw_val) = v.as_str() else {
            continue;
        };
        let val = raw_val.trim();
        if val.is_empty() || val.contains(['\r', '\n', '\0']) || val.len() > MAX_HEADER_VALUE_BYTES
        {
            continue;
        }
        if total_bytes + val.len() > MAX_TOTAL_HEADER_BYTES {
            continue;
        }
        if let Some(prev) = out.get(canon) {
            total_bytes = total_bytes.saturating_sub(prev.len());
        }
        total_bytes += val.len();
        out.insert(canon.to_owned(), val.to_owned());
    }
    out
}

fn is_valid_order_url(raw: &str) -> bool {
    if raw.encode_utf16().count() > 16_000 {
        return false;
    }
    if raw
        .chars()
        .any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"' | '\\'))
    {
        return false;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || has_raw_userinfo(raw) {
        return false;
    }
    parsed.host_str().is_some_and(|h| !h.is_empty())
}

fn has_raw_userinfo(raw: &str) -> bool {
    let Some((_, rest)) = raw.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority
        .rsplit_once('@')
        .is_some_and(|(userinfo, _)| !userinfo.is_empty())
}

#[cfg(windows)]
fn read_session_id_from_token(token: HANDLE) -> Result<u32, String> {
    let mut session_id: u32 = 0;
    let mut returned: u32 = 0;
    let size = u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4);
    // SAFETY: session_id is a valid 4-byte out-buffer for TokenSessionId.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenSessionId,
            (&raw mut session_id).cast(),
            size,
            &raw mut returned,
        )
    };
    if ok == 0 {
        return Err("Failed to query current Windows session id.".to_owned());
    }
    Ok(session_id)
}

#[cfg(windows)]
fn read_sid_from_token(token: HANDLE) -> Result<String, String> {
    let mut needed: u32 = 0;
    // SAFETY: Querying required buffer size with null buffer and 0 length is standard Win32 pattern.
    unsafe {
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &raw mut needed);
    }
    if needed == 0 {
        return Err("Failed to determine token user size.".to_owned());
    }

    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: buffer has exact capacity `needed` bytes and stays alive across GetTokenInformation.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            needed,
            &raw mut needed,
        )
    };
    if ok == 0 {
        return Err("Failed to read token user.".to_owned());
    }

    // SAFETY: buffer was populated with TOKEN_USER by GetTokenInformation(TokenUser).
    let sid = unsafe { (*(buffer.as_ptr().cast::<TOKEN_USER>())).User.Sid };
    let mut wide_ptr: *mut u16 = std::ptr::null_mut();
    // SAFETY: sid points inside `buffer` and `wide_ptr` receives a LocalAlloc string.
    let converted = unsafe { ConvertSidToStringSidW(sid, &raw mut wide_ptr) };
    if converted == 0 || wide_ptr.is_null() {
        return Err("Failed to format user SID.".to_owned());
    }

    // SAFETY: `wide_ptr` is NUL-terminated UTF-16 allocated by ConvertSidToStringSidW.
    let sid_string = unsafe {
        let mut len = 0usize;
        while *wide_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(wide_ptr, len);
        let s = OsString::from_wide(slice).to_string_lossy().into_owned();
        LocalFree(wide_ptr.cast());
        s
    };
    Ok(sid_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_orders() {
        let o = Order::parse(r#"{"url":"https://example.com/v","kind":"Video","option":"1080"}"#)
            .expect("valid video order");
        assert_eq!(o.url, "https://example.com/v");
        assert_eq!(o.kind, "Video");
        assert_eq!(o.option, "1080");

        assert!(
            Order::parse(r#"{"URL":"http://example.com/a","Kind":"Audio","Option":"WAV"}"#).is_ok()
        );
        assert!(Order::parse(
            r#"{"url":"https://example.com/i.png","kind":"Image","option":"Original"}"#
        )
        .is_ok());
        assert_eq!(o.referrer, None);

        let with_ref = Order::parse(
            r#"{"url":"https://cdn.example.com/v.m3u8","kind":"Video","option":"Best","referrer":"https://player.example.com/embed/1"}"#,
        )
        .expect("valid order with referrer");
        assert_eq!(
            with_ref.referrer.as_deref(),
            Some("https://player.example.com/embed/1")
        );

        let with_referer_ci = Order::parse(
            r#"{"url":"https://cdn.example.com/v.m3u8","kind":"Video","option":"Best","Referer":"https://site.example.com/watch"}"#,
        )
        .expect("valid order with case-insensitive referer");
        assert_eq!(
            with_referer_ci.referrer.as_deref(),
            Some("https://site.example.com/watch")
        );

        let with_bad_ref = Order::parse(
            r#"{"url":"https://cdn.example.com/v.m3u8","kind":"Video","option":"Best","referrer":"javascript:alert(1)"}"#,
        )
        .expect("invalid referrer ignored");
        assert_eq!(with_bad_ref.referrer, None);
        assert_eq!(with_bad_ref.title, None);
        assert!(with_bad_ref.headers.is_empty());

        let with_meta = Order::parse(
            r#"{"url":"https://cdn.example.com/master.m3u8","kind":"Video","option":"Best","title":"  Test\r\nMovie  ","headers":{"referer":"https://player.example.com/e/1","origin":"https://player.example.com","user-agent":"Mozilla/5.0 Test","cookie":"sid=abc","accept-language":"tr-TR,tr;q=0.9","x-evil":"drop","bad":"val\r\nInject: 1"}}"#,
        )
        .expect("valid order with title and headers");
        assert_eq!(with_meta.title.as_deref(), Some("TestMovie"));
        assert_eq!(
            with_meta.referrer.as_deref(),
            Some("https://player.example.com/e/1")
        );
        assert_eq!(with_meta.headers.len(), 5);
        assert_eq!(
            with_meta.headers.get("Origin").map(String::as_str),
            Some("https://player.example.com")
        );
        assert_eq!(
            with_meta.headers.get("User-Agent").map(String::as_str),
            Some("Mozilla/5.0 Test")
        );
        assert_eq!(
            with_meta.headers.get("Cookie").map(String::as_str),
            Some("sid=abc")
        );
        assert_eq!(
            with_meta.headers.get("Accept-Language").map(String::as_str),
            Some("tr-TR,tr;q=0.9")
        );
        assert!(!with_meta.headers.contains_key("x-evil"));

        let crlf_header = Order::parse(
            r#"{"url":"https://cdn.example.com/v.m3u8","kind":"Video","option":"Best","headers":{"origin":"https://ok.com\r\nX-Injected: 1"}}"#,
        )
        .expect("crlf header ignored");
        assert!(crlf_header.headers.is_empty());
    }

    #[test]
    fn rejects_invalid_urls_and_formats() {
        assert_eq!(Order::parse("null").unwrap_err(), "Invalid media URL.");
        assert_eq!(
            Order::parse(r#"{"url":"ftp://example.com/a","kind":"Video","option":"Best"}"#)
                .unwrap_err(),
            "Invalid media URL."
        );
        assert_eq!(
            Order::parse(
                r#"{"url":"https://user:pass@example.com/a","kind":"Video","option":"Best"}"#
            )
            .unwrap_err(),
            "Invalid media URL."
        );
        assert_eq!(
            Order::parse(r#"{"url":"https://example.com/a b","kind":"Video","option":"Best"}"#)
                .unwrap_err(),
            "Invalid media URL."
        );
        assert_eq!(
            Order::parse(r#"{"url":"https://example.com/a","kind":"Video","option":"999"}"#)
                .unwrap_err(),
            "Invalid format."
        );
        assert_eq!(
            Order::parse(r#"{"url":"https://example.com/a","kind":"Audio","option":"AAC"}"#)
                .unwrap_err(),
            "Invalid format."
        );
        assert_eq!(
            Order::parse(r#"{"url":"https://example.com/a","kind":"Image","option":"Best"}"#)
                .unwrap_err(),
            "Invalid format."
        );
    }

    #[test]
    fn pipe_matches_sid_session_shape() {
        let pipe = Order::pipe().expect("pipe");
        #[cfg(windows)]
        assert!(pipe.starts_with("LofyChrome22-S-1-"));
        #[cfg(unix)]
        assert!(pipe.starts_with("LofyChrome22-"));
    }

    #[test]
    fn poll_processes_and_acknowledges_jobs() {
        let dir = std::env::temp_dir().join(format!("lofy-poll-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp inbox");
        let job_path = dir.join("1.job");
        fs::write(
            &job_path,
            r#"{"url":"https://example.com/v","kind":"Video","option":"Best"}"#,
        )
        .expect("write job");

        let mut seen = Vec::new();
        Order::poll(&dir, |o| {
            seen.push(o);
            true
        });
        assert_eq!(seen.len(), 1);
        assert!(!job_path.exists());
        assert!(dir.join("1.job.ok").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
