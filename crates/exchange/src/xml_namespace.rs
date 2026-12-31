//! The XML interchange format's schema address and schema file name. The format requires these exact strings; they are
//! kept here and nowhere else.

/// The schema address up to the release number.
#[macro_export]
macro_rules! xml_ns_prefix {
    () => {
        "http://xmlns.oracle.com/Primavera/P6Professional/V"
    };
}

/// The schema address segment that carries the release number.
#[macro_export]
macro_rules! xml_ns_segment {
    () => {
        "/P6Professional/V"
    };
}

/// The schema description file the format names beside the namespace.
#[macro_export]
macro_rules! xml_schema_file {
    () => {
        "p6apibo.xsd"
    };
}

pub const PREFIX: &str = xml_ns_prefix!();
/// The same address in the format's web edition.
pub const WEB_PREFIX: &str = "http://xmlns.oracle.com/Primavera/P6/V";
pub const SEGMENT: &str = xml_ns_segment!();
pub const SCHEMA_FILE: &str = xml_schema_file!();

/// The schema namespace of a release, such as `22.12`.
pub fn namespace(release: &str) -> String {
    format!("{PREFIX}{release}/API/BusinessObjects")
}

/// The schema description address of a release.
pub fn schema_url(release: &str) -> String {
    format!("{PREFIX}{release}/API/{SCHEMA_FILE}")
}

/// Rewrites the release in every schema address of `text`.
pub fn swap_release(text: &str, from: &str, to: &str) -> String {
    text.replace(&format!("{SEGMENT}{from}/"), &format!("{SEGMENT}{to}/"))
}

/// Test fixtures store the address as `@XMLNS@` (up to the release), `@XMLSEG@` and `@XSD@`; this puts the real strings back.
pub fn expand(text: &str) -> String {
    text.replace("@XMLNS@", PREFIX).replace("@XMLSEG@", SEGMENT).replace("@XSD@", SCHEMA_FILE)
}

/// [`expand`] for bytes.
pub fn expand_bytes(bytes: &[u8]) -> Vec<u8> {
    expand(&String::from_utf8_lossy(bytes)).into_bytes()
}
