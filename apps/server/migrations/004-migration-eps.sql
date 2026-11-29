CREATE TABLE sam_migration_eps_directories (
    source_namespace text PRIMARY KEY CHECK (source_namespace <> ''),
    revision bigint NOT NULL CHECK (revision > 0)
);

CREATE TABLE sam_migration_eps_nodes (
    source_namespace text NOT NULL REFERENCES sam_migration_eps_directories (source_namespace),
    source_id text NOT NULL CHECK (source_id <> ''),
    name text NOT NULL CHECK (name <> ''),
    parent_source_id text,
    PRIMARY KEY (source_namespace, source_id),
    FOREIGN KEY (source_namespace, parent_source_id)
        REFERENCES sam_migration_eps_nodes (source_namespace, source_id)
        DEFERRABLE INITIALLY DEFERRED
);

CREATE TABLE sam_migration_eps_placements (
    source_namespace text NOT NULL,
    project_source_id text NOT NULL,
    eps_source_id text NOT NULL,
    PRIMARY KEY (source_namespace, project_source_id),
    FOREIGN KEY (source_namespace, project_source_id)
        REFERENCES sam_migration_projects (source_namespace, source_id),
    FOREIGN KEY (source_namespace, eps_source_id)
        REFERENCES sam_migration_eps_nodes (source_namespace, source_id)
);
