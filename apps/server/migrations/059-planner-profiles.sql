-- The empty account key is the catalog published for everyone.
CREATE TABLE sam_planner_profiles (
    account_id text PRIMARY KEY,
    payload jsonb NOT NULL
);
