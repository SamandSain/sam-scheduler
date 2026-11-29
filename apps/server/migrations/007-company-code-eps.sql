ALTER TABLE sam_company_objects
    ADD COLUMN eps_owner_source_id text,
    ADD CONSTRAINT sam_company_object_eps_kind
        CHECK (eps_owner_source_id IS NULL OR kind = 'activity_code'),
    ADD CONSTRAINT sam_company_object_eps_owner
        FOREIGN KEY (source_namespace, eps_owner_source_id)
        REFERENCES sam_migration_eps_nodes (source_namespace, source_id);
