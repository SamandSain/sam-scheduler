-- a retained XER may be as large as the project data limit (256 MiB), not 64 MiB. SQLite cannot change a
-- CHECK in place, so the table is rebuilt under the same name. Foreign keys cannot be switched off inside the
-- upgrade transaction, so the revision references are set aside while the parent is replaced and put back after;
-- every source row and every reference is copied unchanged (a reference whose source is missing fails the insert).
CREATE TEMP TABLE xer_source_refs_keep AS SELECT project_id, revision, role, sha256 FROM revision_xer_sources;
DELETE FROM revision_xer_sources;
CREATE TABLE xer_sources_new (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK(length(sha256) = 64),
    bytes BLOB NOT NULL CHECK(length(bytes) <= 268435456)
) STRICT;
INSERT INTO xer_sources_new(sha256, bytes) SELECT sha256, bytes FROM xer_sources;
DROP TABLE xer_sources;
ALTER TABLE xer_sources_new RENAME TO xer_sources;
INSERT INTO revision_xer_sources(project_id, revision, role, sha256) SELECT project_id, revision, role, sha256 FROM xer_source_refs_keep;
DROP TABLE xer_source_refs_keep;
