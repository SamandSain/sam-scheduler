//! One wire-size policy shared by JSON decoding, server and LAN clients.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
/// Compact PreviewCommit adds request/preview_sha256 keys and a 64-byte hash.
pub const COMMIT_ENVELOPE_BYTES: usize = 96;
/// A file on its way to a server that reads and lists it first (apps/server/src/bring.rs). It travels as it is, not as text.
pub const BRING_FILE_BYTES: usize = 64 * 1024 * 1024;
pub fn limit_for_path(path: &str) -> usize {
    if path.starts_with("/api/v1/bring/") { BRING_FILE_BYTES }
    else if path.ends_with("-preview") { MAX_REQUEST_BYTES - COMMIT_ENVELOPE_BYTES }
    else { MAX_REQUEST_BYTES }
}
pub fn refusal(limit: usize) -> String {
    format!("SAM request exceeds {limit} encoded JSON bytes. Split the changes into smaller reviewed requests; Preview reserves space for Commit.")
}
/// The refusal for a request to `path`. An import (a project file sent to a shared server) is told what that means for
/// the file: its bytes travel as base64 text, a third larger than the file, so a file of about three quarters of the
/// limit is the most one import request holds (about 12 MB), and a bigger project is split into several files.
pub fn refusal_for_path(path: &str, limit: usize) -> String {
    if path.contains("import") {
        format!(
            "SAM request exceeds {limit} encoded JSON bytes. An imported file travels as text a third larger than the file, so one import request holds a file of about {} MB at most (a limit of {} MiB per request on a shared server). Use a smaller file, or split the project into several files. Nothing was changed.",
            limit / 4 * 3 / 1_000_000, MAX_REQUEST_BYTES >> 20,
)
    } else {
        refusal(limit)
    }
}
/// The refusal for an import sent to a server too old to read a file's bytes as base64 text: it reads only the older list
/// of numbers (three to four characters a byte), so one request holds a file of about a quarter of the limit.
pub fn refusal_for_list_import(limit: usize) -> String {
    format!(
        "SAM request exceeds {limit} encoded JSON bytes. This server is an older version and reads an imported file only as a list of numbers, so one import request holds a file of about {} MB at most. Update the server to the same version as this program to send files of about {} MB, or use a smaller file, or split the project into several files. Nothing was changed.",
        limit / 4 / 1_000_000, limit / 4 * 3 / 1_000_000,
)
}
