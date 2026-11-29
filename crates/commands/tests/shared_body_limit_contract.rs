use sam_domain::request_policy::{MAX_REQUEST_BYTES, COMMIT_ENVELOPE_BYTES, limit_for_path};
use sam_commands::lan::PreviewCommit;
#[test]
fn compact_commit_envelope_matches_reserved_bytes() {
    let request = serde_json::json!({"expected_revision":1,"changes":[]});
    let plain = serde_json::to_vec(&request).unwrap();
    let commit = serde_json::to_vec(&PreviewCommit { request, preview_sha256: "a".repeat(64) }).unwrap();
    assert_eq!(commit.len() - plain.len(), COMMIT_ENVELOPE_BYTES);
    assert_eq!(limit_for_path("/api/v1/projects/X/resource-availability-preview") + COMMIT_ENVELOPE_BYTES, MAX_REQUEST_BYTES);
    assert_eq!(limit_for_path("/api/v1/projects/X/resource-availability"), MAX_REQUEST_BYTES);
}
