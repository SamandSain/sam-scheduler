CREATE TABLE sam_eps_managers (
    source_namespace text NOT NULL REFERENCES sam_migration_eps_directories (source_namespace),
    account_id text NOT NULL REFERENCES sam_accounts (account_id),
    PRIMARY KEY (source_namespace, account_id)
);
