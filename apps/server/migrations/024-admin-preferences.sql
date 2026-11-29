-- SAM Admin Preferences (ADMINISTRATION-006, part 2): one shared, revisioned document, the same one the standalone
-- workspace keeps (sam_domain::admin_preferences). The server validates it before it is stored. Revision 0 is the
-- built-in defaults and is not stored.
CREATE TABLE sam_admin_preferences (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
