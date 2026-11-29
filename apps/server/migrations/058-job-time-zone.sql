-- Existing jobs and receipts keep their UTC interpretation and existing due instants.
ALTER TABLE sam_job_definitions
    ADD COLUMN schedule_version smallint NOT NULL DEFAULT 1 CHECK (schedule_version IN (1, 2)),
    ADD COLUMN time_zone text NOT NULL DEFAULT 'UTC',
    ADD CHECK (schedule_version <> 1 OR time_zone = 'UTC');

ALTER TABLE sam_job_runs
    ADD COLUMN schedule_version smallint NOT NULL DEFAULT 1,
    ADD COLUMN time_zone text NOT NULL DEFAULT 'UTC',
    ADD COLUMN scheduled_for timestamptz;

CREATE UNIQUE INDEX sam_job_scheduled_occurrence ON sam_job_runs (job_id, scheduled_for)
    WHERE trigger = 'schedule' AND scheduled_for IS NOT NULL;

-- PostgreSQL's IANA rules use the later occurrence in a fold and advance a
-- nonexistent wall time by the gap. Check UTC instants after resolving the wall time.
CREATE FUNCTION sam_job_next_due(job_recurrence jsonb, job_zone text, after_instant timestamptz)
RETURNS timestamptz LANGUAGE sql STABLE STRICT AS $$
    WITH dates AS (
        SELECT (after_instant AT TIME ZONE job_zone)::date + days.offset_days AS local_day
        FROM generate_series(-1, 40) AS days(offset_days)
), occurrences AS (
        SELECT (local_day + (job_recurrence->>'at')::time) AT TIME ZONE job_zone AS due
        FROM dates
        WHERE CASE job_recurrence->>'every'
            WHEN 'daily' THEN true
            WHEN 'weekly' THEN (job_recurrence->'days') @> to_jsonb(ARRAY[extract(isodow FROM local_day)::int])
            WHEN 'monthly' THEN extract(day FROM local_day)::int = least(
                (job_recurrence->>'day')::int,
                extract(day FROM date_trunc('month', local_day::timestamp) + interval '1 month' - interval '1 day')::int)
            ELSE false
        END
)
    SELECT min(due) FROM occurrences WHERE due > after_instant
$$;
