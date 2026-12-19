use std::cmp::Ordering;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use regex::Regex;
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::signature::Verifier;
use rsa::{BigUint, RsaPublicKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::channel;

const MAX_RELEASE_JSON_BYTES: u64 = 32_768;
const MAX_RELEASE_SETUP_BYTES: u64 = 180_000_000;

/// GitHub release manifest matching `LofyDownload.ReleaseNote` (`Updates.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseNote {
    pub version: String,
    pub sha256: String,
    pub signature: String,
    pub notes: String,
}

fn version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}$").expect("version regex"))
}

fn sha256_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9a-f]{64}$").expect("sha256 regex"))
}

fn repo_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9_-][A-Za-z0-9_.-]{0,99}$")
            .expect("repo regex")
    })
}

fn find_string_ci(obj: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    for (k, v) in obj {
        if k.eq_ignore_ascii_case(key) {
            return v.as_str().map(ToOwned::to_owned);
        }
    }
    None
}

impl ReleaseNote {
    /// Parses a `ReleaseNote` JSON payload using case-insensitive field names (`JavaScriptSerializer`).
    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let obj = value
            .as_object()
            .ok_or_else(|| "Invalid update signature.".to_owned())?;
        Ok(Self {
            version: find_string_ci(obj, "version").unwrap_or_default(),
            sha256: find_string_ci(obj, "sha256").unwrap_or_default(),
            signature: find_string_ci(obj, "signature").unwrap_or_default(),
            notes: find_string_ci(obj, "notes").unwrap_or_default(),
        })
    }

    /// Canonical signed byte payload (`ReleaseNote.Data`).
    pub fn data(&self) -> Vec<u8> {
        format!(
            "LofyDownload/Windows/x64\n{}\n{}\n{}",
            self.version, self.sha256, self.notes
        )
        .into_bytes()
    }

    /// Streaming lowercase hex SHA-256 digest (`ReleaseNote.Hash`).
    pub fn hash<R: Read + ?Sized>(reader: &mut R) -> io::Result<String> {
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65_536];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        Ok(hex)
    }

    /// Verifies `version`, `sha256`, `notes` length, and PKCS#1 v1.5 RSA-SHA256 signature against `<RSAKeyValue>`.
    pub fn verify(&self, xml_key: &str) -> bool {
        if !version_regex().is_match(&self.version)
            || !sha256_regex().is_match(&self.sha256)
            || self.notes.encode_utf16().count() > 4000
        {
            return false;
        }
        let Ok(sig_bytes) = STANDARD.decode(self.signature.trim()) else {
            return false;
        };
        let Ok(sig) = Signature::try_from(sig_bytes.as_slice()) else {
            return false;
        };
        let Some(pub_key) = parse_rsa_xml_key(xml_key) else {
            return false;
        };
        let verifying_key = VerifyingKey::<Sha256>::new(pub_key);
        verifying_key.verify(&self.data(), &sig).is_ok()
    }

    /// Validates `owner/repo` syntax matching `ReleaseNote.ValidRepo`.
    pub fn valid_repo(repo: &str) -> bool {
        repo_regex().is_match(repo)
    }

    /// Fetches `address` over HTTPS (max 6 redirects, `no-cache, no-store`), enforcing `max` bytes.
    pub fn fetch(address: &str, dst: &mut dyn Write, max: u64) -> Result<(), String> {
        Self::fetch_with_policy(address, dst, max, true)
    }

    /// Fetches `address`, optionally requiring HTTPS on the final URL (false only for loopback tests).
    pub fn fetch_with_policy(
        address: &str,
        dst: &mut dyn Write,
        max: u64,
        require_https: bool,
    ) -> Result<(), String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .redirects(6)
            .build();
        let ua = format!("LofyDownloader/{}", channel::VERSION);
        let response = agent
            .get(address)
            .set("User-Agent", &ua)
            .set("Cache-Control", "no-cache, no-store")
            .call()
            .map_err(|err| match err {
                ureq::Error::Status(_, _) => "Unexpected release response.".to_owned(),
                ureq::Error::Transport(t) => t.to_string(),
            })?;

        if (require_https && !response.get_url().starts_with("https://"))
            || response.status() != 200
        {
            return Err("Unexpected release response.".to_owned());
        }
        if let Some(cl) = response
            .header("Content-Length")
            .and_then(|s| s.trim().parse::<u64>().ok())
        {
            if cl > max {
                return Err("Unexpected release response.".to_owned());
            }
        }

        let mut reader = response.into_reader();
        let mut buf = [0u8; 65_536];
        let mut total: u64 = 0;
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > max {
                return Err("Release too large.".to_owned());
            }
            dst.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Fetches and signature-verifies `lofy.json` from `repo` (`ReleaseNote.Read`).
    pub fn read(repo: &str) -> Result<Self, String> {
        let url = format!("https://github.com/{repo}/releases/latest/download/lofy.json");
        let mut buf = Vec::new();
        Self::fetch(&url, &mut buf, MAX_RELEASE_JSON_BYTES)?;
        let raw = String::from_utf8(buf).map_err(|_| "Invalid update signature.".to_owned())?;
        let note = Self::from_json(&raw).map_err(|_| "Invalid update signature.".to_owned())?;
        if !note.verify(channel::KEY) {
            return Err("Invalid update signature.".to_owned());
        }
        Ok(note)
    }

    /// Downloads `LofyDownload-Setup.exe` into a new `target` file and verifies SHA-256 (`ReleaseNote.Download`).
    pub fn download(&self, repo: &str, target: &Path) -> Result<(), String> {
        let url = format!(
            "https://github.com/{repo}/releases/download/v{}/LofyDownload-Setup.exe",
            self.version
        );
        let mut file = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(target)
            .map_err(|e| e.to_string())?;
        Self::fetch(&url, &mut file, MAX_RELEASE_SETUP_BYTES)?;
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        let mut reader = std::fs::File::open(target).map_err(|e| e.to_string())?;
        let actual = Self::hash(&mut reader).map_err(|e| e.to_string())?;
        if actual != self.sha256 {
            return Err("Update checksum failed.".to_owned());
        }
        Ok(())
    }
}

/// Metadata from the GitHub Releases API for non-Windows update checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacReleaseInfo {
    pub version: String,
    pub notes: String,
    pub html_url: String,
}

/// Fetches the latest GitHub Release tag, notes, and page URL for `repo`.
pub fn fetch_latest_github_release(repo: &str) -> Result<MacReleaseInfo, String> {
    if !ReleaseNote::valid_repo(repo) {
        return Err("Invalid repository name.".to_owned());
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .redirects(4)
        .build();
    let ua = format!("LofyDownloader/{}", channel::VERSION);
    let response = agent
        .get(&url)
        .set("User-Agent", &ua)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| match err {
            ureq::Error::Status(404, _) => "No macOS release published yet.".to_owned(),
            ureq::Error::Status(_, _) => "Unexpected release response.".to_owned(),
            ureq::Error::Transport(t) => t.to_string(),
        })?;
    let body = response.into_string().map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let obj = value
        .as_object()
        .ok_or_else(|| "Unexpected release response.".to_owned())?;
    let tag = find_string_ci(obj, "tag_name").unwrap_or_default();
    let version = tag.trim_start_matches(['v', 'V']).trim().to_owned();
    if !version_regex().is_match(&version) {
        return Err("Unexpected release version.".to_owned());
    }
    let notes = find_string_ci(obj, "body").unwrap_or_default();
    let html_url = find_string_ci(obj, "html_url")
        .filter(|u| u.starts_with("https://github.com/"))
        .unwrap_or_else(|| format!("https://github.com/{repo}/releases/tag/v{version}"));
    Ok(MacReleaseInfo {
        version,
        notes,
        html_url,
    })
}

/// Compares two dotted version strings numerically like `System.Version`.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let pa: Vec<u32> = a
        .split('.')
        .map(|p| p.parse::<u32>())
        .collect::<Result<_, _>>()
        .ok()?;
    let pb: Vec<u32> = b
        .split('.')
        .map(|p| p.parse::<u32>())
        .collect::<Result<_, _>>()
        .ok()?;
    if pa.len() < 2 || pb.len() < 2 || pa.len() > 4 || pb.len() > 4 {
        return None;
    }
    let len = pa.len().max(pb.len());
    for i in 0..len {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        match va.cmp(&vb) {
            Ordering::Equal => continue,
            non_eq => return Some(non_eq),
        }
    }
    Some(Ordering::Equal)
}

fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim())
}

pub fn parse_rsa_xml_key(xml: &str) -> Option<RsaPublicKey> {
    let modulus_b64 = extract_xml_tag(xml, "Modulus")?;
    let exponent_b64 = extract_xml_tag(xml, "Exponent")?;
    let mod_bytes = STANDARD.decode(modulus_b64).ok()?;
    let exp_bytes = STANDARD.decode(exponent_b64).ok()?;
    let n = BigUint::from_bytes_be(&mod_bytes);
    let e = BigUint::from_bytes_be(&exp_bytes);
    RsaPublicKey::new(n, e).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_embedded_channel_rsa_key() {
        assert!(parse_rsa_xml_key(channel::KEY).is_some());
    }

    #[test]
    fn validates_repo_and_versions() {
        assert!(ReleaseNote::valid_repo("lofyist0/LofyDownload-Releases"));
        assert!(ReleaseNote::valid_repo("a/b.c_d-1"));
        assert!(!ReleaseNote::valid_repo("-bad/repo"));
        assert!(!ReleaseNote::valid_repo("owner/"));
        assert!(!ReleaseNote::valid_repo("owner/repo/extra"));

        assert_eq!(compare_versions("2.8.7", "2.8.7"), Some(Ordering::Equal));
        assert_eq!(compare_versions("2.9.0", "2.8.7"), Some(Ordering::Greater));
        assert_eq!(compare_versions("2.8.6", "2.8.7"), Some(Ordering::Less));
    }

    #[test]
    fn hashes_streams_and_rejects_bad_note_fields() {
        let digest = ReleaseNote::hash(&mut Cursor::new(b"abc")).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let bad = ReleaseNote {
            version: "2.8.7-beta".to_owned(),
            sha256: "0".repeat(64),
            signature: "AAAA".to_owned(),
            notes: "ok".to_owned(),
        };
        assert!(!bad.verify(channel::KEY));
    }
}
