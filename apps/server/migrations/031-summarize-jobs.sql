-- SUMM-1 (CONTROLS-011 part 1): the scheduled summarize job types. The kind names the period.
ALTER TABLE sam_job_definitions DROP CONSTRAINT IF EXISTS sam_job_definitions_kind_check;
ALTER TABLE sam_job_definitions ADD CONSTRAINT sam_job_definitions_kind_check
    CHECK (kind IN ('shared-backup', 'summarize-totals', 'summarize-week', 'summarize-month', 'summarize-quarter', 'summarize-year'));
