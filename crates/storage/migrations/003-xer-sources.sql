CREATE TABLE IF NOT EXISTS xer_sources (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK(length(sha256) = 64),
    bytes BLOB NOT NULL CHECK(length(bytes) <= 67108864)
) STRICT;
CREATE TABLE IF NOT EXISTS revision_xer_sources (
    project_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('active', 'original')),
    sha256 TEXT NOT NULL REFERENCES xer_sources(sha256),
    PRIMARY KEY(project_id, revision, role),
    FOREIGN KEY(project_id, revision) REFERENCES revisions(project_id, revision) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS revision_xer_sources_digest ON revision_xer_sources(sha256);
