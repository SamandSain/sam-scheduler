CREATE TABLE sam_xer_sources (
    sha256 text PRIMARY KEY CHECK (length(sha256) = 64),
    bytes bytea NOT NULL CHECK (octet_length(bytes) <= 67108864),
    CHECK (sha256 = encode(sha256(bytes), 'hex'))
);

CREATE TABLE sam_revision_xer_sources (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    role text NOT NULL CHECK (role IN ('active', 'original')),
    sha256 text NOT NULL REFERENCES sam_xer_sources(sha256),
    PRIMARY KEY (project_id, revision, role),
    FOREIGN KEY (project_id, revision)
        REFERENCES sam_project_revisions(project_id, revision) ON DELETE CASCADE
);

CREATE INDEX sam_revision_xer_sources_digest ON sam_revision_xer_sources(sha256);
