CREATE TABLE projects (
    project_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    payload TEXT NOT NULL,
    sha256 TEXT NOT NULL
) STRICT;
CREATE TABLE revisions (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    revision INTEGER NOT NULL CHECK(revision > 0),
    payload TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    PRIMARY KEY(project_id, revision)
) STRICT;
PRAGMA application_id = 1396788563;
PRAGMA user_version = 1;
