-- LDAP sign-in for SAM's shared server (ADMINISTRATION-001). OFF until an administrator saves
-- settings with enabled true. One row holds the settings (servers tried in order: URL, base directory node, search
-- account, user attribute, referrals, time limit) and the search account's password sealed under the server key
-- (SAM_SECRET_KEY_FILE, as the SMTP password: "v1:<key id>:<hex>"); no route returns it. sam_ldap_accounts maps each
-- SAM account that signs in through the directory to its name there. A user's directory password is never stored.
CREATE TABLE sam_ldap_settings (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision >= 1),
    settings jsonb NOT NULL,
    bind_password_sealed text CHECK (bind_password_sealed ~ '^v1:[0-9a-f]{16}:([0-9a-f]{2}){29,}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE TABLE sam_ldap_accounts (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id),
    directory_name text NOT NULL CHECK (length(directory_name) BETWEEN 1 AND 256)
);
