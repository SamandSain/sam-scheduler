-- SAM User Preferences (INTERFACE-019 part 1): one revisioned display-settings document per account, the same one the
-- standalone workspace keeps (sam_domain::user_preferences). Revision 0 is the built-in defaults and is not stored.
-- An account reads and writes only its own row.
CREATE TABLE sam_user_preferences (
    account_id text PRIMARY KEY REFERENCES sam_accounts(account_id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
