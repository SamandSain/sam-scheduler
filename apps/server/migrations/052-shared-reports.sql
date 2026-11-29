-- I-REPORTS-2 (INTERFACE-020 part 2, SAM-only): saved report definitions of a shared project, kept apart from the
-- project's saved revisions (a report write never touches sam_project_revisions), and the report-export job type.
-- Every earlier job kind stays allowed.
CREATE TABLE sam_reports (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    name text NOT NULL CHECK (name <> '' AND octet_length(name) <= 256),
    revision bigint NOT NULL CHECK (revision > 0),
    updated_by text NOT NULL,
    definition jsonb NOT NULL,
    PRIMARY KEY (project_id, name)
);
ALTER TABLE sam_job_definitions DROP CONSTRAINT IF EXISTS sam_job_definitions_kind_check;
ALTER TABLE sam_job_definitions ADD CONSTRAINT sam_job_definitions_kind_check
    CHECK (kind IN ('shared-backup', 'summarize-totals', 'summarize-week', 'summarize-month', 'summarize-quarter', 'summarize-year', 'xer-export', 'report-export'));
