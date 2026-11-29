-- SAM enterprise code dictionary (STRUCTURE-005/006/007, part 1): one shared, revisioned document, the same one
-- the standalone workspace keeps. Project, resource and role code types and their values live in the payload; the
-- server validates it (sam_domain::enterprise_codes) before it is stored. A project copies a type into its own
-- codes through the reviewed codes workflow, so changing this document never rewrites a project.
CREATE TABLE sam_enterprise_codes (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
