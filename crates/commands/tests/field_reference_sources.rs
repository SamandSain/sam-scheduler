//! H3: every catalogue field has exactly one reference source per subject, stored columns
//! are columns SAM's D1 providers read, and the JSON the round's capture tool reads keeps its shape.
use sam_commands::baseline_fields::{
    FIELDS, Subject, field_by_id,
    reference_sources::{CompatOutput, ReferenceSource, RowKey, SOURCES_SCHEMA, reference_source, source_map},
};
use sam_storage::compat_source::d1_columns;

#[test]
fn every_field_and_subject_has_one_source() {
    let map = source_map();
    assert_eq!(map.schema, SOURCES_SCHEMA);
    assert_eq!(map.catalogue_fields, FIELDS.len());
    assert_eq!(map.fields.len(), FIELDS.len());
    // The plan's DD catalogue: DD-01 to DD-12.
    // 419 before DD-08's 38 EPPM web and Team Member fields (6db67e51).
    assert_eq!(map.dd_catalogue_fields, 457);
    let pairs: usize = FIELDS.iter().map(|field| field.subjects.len()).sum();
    assert_eq!(map.counts.values().sum::<usize>(), pairs);
    for (entry, field) in map.fields.iter().zip(FIELDS) {
        assert_eq!(entry.id, field.id);
        let subjects: Vec<Subject> = entry.subjects.iter().map(|s| s.subject).collect();
        assert_eq!(subjects, field.subjects);
    }
    for kind in ["stored_column", "compat_output", "evidence_pending"] {
        assert!(map.counts.get(kind).copied().unwrap_or(0) > 0, "no {kind} source");
    }
}

#[test]
fn stored_columns_are_read_by_the_d1_providers() {
    for entry in source_map().fields {
        for source in entry.subjects {
            if let ReferenceSource::StoredColumn { table, column, row_key, .. } = source.source {
                let columns = d1_columns(table).unwrap_or_else(|| panic!("{table} is not read"));
                assert!(columns.contains(&column), "{}: {table}.{column} is not read", entry.id);
                let expected = match source.subject {
                    Subject::Project if table == "PROJECT" => RowKey::Project,
                    Subject::Project | Subject::Wbs | Subject::Eps => RowKey::WbsNode,
                    Subject::Activity => RowKey::Activity,
                    Subject::Assignment => RowKey::Assignment,
                    other => panic!("{}: stored source for {other:?}", entry.id),
                };
                assert_eq!(row_key, expected, "{}", entry.id);
            }
        }
    }
}

#[test]
fn summaries_use_sumtask_and_other_subjects_fall_back_to_outputs_or_pending() {
    let field = field_by_id("dd02.earned_value_cost").unwrap();
    assert!(matches!(
        reference_source(field, Subject::Wbs),
        ReferenceSource::StoredColumn { table: "SUMTASK", column: "bcwp", .. }
));
    // The same field on an activity is read from the standard Activities spreadsheet by its title.
    match reference_source(field, Subject::Activity) {
        ReferenceSource::CompatOutput { output, header, key_headers } => {
            assert_eq!(output, CompatOutput::ActivitiesSpreadsheet);
            assert_eq!(header, field.label);
            assert_eq!(key_headers, ["Activity ID"]);
        }
        other => panic!("unexpected {other:?}"),
    }
    let lag = field_by_id("dd09.planned_lag").unwrap();
    assert!(matches!(
        reference_source(lag, Subject::Assignment),
        ReferenceSource::StoredColumn { table: "TASKRSRC", column: "target_lag_drtn_hr_cnt", .. }
));
    // EPPM web subjects are never assumed.
    let user = field_by_id("dd11.personal_name").unwrap();
    assert!(matches!(reference_source(user, Subject::User), ReferenceSource::EvidencePending { .. }));
}

#[test]
fn the_capture_tool_reads_this_json_shape() {
    let json = serde_json::to_value(source_map()).unwrap();
    assert_eq!(json["schema"], SOURCES_SCHEMA);
    let entry = json["fields"]
.as_array()
.unwrap()
.iter()
.find(|field| field["id"] == "dd01.bl_project_duration")
.unwrap();
    let wbs = entry["subjects"].as_array().unwrap().iter().find(|s| s["subject"] == "wbs").unwrap();
    assert_eq!(wbs["kind"], "stored_column");
    assert_eq!(wbs["table"], "SUMTASK");
    assert_eq!(wbs["column"], "base_drtn_hr_cnt");
    assert_eq!(wbs["compat_unit"], "hours");
    assert_eq!(wbs["row_key"], "wbs_node");
    assert_eq!(entry["unit"], "working_minutes");
    let activity = entry["subjects"].as_array().unwrap().iter().find(|s| s["subject"] == "activity").unwrap();
    assert_eq!(activity["kind"], "compat_output");
    assert_eq!(activity["output"], "activities_spreadsheet");
    assert_eq!(activity["header"], "BL Project Duration");
}
