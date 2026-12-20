-- Registrations and live grants are excluded from backups. Revision authorship survives a restore.
ALTER TABLE sam_project_revisions ADD COLUMN via_app text;

CREATE TABLE sam_agent_clients (
    client_id text PRIMARY KEY,
    name text NOT NULL,
    redirects text[] NOT NULL,
    registered_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE sam_agent_codes (
    digest bytea PRIMARY KEY CHECK (octet_length(digest) = 32),
    account_id text NOT NULL REFERENCES sam_accounts(account_id),
    client_id text NOT NULL,
    name text NOT NULL,
    redirect_uri text NOT NULL,
    resource text NOT NULL,
    challenge text NOT NULL,
    read_only boolean NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '2 minutes'
);

CREATE TABLE sam_agent_grants (
    id text PRIMARY KEY,
    account_id text NOT NULL REFERENCES sam_accounts(account_id),
    client_id text,
    resource text,
    name text NOT NULL,
    read_only boolean NOT NULL,
    prefix text NOT NULL,
    token_digest bytea UNIQUE NOT NULL CHECK (octet_length(token_digest) = 32),
    access_until timestamptz NOT NULL,
    refresh_digest bytea UNIQUE CHECK (octet_length(refresh_digest) = 32),
    expires_at timestamptz NOT NULL,
    last_used timestamptz,
    CHECK ((client_id IS NULL) = (refresh_digest IS NULL)),
    CHECK ((client_id IS NULL) = (resource IS NULL))
);
CREATE INDEX sam_agent_owner ON sam_agent_grants(account_id);
CREATE TABLE sam_spent_refresh (
    digest bytea PRIMARY KEY,
    grant_id text NOT NULL REFERENCES sam_agent_grants(id) ON DELETE CASCADE
);

CREATE OR REPLACE VIEW sam_active_credentials AS
SELECT account_id, token_digest FROM sam_accounts WHERE NOT disabled AND token_digest IS NOT NULL
UNION ALL
SELECT a.account_id, s.token_digest FROM sam_password_sessions s JOIN sam_accounts a USING (account_id)
WHERE NOT a.disabled AND s.expires_at > statement_timestamp()
UNION ALL
SELECT a.account_id, g.token_digest FROM sam_agent_grants g JOIN sam_accounts a USING (account_id)
WHERE NOT a.disabled AND least(g.access_until, g.expires_at) > statement_timestamp();
