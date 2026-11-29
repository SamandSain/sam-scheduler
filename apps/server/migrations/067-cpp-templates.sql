
CREATE TABLE sam_cpp_templates (
    only_row boolean PRIMARY KEY CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (length(sha256) = 64),
    updated_by text NOT NULL REFERENCES sam_accounts (account_id),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
