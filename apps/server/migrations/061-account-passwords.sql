-- Account passwords are independently versioned from bearer service credentials.
ALTER TABLE sam_accounts ADD COLUMN password_algorithm text;
ALTER TABLE sam_accounts ADD COLUMN password_iterations integer;
ALTER TABLE sam_accounts ADD COLUMN password_salt bytea;
ALTER TABLE sam_accounts ADD COLUMN password_hash bytea;
ALTER TABLE sam_accounts ADD CONSTRAINT sam_password_record CHECK (
    num_nonnulls(password_algorithm, password_iterations, password_salt, password_hash) = 0
    OR (num_nonnulls(password_algorithm, password_iterations, password_salt, password_hash) = 4
        AND password_algorithm = 'pbkdf2-hmac-sha256'
        AND password_iterations >= 600000 AND octet_length(password_salt) = 32
        AND octet_length(password_hash) = 32)
);

CREATE TABLE sam_password_sessions (
    token_digest bytea PRIMARY KEY CHECK (octet_length(token_digest) = 32),
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    expires_at timestamptz NOT NULL
);
CREATE INDEX sam_password_sessions_account ON sam_password_sessions (account_id);
CREATE INDEX sam_password_sessions_expiry ON sam_password_sessions (expires_at);

CREATE VIEW sam_active_credentials AS
SELECT a.account_id, a.token_digest FROM sam_accounts a
WHERE NOT a.disabled AND a.token_digest IS NOT NULL
UNION ALL
SELECT a.account_id, s.token_digest
FROM sam_password_sessions s JOIN sam_accounts a USING (account_id)
WHERE NOT a.disabled AND s.expires_at > statement_timestamp();
