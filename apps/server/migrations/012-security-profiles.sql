-- SAM security profiles (SAM-only, ADMINISTRATION-002-SAM-PROFILES): a project grant names a profile, a named
-- set of SAM privileges, instead of a role. Two built-in profiles carry exactly what the two roles did:
-- Viewer (view) and Editor (every privilege). Existing grants keep their effect: viewer becomes Viewer, editor becomes Editor.
CREATE TABLE sam_security_profiles (
    profile_name text PRIMARY KEY CHECK (profile_name <> '' AND char_length(profile_name) <= 64),
    builtin boolean NOT NULL DEFAULT false,
    -- Sorted, distinct privilege IDs; always includes 'view'. The server validates the IDs.
    privileges text[] NOT NULL CHECK (cardinality(privileges) >= 1 AND 'view' = ANY (privileges)),
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0)
);
CREATE UNIQUE INDEX sam_security_profiles_name_unique_ci ON sam_security_profiles (lower(profile_name));

INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES
    ('Viewer', true, ARRAY['view']),
    ('Editor', true, ARRAY['edit_activities', 'edit_baselines', 'edit_codes', 'edit_costs', 'edit_layouts',
                           'edit_resources', 'schedule', 'view']);

ALTER TABLE sam_project_memberships ADD COLUMN profile text REFERENCES sam_security_profiles (profile_name);
UPDATE sam_project_memberships SET profile = CASE role WHEN 'editor' THEN 'Editor' ELSE 'Viewer' END;
ALTER TABLE sam_project_memberships ALTER COLUMN profile SET NOT NULL;
ALTER TABLE sam_project_memberships DROP COLUMN role;
