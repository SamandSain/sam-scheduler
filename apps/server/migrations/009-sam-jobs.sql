-- SAM job services (SAM-only): administrators, job definitions and an execution log.
CREATE TABLE sam_admins (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id)
);

CREATE TABLE sam_job_definitions (
    job_id text PRIMARY KEY CHECK (job_id ~ '^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$'),
    name text NOT NULL CHECK (name <> '' AND length(name) <= 120),
    kind text NOT NULL CHECK (kind IN ('shared-backup')),
    interval_seconds integer NOT NULL CHECK (interval_seconds BETWEEN 5 AND 31536000),
    enabled boolean NOT NULL,
    max_attempts integer NOT NULL CHECK (max_attempts BETWEEN 1 AND 5),
    retry_seconds integer NOT NULL CHECK (retry_seconds BETWEEN 1 AND 86400),
    revision bigint NOT NULL CHECK (revision > 0),
    next_due timestamptz NOT NULL,
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);

-- The log has no foreign key to the definitions: a deleted job keeps its history.
CREATE TABLE sam_job_runs (
    run_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    job_id text NOT NULL,
    attempt integer NOT NULL CHECK (attempt > 0),
    trigger text NOT NULL CHECK (trigger IN ('schedule', 'run-now', 'retry')),
    state text NOT NULL CHECK (state IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    queued_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    not_before timestamptz NOT NULL DEFAULT statement_timestamp(),
    started_at timestamptz,
    finished_at timestamptz,
    error text,
    artifact text,
    cancel_requested boolean NOT NULL DEFAULT false,
    requested_by text,
    retry_of bigint
);
CREATE INDEX sam_job_runs_active ON sam_job_runs (state, not_before) WHERE state IN ('queued', 'running');
