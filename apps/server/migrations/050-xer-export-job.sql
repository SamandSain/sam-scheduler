-- X-J1 (CONTROLS-014-SAM-JOBS): the scheduled XER export job type. Every earlier kind stays allowed.
ALTER TABLE sam_job_definitions DROP CONSTRAINT IF EXISTS sam_job_definitions_kind_check;
ALTER TABLE sam_job_definitions ADD CONSTRAINT sam_job_definitions_kind_check
    CHECK (kind IN ('shared-backup', 'summarize-totals', 'summarize-week', 'summarize-month', 'summarize-quarter', 'summarize-year', 'xer-export'));
