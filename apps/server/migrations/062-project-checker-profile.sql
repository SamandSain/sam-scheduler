-- The built-in project-wide Superuser profile is assigned explicitly to projects.
-- An existing custom profile of the same name gets no new access.
INSERT INTO sam_security_profiles (profile_name, builtin, privileges)
SELECT 'Project Superuser', true, privileges FROM sam_security_profiles WHERE profile_name = 'Editor'
ON CONFLICT DO NOTHING;
