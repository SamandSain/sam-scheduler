-- SAM shared layouts (SAM-only): Activities layouts a user keeps for themselves
-- and layouts shared with a project's users. Presentation only: a layout never changes the
-- project's saved revisions, and a layout write never touches sam_project_revisions.
CREATE TABLE sam_layouts (
    project_id text NOT NULL REFERENCES sam_projects (project_id),
    scope text NOT NULL CHECK (scope IN ('user', 'project')),
    -- The account of a user layout; empty for a layout shared with the project.
    owner_account text NOT NULL,
    name text NOT NULL CHECK (name <> '' AND octet_length(name) <= 256),
    revision bigint NOT NULL CHECK (revision > 0),
    updated_by text NOT NULL,
    layout jsonb NOT NULL,
    PRIMARY KEY (project_id, scope, owner_account, name),
    CHECK ((scope = 'user') = (owner_account <> ''))
);
