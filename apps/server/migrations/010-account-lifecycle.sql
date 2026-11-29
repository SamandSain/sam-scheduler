-- SAM account lifecycle (SAM-only): disable, revoke and rotate through the reviewed administrator route.
-- A revoked token leaves the account with no token, so the digest may be null; a null never matches a request.
ALTER TABLE sam_accounts ALTER COLUMN token_digest DROP NOT NULL;
ALTER TABLE sam_accounts ADD COLUMN disabled boolean NOT NULL DEFAULT false;
ALTER TABLE sam_accounts ADD COLUMN revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0);
-- An account name is unique ignoring letter case.
CREATE UNIQUE INDEX sam_accounts_name_unique_ci ON sam_accounts (lower(account_id));
