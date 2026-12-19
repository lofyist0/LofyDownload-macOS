use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use chrono::Local;
use regex::Regex;
use url::Url;

use crate::fs_util::{finish_file, valid_url};
use crate::job::{CancelToken, Job};

pub const MAX_HTML_BYTES: usize = 2_000_000;
pub const MAX_IMAGE_BYTES: usize = 52_428_800;

fn meta_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)<meta\s[^>]*>").expect("meta tag regex"))
}

fn meta_attr_name_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:property|name)\s*=\s*['"](?:og:image|twitter:image)['"]"#)
            .expect("meta attr name regex")
    })
}

fn meta_content_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)content\s*=\s*['"]([^'"]+)"#).expect("meta content regex"))
}

/// Inspects magic bytes and returns `"jpg"`, `"png"`, `"gif"`, or `"webp"`, matching `Core.Download`.
pub fn detect_image_ext(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.len() < 12 {
        return Err("Empty image.".to_owned());
    }
    if bytes[0] == 255 && bytes[1] == 216 && bytes[2] == 255 {
        return Ok("jpg");
    }
    if bytes[0] == 137 && &bytes[1..4] == b"PNG" {
        return Ok("png");
    }
    if &bytes[..4] == b"GIF8" {
        return Ok("gif");
    }
    if &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok("webp");
    }
    Err("Use a JPEG, PNG, WebP or GIF link.".to_owned())
}

/// Extracts and resolves `og:image` or `twitter:image` from an HTML document (`Core.Download`).
pub fn extract_preview_image_url(html: &str, base_url: &str) -> Option<String> {
    let base = Url::parse(base_url).ok()?;
    for tag in meta_tag_regex().find_iter(html) {
        let tag_str = tag.as_str();
        if !meta_attr_name_regex().is_match(tag_str) {
            continue;
        }
        let Some(cap) = meta_content_regex().captures(tag_str) else {
            continue;
        };
        let raw_content = cap.get(1)?.as_str();
        let decoded = html_escape::decode_html_entities(raw_content);
        if let Ok(resolved) = base.join(decoded.as_ref()) {
            let candidate = resolved.to_string();
            if valid_url(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Downloads a direct image or `og:image`/`twitter:image` preview (`Core.Download` image branch).
pub fn download_image(job: &Job, cancel: &CancelToken) -> Result<PathBuf, String> {
    download_image_with_max(job, cancel, MAX_IMAGE_BYTES)
}

/// Same as `download_image` with a configurable byte cap (useful in integration tests).
pub fn download_image_with_max(
    job: &Job,
    cancel: &CancelToken,
    max_image_bytes: usize,
) -> Result<PathBuf, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build();
    let mut current_url = job.url.clone();

    for i in 0..2 {
        if cancel.is_cancelled() {
            return Err("Cancelled".to_owned());
        }
        let mut req = agent
            .get(&current_url)
            .set("User-Agent", "Mozilla/5.0 LofyDownloader/1.0");
        if let Some(ref_url) = &job.referrer {
            if valid_url(ref_url) {
                req = req.set("Referer", ref_url);
            }
        }
        let response = req.call().map_err(|e| e.to_string())?;
        let final_url = response.get_url().to_owned();
        let media_type = response
            .header("Content-Type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        if i == 0 && media_type == "text/html" {
            let mut reader = response.into_reader();
            let html_bytes = read_up_to(&mut reader, MAX_HTML_BYTES, cancel)?;
            let html = String::from_utf8_lossy(&html_bytes);
            let link = extract_preview_image_url(&html, &final_url)
                .ok_or_else(|| "No public preview found. Paste a direct image link.".to_owned())?;
            current_url = link;
            continue;
        }

        let mut reader = response.into_reader();
        let mut buf = [0u8; 65_536];
        let mut bytes = Vec::new();
        loop {
            if cancel.is_cancelled() {
                return Err("Cancelled".to_owned());
            }
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            if bytes.len() + n > max_image_bytes {
                return Err("Image exceeds 50 MB.".to_owned());
            }
            bytes.extend_from_slice(&buf[..n]);
        }

        let ext = detect_image_ext(&bytes)?;
        if cancel.is_cancelled() {
            return Err("Cancelled".to_owned());
        }

        let temp = job.folder.join(format!("{}.tmp", job.id));
        {
            let mut f = File::create(&temp).map_err(|e| e.to_string())?;
            f.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let target_name = format!("Lofy-{stamp}.{ext}");
        match finish_file(&temp, &job.folder, &target_name) {
            Ok(final_path) => return Ok(final_path),
            Err(err) => {
                let _ = fs::remove_file(&temp);
                return Err(err.to_string());
            }
        }
    }

    Err("Image unavailable.".to_owned())
}

fn read_up_to(
    reader: &mut dyn Read,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Vec<u8>, String> {
    let mut buf = [0u8; 16_384];
    let mut out = Vec::new();
    while out.len() < limit {
        if cancel.is_cancelled() {
            return Err("Cancelled".to_owned());
        }
        let remaining = limit - out.len();
        let chunk = remaining.min(buf.len());
        let n = reader.read(&mut buf[..chunk]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_magic_image_headers() {
        assert_eq!(detect_image_ext(&[0u8; 5]).unwrap_err(), "Empty image.");
        assert_eq!(
            detect_image_ext(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap(),
            "jpg"
        );
        assert_eq!(
            detect_image_ext(&[137, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0]).unwrap(),
            "png"
        );
        assert_eq!(detect_image_ext(b"GIF89a000000").unwrap(), "gif");
        assert_eq!(detect_image_ext(b"RIFF1234WEBP").unwrap(), "webp");
        assert_eq!(
            detect_image_ext(b"RIFF1234WAVE").unwrap_err(),
            "Use a JPEG, PNG, WebP or GIF link."
        );
    }

    #[test]
    fn extracts_og_and_twitter_preview_urls() {
        let html = r#"<html><head><meta property="og:image" content="/assets/pic.png?a=1&amp;b=2"></head></html>"#;
        assert_eq!(
            extract_preview_image_url(html, "https://example.com/post/1"),
            Some("https://example.com/assets/pic.png?a=1&b=2".to_owned())
        );

        let twitter = r#"<meta name='twitter:image' content='https://cdn.example.com/x.jpg'>"#;
        assert_eq!(
            extract_preview_image_url(twitter, "https://example.com/"),
            Some("https://cdn.example.com/x.jpg".to_owned())
        );

        assert_eq!(
            extract_preview_image_url(
                "<html><meta name='description' content='hi'></html>",
                "https://example.com/"
            ),
            None
        );
    }
}
