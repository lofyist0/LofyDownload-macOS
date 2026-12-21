use std::fs;
use std::path::{Path, PathBuf};

/// Maximum valid theme/accent index (`0..=8` anime, `9` classic, `10..=16` ColorHunt).
pub const MAX_THEME_INDEX: i32 = 16;

/// Returns the platform-standard `LofyDownload/appearance.txt` path when available.
pub fn default_appearance_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|dir| {
            PathBuf::from(dir)
                .join("LofyDownload")
                .join("appearance.txt")
        })
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join("Library")
                .join("Application Support")
                .join("LofyDownload")
                .join("appearance.txt")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|dir| dir.join("LofyDownload").join("appearance.txt"))
    }
}

/// Reads `[theme, accent]` from `%LOCALAPPDATA%\LofyDownload\appearance.txt`,
/// falling back to `[0, -1]` on any missing file or parse/range error.
pub fn read_appearance() -> [i32; 2] {
    match default_appearance_path() {
        Some(path) => read_appearance_from(&path),
        None => [0, -1],
    }
}

/// Reads `[theme, accent]` from the given file path, falling back to `[0, -1]`.
pub fn read_appearance_from(path: &Path) -> [i32; 2] {
    let Ok(raw) = fs::read_to_string(path) else {
        return [0, -1];
    };
    parse_appearance(&raw)
}

fn parse_appearance(raw: &str) -> [i32; 2] {
    let cleaned = raw.trim_start_matches('\u{feff}');
    let mut parts = cleaned.split(',');
    let (Some(first), Some(second)) = (parts.next(), parts.next()) else {
        return [0, -1];
    };
    let Ok(theme) = first.trim().parse::<i32>() else {
        return [0, -1];
    };
    let Ok(accent) = second.trim().parse::<i32>() else {
        return [0, -1];
    };
    if (0..=MAX_THEME_INDEX).contains(&theme) && (-1..=MAX_THEME_INDEX).contains(&accent) {
        [theme, accent]
    } else {
        [0, -1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_invalid_appearance() {
        assert_eq!(parse_appearance("3,6"), [3, 6]);
        assert_eq!(parse_appearance("\u{feff} 9 , -1 \r\n"), [9, -1]);
        assert_eq!(parse_appearance("0,-1"), [0, -1]);
        assert_eq!(parse_appearance("10,-1"), [10, -1]);
        assert_eq!(parse_appearance("16,12"), [16, 12]);
        assert_eq!(parse_appearance("17,0"), [0, -1]);
        assert_eq!(parse_appearance("0,-2"), [0, -1]);
        assert_eq!(parse_appearance("0,17"), [0, -1]);
        assert_eq!(parse_appearance("bad"), [0, -1]);
        assert_eq!(parse_appearance(""), [0, -1]);
    }
}
