-- Sign-in passes from Sam&Sain Cloud that this server has already accepted, so each one works once. A pass lives two
-- minutes at most and its row ten; a backup leaves this table out.
CREATE TABLE sam_cloud_passes (
    pass_id text PRIMARY KEY,
    expires_at timestamptz NOT NULL
);
CREATE INDEX sam_cloud_passes_expiry ON sam_cloud_passes (expires_at);
