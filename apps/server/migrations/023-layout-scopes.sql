-- SAM layout scopes (SAM-only, IF-H-LAYOUT-SCOPES-1): Activities layouts a SAM administrator makes available to
-- all users ('global') or hands to one account ('account'), across projects. Presentation only: a layout never
-- changes a project's saved revisions. Changed only by a server administrator through Preview and Commit.
CREATE TABLE sam_layout_scopes (
    scope text NOT NULL CHECK (scope IN ('global', 'account')),
    -- The receiving account of an 'account' layout; empty for a 'global' layout.
    account_id text NOT NULL,
    view text NOT NULL CHECK (view IN ('activities')),
    name text NOT NULL CHECK (name <> '' AND octet_length(name) <= 256),
    revision bigint NOT NULL CHECK (revision > 0),
    updated_by text NOT NULL,
    layout jsonb NOT NULL,
    PRIMARY KEY (scope, account_id, view, name),
    CHECK ((scope = 'account') = (account_id <> ''))
);
