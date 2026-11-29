-- Job Services (CONTROLS-014): the Schedule and Apply Actuals job types (project_jobs::KINDS, jobs.rs KINDS) were
-- admitted by the server but never by this check, so saving such a job failed in the database. Every earlier kind
-- stays allowed. No backed-up table changes (sam_job_definitions is not in a backup).
ALTER TABLE sam_job_definitions DROP CONSTRAINT IF EXISTS sam_job_definitions_kind_check;
ALTER TABLE sam_job_definitions ADD CONSTRAINT sam_job_definitions_kind_check
    CHECK (kind IN ('shared-backup', 'summarize-totals', 'summarize-week', 'summarize-month', 'summarize-quarter',
                    'summarize-year', 'xer-export', 'report-export', 'schedule', 'apply-actuals'));
