-- SAM Admin Categories (ADMINISTRATION-014, part 2): one shared, revisioned document, the same one the standalone
-- workspace keeps (expense categories, WBS categories, baseline types, document categories and status, risk
-- categories, notebook topics). The server validates it (sam_domain::categories) before it is stored. Revision 0 is
-- the built-in set and is not stored. Stored project work is never rewritten by a change here.
CREATE TABLE sam_admin_categories (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
