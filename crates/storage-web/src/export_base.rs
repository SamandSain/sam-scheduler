//! The stored export base of a local workspace (plain data only).

/// A base read back, already checked against the project's current head and against its own digest.
pub struct StoredExportBase {
    pub revision: i64,
    pub mode: String,
    pub version: String,
    pub obs_sha256: String,
    pub engine_sha256: String,
    pub state_digest: String,
    pub report: String,
    pub bytes: Vec<u8>,
}
