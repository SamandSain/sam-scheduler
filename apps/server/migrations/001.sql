CREATE TABLE sam_accounts (
    account_id text PRIMARY KEY CHECK (account_id <> ''),
    token_digest bytea NOT NULL UNIQUE CHECK (octet_length(token_digest) = 32)
);

CREATE TABLE sam_projects (
    project_id text PRIMARY KEY CHECK (project_id <> ''),
    head_revision bigint NOT NULL CHECK (head_revision > 0)
);

CREATE TABLE sam_project_memberships (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    role text NOT NULL CHECK (role IN ('viewer', 'editor')),
    PRIMARY KEY (project_id, account_id)
);

CREATE TABLE sam_project_revisions (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    revision bigint NOT NULL CHECK (revision > 0),
    state bytea NOT NULL CHECK (octet_length(state) > 0),
    editor_account_id text REFERENCES sam_accounts (account_id),
    saved_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (project_id, revision)
);

ALTER TABLE sam_projects
    ADD CONSTRAINT sam_projects_has_head
    FOREIGN KEY (project_id, head_revision)
    REFERENCES sam_project_revisions (project_id, revision)
    DEFERRABLE INITIALLY DEFERRED;
