ALTER TABLE sam_company_objects DROP CONSTRAINT sam_company_objects_kind_check;
ALTER TABLE sam_company_objects ADD CONSTRAINT sam_company_objects_kind_check
    CHECK (kind IN ('calendar', 'resource', 'activity_code', 'activity_udf'));


CREATE OR REPLACE FUNCTION sam_validate_company_project(target text) RETURNS void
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
        ELSIF binding.kind = 'activity_code' THEN
            SELECT code INTO actual
            FROM jsonb_array_elements(COALESCE(document->'activity_code_directory', '[]'::jsonb)) code
            WHERE code->>'id' = binding.local_id;
        ELSIF binding.kind = 'activity_udf' THEN
            SELECT field INTO actual
            FROM jsonb_array_elements(COALESCE(document->'activity_udf_definitions', '[]'::jsonb)) field
            WHERE field->>'id' = binding.local_id;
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
