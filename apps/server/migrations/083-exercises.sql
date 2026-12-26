-- Exercises for a class (apps/server/src/exercises.rs). A teacher puts up a project; everybody who starts it gets a copy, which
-- is an ordinary project of theirs, and hands in a version of it. The answer is an ordinary project too, which only teachers
-- can open.
CREATE TABLE sam_exercises (
    exercise_id bigint PRIMARY KEY,
    name text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 120),
    start_project text REFERENCES sam_projects (project_id) ON DELETE SET NULL,
    answer_project text REFERENCES sam_projects (project_id) ON DELETE SET NULL,
    made_by text NOT NULL REFERENCES sam_accounts (account_id),
    made_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    is_open boolean NOT NULL DEFAULT true
);

-- One row for each person who started one. compared is what compared_with (both versions, and how they were compared) gave;
-- it is worked out again when that is no longer what stands there.
CREATE TABLE sam_exercise_copies (
    exercise_id bigint NOT NULL REFERENCES sam_exercises (exercise_id) ON DELETE CASCADE,
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    project_id text NOT NULL UNIQUE REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    started_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    handed_in_revision bigint,
    handed_in_at timestamptz,
    compared_with text,
    compared jsonb,
    PRIMARY KEY (exercise_id, account_id),
    CHECK ((handed_in_revision IS NULL) = (handed_in_at IS NULL)),
    CHECK ((compared_with IS NULL) = (compared IS NULL))
);
