-- Progress by phone (apps/server/src/progress_links.rs): a planner asks somebody on the site with a link, which needs no account.
-- project_name and tasks are all that the link shows: names and days. answers is what came back, until a planner has looked it over.
CREATE TABLE sam_progress_links (
    link_id bigint PRIMARY KEY,
    project_id text NOT NULL REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    token text UNIQUE CHECK (char_length(token) = 64),
    person text NOT NULL CHECK (btrim(person) <> '' AND char_length(person) <= 60),
    made_by text NOT NULL REFERENCES sam_accounts (account_id),
    made_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    ends_at timestamptz NOT NULL,
    project_name text NOT NULL,
    data_date text NOT NULL,
    revision bigint NOT NULL,
    tasks jsonb NOT NULL,
    answers jsonb,
    answered_at timestamptz,
    taken_at timestamptz,
    CHECK ((answers IS NULL) = (answered_at IS NULL))
);
CREATE INDEX sam_progress_links_project ON sam_progress_links (project_id);
