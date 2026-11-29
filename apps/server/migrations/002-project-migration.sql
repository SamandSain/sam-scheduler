CREATE TABLE IF NOT EXISTS sam_migration_projects (
    source_namespace text NOT NULL CHECK (source_namespace <> ''),
    source_id text NOT NULL CHECK (source_id <> ''),
    project_id text NOT NULL UNIQUE REFERENCES sam_projects (project_id),
    PRIMARY KEY (source_namespace, source_id)
);

CREATE TABLE IF NOT EXISTS sam_migration_batches (
    source_namespace text NOT NULL CHECK (source_namespace <> ''),
    batch_id text NOT NULL CHECK (batch_id <> ''),
    request_sha256 bytea NOT NULL CHECK (octet_length(request_sha256) = 32),
    receipt jsonb NOT NULL,
    applied_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (source_namespace, batch_id)
);
-- Close the pre-upgrade read path in an already-running server as well.
ALTER TABLE sam_project_revisions RENAME COLUMN state TO state_payload;
