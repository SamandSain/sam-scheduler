-- Issue Notify (CONTROLS-017): the history of notifications made about a project issue. Each row records one Notify
-- request: who made it, the sender address used, the recipients, the subject and body, and the ids of the messages it
-- left in the local mail capture (sam_mail_capture). Nothing is ever delivered. The history is append-only and is kept
-- when the issue or the sending account is later removed; it goes with its project.
CREATE TABLE sam_issue_notifications (
    project_id text NOT NULL REFERENCES sam_projects(project_id) ON DELETE CASCADE,
    issue_id text NOT NULL CHECK (issue_id <> ''),
    seq bigint NOT NULL CHECK (seq > 0),
    sender text NOT NULL,
    from_address text NOT NULL,
    recipients jsonb NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    capture_ids jsonb NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (project_id, issue_id, seq)
);
