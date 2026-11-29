-- Job Services (CONTROLS-014): a standard-style recurrence (daily, weekly on chosen days, monthly on a
-- day, at a UTC time) in place of the interval, and EPS nodes (namespace/source ID) whose projects, and those of
-- the nodes below, the job runs on beside any named projects.
ALTER TABLE sam_job_definitions ADD COLUMN recurrence jsonb;
ALTER TABLE sam_job_definitions ADD COLUMN eps_nodes text[] CHECK (eps_nodes IS NULL OR cardinality(eps_nodes) >= 1);
