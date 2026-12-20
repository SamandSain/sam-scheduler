-- A seat says what kind of use an account is for: an editor seat can be given write rights and counts toward
-- SAM_MAX_EDITORS when that limit is set; a viewer seat can only be given read-only profiles and is never an
-- administrator. An account with no row here is an editor, so accounts made by any older path stay editors.
CREATE TABLE sam_account_seats (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id),
    seat text NOT NULL CHECK (seat IN ('editor', 'viewer'))
);
-- Every account that exists when this migration runs becomes an editor.
INSERT INTO sam_account_seats (account_id, seat) SELECT account_id, 'editor' FROM sam_accounts;
