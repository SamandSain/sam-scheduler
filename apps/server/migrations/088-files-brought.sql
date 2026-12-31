-- The file a version of a project came from (store/bring_in.rs, project_import.rs): the SHA-256 of the file. A version without it was made by
-- working in SAM. So bringing the same files again changes nothing, and a newer file takes the place of a project nobody has worked on.
ALTER TABLE sam_project_revisions ADD COLUMN file_sha256 text CHECK (file_sha256 ~ '^[0-9a-f]{64}$');

-- Bring your projects (bring.rs): what one person brings in one go. The files stay until their projects are on the server or the person lets
-- them go; the list of what became of each project stays after that.
CREATE TABLE sam_brings (
    bring_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id text NOT NULL REFERENCES sam_accounts (account_id) ON UPDATE CASCADE ON DELETE CASCADE,
    state text NOT NULL DEFAULT 'taking' CHECK (state IN ('taking', 'reading', 'choosing', 'bringing', 'done')),
    -- Who may open the projects: 'me', 'everybody', or the accounts that were chosen.
    who jsonb,
    started_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    ended_at timestamptz
);
CREATE INDEX sam_brings_open ON sam_brings (bring_id) WHERE state IN ('reading', 'bringing');
CREATE TABLE sam_bring_files (
    bring_id bigint NOT NULL REFERENCES sam_brings (bring_id) ON DELETE CASCADE,
    file_no integer NOT NULL,
    name text NOT NULL,
    size bigint NOT NULL,
    -- When it was last changed on the person's computer, as that computer says it.
    changed text,
    bytes bytea,
    looked_at boolean NOT NULL DEFAULT false,
    problem text,
    PRIMARY KEY (bring_id, file_no)
);
CREATE TABLE sam_bring_projects (
    bring_id bigint NOT NULL,
    place integer NOT NULL,
    file_no integer NOT NULL,
    -- The name of its file, with its place in an archive, and the file's SHA-256.
    name text NOT NULL,
    file_sha256 text NOT NULL,
    line jsonb NOT NULL,
    data_date text NOT NULL,
    -- Projects of one file that are tied to each other go together: the lowest place among them.
    tied_to integer NOT NULL,
    advice text NOT NULL DEFAULT 'new',
    note text,
    state text NOT NULL DEFAULT 'listed' CHECK (state IN ('listed', 'chosen', 'copy', 'there', 'refused')),
    project_id text,
    revision bigint,
    PRIMARY KEY (bring_id, place),
    FOREIGN KEY (bring_id, file_no) REFERENCES sam_bring_files (bring_id, file_no) ON DELETE CASCADE
);
-- Projects the rule "every account opens every project" passes by, because the person who brought them wants to look through them first or
-- chose who opens them (team_access.rs). An administrator opens them all the same where administrators open everything.
CREATE TABLE sam_projects_apart (
    project_id text PRIMARY KEY REFERENCES sam_projects (project_id) ON UPDATE CASCADE ON DELETE CASCADE
);
