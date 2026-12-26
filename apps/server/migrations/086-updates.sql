-- Updates of a schedule that somebody approves (apps/server/src/updates.rs). An update is one saved version under a number of its own;
-- a saved version never changes, so what was approved stays as it was. since is the version approved before it.
CREATE TABLE sam_updates (
    project_id text NOT NULL REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    number integer NOT NULL CHECK (number > 0),
    revision bigint NOT NULL,
    since bigint,
    note text NOT NULL DEFAULT '' CHECK (char_length(note) <= 2000),
    sent_by text NOT NULL REFERENCES sam_accounts (account_id),
    sent_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    state text NOT NULL DEFAULT 'sent' CHECK (state IN ('sent', 'approved', 'returned', 'replaced', 'withdrawn')),
    decided_by text REFERENCES sam_accounts (account_id),
    decided_at timestamptz,
    decision text NOT NULL DEFAULT '' CHECK (char_length(decision) <= 2000),
    PRIMARY KEY (project_id, number),
    CHECK ((decided_by IS NULL) = (decided_at IS NULL)),
    CHECK (state = 'sent' OR decided_at IS NOT NULL)
);
CREATE UNIQUE INDEX sam_updates_waiting ON sam_updates (project_id) WHERE state = 'sent';
-- Links that need no account (apps/server/src/outside.rs). The page an owner looks at: one for each project, with the version there is
-- now or only the last approved one. The tables a spreadsheet or a dashboard reads: one for each person, with the projects that
-- person may open at the time it is read.
CREATE TABLE sam_owner_links (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    token text NOT NULL UNIQUE CHECK (char_length(token) = 64),
    approved_only boolean NOT NULL DEFAULT false,
    made_by text NOT NULL REFERENCES sam_accounts (account_id),
    made_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE TABLE sam_table_links (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id),
    token text NOT NULL UNIQUE CHECK (char_length(token) = 64),
    made_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
