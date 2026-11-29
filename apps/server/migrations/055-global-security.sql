-- SAM global security profiles and user OBS assignments (ADMINISTRATION-001, -002): one revisioned document
-- (sam_domain::global_security::Settings). A project grant that a user's OBS assignment gives is an ordinary
-- membership row marked with the OBS element it came from; an explicit grant (granted_by_obs NULL) always wins.
CREATE TABLE sam_global_security (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
ALTER TABLE sam_project_memberships ADD COLUMN granted_by_obs text;
