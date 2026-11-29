-- a retained XER may be as large as the project data limit (256 MiB), not 64 MiB. re-imports
-- its own export of a 100,000-activity project (65 MB), and SAM must too. Only the size ceiling changes.
ALTER TABLE sam_xer_sources DROP CONSTRAINT IF EXISTS sam_xer_sources_bytes_check;
ALTER TABLE sam_xer_sources ADD CONSTRAINT sam_xer_sources_bytes_check CHECK (octet_length(bytes) <= 268435456);
