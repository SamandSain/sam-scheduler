-- the stored export base. The calculated XER of an imported project's head revision is built after its
-- Schedule save and kept here, so a shared export of an unchanged head does not rebuild the file from the project.
-- A derived cache: it is read only while its revision is still the project's head, a project's removal removes it,
-- and a backup leaves it out (the next Schedule, or a rebuild at export, makes it again).
CREATE TABLE sam_export_bases (
    project_id text PRIMARY KEY REFERENCES sam_projects(project_id) ON DELETE CASCADE,
    revision bigint NOT NULL,
    mode text NOT NULL,
    version text NOT NULL,
    obs_sha256 text NOT NULL,
    engine_sha256 text NOT NULL,
    state_digest text NOT NULL,
    report text NOT NULL,
    bytes_sha256 text NOT NULL CHECK (length(bytes_sha256) = 64),
    bytes bytea NOT NULL,
    CHECK (bytes_sha256 = encode(sha256(bytes), 'hex'))
);
