-- A class (apps/server/src/class.rs, exercises.rs): who works with whom on an exercise, and who may send links. An exercise without a row
-- in sam_exercise_ways is one everybody does alone, as all were before.
CREATE TABLE sam_exercise_ways (
    exercise_id bigint PRIMARY KEY REFERENCES sam_exercises (exercise_id) ON DELETE CASCADE,
    way text NOT NULL CHECK (way IN ('groups', 'everybody'))
);

-- The group of somebody in one exercise. Nobody in it: that person works alone.
CREATE TABLE sam_exercise_members (
    exercise_id bigint NOT NULL REFERENCES sam_exercises (exercise_id) ON DELETE CASCADE,
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    group_no integer NOT NULL CHECK (group_no BETWEEN 1 AND 500),
    PRIMARY KEY (exercise_id, account_id)
);

-- The one copy of a group, handed in once for all of them; group 0 is the whole class. The columns are those of sam_exercise_copies.
CREATE TABLE sam_group_copies (
    exercise_id bigint NOT NULL REFERENCES sam_exercises (exercise_id) ON DELETE CASCADE,
    group_no integer NOT NULL CHECK (group_no BETWEEN 0 AND 500),
    project_id text NOT NULL UNIQUE REFERENCES sam_projects (project_id) ON DELETE CASCADE,
    started_by text NOT NULL REFERENCES sam_accounts (account_id),
    started_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    handed_in_by text REFERENCES sam_accounts (account_id),
    handed_in_revision bigint,
    handed_in_at timestamptz,
    compared_with text,
    compared jsonb,
    PRIMARY KEY (exercise_id, group_no),
    CHECK ((handed_in_revision IS NULL) = (handed_in_at IS NULL)),
    CHECK ((handed_in_revision IS NULL) = (handed_in_by IS NULL)),
    CHECK ((compared_with IS NULL) = (compared IS NULL))
);

-- The students of a class who may share what they made: by link, by email, and by phone.
CREATE TABLE sam_class_links (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id)
);

-- What holds for the whole class. One row, or none while nothing was changed.
CREATE TABLE sam_class_rules (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    own_projects boolean NOT NULL DEFAULT false
);
