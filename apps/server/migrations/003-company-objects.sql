ALTER TABLE sam_migration_projects
    ADD CONSTRAINT sam_migration_project_namespace UNIQUE (source_namespace, project_id);

CREATE TABLE sam_company_objects (
    source_namespace text NOT NULL CHECK (source_namespace <> ''),
    kind text NOT NULL CHECK (kind IN ('calendar', 'resource')),
    source_id text NOT NULL CHECK (source_id <> ''),
    revision bigint NOT NULL CHECK (revision > 0),
    definition jsonb NOT NULL CHECK (definition->>'id' IS NOT DISTINCT FROM source_id),
    PRIMARY KEY (source_namespace, kind, source_id)
);

CREATE TABLE sam_company_projections (
    project_id text NOT NULL,
    kind text NOT NULL,
    local_id text NOT NULL CHECK (local_id <> ''),
    source_namespace text NOT NULL,
    source_id text NOT NULL,
    PRIMARY KEY (project_id, kind, local_id),
    UNIQUE (source_namespace, kind, source_id, project_id),
    FOREIGN KEY (source_namespace, project_id)
        REFERENCES sam_migration_projects (source_namespace, project_id),
    FOREIGN KEY (source_namespace, kind, source_id)
        REFERENCES sam_company_objects (source_namespace, kind, source_id)
);

-- The project keeps its local IDs and materialized schedule inputs. The directory
-- remains authoritative for the current heads, including writes from a running
-- older server. Historical revisions remain intact.
CREATE FUNCTION sam_validate_company_project(target text) RETURNS void
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
DECLARE
    binding record;
    document jsonb;
    expected jsonb;
    actual jsonb;
    local_calendar text;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM sam_company_projections WHERE project_id = target) THEN
        RETURN;
    END IF;
    SELECT convert_from(r.state_payload, 'UTF8')::jsonb->'document' INTO STRICT document
    FROM sam_projects p JOIN sam_project_revisions r
        ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
    WHERE p.project_id = target;
    FOR binding IN
        SELECT b.kind, b.local_id, b.source_namespace, o.definition
        FROM sam_company_projections b JOIN sam_company_objects o
            USING (source_namespace, kind, source_id)
        WHERE b.project_id = target
    LOOP
        expected := jsonb_set(binding.definition, '{id}', to_jsonb(binding.local_id));
        IF binding.kind = 'calendar' THEN
            SELECT calendar INTO actual
            FROM jsonb_array_elements(
                jsonb_build_array(document #> '{input,calendar}')
                || COALESCE(document #> '{input,additional_calendars}', '[]'::jsonb)
) calendar WHERE calendar->>'id' = binding.local_id;
        ELSE
            IF expected ? 'calendar_id' THEN
                SELECT local_id INTO local_calendar FROM sam_company_projections
                WHERE project_id = target AND kind = 'calendar'
                    AND source_namespace = binding.source_namespace
                    AND source_id = expected->>'calendar_id';
                IF NOT FOUND THEN
                    RAISE check_violation USING MESSAGE = 'Company resource calendar projection is missing';
                END IF;
                expected := jsonb_set(expected, '{calendar_id}', to_jsonb(local_calendar));
            END IF;
            SELECT resource INTO actual
            FROM jsonb_array_elements(COALESCE(document->'resource_directory', '[]'::jsonb)) resource
            WHERE resource->>'id' = binding.local_id;
        END IF;
        IF actual IS DISTINCT FROM expected THEN
            RAISE check_violation USING MESSAGE = format(
                'Project %s: bound company %s %s must match its directory definition',
                target, binding.kind, binding.local_id
), CONSTRAINT = 'sam_company_projection_definition';
        END IF;
    END LOOP;
END;
$$;

CREATE FUNCTION sam_enforce_company_project() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
BEGIN
    PERFORM sam_validate_company_project(NEW.project_id);
    RETURN NULL;
END;
$$;

CREATE FUNCTION sam_enforce_company_definition() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
BEGIN
    PERFORM sam_validate_company_project(project_id)
    FROM sam_company_projections
    WHERE (source_namespace, kind, source_id) =
        (NEW.source_namespace, NEW.kind, NEW.source_id);
    RETURN NULL;
END;
$$;

CREATE CONSTRAINT TRIGGER sam_company_head
AFTER UPDATE ON sam_projects DEFERRABLE INITIALLY DEFERRED
FOR EACH ROW EXECUTE FUNCTION sam_enforce_company_project();

CREATE CONSTRAINT TRIGGER sam_company_binding
AFTER INSERT OR UPDATE ON sam_company_projections DEFERRABLE INITIALLY DEFERRED
FOR EACH ROW EXECUTE FUNCTION sam_enforce_company_project();

CREATE CONSTRAINT TRIGGER sam_company_definition
AFTER UPDATE ON sam_company_objects DEFERRABLE INITIALLY DEFERRED
FOR EACH ROW EXECUTE FUNCTION sam_enforce_company_definition();
