-- What a saved version changed (apps/server/src/history.rs), worked out when somebody first asks for it, so a save takes no
-- longer. It can always be worked out again: a backup leaves it out, and it follows its version when a project gets
-- another ID or is deleted. format is version_changes::FORMAT when it was written.
CREATE TABLE sam_revision_changes (
    project_id text NOT NULL,
    revision bigint NOT NULL,
    format integer NOT NULL,
    changes jsonb NOT NULL,
    PRIMARY KEY (project_id, revision),
    FOREIGN KEY (project_id, revision) REFERENCES sam_project_revisions (project_id, revision) ON UPDATE CASCADE ON DELETE CASCADE
);
