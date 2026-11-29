-- SAM project locks (ADMINISTRATION-004 Exclusive project access, ADMINISTRATION-005 Check-in and check-out, part 1).
-- At most one lock per project. 'exclusive': only the holder commits, everyone else reads. 'checked_out': nobody commits
-- through the normal routes; the holder's check-in is the one write. base_revision is the head when the lock was taken.
-- The rules are sam_storage::locks; the lock never expires by itself.
CREATE TABLE sam_project_locks (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('exclusive', 'checked_out')),
    holder_account_id text NOT NULL REFERENCES sam_accounts (account_id) ON DELETE CASCADE,
    base_revision bigint NOT NULL CHECK (base_revision > 0),
    taken_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
