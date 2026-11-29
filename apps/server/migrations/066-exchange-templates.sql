CREATE TABLE IF NOT EXISTS sam_exchange_template_catalog (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    updated_by text NOT NULL REFERENCES sam_accounts (account_id)
);
