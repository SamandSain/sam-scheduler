-- SAM project portfolios (STRUCTURE-002): one shared, revisioned directory, the same document the standalone
-- workspace keeps (sam_domain::portfolios::Directory). The server validates it before it is stored; readers see
-- only the portfolios they own or that are shared with them, with members among the projects they may open.
CREATE TABLE sam_portfolios (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
