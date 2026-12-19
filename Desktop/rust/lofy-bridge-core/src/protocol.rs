use std::io::{self, ErrorKind, Read, Write};

use serde::Serialize;
#[cfg(windows)]
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

const MAX_FRAME_BYTES: i32 = 65_536;

#[derive(Serialize)]
struct ReplyPayload<'a> {
    ok: bool,
    message: &'a str,
    appearance: [i32; 2],
}

/// Returns the `.NET BinaryReader` EOF message matching the active Windows UI language.
fn eof_message() -> &'static str {
    #[cfg(windows)]
    {
        // SAFETY: GetUserDefaultUILanguage takes no arguments and returns a LANGID.
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary_lang = lang_id & 0x03ff;
        if primary_lang == 0x1f {
            // Turkish (LANG_TURKISH)
            return "Akış sonunun ötesinde okuma yapılamaz.";
        }
    }
    "Unable to read beyond the end of the stream."
}

/// Reads one Chrome Native Messaging frame (4-byte little-endian length prefix + UTF-8 payload).
pub fn read_frame<R: Read + ?Sized>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    if let Err(err) = reader.read_exact(&mut len_buf) {
        if err.kind() == ErrorKind::UnexpectedEof {
            return Err(eof_message().to_owned());
        }
        return Err(err.to_string());
    }
    let len = i32::from_le_bytes(len_buf);
    if !(1..=MAX_FRAME_BYTES).contains(&len) {
        return Err("Invalid request.".to_owned());
    }
    let target = len as usize;
    let mut payload = vec![0u8; target];
    let mut read_total = 0usize;
    while read_total < target {
        match reader.read(&mut payload[read_total..]) {
            Ok(0) => return Err("Incomplete request.".to_owned()),
            Ok(n) => read_total += n,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(payload)
}

/// Writes one Chrome Native Messaging reply frame matching `Host.Reply`.
pub fn write_reply<W: Write + ?Sized>(
    writer: &mut W,
    ok: bool,
    message: &str,
    appearance: [i32; 2],
) -> io::Result<()> {
    let payload = ReplyPayload {
        ok,
        message,
        appearance,
    };
    let json = serde_json::to_vec(&payload).map_err(io::Error::other)?;
    let len = u32::try_from(json.len()).map_err(io::Error::other)?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&json)?;
    writer.flush()
}

/// Matches `json == "\"ping\""` or `^\s*\{\s*"type"\s*:\s*"appearance"\s*\}\s*$`.
pub fn is_ping_or_appearance(json: &str) -> bool {
    if json == "\"ping\"" {
        return true;
    }
    is_type_message(json, "appearance")
}

/// Matches `^\s*\{\s*"type"\s*:\s*"version"\s*\}\s*$`.
pub fn is_version_query(json: &str) -> bool {
    is_type_message(json, "version")
}

fn is_type_message(json: &str, expected: &str) -> bool {
    let trimmed = json.trim();
    let Some(inner) = trimmed.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return false;
    };
    let Some((key, val)) = inner.split_once(':') else {
        return false;
    };
    key.trim() == "\"type\"" && val.trim() == format!("\"{expected}\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn recognizes_ping_and_appearance() {
        assert!(is_ping_or_appearance("\"ping\""));
        assert!(is_ping_or_appearance(r#"{"type":"appearance"}"#));
        assert!(is_ping_or_appearance(
            " \n\t { \t \"type\" : \"appearance\" } \r\n "
        ));
        assert!(!is_ping_or_appearance(" \"ping\" "));
        assert!(!is_ping_or_appearance(r#"{"type":"other"}"#));
        assert!(!is_ping_or_appearance(r#"{"type":"appearance","x":1}"#));
        assert!(is_version_query(r#"{"type":"version"}"#));
        assert!(is_version_query(" \n { \"type\" : \"version\" } \r\n "));
        assert!(!is_version_query(r#"{"type":"appearance"}"#));
        assert!(!is_version_query(r#"{"type":"version","x":1}"#));
    }

    #[test]
    fn reads_and_validates_frames() {
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert!(read_frame(&mut empty).is_err());

        let mut zero = Cursor::new(0i32.to_le_bytes());
        assert_eq!(read_frame(&mut zero).unwrap_err(), "Invalid request.");

        let mut huge = Cursor::new(65_537i32.to_le_bytes());
        assert_eq!(read_frame(&mut huge).unwrap_err(), "Invalid request.");

        let mut truncated = Cursor::new([10, 0, 0, 0, b'a', b'b']);
        assert_eq!(
            read_frame(&mut truncated).unwrap_err(),
            "Incomplete request."
        );

        let mut ok_input = Cursor::new([6, 0, 0, 0, b'"', b'p', b'i', b'n', b'g', b'"']);
        assert_eq!(read_frame(&mut ok_input).unwrap(), b"\"ping\"");
    }

    #[test]
    fn writes_reply_frame() {
        let mut out = Vec::new();
        write_reply(&mut out, true, "Bridge connected", [0, -1]).expect("write");
        let len = u32::from_le_bytes(out[..4].try_into().unwrap()) as usize;
        assert_eq!(len, out.len() - 4);
        assert_eq!(
            std::str::from_utf8(&out[4..]).unwrap(),
            r#"{"ok":true,"message":"Bridge connected","appearance":[0,-1]}"#
        );
    }
}
