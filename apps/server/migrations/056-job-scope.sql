-- Job Services (CONTROLS-014): a job may name the projects it runs on; NULL keeps every project the job's
-- administrator can reach. The standard Job Services choose projects per job.
ALTER TABLE sam_job_definitions ADD COLUMN projects text[] CHECK (projects IS NULL OR cardinality(projects) >= 1);
