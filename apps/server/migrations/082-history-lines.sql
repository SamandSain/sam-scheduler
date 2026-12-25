-- History shows changes made close together as one line, so what is kept is the difference between any two versions
-- (`since`, exclusive), not only between neighbours. What was kept before is worked out again when somebody asks.
DROP TABLE sam_revision_changes;
CREATE TABLE sam_revision_changes (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    since bigint NOT NULL,
    format integer NOT NULL,
    changes jsonb NOT NULL,
    PRIMARY KEY (project_id, revision, since),
    FOREIGN KEY (project_id, revision) REFERENCES sam_project_revisions (project_id, revision) ON UPDATE CASCADE ON DELETE CASCADE
);
-- The version that was brought back, on the version it became.
ALTER TABLE sam_project_revisions ADD COLUMN restored_from bigint;
-- What the list of projects says about a project's latest version (store/catalog.rs), so the whole project is not read for it each
-- time. Worked out again whenever it is missing: a backup leaves it out.
CREATE TABLE sam_project_listing (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id) ON UPDATE CASCADE ON DELETE CASCADE,
    revision bigint NOT NULL,
    format integer NOT NULL,
    line jsonb NOT NULL
);
