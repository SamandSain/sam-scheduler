-- r25: records of the 0.4 features on a shared project (Schedule Health's deliberate marks, saved Time Impact Analyses,
-- submission records with the copy of the submitted schedule, and the pack settings), kept apart from the project's
-- saved revisions (a record write never touches sam_project_revisions). The body is the same JSON a local workspace
-- keeps in its files beside the workspace, so a project can move between the two. A write names the revision it
-- read; one made from an older read is refused. A submission's schedule copy is the attached file, limited in size.
CREATE TABLE sam_shared_records (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    kind text NOT NULL CHECK (kind IN ('health-marks', 'time-impact', 'submission', 'pack-settings')),
    name text NOT NULL CHECK (name <> '' AND octet_length(name) <= 1024),
    revision bigint NOT NULL CHECK (revision > 0),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    body jsonb NOT NULL,
    attachment bytea,
    attachment_sha256 text,
    PRIMARY KEY (project_id, kind, name),
    CHECK (octet_length(attachment) IS NULL OR octet_length(attachment) <= 10485760),
    CHECK ((attachment IS NULL) = (attachment_sha256 IS NULL))
);
-- The audit log of the records: one row per write and delete (who, what, which revision). It keeps no foreign key to
-- sam_projects, so a project's removal leaves its history, as the project copy log does.
CREATE TABLE sam_shared_record_log (
    log_id bigserial PRIMARY KEY,
    project_id text NOT NULL CHECK (project_id <> ''),
    kind text NOT NULL,
    name text NOT NULL,
    action text NOT NULL CHECK (action IN ('write', 'delete')),
    revision bigint NOT NULL CHECK (revision >= 0),
    account_id text NOT NULL,
    detail text NOT NULL,
    logged_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE INDEX sam_shared_record_log_project ON sam_shared_record_log (project_id, log_id);
