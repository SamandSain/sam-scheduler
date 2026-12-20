//! XML inside a ZIP archive (EXCHANGE-004 part 3): The standard Import wizard accepts an archive holding the exchange file.
//!
//! SAM unpacks the archive to the one `.xml` it holds and imports that file as usual, so the retained original is the
//! unpacked XML (the XML export writes that XML, or the XML wrapped again when the new file name ends in `.zip`).
//! An archive that holds no XML, more than one, a folder, an encrypted or non-DEFLATE entry, or an entry that unpacks
//! to more than the semantic import limit is refused with the reason; nothing is guessed. Entry sizes are enforced
//! while reading, not from the declared header sizes.
use std::io::{Cursor, Read, Write};

pub use crate::xer_zip::{is_zip, MAX_ENTRIES};
/// The same ceiling as an XER archive, and the ceiling for a plain.xml file read from disk.
pub const MAX_ARCHIVE_BYTES: usize = crate::xer_zip::MAX_ARCHIVE_BYTES;

/// Returns the bytes unchanged when they are not a ZIP archive; otherwise the single XML the archive holds.
pub fn unpack_if_zip(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if !is_zip(&bytes) {
        return Ok(bytes);
    }
    unpack(&bytes).map(|unpacked| unpacked.1)
}

/// The entry name and the XML bytes of an archive that holds exactly one `.xml` file.
pub fn unpack(bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(format!("The ZIP archive is larger than {} MiB", MAX_ARCHIVE_BYTES / 1024 / 1024));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not a readable ZIP archive: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err(format!("The ZIP archive has more than {MAX_ENTRIES} entries"));
    }
    let mut names = Vec::new();
    let mut xmls = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| format!("Unreadable ZIP entry: {e}"))?;
        let name = entry.name().map_err(|e| format!("Unreadable ZIP entry name: {e}"))?.into_owned();
        if entry.is_dir() {
            return Err(format!("ZIP entry {name} is a folder; an XML archive holds files only"));
        }
        if name.to_ascii_lowercase().ends_with(".xml") {
            xmls.push((i, name.clone()));
        }
        names.push(name);
    }
    match xmls.len() {
        0 => Err(format!("The ZIP archive holds no .xml file (it holds: {})", names.join(", "))),
        1 => {
            let (index, name) = xmls.remove(0);
            let mut entry = zip.by_index(index).map_err(|e| format!("Cannot read {name} (encrypted or unsupported entries are refused): {e}"))?;
            if !matches!(entry.compression(), zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated) {
                return Err(format!("ZIP entry {name} is not DEFLATE compressed"));
            }
            let limit = crate::xml_import::MAX_XML_SOURCE_BYTES as u64;
            let mut body = Vec::new();
            (&mut entry).take(limit + 1).read_to_end(&mut body).map_err(|e| format!("Unreadable ZIP entry {name}: {e}"))?;
            if body.len() as u64 > limit {
                return Err(format!("ZIP entry {name} unpacks to more than the {} MiB semantic import limit", crate::xml_import::MAX_XML_SOURCE_BYTES >> 20));
            }
            Ok((name, body))
        }
        n => Err(format!(
            "The ZIP archive holds {n} .xml files ({}); import one file at a time",
            xmls.into_iter().map(|x| x.1).collect::<Vec<_>>().join(", ")
)),
    }
}

/// A deterministic archive holding one entry (fixed timestamp, DEFLATE), for packing an exported XML.
pub fn pack(entry_name: &str, xml: &[u8]) -> Result<Vec<u8>, String> {
    if entry_name.is_empty() || entry_name.contains(['/', '\\']) || !entry_name.to_ascii_lowercase().ends_with(".xml") {
        return Err("The archive entry name must be a plain file name ending in .xml".into());
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
.compression_method(zip::CompressionMethod::Deflated)
.last_modified_time(zip::DateTime::default());
    zip.start_file(entry_name, options).map_err(|e| format!("Cannot start the archive entry: {e}"))?;
    zip.write_all(xml).map_err(|e| format!("Cannot write the archive entry: {e}"))?;
    Ok(zip.finish().map_err(|e| format!("Cannot finish the archive: {e}"))?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_xml_unpacks_to_the_same_bytes() {
        let xml = b"<APIBusinessObjects/>".to_vec();
        let zipped = pack("project.xml", &xml).unwrap();
        assert!(is_zip(&zipped));
        assert_eq!(unpack(&zipped).unwrap(), ("project.xml".to_string(), xml.clone()));
        assert_eq!(unpack_if_zip(zipped).unwrap(), xml.clone());
        assert_eq!(unpack_if_zip(xml.clone()).unwrap(), xml);
    }

    #[test]
    fn an_archive_without_exactly_one_xml_is_refused() {
        let none = pack_raw(&[("notes.txt", b"x".as_slice())]);
        assert!(unpack(&none).unwrap_err().contains("holds no .xml"));
        let two = pack_raw(&[("a.xml", b"<a/>".as_slice()), ("b.xml", b"<b/>".as_slice())]);
        assert!(unpack(&two).unwrap_err().contains("holds 2 .xml"));
        assert!(pack("sub/p.xml", b"x").is_err());
        assert!(pack("p.xer", b"x").is_err());
    }

    fn pack_raw(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
}
