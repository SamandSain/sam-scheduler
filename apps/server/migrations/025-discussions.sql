-- SAM activity Discussion and activity owner (ACTIVITIES-020, part 1 of ACTIVITIES-021). SAM-only, shared server only.
-- Posts are append-only (seq increases with every post on the server). Each account keeps its own read position
-- per activity. The owner of an activity is one account that holds a grant on the project.
-- The access item post_comments joins the profile privilege list (like see_costs); every existing profile that holds
-- edit_activities gains it, so no one who could change activities loses the ability to comment.
CREATE TABLE sam_activity_posts (
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id text NOT NULL,
    activity_id text NOT NULL CHECK (activity_id <> '' AND char_length(activity_id) <= 128),
    author text NOT NULL REFERENCES sam_accounts (account_id),
    body text NOT NULL CHECK (body <> '' AND char_length(body) <= 4000),
    posted_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE INDEX sam_activity_posts_activity ON sam_activity_posts (project_id, activity_id, seq);

CREATE TABLE sam_activity_read_state (
    project_id text NOT NULL,
    activity_id text NOT NULL,
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    last_read_seq bigint NOT NULL CHECK (last_read_seq >= 0),
    PRIMARY KEY (project_id, activity_id, account_id)
);

CREATE TABLE sam_activity_owners (
    project_id text NOT NULL,
    activity_id text NOT NULL,
    owner_id text NOT NULL REFERENCES sam_accounts (account_id),
    assigned_by text NOT NULL REFERENCES sam_accounts (account_id),
    assigned_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (project_id, activity_id)
);

UPDATE sam_security_profiles
   SET privileges = (SELECT array_agg(DISTINCT p COLLATE "C" ORDER BY p COLLATE "C")
                       FROM unnest(privileges || ARRAY['post_comments']) AS p)
 WHERE 'edit_activities' = ANY (privileges);
