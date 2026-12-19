use std::fs::{self, OpenOptions};
use std::io;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use url::Url;
#[cfg(windows)]
use windows_sys::Win32::Foundation::GetLastError;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

#[cfg(windows)]
const ERROR_FILE_EXISTS: u32 = 80;
#[cfg(windows)]
const ERROR_ALREADY_EXISTS: u32 = 183;
#[cfg(windows)]
const ERROR_NOT_SAME_DEVICE: u32 = 17;

/// Returns the platform-standard `LofyDownload` app data directory (`Core.Home`).
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        match std::env::var_os("LOCALAPPDATA") {
            Some(dir) => PathBuf::from(dir).join("LofyDownload"),
            None => PathBuf::from("LofyDownload"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match std::env::var_os("HOME") {
            Some(dir) => PathBuf::from(dir)
                .join("Library")
                .join("Application Support")
                .join("LofyDownload"),
            None => PathBuf::from("LofyDownload"),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
            })
            .map(|dir| dir.join("LofyDownload"))
            .unwrap_or_else(|| PathBuf::from("LofyDownload"))
    }
}

/// Validates an HTTP or HTTPS URL with no userinfo, matching `Core.Valid`.
pub fn valid_url(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || has_raw_userinfo(trimmed) {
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
fn to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Atomically writes UTF-8 (without BOM) to `path`, matching `Core.Write`.
pub fn atomic_write(path: &Path, body: &str) -> io::Result<()> {
    let mut temp_os = path.as_os_str().to_os_string();
    temp_os.push(".tmp");
    let temp = PathBuf::from(temp_os);
    fs::write(&temp, body.as_bytes())?;

    #[cfg(windows)]
    {
        let src_w = to_wide_null(&temp);
        let dst_w = to_wide_null(path);
        // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers that outlive the call.
        let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
        if ok == 0 {
            let err = io::Error::last_os_error();
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
    }
    #[cfg(not(windows))]
    {
        if let Err(err) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
    }
    Ok(())
}

/// Splits `name` into `(stem, extension)` matching `.NET Path.GetFileNameWithoutExtension`
/// and `Path.GetExtension` (for a bare filename with no directory separators).
pub fn dotnet_split_ext(name: &str) -> (&str, &str) {
    let Some(dot_idx) = name.rfind('.') else {
        return (name, "");
    };
    if dot_idx == name.len() - 1 {
        // .NET Path.GetExtension("foo.") == "", Path.GetFileNameWithoutExtension("foo.") == "foo"
        return (&name[..dot_idx], "");
    }
    (&name[..dot_idx], &name[dot_idx..])
}

fn utf16_prefix(s: &str, max_units: usize) -> &str {
    let mut units = 0usize;
    let mut end = 0usize;
    for (idx, ch) in s.char_indices() {
        let next = units + ch.len_utf16();
        if next > max_units {
            break;
        }
        units = next;
        end = idx + ch.len_utf8();
    }
    &s[..end]
}

fn reserved_name_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)")
            .expect("valid reserved name regex")
    })
}

/// Sanitizes a file name matching `Core.SafeName`.
pub fn safe_name(s: &str) -> String {
    let replaced: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\x00'..='\x1f' => '_',
            other => other,
        })
        .collect();
    let mut clean = replaced.trim().trim_end_matches('.').to_owned();
    if reserved_name_regex().is_match(&clean) {
        clean.insert(0, '_');
    }
    if clean.encode_utf16().count() > 150 {
        let ext = dotnet_split_ext(&clean).1;
        let head = utf16_prefix(&clean, 120);
        let tail = utf16_prefix(ext, 20);
        clean = format!("{head}{tail}");
    }
    if clean.trim().is_empty() {
        "download".to_owned()
    } else {
        clean
    }
}

/// Moves `src` into `directory` under `name`, appending ` (1)`, ` (2)`, ... on collision
/// without ever overwriting an existing destination file (`Core.FinishFile`).
pub fn finish_file(src: &Path, directory: &Path, name: &str) -> io::Result<PathBuf> {
    let (stem, ext) = dotnet_split_ext(name);
    for i in 0u32.. {
        let candidate_name = if i == 0 {
            name.to_owned()
        } else {
            format!("{stem} ({i}){ext}")
        };
        let candidate = directory.join(candidate_name);

        #[cfg(windows)]
        {
            let src_w = to_wide_null(src);
            let dst_w = to_wide_null(&candidate);
            // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers that outlive the call;
            // flags == 0 never overwrites an existing file.
            let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), 0) };
            if ok != 0 {
                return Ok(candidate);
            }
            // SAFETY: Called immediately after failing Win32 MoveFileExW on the same thread.
            let code = unsafe { GetLastError() };
            if code == ERROR_ALREADY_EXISTS || code == ERROR_FILE_EXISTS {
                continue;
            }
            if code == ERROR_NOT_SAME_DEVICE {
                match copy_new_and_remove(src, &candidate) {
                    Ok(()) => return Ok(candidate),
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(err) => return Err(err),
                }
            }
            let err = io::Error::from_raw_os_error(code as i32);
            if !candidate.exists() {
                return Err(err);
            }
        }

        #[cfg(not(windows))]
        {
            match fs::hard_link(src, &candidate) {
                Ok(()) => {
                    let _ = fs::remove_file(src);
                    return Ok(candidate);
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => match copy_new_and_remove(src, &candidate) {
                    Ok(()) => return Ok(candidate),
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(err) => return Err(err),
                },
            }
        }
    }
    unreachable!("u32 counter covers all practical collisions")
}

fn copy_new_and_remove(src: &Path, candidate: &Path) -> io::Result<()> {
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(candidate)?;
    let mut input = fs::File::open(src)?;
    io::copy(&mut input, &mut dst)?;
    drop(input);
    drop(dst);
    fs::remove_file(src)
}

/// Searches standard LofyDownloader tool folders and `PATH` for `exe` (`Core.FindTool`).
pub fn find_tool(exe: &str) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(current) = std::env::current_exe() {
            if let Some(parent) = current.parent() {
                dirs.push(parent.to_path_buf());
            }
        }
        let home = home_dir();
        dirs.push(home.join("tools"));
        if let Some(parent) = home.parent() {
            dirs.push(parent.join("Microsoft").join("WinGet").join("Links"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let pf_path = PathBuf::from(pf);
            dirs.push(pf_path.join("nodejs"));
            dirs.push(pf_path.join("WinGet").join("Links"));
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for segment in path_var.to_string_lossy().split(';') {
                let trimmed = segment.trim().trim_matches('"');
                if !trimmed.is_empty() {
                    dirs.push(PathBuf::from(trimmed));
                }
            }
        }
        find_tool_in_dirs(exe, &dirs)
    }
    #[cfg(not(windows))]
    {
        let tool_name = exe.strip_suffix(".exe").unwrap_or(exe);
        if let Ok(current) = std::env::current_exe() {
            if let Some(parent) = current.parent() {
                dirs.push(parent.to_path_buf());
                if let Some(contents) = parent.parent() {
                    dirs.push(contents.join("Resources").join("bin"));
                }
            }
        }
        dirs.push(home_dir().join("tools"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/local/bin"));
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".deno").join("bin"));
            dirs.push(home.join(".local").join("bin"));
            dirs.push(home.join(".nvm").join("current").join("bin"));
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for segment in path_var.to_string_lossy().split(':') {
                let trimmed = segment.trim().trim_matches('"');
                if !trimmed.is_empty() {
                    dirs.push(PathBuf::from(trimmed));
                }
            }
        }
        find_tool_in_dirs(tool_name, &dirs)
    }
}

/// Searches the provided ordered directory list for `exe`, returning the first full path found.
pub fn find_tool_in_dirs(exe: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let trimmed = dir.to_string_lossy();
        let trimmed = trimmed.trim().trim_matches('"');
        if trimmed.is_empty() {
            continue;
        }
        let candidate = Path::new(trimmed).join(exe);
        if candidate.is_file() {
            return std::path::absolute(&candidate).ok().or(Some(candidate));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_urls_like_core_valid() {
        assert!(valid_url("https://example.com/watch?v=1"));
        assert!(valid_url("http://example.com"));
        assert!(valid_url("https://@example.com/a"));
        assert!(!valid_url("https://:@example.com/a"));
        assert!(!valid_url("https://user:pass@example.com/a"));
        assert!(!valid_url("ftp://example.com/a"));
        assert!(!valid_url("not a url"));
        assert!(!valid_url(""));
    }

    #[test]
    fn sanitizes_filenames_like_safe_name() {
        assert_eq!(
            safe_name("hello<world>:test?.mp4"),
            "hello_world__test_.mp4"
        );
        assert_eq!(safe_name("CON"), "_CON");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("lpt9.mp4"), "_lpt9.mp4");
        assert_eq!(safe_name("   ...  "), "download");
        assert_eq!(safe_name("file..."), "file");
        let long = format!("{}.mp4", "a".repeat(160));
        let sn = safe_name(&long);
        assert_eq!(sn.len(), 124);
        assert!(sn.ends_with(".mp4"));
    }

    #[test]
    fn splits_dotnet_extensions() {
        assert_eq!(dotnet_split_ext("video.mp4"), ("video", ".mp4"));
        assert_eq!(dotnet_split_ext(".bashrc"), ("", ".bashrc"));
        assert_eq!(dotnet_split_ext("noext"), ("noext", ""));
        assert_eq!(dotnet_split_ext("foo."), ("foo", ""));
    }

    #[test]
    fn atomic_write_and_finish_file_collision_handling() {
        let dir = std::env::temp_dir().join(format!("lofy-fs-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let cfg = dir.join("pref.txt");
        atomic_write(&cfg, "first").unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "first");
        atomic_write(&cfg, "second").unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "second");

        let s1 = dir.join("s1.tmp");
        let s2 = dir.join("s2.tmp");
        fs::write(&s1, b"one").unwrap();
        fs::write(&s2, b"two").unwrap();
        let p1 = finish_file(&s1, &dir, "clip.mp4").unwrap();
        let p2 = finish_file(&s2, &dir, "clip.mp4").unwrap();
        assert_eq!(p1.file_name().unwrap(), "clip.mp4");
        assert_eq!(p2.file_name().unwrap(), "clip (1).mp4");
        assert_eq!(fs::read(&p1).unwrap(), b"one");
        assert_eq!(fs::read(&p2).unwrap(), b"two");

        let _ = fs::remove_dir_all(&dir);
    }
}
