-- SAM access items and resource access roots (SAM-only, ADMINISTRATION-002 part 2).
-- A profile's one privilege list now also holds four access items: see_costs, see_proficiency, see_resources and
-- edit_secure_codes. No account's access changes at the migration: every existing profile gains the three see_* items
-- (they could see all of that before), and edit_secure_codes where the profile holds edit_codes (a secure code type
-- does not exist yet, so nothing was locked). A project grant may name resource access roots (NULL means every resource).
UPDATE sam_security_profiles
   SET privileges = (SELECT array_agg(DISTINCT p COLLATE "C" ORDER BY p COLLATE "C")
                       FROM unnest(privileges || ARRAY['see_costs', 'see_proficiency', 'see_resources']) AS p);
UPDATE sam_security_profiles
   SET privileges = (SELECT array_agg(DISTINCT p COLLATE "C" ORDER BY p COLLATE "C")
                       FROM unnest(privileges || ARRAY['edit_secure_codes']) AS p)
 WHERE 'edit_codes' = ANY (privileges);

ALTER TABLE sam_project_memberships
    ADD COLUMN resource_roots text[] CHECK (resource_roots IS NULL OR cardinality(resource_roots) >= 1);
