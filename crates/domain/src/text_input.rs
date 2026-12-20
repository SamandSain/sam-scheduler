//! One reader for every JSON or text file SAM reads. Windows PowerShell saves text as UTF-8 with a
//! byte-order mark (`Set-Content -Encoding UTF8`) or as UTF-16 with one (`>` and `Out-File` in Windows PowerShell 5.1);
//! both are accepted everywhere, so a file saved by any editor on Windows reads the same as plain UTF-8.
use std::borrow::Cow;

/// The bytes of a text file as plain UTF-8: a UTF-8 byte-order mark is removed and UTF-16 (either byte order, with its
/// byte-order mark) is converted. Bytes with no byte-order mark are returned as they are.
pub fn utf8_bytes(bytes: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Ok(Cow::Borrowed(rest));
    }
    let little = bytes.starts_with(&[0xFF, 0xFE]);
    if little || bytes.starts_with(&[0xFE, 0xFF]) {
        let body = &bytes[2..];
        if body.len() % 2 != 0 {
            return Err("The file is saved as UTF-16 but is cut off in the middle of a character. Save it again as UTF-8.".into());
        }
        let units: Vec<u16> = body
.chunks_exact(2)
.map(|pair| if little { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) })
.collect();
        let text = String::from_utf16(&units).map_err(|_| "The file is saved as UTF-16 but holds text that is not valid. Save it again as UTF-8.".to_owned())?;
        return Ok(Cow::Owned(text.into_bytes()));
    }
    Ok(Cow::Borrowed(bytes))
}

/// The text of a text file: `utf8_bytes`, then read as UTF-8.
pub fn text(bytes: &[u8]) -> Result<String, String> {
    let plain = utf8_bytes(bytes)?;
    String::from_utf8(plain.into_owned()).map_err(|_| "The file is not UTF-8 text. Save it as UTF-8 (a byte-order mark is fine).".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_and_utf16_files_with_a_byte_order_mark_read_as_plain_text() {
        let plain = "{\"name\":\"caf\u{e9}\"}";
        assert_eq!(text(plain.as_bytes()).unwrap(), plain);
        let mut utf8 = vec![0xEF, 0xBB, 0xBF];
        utf8.extend_from_slice(plain.as_bytes());
        assert_eq!(text(&utf8).unwrap(), plain);
        let mut little = vec![0xFF, 0xFE];
        little.extend(plain.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(text(&little).unwrap(), plain);
        let mut big = vec![0xFE, 0xFF];
        big.extend(plain.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(text(&big).unwrap(), plain);
        assert!(utf8_bytes(&[0xFF, 0xFE, 0x41]).is_err());
    }
}
