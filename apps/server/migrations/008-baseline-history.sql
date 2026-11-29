CREATE TABLE sam_migrated_baseline_history (
    project_id text NOT NULL REFERENCES sam_migration_projects (project_id),
    baseline_id text NOT NULL CHECK (baseline_id ~ '^[0-9a-f]{64}$'),
    source_revision bigint NOT NULL CHECK (source_revision > 0),
    before_payload bytea NOT NULL,
    captured_payload bytea NOT NULL,
    PRIMARY KEY (project_id, baseline_id)
);
