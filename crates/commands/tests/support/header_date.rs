//! tfR2: the source-preserving schedule export writes the ERMHDR line the way the standard behaviour does, with the export day
//! in its date field (schemacov3, deliberate), where the retained source keeps the date of the file it came from. Tests
//! that say "the unchanged project writes the original packet" therefore compare the bytes without that one field.
#![allow(dead_code)]

/// The bytes with the date field (third) of the ERMHDR line blanked; every other byte is kept.
pub fn undated(bytes: &[u8]) -> Vec<u8> {
    if !bytes.starts_with(b"ERMHDR\t") {
        return bytes.to_vec();
    }
    let end = bytes.iter().position(|&b| b == b'\r' || b == b'\n').unwrap_or(bytes.len());
    let mut out = Vec::with_capacity(bytes.len());
    for (i, field) in bytes[..end].split(|&b| b == b'\t').enumerate() {
        if i > 0 {
            out.push(b'\t');
        }
        if i != 2 {
            out.extend_from_slice(field);
        }
    }
    out.extend_from_slice(&bytes[end..]);
    out
}

/// Equal apart from the ERMHDR export date.
pub fn same_but_date(a: &[u8], b: &[u8]) -> bool {
    undated(a) == undated(b)
}
