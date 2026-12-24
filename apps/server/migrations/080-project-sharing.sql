-- Sharing one project. A person's role on a project stays an ordinary row of
-- sam_project_memberships, so every access check and the hiding of costs work as before; these tables say who was given
-- it in the Share window, and what the project's link allows.

-- Accounts that are not on the team: a person somebody shared a project with, or whoever opens a project's link without
-- signing in. A guest has only the projects shared with them. may_edit is what the cloud site said at the last sign-in.
CREATE TABLE sam_guests (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id),
    kind text NOT NULL CHECK (kind IN ('person', 'link')),
    may_edit boolean NOT NULL DEFAULT false
);

-- One row for a project that was ever shared: what is shown, who may share it on, and its link while that is open.
CREATE TABLE sam_project_sharing (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id),
    project_name text NOT NULL DEFAULT '',
    show_costs boolean NOT NULL DEFAULT false,
    editors_share boolean NOT NULL DEFAULT false,
    link_role text CHECK (link_role IN ('viewer', 'commenter', 'editor')),
    link_token text UNIQUE CHECK (char_length(link_token) = 64),
    link_account text REFERENCES sam_accounts (account_id),
    CHECK ((link_role IS NULL) = (link_token IS NULL))
);

-- The role somebody was given in the Share window, or by opening the link. since: when it last changed.
CREATE TABLE sam_project_shares (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    role text NOT NULL CHECK (role IN ('viewer', 'commenter', 'editor')),
    by_link boolean NOT NULL DEFAULT false,
    shared_by text NOT NULL,
    since timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (project_id, account_id)
);
CREATE INDEX sam_project_shares_account ON sam_project_shares (account_id);
