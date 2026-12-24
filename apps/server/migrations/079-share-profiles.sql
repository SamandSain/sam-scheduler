-- Four more built-in profiles, for sharing one project (080): a viewer who comments, and each role without costs. An
-- editor who does not see costs could not see what a change to resources, costs or baselines does, so that editor
-- changes none of those. A profile a company already has under one of these names is left as it is.
INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES
    ('Viewer who comments', true, ARRAY['post_comments', 'see_costs', 'see_proficiency', 'see_resources', 'view']),
    ('Viewer, costs hidden', true, ARRAY['see_proficiency', 'see_resources', 'view']),
    ('Viewer who comments, costs hidden', true, ARRAY['post_comments', 'see_proficiency', 'see_resources', 'view']),
    ('Editor, costs hidden', true, ARRAY['edit_activities', 'edit_codes', 'edit_layouts', 'post_comments', 'schedule',
                                         'see_proficiency', 'see_resources', 'view'])
ON CONFLICT DO NOTHING;
