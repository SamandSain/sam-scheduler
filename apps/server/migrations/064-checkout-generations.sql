-- Keep the last generation through release so a repeated checkout at the same revision has a distinct identity.
CREATE TABLE sam_checkout_generations (
    project_id text PRIMARY KEY REFERENCES sam_projects(project_id) ON DELETE CASCADE,
    checkout jsonb NOT NULL CHECK (jsonb_typeof(checkout) = 'object')
);
