-- SAM reviewed project copy and guarded project delete on the server (STRUCTURE-015 part 2). SAM specification, not parity.
-- One row per committed copy or delete: who, which project, what it was and what the reviewed Preview said it would do.
-- The log keeps no foreign key to sam_projects, so a delete's own row outlives the project it records.
CREATE TABLE sam_project_copy_log (
    log_id bigserial PRIMARY KEY,
    action text NOT NULL CHECK (action IN ('copy', 'delete')),
    project_id text NOT NULL CHECK (project_id <> ''),
    source_project_id text,
    project_name text NOT NULL,
    account_id text NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    detail jsonb NOT NULL DEFAULT '{}'::jsonb,
    logged_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE INDEX sam_project_copy_log_project ON sam_project_copy_log (project_id, log_id);
