-- SAM OBS (STRUCTURE-004): one shared, revisioned tree of responsible managers, the same document the standalone
-- workspace keeps (sam_domain::obs::Directory), with the EPS responsible managers. Administrators change it.
CREATE TABLE sam_obs (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
