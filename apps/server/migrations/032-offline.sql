-- SAM deliberate offline shared editing (ADMINISTRATION-019, part 1). SAM specification, not parity.
-- A project is offline-enabled by a server administrator, an account is offline-eligible by a server administrator,
-- and an eligible account on an enabled project may hold one offline session (the revision its cached copy was taken
-- at). History keeps each reconciliation: who, from which revision, onto which head, what was saved.
CREATE TABLE sam_offline_projects (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    enabled_by text NOT NULL
);
CREATE TABLE sam_offline_accounts (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id) ON DELETE CASCADE,
    enabled_by text NOT NULL
);
CREATE TABLE sam_offline_sessions (
    project_id text NOT NULL REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    account_id text NOT NULL REFERENCES sam_accounts (account_id) ON DELETE CASCADE,
    base_revision bigint NOT NULL CHECK (base_revision > 0),
    started_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (project_id, account_id)
);
CREATE TABLE sam_offline_history (
    history_id bigserial PRIMARY KEY,
    project_id text NOT NULL REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    account_id text NOT NULL REFERENCES sam_accounts (account_id) ON DELETE CASCADE,
    base_revision bigint NOT NULL,
    head_before bigint NOT NULL,
    saved_revision bigint NOT NULL,
    offline_changes bigint NOT NULL,
    conflicts_settled jsonb NOT NULL DEFAULT '[]'::jsonb,
    reconciled_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
