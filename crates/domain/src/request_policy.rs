//! One wire-size policy shared by JSON decoding, server and LAN clients.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
/// Compact PreviewCommit adds request/preview_sha256 keys and a 64-byte hash.
pub const COMMIT_ENVELOPE_BYTES: usize = 96;
pub fn limit_for_path(path: &str) -> usize {
    if path.ends_with("-preview") { MAX_REQUEST_BYTES - COMMIT_ENVELOPE_BYTES }
    else { MAX_REQUEST_BYTES }
}
pub fn refusal(limit: usize) -> String {
    format!("SAM request exceeds {limit} encoded JSON bytes. Split the changes into smaller reviewed requests; Preview reserves space for Commit.")
}
