//! XER inside a ZIP archive (EXCHANGE-001 part 3): The standard Import wizard accepts an archive holding the exchange file.
//!
//! SAM unpacks the archive to the one `.xer` it holds and imports that file as usual, so the retained original
//! source is the unpacked XER (Export Original Source returns that XER, not the archive). An archive that holds no
//! XER, more than one, a folder, an encrypted or non-DEFLATE entry, or more than the semantic import limit
//! (`project_import::MAX_SOURCE_BYTES`) is refused with the reason; nothing is guessed. The archive itself is capped
//! at `MAX_ARCHIVE_BYTES`, with at most `MAX_ENTRIES` entries; entry sizes are enforced while reading, not from the
//! declared header sizes.
use std::io::{Cursor, Read, Write};

pub const MAX_ARCHIVE_BYTES: usize = crate::project_import::MAX_SOURCE_BYTES + 1024 * 1024;
pub const MAX_ENTRIES: usize = 64;
const MAGIC: &[u8; 4] = b"PK\x03\x04";

/// True when the bytes begin like a ZIP archive with a local file header.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Returns the bytes unchanged when they are not a ZIP archive; otherwise the single XER the archive holds.
pub fn unpack_if_zip(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !is_zip(&bytes) {
        return Ok(bytes);
    }
    unpack(&bytes).map(|unpacked| unpacked.1)
}

/// The entry name and the XER bytes of an archive that holds exactly one `.xer` file.
pub fn unpack(bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(format!("The ZIP archive is larger than {} MiB", MAX_ARCHIVE_BYTES / 1024 / 1024));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not a readable ZIP archive: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The ZIP archive has more than {MAX_ENTRIES} entries"));
    }
    let mut names = Vec::new();
    let mut xers = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| format!("Unreadable ZIP entry: {e}"))?;
        let name = entry.name().map_err(|e| format!("Unreadable ZIP entry name: {e}"))?.into_owned();
        if entry.is_dir() {
            return Err(format!("ZIP entry {name} is a folder; an XER archive holds files only"));
        }
        if name.to_ascii_lowercase().ends_with(".xer") {
            xers.push((i, name.clone()));
        }
        names.push(name);
    }
    match xers.len() {
        0 => Err(format!("The ZIP archive holds no .xer file (it holds: {})", names.join(", "))),
        1 => {
            let (index, name) = xers.remove(0);
            let mut entry = zip.by_index(index).map_err(|e| format!("Cannot read {name} (encrypted or unsupported entries are refused): {e}"))?;
            if !matches!(entry.compression(), zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated) {
                return Err(format!("ZIP entry {name} is not DEFLATE compressed"));
            }
            let limit = crate::project_import::MAX_SOURCE_BYTES as u64;
            let mut body = Vec::new();
            (&mut entry).take(limit + 1).read_to_end(&mut body).map_err(|e| format!("Unreadable ZIP entry {name}: {e}"))?;
            if body.len() as u64 > limit {
                return Err(format!(
                    "ZIP entry {name} unpacks to more than the {} MiB semantic XER import limit",
                    crate::project_import::MAX_SOURCE_MIB,
));
            }
            Ok((name, body))
        }
        n => Err(format!(
            "The ZIP archive holds {n} .xer files ({}); import one file at a time",
            xers.into_iter().map(|x| x.1).collect::<Vec<_>>().join(", ")
)),
    }
}

/// A deterministic archive holding one entry (fixed timestamp, DEFLATE), for packing an exported XER.
pub fn pack(entry_name: &str, xer: &[u8]) -> Result<Vec<u8>, String> {
    if entry_name.is_empty() || entry_name.contains(['/', '\\']) || !entry_name.to_ascii_lowercase().ends_with(".xer") {
        return Err("The archive entry name must be a plain file name ending in .xer".into());
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
.compression_method(zip::CompressionMethod::Deflated)
.last_modified_time(zip::DateTime::default());
    zip.start_file(entry_name, options).map_err(|e| format!("Cannot start the archive entry: {e}"))?;
    zip.write_all(xer).map_err(|e| format!("Cannot write the archive entry: {e}"))?;
    Ok(zip.finish().map_err(|e| format!("Cannot finish the archive: {e}"))?.into_inner())
}
