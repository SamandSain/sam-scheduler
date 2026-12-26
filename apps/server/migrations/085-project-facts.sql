-- What the company's home page says about a saved version (apps/server/src/company_home.rs): its finish, how far the project is and
-- which checks fail. A version never changes, so it is worked out once, when somebody first asks. A backup leaves it out, and it
-- follows its version when a project gets another ID or is deleted. format is project_facts::FORMAT; whole is false for a version of
-- which only the finish was needed.
CREATE TABLE sam_project_facts (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    format integer NOT NULL,
    whole boolean NOT NULL,
    facts jsonb NOT NULL,
    PRIMARY KEY (project_id, revision),
    FOREIGN KEY (project_id, revision) REFERENCES sam_project_revisions (project_id, revision) ON UPDATE CASCADE ON DELETE CASCADE
);
-- What newly fails the standard checks in a version, against an earlier one (since), worked out and kept the same way.
CREATE TABLE sam_project_found (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    since bigint NOT NULL,
    format integer NOT NULL,
    found jsonb NOT NULL,
    PRIMARY KEY (project_id, revision, since),
    FOREIGN KEY (project_id, revision) REFERENCES sam_project_revisions (project_id, revision) ON UPDATE CASCADE ON DELETE CASCADE
);
-- Other things worked out once about a version and kept the same way: what it needs of its people and machines (pool.rs), and its
-- calendars (standards.rs).
CREATE TABLE sam_project_kept (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    kind text NOT NULL CHECK (kind IN ('needs', 'calendars')),
    format integer NOT NULL,
    value jsonb NOT NULL,
    PRIMARY KEY (project_id, revision, kind),
    FOREIGN KEY (project_id, revision) REFERENCES sam_project_revisions (project_id, revision) ON UPDATE CASCADE ON DELETE CASCADE
);
