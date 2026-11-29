-- SAM identity (ADM-IDENTITY): account personal information, the account change log, consent notices and
-- their acknowledgements. SAM-only; none of this is the standard Users dialog, and no the database sign-in is involved.

-- What SAM stores about a person beside the account name and token (shown back to that person, and to administrators).
CREATE TABLE sam_account_info (
    account_id text PRIMARY KEY REFERENCES sam_accounts (account_id),
    display_name text,
    email text,
    -- 'ldif' when an LDIF import provisioned or last updated the account; null for accounts made by hand.
    source text CHECK (source IS NULL OR source = 'ldif'),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);

-- Every committed account change. No foreign key: the history outlives the account it names.
CREATE TABLE sam_account_audit (
    audit_id bigint PRIMARY KEY CHECK (audit_id > 0),
    at timestamptz NOT NULL DEFAULT statement_timestamp(),
    actor text NOT NULL,
    account_id text NOT NULL,
    action text NOT NULL,
    from_revision bigint NOT NULL,
    to_revision bigint NOT NULL,
    summary text NOT NULL
);

-- One row per saved version of the consent notice. The latest version is the notice in force; version 0 (no rows)
-- is "no notice".
CREATE TABLE sam_consent_versions (
    version bigint PRIMARY KEY CHECK (version > 0),
    enabled boolean NOT NULL,
    message text NOT NULL,
    changed_by text NOT NULL,
    changed_at timestamptz NOT NULL DEFAULT statement_timestamp()
);

-- An account's acknowledgement of one version.
CREATE TABLE sam_consent_acks (
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    version bigint NOT NULL REFERENCES sam_consent_versions (version),
    acknowledged_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (account_id, version)
);
