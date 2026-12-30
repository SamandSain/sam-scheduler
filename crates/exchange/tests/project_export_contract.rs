use sam_domain::workspace::ProjectDocument;
use sam_exchange::{TextEncoding, XerDocument, project_export};
use std::collections::BTreeMap;

fn document() -> ProjectDocument {
    let input = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap();
    let settings = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap();
    let mut d = ProjectDocument {
        native_compat: None,
        original_source_xer: None,
        assignment_pricing: None,
        interproject_relationships: vec![],
        activity_planned_finishes: BTreeMap::new(),
        activity_numbering: None,
        activity_expenses: vec![],
        activity_steps: vec![],
        activity_notes: vec![],
        activity_details: vec![],
        finance: vec![],
        global_changes: vec![],
        thresholds: vec![],
        resource_cost_accounts: vec![],
        resource_details: vec![],
        project_issues: vec![],
        project_risks: vec![],
        top_down: vec![],
        project_record: None,
        expense_categories: vec![],
        cost_accounts: vec![],
        activity_udf_definitions: vec![],
        activity_udf_values: vec![],
        activity_code_directory: vec![],
        structure_codes: vec![],
        subject_udfs: vec![],
        activity_code_assignments: vec![],
        resource_directory: vec![],
        schema_version: 1,
        source_xer: None,
        activity_source_codes: BTreeMap::new(),
        wbs_source_codes: Default::default(),
        adopted_families: Default::default(),
        source_project_ids: Default::default(),
        activity_guids: BTreeMap::new(),
        name: "Original exchange project".into(),
        input,
        settings,
        activity_names: BTreeMap::new(),
        wbs_names: BTreeMap::new(),
        wbs_categories: BTreeMap::new(),
        wbs_details: None,
    };
    for a in &d.input.activities {
        d.activity_names
.insert(a.id.clone(), format!("Work {}", a.id));
    }
    for w in &d.input.wbs {
        d.wbs_names.insert(
            w.id.clone(),
            if w.parent.is_none() {
                d.name.clone()
            } else {
                "Work package".into()
            },
);
    }
    d
}

#[test]
fn project_activity_numbering_roundtrips_without_changing_source_bytes() {
    let mut original = document();
    let expected = sam_domain::workspace::ActivityNumbering {
        prefix: "JOB-".into(), base: "2400".into(), step: "25".into(),
    };
    original.activity_numbering = Some(expected.clone());
    let bytes = project_export::export(&original, "2026-11-07", "CAD").unwrap().bytes;
    let mut imported = sam_exchange::project_import::preview(bytes.clone(), TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&original.settings)).unwrap();
    assert_eq!(imported.document.activity_numbering, Some(expected));
    assert_eq!(sam_exchange::source_names::export(&imported.document).unwrap().bytes, bytes);
    imported.document.activity_numbering.as_mut().unwrap().step = "99".into();
    let changed = sam_exchange::source_names::export(&imported.document).unwrap();
    let reread = sam_exchange::project_import::preview(changed.bytes, TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&original.settings)).unwrap();
    assert_eq!(reread.document.activity_numbering.unwrap().step, "99");
    imported.document.activity_numbering = None; // legacy persisted import
    assert_eq!(sam_exchange::source_names::export(&imported.document).unwrap().bytes, bytes);
}

#[test]
fn project_numbering_adds_missing_source_columns_and_roundtrips() {
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "CAD").unwrap().bytes;
    let text = String::from_utf8(bytes).unwrap();
    let mut in_project = false;
    let mut keep = Vec::new();
    let mut modified = String::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with("%T\t") { in_project = line.starts_with("%T\tPROJECT\r") || line.starts_with("%T\tPROJECT\n"); }
        let ending = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
        if in_project && line.starts_with("%F\t") {
            let fields: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
            keep = fields.iter().map(|f| !["task_code_prefix", "task_code_base", "task_code_step"].contains(f)).collect();
            modified.push_str(&fields.iter().zip(&keep).filter_map(|(v,k)| k.then_some(*v)).collect::<Vec<_>>().join("\t"));
            modified.push_str(ending);
        } else if in_project && line.starts_with("%R\t") {
            let fields: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
            modified.push_str(&fields.iter().zip(&keep).filter_map(|(v,k)| k.then_some(*v)).collect::<Vec<_>>().join("\t"));
            modified.push_str(ending);
        } else { modified.push_str(line); }
    }
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
    let mut imported = sam_exchange::project_import::preview(modified.as_bytes().to_vec(), TextEncoding::Windows1252, context.clone()).unwrap().document;
    assert!(imported.activity_numbering.is_none());
    assert_eq!(sam_exchange::source_codes::export(&imported).unwrap().bytes, modified.as_bytes());
    imported.activity_numbering = Some(sam_domain::workspace::ActivityNumbering { prefix:"JOB-".into(), base:"0042".into(), step:"3".into() });
    let output = sam_exchange::source_codes::export(&imported).unwrap();
    let mut expected = String::new();
    let mut project = false;
    for line in modified.split_inclusive('\n') {
        if line.starts_with("%T\t") { project = line.starts_with("%T\tPROJECT\r") || line.starts_with("%T\tPROJECT\n"); }
        let content = line.trim_end_matches(['\r', '\n']);
        expected.push_str(content);
        if project && line.starts_with("%F\t") { expected.push_str("\ttask_code_prefix\ttask_code_base\ttask_code_step"); }
        if project && line.starts_with("%R\t") { expected.push_str("\tJOB-\t0042\t3"); }
        expected.push_str(&line[content.len()..]);
    }
    assert_eq!(output.bytes, expected.as_bytes());
    let reread = sam_exchange::project_import::preview(output.bytes, TextEncoding::Windows1252, context).unwrap().document;
    assert_eq!(reread.activity_numbering, imported.activity_numbering);
    let ordinary = sam_exchange::source_schedule::export(&imported, None).unwrap();
    let ordinary = XerDocument::parse(ordinary.bytes, TextEncoding::Windows1252).unwrap();
    let project = ordinary.table("PROJECT").unwrap();
    assert_eq!(project.rows[0][project.field("task_code_step").unwrap()], "3");
    assert_eq!(imported.source_xer.unwrap().bytes, modified.as_bytes());
}

#[test]
fn source_project_dates_roundtrip_and_unchanged_bytes_survive() {
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
    let mut imported = sam_exchange::project_import::preview(bytes.clone(), TextEncoding::Windows1252, context.clone()).unwrap().document;
    assert_eq!(sam_exchange::source_codes::export(&imported).unwrap().bytes, bytes);
    imported.input.project.planned_start = "2027-02-01 08:00".into();
    imported.input.project.data_date = "2027-02-03 12:00".into();
    let output = sam_exchange::source_codes::export(&imported).unwrap();
    let reparsed = sam_exchange::project_import::preview(output.bytes, TextEncoding::Windows1252, context).unwrap().document;
    assert_eq!(reparsed.input.project.planned_start, imported.input.project.planned_start);
    assert_eq!(reparsed.input.project.data_date, imported.input.project.data_date);
    let schedule = sam_exchange::source_schedule::export(&imported, None).unwrap();
    let table = XerDocument::parse(schedule.bytes, TextEncoding::Windows1252).unwrap();
    let project = table.table("PROJECT").unwrap();
    assert_eq!(project.rows[0][project.field("last_recalc_date").unwrap()], "2027-02-03 12:00");
    imported.input.project.data_date = "2027-02-30 12:00".into();
    assert!(sam_exchange::source_codes::export(&imported).is_err());
}

#[test]
fn project_dates_and_must_finish_roundtrip_for_native_and_source() {
    let mut native = document();
    native.input.project.data_date = "2026-11-10 08:00".into();
    native.input.project.must_finish_by = Some("2026-11-30 17:00".into());
    let bytes = project_export::export(&native, "2026-11-07", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&native.settings);
    let mut imported = sam_exchange::project_import::preview(bytes.clone(), TextEncoding::Windows1252, context.clone()).unwrap().document;
    assert_eq!(imported.input.project.data_date, native.input.project.data_date);
    assert_eq!(imported.input.project.must_finish_by, native.input.project.must_finish_by);
    assert_eq!(sam_exchange::source_codes::export(&imported).unwrap().bytes, bytes);
    imported.input.project.must_finish_by = Some("2026-12-02 17:00".into());
    let output = sam_exchange::source_codes::export(&imported).unwrap();
    let mut reread = sam_exchange::project_import::preview(output.bytes, TextEncoding::Windows1252, context.clone()).unwrap().document;
    assert_eq!(reread.input.project.must_finish_by, imported.input.project.must_finish_by);
    let schedule = sam_exchange::source_schedule::export(&imported, None).unwrap();
    let table = XerDocument::parse(schedule.bytes, TextEncoding::Windows1252).unwrap();
    let project = table.table("PROJECT").unwrap();
    assert_eq!(project.rows[0][project.field("plan_end_date").unwrap()], "2026-12-02 17:00");
    reread.input.project.must_finish_by = None;
    let cleared = sam_exchange::source_codes::export(&reread).unwrap();
    let again = sam_exchange::project_import::preview(cleared.bytes, TextEncoding::Windows1252, context).unwrap().document;
    assert_eq!(again.input.project.must_finish_by, None);
}

#[test]
fn source_project_dates_preserve_the_other_fallback_date() {
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "CAD").unwrap().bytes;
    let text = String::from_utf8(bytes).unwrap();
    for blank_field in ["plan_start_date", "last_recalc_date"] {
        let mut in_project = false;
        let mut column = 0;
        let mut modified = String::new();
        for line in text.split_inclusive('\n') {
            if line.starts_with("%T\t") { in_project = line.starts_with("%T\tPROJECT\r") || line.starts_with("%T\tPROJECT\n"); }
            if in_project && line.starts_with("%F\t") {
                column = line.trim_end_matches(['\r', '\n']).split('\t').position(|v| v == blank_field).unwrap();
            }
            if in_project && line.starts_with("%R\t") {
                let ending = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
                let mut values: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
                values[column] = "";
                modified.push_str(&values.join("\t")); modified.push_str(ending);
            } else { modified.push_str(line); }
        }
        let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
        let mut imported = sam_exchange::project_import::preview(modified.as_bytes().to_vec(), TextEncoding::Windows1252, context.clone()).unwrap().document;
        let old = imported.input.project.clone();
        if blank_field == "plan_start_date" { imported.input.project.data_date = "2027-02-03 12:00".into(); }
        else { imported.input.project.planned_start = "2027-02-01 08:00".into(); }
        let output = sam_exchange::source_codes::export(&imported).unwrap();
        let roundtrip = sam_exchange::project_import::preview(output.bytes, TextEncoding::Windows1252, context).unwrap().document.input.project;
        if blank_field == "plan_start_date" { assert_eq!(roundtrip.planned_start, old.planned_start); }
        else { assert_eq!(roundtrip.data_date, old.data_date); }
        assert_eq!(roundtrip.planned_start, imported.input.project.planned_start);
        assert_eq!(roundtrip.data_date, imported.input.project.data_date);
    }
}

#[test]
fn nonworking_calendar_export_changes_only_calendar_data_and_imports() {
    let mut d = document();
    let baseline = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    // Independently known OLE anchor, not the writer's epoch calculation.
    d.input.calendar.exceptions = vec![serde_json::json!({
        "kind":"sam_dated_override_v1", "date":"1970-01-01", "work_intervals":[]
    })];
    let output = project_export::export(&d, "2026-11-07", "CAD").unwrap();
    let expected = String::from_utf8(baseline).unwrap().replacen(
        "(0||Exceptions()())", "(0||Exceptions()((0||0(d|25569)())))", 1);
    assert_eq!(output.bytes, expected.as_bytes());
    let preview = sam_exchange::project_import::preview(output.bytes, TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&d.settings)).unwrap();
    assert_eq!(preview.document.input.calendar.exceptions, d.input.calendar.exceptions);
    assert!(preview.report.calculation_blockers.is_empty());
    assert!(!output.report.calculated_dates_included);
}

#[test]
fn nonworking_calendar_writer_refuses_unproved_or_opaque_overrides() {
    let base = document();
    let closure = serde_json::json!({"kind":"sam_dated_override_v1", "date":"1970-01-01", "work_intervals":[]});
    // A working exception is written with its hours.
    let mut worked = base.clone();
    worked.input.calendar.exceptions = vec![serde_json::json!({"kind":"sam_dated_override_v1", "date":"1970-01-01", "work_intervals":[["08:00","12:00"]]})];
    let text = String::from_utf8(project_export::export(&worked, "2026-11-07", "CAD").unwrap().bytes).unwrap();
    assert!(text.contains("(0||0(d|25569)((0||0(s|08:00|f|12:00)())))"));
    for values in [
        vec![serde_json::json!({"date":"1970-01-01", "work_intervals":[]})],
        vec![serde_json::json!({"kind":"sam_dated_override_v1", "date":"1970-01-01", "work_intervals":[], "extra":true})],
        vec![closure.clone(), closure],
        vec![serde_json::json!({"kind":"sam_dated_override_v1", "date":"1900-02-29", "work_intervals":[]})],
        vec![serde_json::json!({"kind":"sam_dated_override_v1", "date":"2201-01-01", "work_intervals":[]})],
    ] {
        let mut bad = base.clone(); bad.input.calendar.exceptions = values;
        assert!(project_export::export(&bad, "2026-11-07", "CAD").is_err());
    }
}

#[test]
fn nonworking_calendar_import_refuses_malformed_or_unproved_exceptions() {
    let d = document();
    let baseline = String::from_utf8(project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes).unwrap();
    for child in [
        "(0||0(d|25569.5)())", "(0||0(d|-1)())", "(0||0(d|025569)())",
        "(0||0(d|+25569)())", "(0||0(d|999999999999999999999999)())",
        "(0||0(d|25569|extra|1)())",
        // numbers every exception 0 and the reader checks only that the number is a plain integer, so "(0||1(d|25569))" is read.
        "(0||0(d|0)())",
        "(0||0(d|109940)())",
    ] {
        let text = baseline.replacen("(0||Exceptions()())", &format!("(0||Exceptions()({child}))"), 1);
        // calendar standing in and Schedule blocked, the blocker naming the calendar.
        let read = sam_exchange::project_import::preview(text.into_bytes(), TextEncoding::Windows1252,
            sam_exchange::project_import::ImportContext::from_settings(&d.settings));
        match read {
            // importfix 2 (the 25.12 release, xf-unreadable-calendar): The standard behaviour schedules such a project on its default calendar, so the import notes name the calendar and Schedule is not blocked.
            Ok(p) => assert!(p.report.notes.iter().any(|n| n.contains("could not be read")), "{child}: {:?}", p.report.notes),
            Err(e) => panic!("{child}: refused instead of opening with a blocker: {e}"),
        }
    }
    // A repeated exception date is accepted since X12 (5ee55649): the last entry is kept and the
    // import Preview reports it, the standard precedence unverified.
    let repeated = baseline.replacen("(0||Exceptions()())", "(0||Exceptions()((0||0(d|25569)())(0||1(d|25569)())))", 1);
    let preview = sam_exchange::project_import::preview(repeated.into_bytes(), TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&d.settings)).unwrap();
    let kept: Vec<_> = preview.document.input.calendars()
.flat_map(|c| c.exceptions.iter())
.filter(|e| e["date"] == "1970-01-01")
.collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(preview.report.notes.iter().any(|n| n.contains("repeated exception") && n.contains("the original precedence unverified")), "{:?}", preview.report.notes);
}

#[test]
fn xer_export_preserves_inputs_and_references_without_borrowed_dates() {
    let mut d = document();
    let exported = project_export::export(&d, "2026-11-07", "CAD").unwrap();
    let xer = XerDocument::parse(exported.bytes.clone(), TextEncoding::Windows1252).unwrap();
    assert_eq!(xer.table("PROJECT").unwrap().rows.len(), 1);
    let tasks = xer.table("TASK").unwrap();
    let code = tasks.field("task_code").unwrap();
    let duration = tasks.field("remain_drtn_hr_cnt").unwrap();
    assert_eq!(tasks.rows[0][code], "A1000");
    assert_eq!(tasks.rows[0][duration], "16");
    assert!(tasks.field("early_start_date").is_err());
    assert!(tasks.field("early_end_date").is_err());
    let p = xer.table("TASKPRED").unwrap();
    let id = tasks.field("task_id").unwrap();
    assert_eq!(
        p.rows[0][p.field("pred_task_id").unwrap()],
        tasks.rows[0][id]
);
    assert_eq!(p.rows[0][p.field("task_id").unwrap()], tasks.rows[1][id]);
    assert!(!exported.report.warnings.is_empty());
    d.input.activities.reverse();
    d.input.wbs.reverse();
    assert_eq!(
        exported.bytes,
        project_export::export(&d, "2026-11-07", "CAD")
.unwrap()
.bytes
);
}

#[test]
fn xer_export_preserves_unicode_and_rejects_invalid_or_unsupported_inputs() {
    let d = document();
    for (date, currency) in [
        ("2026-02-30", "CAD"),
        ("2026-11-07", "cad"),
        ("2026-11-07\t", "CAD"),
    ] {
        assert!(project_export::export(&d, date, currency).is_err());
    }
    let mut unicode = d.clone();
    let name = "Caf\u{e9} \u{1f600}";
    unicode.activity_names.insert("A1000".into(), name.into());
    let written = project_export::export(&unicode, "2026-11-07", "CAD").unwrap();
    assert_eq!(written.report.encoding, "utf8");
    assert!(written.report.warnings.iter().any(|w| w.contains("UTF-8")));
    let reread = XerDocument::parse(written.bytes, TextEncoding::Utf8).unwrap();
    let tasks = reread.table("TASK").unwrap();
    assert_eq!(tasks.rows[0][tasks.field("task_name").unwrap()], name);
    let mut bad = d.clone();
    bad.activity_names
.insert("A1000".into(), "Injected\tfield".into());
    assert!(project_export::export(&bad, "2026-11-07", "CAD").is_err());
    bad = d.clone();
    // FLOAT-1 admitted the progress modes and B33 LAG-CALENDAR all four lag calendars; an unknown one is outside the profile.
    bad.settings.lag_calendar = "unknown".into();
    assert!(
        project_export::export(&bad, "2026-11-07", "CAD")
.err()
.unwrap()
.contains("XER export profile")
);
    bad = d.clone();
    bad.input.activities[0].status = "in_progress".into();
    assert!(
        project_export::export(&bad, "2026-11-07", "CAD")
.err()
.unwrap()
.contains("remaining duration")
);
    bad = d.clone();
    bad.input.relationships[0].relationship_type = "UNKNOWN".into();
    assert!(
        project_export::export(&bad, "2026-11-07", "CAD")
.err()
.unwrap()
.contains("XER export profile")
);
    bad = d.clone();
    bad.activity_names
.insert("UNKNOWN".into(), "Do not discard".into());
    assert!(project_export::export(&bad, "2026-11-07", "CAD").is_err());
    bad = d.clone();
    bad.wbs_names.insert(
        d.input
.wbs
.iter()
.find(|w| w.parent.is_none())
.unwrap()
.id
.clone(),
        "Different root name".into(),
);
    assert!(project_export::export(&bad, "2026-11-07", "CAD").is_ok());
    bad = d;
    bad.activity_names
.insert("A1000".into(), "Caf\u{e9} work".into());
    let x = project_export::export(&bad, "2026-11-07", "CAD").unwrap();
    let parsed = XerDocument::parse(x.bytes, TextEncoding::Windows1252).unwrap();
    let t = parsed.table("TASK").unwrap();
    assert_eq!(t.rows[0][t.field("task_name").unwrap()], "Caf\u{e9} work");
}

#[test]
fn signed_fs_export_changes_only_lag_cells_and_preserves_zero_bytes() {
    let mut d = document();
    let zero = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    for lag in [3, -2, 0] {
        d.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(lag);
        let output = project_export::export(&d, "2026-11-07", "CAD").unwrap();
        let parsed = XerDocument::parse(output.bytes.clone(), TextEncoding::Windows1252).unwrap();
        let links = parsed.table("TASKPRED").unwrap();
        assert_eq!(links.rows[0][links.field("lag_hr_cnt").unwrap()], lag.to_string());
        let expected = String::from_utf8(zero.clone()).unwrap().replacen(
            "\tPR_FS\t0\r\n", &format!("\tPR_FS\t{lag}\r\n"), 1);
        assert_eq!(output.bytes, expected.into_bytes());
        assert!(!output.report.calculated_dates_included);
    }
    for kind in ["ss", "PR_FS", "FS\t"] {
        d.input.relationships[0].relationship_type = kind.into();
        assert!(project_export::export(&d, "2026-11-07", "CAD").err().unwrap().contains("profile"));
    }
}

#[test]
fn four_relationship_types_change_only_enum_and_lag_cells() {
    let mut d = document();
    let baseline = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    for kind in ["FS", "SS", "FF", "SF"] {
        for lag in [-3, 0, 5] {
            d.input.relationships[0].relationship_type = kind.into();
            d.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(lag);
            let output = project_export::export(&d, "2026-11-07", "CAD").unwrap();
            let expected = String::from_utf8(baseline.clone()).unwrap().replacen(
                "\tPR_FS\t0\r\n", &format!("\tPR_{kind}\t{lag}\r\n"), 1);
            assert_eq!(output.bytes, expected.into_bytes());
            assert!(!output.report.calculated_dates_included);
        }
    }
}

#[test]
fn mixed_relationship_order_references_and_remaining_guards() {
    let mut d = document();
    let mut activity = d.input.activities[1].clone();
    activity.id = "A1020".into();
    d.activity_names.insert(activity.id.clone(), "Third task".into());
    d.input.activities.push(activity);
    let mut second = d.input.relationships[0].clone();
    second.predecessor = "A1010".into();
    second.successor = "A1020".into();
    d.input.relationships.push(second);
    d.input.relationships[0].relationship_type = "SS".into();
    d.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(3);
    d.input.relationships[1].relationship_type = "FF".into();
    d.input.relationships[1].lag_hours = sam_domain::schedule::SignedHours::from_whole(-2);
    let mut third = d.input.relationships[0].clone();
    third.successor = d.input.relationships[1].successor.clone();
    third.relationship_type = "SF".into();
    third.lag_hours = sam_domain::schedule::SignedHours::from_whole(5);
    d.input.relationships.push(third);
    let bytes = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    let xer = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let links = xer.table("TASKPRED").unwrap();
    let observed: Vec<_> = links.rows.iter().map(|r| (
        r[links.field("task_pred_id").unwrap()].as_str(),
        r[links.field("pred_task_id").unwrap()].as_str(),
        r[links.field("task_id").unwrap()].as_str(),
        r[links.field("pred_type").unwrap()].as_str(),
        r[links.field("lag_hr_cnt").unwrap()].as_str(),
)).collect();
    assert_eq!(observed, vec![
        ("10001", "10001", "10002", "PR_SS", "3"),
        ("10002", "10001", "10003", "PR_SF", "5"),
        ("10003", "10002", "10003", "PR_FF", "-2"),
    ]);
    d.input.relationships.reverse();
    assert_eq!(bytes, project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes);
    for mutation in [0, 1, 2, 3, 5, 6] {
        let mut bad = d.clone();
        match mutation {
            0 => bad.input.relationships[0].successor = "MISSING".into(),
            1 => bad.input.relationships.push(bad.input.relationships[0].clone()),
            2 => bad.settings.lag_calendar = "unknown".into(),
            // A not-started activity's Expected Finish is written as the 22.12 release writes it
            // (not_started_expected_finish_is_written; fix-03b); an actual date is not.
            3 => bad.input.activities[0].actual_start = Some("2026-11-10 08:00".into()),
            5 => bad.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_minutes(i32::MAX),
            _ => bad.input.activities[0].activity_type = "start_milestone".into(),
        }
        assert!(project_export::export(&bad, "2026-11-07", "CAD").is_err(), "mutation {mutation}");
    }
    // Two links of different types between the same two activities, start to start and finish to finish, are two rows. The same type
    // twice is refused (mutation 1).
    let mut repeated = d.clone();
    let mut other = repeated.input.relationships[0].clone();
    other.relationship_type = if other.relationship_type == "FS" { "FF".into() } else { "FS".into() };
    repeated.input.relationships.push(other);
    let both = project_export::export(&repeated, "2026-11-07", "CAD").unwrap().report;
    assert_eq!(both.relationships, d.input.relationships.len() + 1);
    // Leveling during scheduling is exported since X4 (26611dad); XER cannot carry the option, so the report says so.
    let mut leveled = d.clone();
    leveled.settings.level_during_scheduling = true;
    let report = project_export::export(&leveled, "2026-11-07", "CAD").unwrap().report;
    assert!(report.warnings.iter().any(|w| w.contains("levels resources during scheduling")), "{:?}", report.warnings);
}

#[test]
fn imports_parentless_wbs_blank_data_date_and_compat_milestones() {
    let d = document();
    let bytes = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    let source = String::from_utf8(bytes).unwrap();
    let mut table = "";
    let mut fields: Vec<&str> = vec![];
    let mut changed_wbs = false;
    let mut changed_task = false;
    let mut lines = Vec::new();
    for line in source.lines() {
        let mut cells: Vec<&str> = line.split('\t').collect();
        match cells[0] {
            "%T" => table = cells[1],
            "%F" => fields = cells[1..].to_vec(),
            "%R" if table == "PROJECT" => {
                let i = fields.iter().position(|x| *x == "last_recalc_date").unwrap() + 1;
                cells[i] = "";
            },
            "%R" if table == "PROJWBS" && !changed_wbs => {
                let flag = fields.iter().position(|x| *x == "proj_node_flag").unwrap() + 1;
                if cells[flag] != "Y" {
                    cells[flag] = "";
                    let parent = fields.iter().position(|x| *x == "parent_wbs_id").unwrap() + 1;
                    cells[parent] = "";
                    changed_wbs = true;
                }
            },
            "%R" if table == "TASK" && !changed_task => {
                for (name, value) in [("task_type", "TT_Mile"), ("target_drtn_hr_cnt", "0"), ("remain_drtn_hr_cnt", "0")] {
                    let i = fields.iter().position(|x| *x == name).unwrap() + 1;
                    cells[i] = value;
                }
                changed_task = true;
            },
            _ => (),
        }
        lines.push(cells.join("\t"));
    }
    assert!(changed_wbs && changed_task);
    let p = sam_exchange::project_import::preview(lines.join("\n").into_bytes(), TextEncoding::Utf8,
        sam_exchange::project_import::ImportContext::from_settings(&d.settings)).unwrap();
    assert_eq!(p.document.input.project.data_date, p.document.input.project.planned_start);
    let root = p.document.input.wbs.iter().find(|w| w.parent.is_none()).unwrap();
    assert!(p.document.input.wbs.iter().any(|w| w.parent.as_deref() == Some(root.id.as_str())));
    assert!(p.document.input.activities.iter().any(|a| a.activity_type == "start_milestone"));
}

fn exported(d: &ProjectDocument) -> XerDocument {
    let x = project_export::export(d, "2026-11-07", "CAD").unwrap();
    XerDocument::parse(x.bytes, TextEncoding::Windows1252).unwrap()
}
fn cell(x: &XerDocument, table: &str, row: usize, field: &str) -> String {
    let t = x.table(table).unwrap();
    t.rows[row][t.field(field).unwrap()].clone()
}
fn refused(d: &ProjectDocument, needle: &str) {
    let e = project_export::export(d, "2026-11-07", "CAD").err().expect("refused");
    assert!(e.contains(needle), "{e}");
}
/// TASK row of an activity: rows are ordered by Sam activity ID.
fn task_row(d: &ProjectDocument, index: usize) -> usize {
    let mut ids: Vec<_> = d.input.activities.iter().map(|a| a.id.clone()).collect();
    ids.sort();
    ids.iter().position(|s| *s == d.input.activities[index].id).unwrap()
}

#[test]
fn progress_writes_status_actual_dates_and_remaining() {
    let mut d = document();
    d.input.activities[0].status = "completed".into();
    d.input.activities[0].actual_start = Some("2026-11-02 08:00".into());
    d.input.activities[0].actual_finish = Some("2026-11-03 16:00".into());
    d.input.activities[0].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    d.input.activities[1].status = "in_progress".into();
    d.input.activities[1].actual_start = Some("2026-11-04 08:00".into());
    d.input.activities[1].remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(8));
    d.input.activities[1].expected_finish = Some("2026-11-09 16:00".into());
    let x = exported(&d);
    let done = task_row(&d, 0);
    assert_eq!(cell(&x, "TASK", done, "status_code"), "TK_Complete");
    assert_eq!(cell(&x, "TASK", done, "act_start_date"), "2026-11-02 08:00");
    assert_eq!(cell(&x, "TASK", done, "act_end_date"), "2026-11-03 16:00");
    assert_eq!(cell(&x, "TASK", done, "remain_drtn_hr_cnt"), "0");
    let active = task_row(&d, 1);
    assert_eq!(cell(&x, "TASK", active, "status_code"), "TK_Active");
    assert_eq!(cell(&x, "TASK", active, "act_start_date"), "2026-11-04 08:00");
    assert_eq!(cell(&x, "TASK", active, "act_end_date"), "");
    assert_eq!(cell(&x, "TASK", active, "remain_drtn_hr_cnt"), "8");
    assert_eq!(cell(&x, "TASK", active, "expect_end_date"), "2026-11-09 16:00");
}

/// fix-03b: a calculated export writes the project WBS node's code as the Project ID, as
/// another code in their input); the node's name and every other node stay, and a plain round
/// trip keeps the source's code.
#[test]
fn calculated_export_writes_the_project_node_code_as_the_project_id() {
    let d = document();
    let native = String::from_utf8(project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes).unwrap();
    // The source names its project node differently, as a file copied from another project does.
    let (mut table, mut fields, mut source) = (String::new(), Vec::<String>::new(), String::new());
    for line in native.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let mut cells: Vec<&str> = content.split('\t').collect();
        let kind = cells[0];
        match kind {
            "%T" => table = cells[1].to_owned(),
            "%F" => fields = cells[1..].iter().map(|f| f.to_string()).collect(),
            "%R" if table == "PROJWBS" => {
                let at = |name: &str| fields.iter().position(|f| f == name).unwrap() + 1;
                if cells[at("proj_node_flag")] == "Y" {
                    cells[at("wbs_short_name")] = "OLDROOT";
                    source.push_str(&cells.join("\t"));
                    source.push_str(&line[content.len()..]);
                    continue;
                }
            }
            _ => {}
        }
        source.push_str(line);
    }
    let context = sam_exchange::project_import::ImportContext::from_settings(&d.settings);
    let doc = sam_exchange::project_import::preview(source.clone().into_bytes(), TextEncoding::Windows1252, context)
.unwrap()
.document;
    let activities = sam_engine::compat::calculate(&doc.input, &doc.settings).unwrap();
    let calculated = sam_domain::workspace::CalculatedSchedule {
        input_sha256: String::new(), settings_sha256: String::new(), engine_source_sha256: sam_engine::source_hash(),
        profile: sam_engine::profile(&doc.settings).into(), activities, transition_v1: None,
        open_project_finishes_v1: None, linked_schedule_v1: None, closed_links_v1: None, compat_conversion_v1: None,
        project_finish_v1: None, leveled_v1: false,
    };
    let read = |bytes: Vec<u8>| XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let project_id = |x: &XerDocument| {
        let p = x.table("PROJECT").unwrap();
        p.rows[0][p.field("proj_short_name").unwrap()].clone()
    };
    let nodes = |x: &XerDocument| -> Vec<[String; 3]> {
        let w = x.table("PROJWBS").unwrap();
        let col = |name| w.field(name).unwrap();
        w.rows.iter().map(|r| [r[col("proj_node_flag")].clone(), r[col("wbs_short_name")].clone(), r[col("wbs_name")].clone()]).collect()
    };
    let before = read(source.clone().into_bytes());
    assert!(nodes(&before).iter().any(|[flag, code, _]| flag == "Y" && code == "OLDROOT"));
    assert_ne!(project_id(&before), "OLDROOT");
    let expected: Vec<[String; 3]> = nodes(&before)
.into_iter()
.map(|[flag, code, name]| {
            let code = if flag == "Y" { project_id(&before) } else { code };
            [flag, code, name]
        })
.collect();
    let export = sam_exchange::source_schedule::export(&doc, Some(&calculated)).unwrap();
    assert_eq!(export.report.root_wbs_code_in_xer, project_id(&before));
    assert_eq!(nodes(&read(export.bytes)), expected);
    // tfR2: the source-preserving export writes the export day in the ERMHDR date (schemacov3), so the bytes are compared apart from it.
    let undated = |bytes: &[u8]| {
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let (head, rest) = text.split_once("\r\n").unwrap_or((text.as_str(), ""));
        let head: Vec<&str> = head.split('\t').enumerate().filter(|(i, _)| *i != 2).map(|(_, f)| f).collect();
        format!("{}\r\n{rest}", head.join("\t"))
    };
    assert_eq!(undated(&sam_exchange::source_schedule::export(&doc, None).unwrap().bytes), undated(source.as_bytes()));
}

/// fix-03: a not-started task keeps its Expected Finish in the XER, as the 22.12 release writes it.
#[test]
fn not_started_expected_finish_is_written() {
    let mut d = document();
    d.input.activities[0].expected_finish = Some("2026-11-12 16:00".into());
    let x = exported(&d);
    let row = task_row(&d, 0);
    assert_eq!(cell(&x, "TASK", row, "status_code"), "TK_NotStart");
    assert_eq!(cell(&x, "TASK", row, "expect_end_date"), "2026-11-12 16:00");
}

/// An XER file with some cells of one TASK row replaced (row = position among the TASK rows).
fn with_task_cells(xer: &str, row: usize, edits: &[(&str, &str)]) -> String {
    let (mut table, mut fields, mut seen, mut out) = (String::new(), Vec::<String>::new(), 0, String::new());
    for line in xer.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let mut cells: Vec<String> = content.split('\t').map(str::to_owned).collect();
        let kind = cells[0].clone();
        match kind.as_str() {
            "%T" => table = cells[1].clone(),
            "%F" => fields = cells[1..].to_vec(),
            "%R" if table == "TASK" => {
                seen += 1;
                if seen == row + 1 {
                    for (field, value) in edits {
                        let at = fields.iter().position(|f| f == field).unwrap() + 1;
                        cells[at] = (*value).to_owned();
                    }
                    out.push_str(&cells.join("\t"));
                    out.push_str(&line[content.len()..]);
                    continue;
                }
            }
            _ => {}
        }
        out.push_str(line);
    }
    out
}

/// with "Missing exported predecessor": the activity table could not be written and that reason
/// was hidden behind the first relationship. The states behind them (a not-started Expected
/// Finish, a constraint window on one side, a Start On or Finish On primary with a secondary)
/// are written back as the 22.12 release keeps them; an activity the writer still cannot write (the same
/// constraint kind twice, SAM's rule) is named in the refusal.
#[test]
fn retained_export_writes_compat_states_and_names_an_activity_it_cannot_write() {
    let d = document();
    let native = String::from_utf8(project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes).unwrap();
    let context = sam_exchange::project_import::ImportContext::from_settings(&d.settings);
    // A1000 is the predecessor of the only relationship (A1000 -> A1010).
    assert_eq!(d.input.activities[0].id, "A1000");
    let first = task_row(&d, 0);
    let import = |edits: &[(&str, &str)]| {
        let source = with_task_cells(&native, first, edits);
        sam_exchange::project_import::preview(source.into_bytes(), TextEncoding::Windows1252, context.clone())
.unwrap()
.document
    };
    let written: [&[(&str, &str)]; 5] = [
        &[("expect_end_date", "2026-11-12 16:00")],
        &[("cstr_type", "CS_MSOA"), ("cstr_date", "2026-11-09 08:00"), ("cstr_type2", "CS_MSOB"), ("cstr_date2", "2026-11-11 08:00")],
        &[("cstr_type", "CS_MEOB"), ("cstr_date", "2026-11-12 16:00"), ("cstr_type2", "CS_MEOA"), ("cstr_date2", "2026-11-10 16:00")],
        &[("cstr_type", "CS_MSO"), ("cstr_date", "2026-11-09 08:00"), ("cstr_type2", "CS_MEOB"), ("cstr_date2", "2026-11-12 16:00")],
        &[("cstr_type", "CS_MEO"), ("cstr_date", "2026-11-10 16:00"), ("cstr_type2", "CS_MSOA"), ("cstr_date2", "2026-11-09 08:00")],
    ];
    for edits in written {
        let doc = import(edits);
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap_or_else(|e| panic!("{edits:?}: {e}"));
        let x = XerDocument::parse(out.bytes, TextEncoding::Windows1252).unwrap();
        for (field, value) in edits {
            assert_eq!(cell(&x, "TASK", first, field), *value, "{edits:?}");
        }
        assert_eq!(x.table("TASKPRED").unwrap().rows.len(), 1, "{edits:?}");
    }
    let doc = import(&[("cstr_type", "CS_MSOA"), ("cstr_date", "2026-11-09 08:00"), ("cstr_type2", "CS_MSOA"), ("cstr_date2", "2026-11-10 08:00")]);
    let e = sam_exchange::source_schedule::export(&doc, None).err().expect("the same kind twice is refused");
    assert!(e.contains("The activities cannot be written to XER"), "{e}");
    assert!(e.contains("Activity A1000") && e.contains("secondary constraint"), "{e}");
    assert!(!e.contains("Missing exported"), "{e}");
}

#[test]
fn progress_refusals_name_the_missing_or_inconsistent_state() {
    let base = document();
    for (mutation, needle) in [
        (0, "actual start"),
        (1, "remaining"),
        (2, "actual finish"),
        (3, "no actual dates"),
        (4, "finishes after"),
        (5, "YYYY-MM-DD HH:MM"),
        (6, "cannot be exported"),
    ] {
        let mut bad = base.clone();
        let a = &mut bad.input.activities[0];
        match mutation {
            0 => { a.status = "in_progress".into(); a.remaining_duration_hours = Some(a.duration_hours); }
            1 => { a.status = "in_progress".into(); a.actual_start = Some("2026-11-02 08:00".into()); }
            2 => { a.status = "completed".into(); a.actual_start = Some("2026-11-02 08:00".into()); }
            3 => a.actual_start = Some("2026-11-02 08:00".into()),
            4 => { a.status = "completed".into(); a.actual_start = Some("2026-11-03 08:00".into()); a.actual_finish = Some("2026-11-02 08:00".into()); }
            5 => { a.status = "in_progress".into(); a.remaining_duration_hours = Some(a.duration_hours); a.actual_start = Some("2026-02-30 08:00".into()); }
            _ => a.status = "paused".into(),
        }
        refused(&bad, needle);
    }
}

#[test]
fn constraints_write_primary_and_secondary_and_refuse_the_rest() {
    let mut d = document();
    d.input.activities[0].constraints = vec![serde_json::json!({"kind": "sam_start_on_or_after_v1", "date": "2026-11-09 08:00"})];
    d.input.activities[1].constraints = vec![
        serde_json::json!({"kind": "sam_start_on_or_after_v1", "date": "2026-11-10 08:00"}),
        serde_json::json!({"kind": "sam_finish_on_or_before_v1", "date": "2026-11-20 16:00"}),
    ];
    let x = exported(&d);
    let (first, second) = (task_row(&d, 0), task_row(&d, 1));
    assert_eq!(cell(&x, "TASK", first, "cstr_type"), "CS_MSOA");
    assert_eq!(cell(&x, "TASK", first, "cstr_date"), "2026-11-09 08:00");
    assert_eq!(cell(&x, "TASK", first, "cstr_type2"), "");
    assert_eq!(cell(&x, "TASK", second, "cstr_type"), "CS_MSOA");
    assert_eq!(cell(&x, "TASK", second, "cstr_type2"), "CS_MEOB");
    assert_eq!(cell(&x, "TASK", second, "cstr_date2"), "2026-11-20 16:00");
    // A window on one side is written as the 22.12 release itself writes it back after Schedule
    //.
    let mut window = document();
    window.input.activities[0].constraints = vec![
        serde_json::json!({"kind": "sam_start_on_or_after_v1", "date": "2026-11-09 08:00"}),
        serde_json::json!({"kind": "sam_start_on_or_before_v1", "date": "2026-11-11 08:00"}),
    ];
    let x = exported(&window);
    assert_eq!(cell(&x, "TASK", task_row(&window, 0), "cstr_type"), "CS_MSOA");
    assert_eq!(cell(&x, "TASK", task_row(&window, 0), "cstr_type2"), "CS_MSOB");
    assert_eq!(cell(&x, "TASK", task_row(&window, 0), "cstr_date2"), "2026-11-11 08:00");
    for (kind, code) in [
        ("sam_start_on_v1", "CS_MSO"), ("sam_start_on_or_before_v1", "CS_MSOB"), ("sam_finish_on_v1", "CS_MEO"),
        ("sam_finish_on_or_after_v1", "CS_MEOA"), ("sam_finish_on_or_before_v1", "CS_MEOB"),
        ("sam_mandatory_start_v1", "CS_MANDSTART"), ("sam_mandatory_finish_v1", "CS_MANDFIN"),
    ] {
        let mut one = document();
        one.input.activities[0].constraints = vec![serde_json::json!({"kind": kind, "date": "2026-11-09 08:00"})];
        assert_eq!(cell(&exported(&one), "TASK", task_row(&one, 0), "cstr_type"), code);
    }
    let mut alap = document();
    alap.input.activities[0].constraints = vec![serde_json::json!({"kind": "sam_as_late_as_possible_v1"})];
    let x = exported(&alap);
    assert_eq!(cell(&x, "TASK", task_row(&alap, 0), "cstr_type"), "CS_ALAP");
    assert_eq!(cell(&x, "TASK", task_row(&alap, 0), "cstr_date"), "");
    // Any two different kinds are written as held: The 22.12 release imports and re-exports such pairs
    // unchanged (reference cases: Start On with Finish On, a secondary Mandatory Start or As Late As
    // Possible), so an imported pair round-trips.
    for (primary, secondary, date2, codes) in [
        ("sam_mandatory_start_v1", "sam_finish_on_or_before_v1", "2026-11-12 16:00", ["CS_MANDSTART", "CS_MEOB"]),
        ("sam_start_on_v1", "sam_finish_on_v1", "2026-11-12 16:00", ["CS_MSO", "CS_MEO"]),
        ("sam_start_on_or_after_v1", "sam_mandatory_start_v1", "2026-11-10 08:00", ["CS_MSOA", "CS_MANDSTART"]),
    ] {
        let mut pair = document();
        pair.input.activities[0].constraints = vec![
            serde_json::json!({"kind": primary, "date": "2026-11-09 08:00"}),
            serde_json::json!({"kind": secondary, "date": date2}),
        ];
        let x = exported(&pair);
        let row = task_row(&pair, 0);
        assert_eq!([cell(&x, "TASK", row, "cstr_type"), cell(&x, "TASK", row, "cstr_type2")], codes);
        assert_eq!(cell(&x, "TASK", row, "cstr_date2"), date2);
    }
    let mut late = document();
    late.input.activities[0].constraints = vec![
        serde_json::json!({"kind": "sam_start_on_or_after_v1", "date": "2026-11-09 08:00"}),
        serde_json::json!({"kind": "sam_as_late_as_possible_v1"}),
    ];
    let x = exported(&late);
    assert_eq!(cell(&x, "TASK", task_row(&late, 0), "cstr_type2"), "CS_ALAP");
    assert_eq!(cell(&x, "TASK", task_row(&late, 0), "cstr_date2"), "");
    for (mutation, needle) in [
        (0, "opaque"), (1, "cannot be exported"), (2, "exactly a kind and a date"), (3, "YYYY-MM-DD HH:MM"),
        (4, "secondary constraint"), (5, "secondary constraint"), (6, "at most a primary"), (7, "carries no date"),
    ] {
        let mut bad = document();
        let a = &mut bad.input.activities[0];
        let on = |kind: &str| serde_json::json!({"kind": kind, "date": "2026-11-09 08:00"});
        a.constraints = match mutation {
            0 => vec![serde_json::json!("opaque")],
            1 => vec![on("sam_unknown_v1")],
            2 => vec![serde_json::json!({"kind": "sam_start_on_v1"})],
            3 => vec![serde_json::json!({"kind": "sam_start_on_v1", "date": "2026-11-09"})],
            4 => vec![on("sam_start_on_or_after_v1"), on("sam_start_on_or_after_v1")],
            5 => vec![serde_json::json!({"kind": "sam_as_late_as_possible_v1"}), serde_json::json!({"kind": "sam_as_late_as_possible_v1"})],
            6 => vec![on("sam_start_on_v1"), on("sam_finish_on_v1"), on("sam_finish_on_or_before_v1")],
            _ => vec![serde_json::json!({"kind": "sam_as_late_as_possible_v1", "date": "2026-11-09 08:00"})],
        };
        refused(&bad, needle);
    }
}

#[test]
fn additional_calendars_get_ids_shifts_and_activity_references() {
    let mut d = document();
    let mut night = d.input.calendar.clone();
    night.id = "Night shift".into();
    night.work_intervals = vec![["20:00".into(), "24:00".into()]];
    night.exceptions = vec![];
    let mut short_friday = d.input.calendar.clone();
    short_friday.id = "Four on".into();
    short_friday.weekday_intervals.insert(5, vec![["08:00".into(), "12:00".into()]]);
    short_friday.exceptions = vec![];
    d.input.additional_calendars = vec![night, short_friday];
    d.input.activities[0].calendar = "Night shift".into();
    d.input.activities[1].calendar = "Four on".into();
    let x = exported(&d);
    assert_eq!(x.table("CALENDAR").unwrap().rows.len(), 3);
    assert_eq!(cell(&x, "CALENDAR", 0, "clndr_name"), d.input.calendar.id);
    assert_eq!(cell(&x, "CALENDAR", 1, "clndr_name"), "Four on");
    assert_eq!(cell(&x, "CALENDAR", 1, "clndr_id"), "1002");
    assert_eq!(cell(&x, "CALENDAR", 2, "clndr_name"), "Night shift");
    assert_eq!(cell(&x, "CALENDAR", 2, "clndr_id"), "1003");
    assert!(cell(&x, "CALENDAR", 2, "clndr_data").contains("s|20:00|f|00:00"));
    // ISO Friday is day 6.
    assert!(cell(&x, "CALENDAR", 1, "clndr_data").contains("(0||6()((0||0(s|08:00|f|12:00)())))"));
    assert_eq!(cell(&x, "TASK", task_row(&d, 0), "clndr_id"), "1003");
    assert_eq!(cell(&x, "TASK", task_row(&d, 1), "clndr_id"), "1002");
    let mut unknown = d.clone();
    unknown.input.activities[0].calendar = "Missing".into();
    refused(&unknown, "does not hold");
    let mut same = d.clone();
    same.input.additional_calendars[0].id = same.input.calendar.id.clone();
    refused(&same, "distinct names");
    let mut closed = d.clone();
    closed.input.additional_calendars[0].exceptions =
        vec![serde_json::json!({"date": "2026-11-11", "work_intervals": [["08:00", "12:00"]]})];
    assert!(project_export::export(&closed, "2026-11-07", "CAD").is_err());
}

#[test]
fn calendar_types_write_compat_classes_and_refuse_a_bad_base() {
    use sam_domain::calendars::CalendarType;
    let mut d = document();
    let mut global = d.input.calendar.clone();
    global.id = "Company 5-Day".into();
    global.exceptions = vec![];
    global.calendar_type = Some(CalendarType::Global);
    let mut resource = global.clone();
    resource.id = "Crew".into();
    resource.calendar_type = Some(CalendarType::Resource);
    let mut project = global.clone();
    project.id = "Site".into();
    project.calendar_type = Some(CalendarType::Project);
    d.input.additional_calendars = vec![global, resource, project];
    let x = exported(&d);
    // Rows follow calendar-name order after the default (1001): Company 5-Day, Crew, Site.
    assert_eq!(cell(&x, "CALENDAR", 1, "clndr_type"), "CA_Base");
    assert_eq!(cell(&x, "CALENDAR", 1, "proj_id"), "");
    assert_eq!(cell(&x, "CALENDAR", 2, "clndr_type"), "CA_Rsrc");
    assert_eq!(cell(&x, "CALENDAR", 2, "proj_id"), "");
    assert_eq!(cell(&x, "CALENDAR", 3, "clndr_type"), "CA_Project");
    assert_eq!(cell(&x, "CALENDAR", 3, "proj_id"), "1000");
    assert_eq!(cell(&x, "CALENDAR", 0, "clndr_type"), "CA_Project");
    assert_eq!(cell(&x, "CALENDAR", 3, "base_clndr_id"), "");
    // A Project calendar cannot be the base of another calendar.
    let mut bad = d.clone();
    bad.input.additional_calendars[1].base_calendar_id = Some("Site".into());
    refused(&bad, "only a Global calendar can be a base");
}

fn code_document() -> ProjectDocument {
    let mut d = document();
    d.activity_code_directory = vec![
        serde_json::json!({"kind":"sam_project_activity_code_v1","id":"PHASE","name":"Phase","max_length":10,"values":[
            {"id":"DES","name":"Design","description":"Design phase"},
            {"id":"DES-A","name":"DesignA","description":"","parent_id":"DES"},
            {"id":"BLD","name":"Build","description":"Build phase"}]}),
        serde_json::json!({"kind":"sam_project_activity_code_v1","id":"AREA","name":"Area","max_length":5,"values":[
            {"id":"N","name":"North","description":""}],"secure":true}),
    ];
    let first = d.input.activities[0].id.clone();
    let second = d.input.activities[1].id.clone();
    d.activity_code_assignments = vec![
        serde_json::json!({"kind":"sam_activity_code_assignment_v1","activity_id":second,"code_id":"PHASE","value_id":"BLD"}),
        serde_json::json!({"kind":"sam_activity_code_assignment_v1","activity_id":first,"code_id":"PHASE","value_id":"DES-A"}),
    ];
    d
}

#[test]
fn activity_codes_write_types_values_hierarchy_and_assignments() {
    let d = code_document();
    let x = exported(&d);
    // Types in code ID order (AREA, PHASE), project scope, this project's ID.
    assert_eq!(cell(&x, "ACTVTYPE", 0, "actv_code_type"), "Area");
    assert_eq!(cell(&x, "ACTVTYPE", 0, "super_flag"), "Y");
    assert_eq!(cell(&x, "ACTVTYPE", 1, "actv_code_type"), "Phase");
    assert_eq!(cell(&x, "ACTVTYPE", 1, "actv_short_len"), "10");
    assert_eq!(cell(&x, "ACTVTYPE", 1, "actv_code_type_scope"), "AS_Project");
    assert_eq!(cell(&x, "ACTVTYPE", 1, "proj_id"), cell(&x, "PROJECT", 0, "proj_id"));
    // Values: AREA/North, then PHASE Design, DesignA (child), Build.
    let values = x.table("ACTVCODE").unwrap();
    let names: Vec<_> = values.rows.iter().map(|r| r[values.field("short_name").unwrap()].clone()).collect();
    assert_eq!(names, ["North", "Design", "DesignA", "Build"]);
    assert_eq!(cell(&x, "ACTVCODE", 2, "parent_actv_code_id"), cell(&x, "ACTVCODE", 1, "actv_code_id"));
    assert_eq!(cell(&x, "ACTVCODE", 1, "parent_actv_code_id"), "");
    assert_eq!(cell(&x, "ACTVCODE", 3, "seq_num"), "1");
    assert_eq!(cell(&x, "ACTVCODE", 1, "actv_code_name"), "Design phase");
    // Assignments point at the task ids and value ids.
    let assigned = x.table("TASKACTV").unwrap();
    assert_eq!(assigned.rows.len(), 2);
    let design_a = cell(&x, "ACTVCODE", 2, "actv_code_id");
    let first_task = (10001 + task_row(&d, 0)).to_string();
    let row = (0..2).find(|i| cell(&x, "TASKACTV", *i, "task_id") == first_task).unwrap();
    assert_eq!(cell(&x, "TASKACTV", row, "actv_code_id"), design_a);
    assert_eq!(cell(&x, "TASKACTV", row, "actv_code_type_id"), cell(&x, "ACTVTYPE", 1, "actv_code_type_id"));
}

#[test]
fn activity_code_export_refuses_what_compat_cannot_be_shown_to_carry() {
    // A coloured value is written as the standard behaviour writes ACTVCODE.color (xchgacct: RRGGBB, no '#'), no longer refused.
    let mut colored = code_document();
    colored.activity_code_directory[0]["values"][0]["color"] = serde_json::json!("#FF0000");
    let x = exported(&colored);
    let values = x.table("ACTVCODE").unwrap();
    let colors: Vec<_> = values.rows.iter().map(|r| r[values.field("color").unwrap()].clone()).collect();
    assert!(colors.contains(&"FF0000".to_string()), "{colors:?}");
    assert!(colors.iter().all(|c| c.is_empty() || c == "FF0000"), "{colors:?}");
    let mut opaque = code_document();
    opaque.activity_code_directory.push(serde_json::json!({"kind":"future_code_v9"}));
    assert!(project_export::export(&opaque, "2026-11-07", "CAD").is_err());
    let mut long = code_document();
    long.activity_code_directory[0]["name"] = serde_json::json!("N".repeat(41));
    refused(&long, "Activity Code Type name");
    // A project without codes writes none of the three tables.
    let plain = exported(&document());
    for t in ["ACTVTYPE", "ACTVCODE", "TASKACTV", "ACCOUNT"] {
        assert!(plain.table(t).is_err(), "{t}");
    }
}

#[test]
fn cost_accounts_write_the_hierarchy_parents_first() {
    let mut d = document();
    d.cost_accounts = vec![
        serde_json::json!({"kind":"sam_cost_account_v1","id":"LAB","name":"Labor","description":"All labor","parent_id":"ENG"}),
        serde_json::json!({"kind":"sam_cost_account_v1","id":"ENG","name":"Engineering","description":"","parent_id":null}),
        serde_json::json!({"kind":"sam_cost_account_v1","id":"MAT","name":"Materials","description":"","parent_id":null}),
    ];
    let x = exported(&d);
    let names: Vec<_> = (0..3).map(|i| cell(&x, "ACCOUNT", i, "acct_short_name")).collect();
    assert_eq!(names, ["ENG", "LAB", "MAT"]);
    assert_eq!(cell(&x, "ACCOUNT", 1, "parent_acct_id"), cell(&x, "ACCOUNT", 0, "acct_id"));
    assert_eq!(cell(&x, "ACCOUNT", 0, "parent_acct_id"), "");
    assert_eq!(cell(&x, "ACCOUNT", 1, "acct_name"), "Labor");
    assert_eq!(cell(&x, "ACCOUNT", 1, "acct_descr"), "All labor");
    assert_eq!(cell(&x, "ACCOUNT", 2, "acct_seq_num"), "1");
    // Expenses and baselines are still not written, so they still refuse.
    let mut with_expense = d.clone();
    with_expense.activity_expenses = vec![serde_json::json!({"kind":"future_expense"})];
    assert!(project_export::export(&with_expense, "2026-11-07", "CAD").is_err());
    // A description's line break is written as the standard memo line break (0x7F 0x7F; xchgacct), not refused.
    let mut multiline = d;
    multiline.cost_accounts[0]["description"] = serde_json::json!("two\nlines");
    let x = exported(&multiline);
    let lab = (0..3).find(|i| cell(&x, "ACCOUNT", *i, "acct_short_name") == "LAB").unwrap();
    assert_eq!(cell(&x, "ACCOUNT", lab, "acct_descr"), "two\u{7f}\u{7f}lines");
}

fn udf_document() -> ProjectDocument {
    let mut d = document();
    let first = d.input.activities[0].id.clone();
    let second = d.input.activities[1].id.clone();
    d.activity_udf_definitions = vec![
        serde_json::json!({"kind":"sam_activity_udf_definition_v1","id":"A-TXT","name":"Area note","data_type":"text"}),
        serde_json::json!({"kind":"sam_activity_udf_definition_v1","id":"A-COST","name":"Budget hint","data_type":"cost"}),
        serde_json::json!({"kind":"sam_activity_udf_definition_v1","id":"A-START","name":"Target start","data_type":"start_date"}),
    ];
    d.activity_udf_values = vec![
        serde_json::json!({"kind":"sam_activity_udf_text_v1","activity_id":second,"field_id":"A-TXT","text":"north wing"}),
        serde_json::json!({"kind":"sam_activity_udf_cost_v1","activity_id":first,"field_id":"A-COST","value":"12.50"}),
        serde_json::json!({"kind":"sam_activity_udf_start_date_v1","activity_id":first,"field_id":"A-START","value":"2027-03-01 08:00"}),
    ];
    d.subject_udfs = vec![
        serde_json::json!({"kind":"sam_udf_definition_v1","subject":"project","id":"P-INT","name":"Phase count","data_type":"integer"}),
        serde_json::json!({"kind":"sam_udf_value_v1","subject":"project","subject_id":d.input.project.id,"field_id":"P-INT","value":"3"}),
    ];
    d
}

#[test]
fn udf_export_writes_types_for_every_subject_and_values_in_their_cells() {
    let d = udf_document();
    let x = exported(&d);
    let types = x.table("UDFTYPE").unwrap();
    let labels: Vec<_> = types.rows.iter().map(|r| r[types.field("udf_type_label").unwrap()].clone()).collect();
    assert_eq!(labels, ["Area note", "Budget hint", "Target start", "Phase count"]);
    let tables: Vec<_> = types.rows.iter().map(|r| r[types.field("table_name").unwrap()].clone()).collect();
    assert_eq!(tables, ["TASK", "TASK", "TASK", "PROJECT"]);
    let logical: Vec<_> = types.rows.iter().map(|r| r[types.field("logical_data_type").unwrap()].clone()).collect();
    assert_eq!(logical, ["FT_TEXT", "FT_MONEY", "FT_START_DATE", "FT_INT"]);
    let values = x.table("UDFVALUE").unwrap();
    assert_eq!(values.rows.len(), 4);
    let find = |type_id: &str| {
        (0..4).find(|i| cell(&x, "UDFVALUE", *i, "udf_type_id") == type_id).unwrap()
    };
    let text = find("6001");
    assert_eq!(cell(&x, "UDFVALUE", text, "udf_text"), "north wing");
    assert_eq!(cell(&x, "UDFVALUE", text, "fk_id"), (10001 + task_row(&d, 1)).to_string());
    assert_eq!(cell(&x, "UDFVALUE", find("6002"), "udf_number"), "12.50");
    assert_eq!(cell(&x, "UDFVALUE", find("6003"), "udf_date"), "2027-03-01 08:00");
    let project = find("6004");
    assert_eq!(cell(&x, "UDFVALUE", project, "udf_number"), "3");
    assert_eq!(cell(&x, "UDFVALUE", project, "fk_id"), cell(&x, "PROJECT", 0, "proj_id"));
    // A project without fields writes neither table.
    let plain = exported(&document());
    assert!(plain.table("UDFTYPE").is_err() && plain.table("UDFVALUE").is_err());
}

#[test]
fn udf_export_refuses_what_it_cannot_carry() {
    let mut indicator = udf_document();
    indicator.activity_udf_definitions.push(
        serde_json::json!({"kind":"sam_activity_udf_definition_v1","id":"A-IND","name":"Flag","data_type":"indicator"}),
);
    refused(&indicator, "Indicator");
    let mut empty = udf_document();
    empty.activity_udf_values[0]["text"] = serde_json::json!("");
    refused(&empty, "empty Text");
    let mut long = udf_document();
    long.activity_udf_definitions[0]["name"] = serde_json::json!("N".repeat(33));
    refused(&long, "User Defined Field name");
    let mut opaque = udf_document();
    opaque.subject_udfs.push(serde_json::json!({"kind":"future_field_v9"}));
    assert!(project_export::export(&opaque, "2026-11-07", "CAD").is_err());
}
// ---- ISSUES (CONTROLS-009 part 1): PROJISSU written from local project issues.
fn issue_json(id: &str, title: &str, status: &str, extra: &str) -> serde_json::Value {
    serde_json::from_str(&format!(
        r#"{{"kind":"sam_project_issue_v1","id":"{id}","title":"{title}","description":"Access blocked","status":"{status}"{extra}}}"#
))
.unwrap()
}
fn with_owner(d: &mut ProjectDocument) {
    d.resource_directory = vec![serde_json::from_str(r#"{"id":"CREW","name":"Crew","resource_type":"labor"}"#).unwrap()];
}

#[test]
fn projissu_maps_status_priority_activity_wbs_and_owner() {
    let mut d = document();
    with_owner(&mut d);
    let a = d.input.activities[0].id.clone();
    d.project_issues = vec![
        issue_json("B2", "Hold issue", "on_hold", r#","priority":"high""#),
        issue_json("A1", "Linked issue", "open", &format!(r#","owner_resource_id":"CREW","activity_ids":["{a}"]"#)),
        issue_json("C3", "Closed issue", "closed", r#","priority":"low""#),
    ];
    let x = exported(&d);
    let t = x.table("PROJISSU").expect("PROJISSU written");
    assert_eq!(t.rows.len(), 3);
    // Ordered by Issue ID without case: A1, B2, C3.
    assert_eq!(cell(&x, "PROJISSU", 0, "issue_name"), "Linked issue");
    assert_eq!(cell(&x, "PROJISSU", 0, "status_code"), "TS_Open");
    assert_eq!(cell(&x, "PROJISSU", 0, "priority_type"), "PT_Normal");
    let task = cell(&x, "TASK", task_row(&d, 0), "task_id");
    let wbs = cell(&x, "TASK", task_row(&d, 0), "wbs_id");
    assert_eq!(cell(&x, "PROJISSU", 0, "task_id"), task);
    assert_eq!(cell(&x, "PROJISSU", 0, "wbs_id"), wbs);
    assert_eq!(cell(&x, "PROJISSU", 0, "rsrc_id"), cell(&x, "RSRC", 0, "rsrc_id"));
    assert_eq!(cell(&x, "PROJISSU", 0, "issue_notes"), "Access blocked");
    assert_eq!(cell(&x, "PROJISSU", 1, "status_code"), "TS_OnHold");
    assert_eq!(cell(&x, "PROJISSU", 1, "priority_type"), "PT_High");
    assert_eq!(cell(&x, "PROJISSU", 1, "task_id"), "");
    assert_eq!(cell(&x, "PROJISSU", 1, "rsrc_id"), "");
    assert_eq!(cell(&x, "PROJISSU", 2, "status_code"), "TS_Closed");
    assert_eq!(cell(&x, "PROJISSU", 2, "priority_type"), "PT_Low");
    // A project issue sits on the root WBS.
    let wbs_table = x.table("PROJWBS").unwrap();
    let root_row = (0..wbs_table.rows.len()).find(|&r| cell(&x, "PROJWBS", r, "parent_wbs_id").is_empty()).expect("root WBS");
    assert_eq!(cell(&x, "PROJISSU", 1, "wbs_id"), cell(&x, "PROJWBS", root_row, "wbs_id"));
    assert!(x.table("ISSUHIST").is_err());
}

// CONTROLS-009/010: Identified By and Date Identified reach add_by_name and add_date; an issue
#[test]
fn projissu_writes_identified_by_and_date_identified() {
    let mut d = document();
    d.project_issues = vec![
        issue_json("A1", "Named", "open", r#","identified_by":"Site engineer","date_identified":"2026-11-19""#),
        issue_json("B2", "Unnamed", "open", ""),
    ];
    let x = exported(&d);
    assert_eq!(cell(&x, "PROJISSU", 0, "add_by_name"), "Site engineer");
    assert_eq!(cell(&x, "PROJISSU", 0, "add_date"), "2026-11-19 00:00");
    assert_eq!(cell(&x, "PROJISSU", 1, "add_by_name"), "");
    assert_eq!(cell(&x, "PROJISSU", 1, "add_date"), "");
}

#[test]
fn projissu_is_absent_without_issues_and_export_is_deterministic() {
    let d = document();
    assert!(exported(&d).table("PROJISSU").is_err());
    let mut with = document();
    with.project_issues = vec![issue_json("A1", "Only", "open", "")];
    let first = project_export::export(&with, "2026-11-07", "CAD").unwrap();
    let second = project_export::export(&with, "2026-11-07", "CAD").unwrap();
    assert_eq!(first.bytes, second.bytes);
    assert!(first.report.warnings.iter().any(|w| w.contains("PROJISSU")));
}

#[test]
fn projissu_refusals_name_the_issue() {
    let a = document().input.activities[0].id.clone();
    let b = document().input.activities[1].id.clone();
    let mut long = document();
    long.project_issues = vec![issue_json("L1", &"x".repeat(101), "open", "")];
    refused(&long, "at most 100 characters");
    let mut multi = document();
    multi.project_issues = vec![issue_json("M1", "Two links", "open", &format!(r#","activity_ids":["{a}","{b}"]"#))];
    refused(&multi, "a source issue names one");
    let mut lines = document();
    let mut v = issue_json("N1", "Lines", "open", "");
    v["description"] = "one\ntwo".into();
    lines.project_issues = vec![v];
    refused(&lines, "line breaks");
    let mut unknown = document();
    unknown.project_issues = vec![serde_json::json!({"kind":"future_issue_v9","id":"U1"})];
    refused(&unknown, "cannot carry the project issues");
}

/// AUTO-2 (reference cases, reference cases): The standard behaviour writes nothing for Schedule automatically or for recalculating
/// assignment costs, so a project holding either option still exports, byte for byte as without.
#[test]
fn automatic_scheduling_and_cost_recalculation_options_export_and_write_nothing() {
    let plain = project_export::export(&document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut d = document();
    d.settings.automatic_scheduling = true;
    d.settings.recalculate_assignment_costs = true;
    assert_eq!(plain, project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes);
}

// ---- I-RICH-1 (INTERFACE-033 part 1): MEMOTYPE and TASKMEMO written from activity notes.
fn note_value(activity: &str, topic_id: &str, topic: &str, html: &str) -> serde_json::Value {
    let note = sam_domain::activity_notebook::ActivityNote::rich(activity, topic_id, topic, html).unwrap();
    sam_domain::activity_notebook::write_record(&note).unwrap()
}

#[test]
fn memos_write_topics_and_clean_html_wrapped_like_compat() {
    let mut d = document();
    let a = d.input.activities[0].id.clone();
    let b = d.input.activities[1].id.clone();
    d.activity_notes = vec![
        note_value(&a, "status", "Current Status", r#"<p onclick="x">On <b>track</b> <a href="https://example.com/a">plan</a></p><script>x()</script>"#),
        note_value(&a, "risk", "Anticipated Problems", "<ul><li>Rain</li></ul><table><tr><td>1</td></tr></table>"),
        note_value(&b, "status2", "current status", "<p>Second</p>"),
    ];
    let x = exported(&d);
    let types = x.table("MEMOTYPE").expect("MEMOTYPE written");
    assert_eq!(types.rows.len(), 2, "topic names are shared without regard to letter case");
    assert_eq!(cell(&x, "MEMOTYPE", 0, "task_flag"), "Y");
    assert_eq!(cell(&x, "MEMOTYPE", 0, "proj_flag"), "N");
    let memos = x.table("TASKMEMO").expect("TASKMEMO written");
    assert_eq!(memos.rows.len(), 3);
    let task_a = cell(&x, "TASK", task_row(&d, 0), "task_id");
    let (mut seen_status, mut seen_risk) = (false, false);
    for r in 0..3 {
        let value = cell(&x, "TASKMEMO", r, "task_memo");
        assert!(value.starts_with("<HTML><BODY>") && value.ends_with("</BODY></HTML>"), "{value}");
        assert!(!value.contains("script") && !value.contains("onclick"), "{value}");
        if cell(&x, "TASKMEMO", r, "task_id") == task_a && value.contains("track") {
            assert_eq!(value, "<HTML><BODY><p>On <strong>track</strong> <a href=\"https://example.com/a\">plan</a></p></BODY></HTML>");
            seen_status = true;
        }
        if value.contains("<table>") {
            assert!(value.contains("<ul><li>Rain</li></ul>"));
            seen_risk = true;
        }
    }
    assert!(seen_status && seen_risk);
    // Without notes neither table is written, and the export is deterministic.
    assert!(exported(&document()).table("MEMOTYPE").is_err());
    assert_eq!(project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes, project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes);
}

#[test]
fn plain_notes_export_as_a_paragraph_and_refusals_are_plain() {
    let mut d = document();
    let a = d.input.activities[0].id.clone();
    let plain = sam_domain::activity_notebook::ActivityNote {
        activity_id: a.clone(),
        topic_id: "p".into(),
        topic: "Note".into(),
        text: "Line one\nLine & two".into(),
        html: None,
    };
    d.activity_notes = vec![sam_domain::activity_notebook::write_record(&plain).unwrap()];
    let x = exported(&d);
    assert_eq!(cell(&x, "TASKMEMO", 0, "task_memo"), "<HTML><BODY><p>Line one<br>Line &amp; two</p></BODY></HTML>");
    let mut long = d.clone();
    long.activity_notes = vec![note_value(&a, "p", &"T".repeat(33), "<p>x</p>")];
    refused(&long, "Notebook topic");
}

#[test]
fn milestones_write_tt_mile_and_tt_finmile_with_zero_durations_and_read_back() {
    use sam_domain::schedule::Hours;
    let mut d = document();
    for (i, kind) in [(0, "start_milestone"), (1, "finish_milestone")] {
        d.input.activities[i].activity_type = kind.into();
        d.input.activities[i].duration_hours = Hours::from_whole(0);
    }
    let x = exported(&d);
    for (i, ty) in [(0, "TT_Mile"), (1, "TT_FinMile")] {
        let r = task_row(&d, i);
        assert_eq!(cell(&x, "TASK", r, "task_type"), ty);
        assert_eq!(cell(&x, "TASK", r, "target_drtn_hr_cnt"), "0");
        assert_eq!(cell(&x, "TASK", r, "remain_drtn_hr_cnt"), "0");
    }
    let bytes = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    let back = sam_exchange::project_import::preview(bytes, TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&d.settings)).unwrap().document;
    let kind = |id: &str| back.input.activities.iter().find(|a| a.id == id).unwrap().activity_type.clone();
    assert_eq!(kind(&d.input.activities[0].id), "start_milestone");
    assert_eq!(kind(&d.input.activities[1].id), "finish_milestone");
}

#[test]
fn milestones_refuse_duration_in_progress_expected_finish_and_split_actuals_and_complete_with_one_date() {
    use sam_domain::schedule::Hours;
    let milestone = || {
        let mut d = document();
        d.input.activities[0].activity_type = "start_milestone".into();
        d.input.activities[0].duration_hours = Hours::from_whole(0);
        d
    };
    let mut d = milestone();
    d.input.activities[0].duration_hours = Hours::from_whole(8);
    refused(&d, "zero original and remaining duration");
    let mut d = milestone();
    d.input.activities[0].status = "in_progress".into();
    d.input.activities[0].actual_start = Some("2026-11-04 08:00".into());
    d.input.activities[0].remaining_duration_hours = Some(Hours::from_whole(0));
    refused(&d, "never In Progress");
    let mut d = milestone();
    d.input.activities[0].expected_finish = Some("2026-11-09 16:00".into());
    refused(&d, "no expected finish");
    let mut d = milestone();
    d.input.activities[0].status = "completed".into();
    d.input.activities[0].actual_start = Some("2026-11-02 08:00".into());
    d.input.activities[0].actual_finish = Some("2026-11-03 08:00".into());
    d.input.activities[0].remaining_duration_hours = Some(Hours::from_whole(0));
    refused(&d, "one actual date");
    d.input.activities[0].actual_finish = Some("2026-11-02 08:00".into());
    let x = exported(&d);
    let r = task_row(&d, 0);
    assert_eq!(cell(&x, "TASK", r, "status_code"), "TK_Complete");
    assert_eq!(cell(&x, "TASK", r, "act_start_date"), cell(&x, "TASK", r, "act_end_date"));
}

#[test]
fn schedule_options_with_known_xer_values_are_written_not_refused() {
    // FLOAT-1 and EF-1: values taken from an export (FT_FF, fixtures/reference/380-exchange.xer) or the 22.12 release
    let mut d = document();
    d.settings.make_open_ended_critical = true;
    d.settings.use_expected_finish = false;
    d.settings.critical_method = "longest_path".into();
    d.settings.critical_threshold_hours = 8;
    d.settings.progress_mode = "progress_override".into();
    d.settings.start_to_start_lag_from = "early_start".into();
    d.settings.total_float_method = "finish_float".into();
    let text = String::from_utf8(project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes).unwrap();
    for token in ["CT_DrivPath", "FT_FF"] {
        assert!(text.contains(token), "{token} missing");
    }
    let row = |table: &str| -> std::collections::BTreeMap<String, String> {
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| *l == format!("%T\t{table}")).unwrap();
        let fields: Vec<&str> = lines[at + 1].trim_start_matches("%F\t").split('\t').collect();
        let values: Vec<&str> = lines[at + 2].trim_start_matches("%R\t").split('\t').collect();
        fields.iter().zip(values).map(|(f, v)| (f.to_string(), v.to_string())).collect()
    };
    let o = row("SCHEDOPTIONS");
    assert_eq!(o["sched_open_critical_flag"], "Y");
    assert_eq!(o["sched_use_expect_end_flag"], "N");
    assert_eq!(o["sched_lag_early_start_flag"], "Y");
    assert_eq!(o["sched_retained_logic"], "N");
    assert_eq!(o["sched_progress_override"], "Y");
    let p = row("PROJECT");
    assert_eq!(p["critical_drtn_hr_cnt"], "8");
    assert_eq!(p["critical_path_type"], "CT_DrivPath");
}

#[test]
fn native_export_preflights_deadline_and_roundtrips_compat_float_and_external_options() {
    let mut doc = document();
    doc.input.project.must_finish_by = Some("2026-11-12 17:00".into());
    doc.settings.ignore_external_relationships = true;
    doc.settings.float_end_date = "all_projects".into();
    doc.settings.total_float_method = "start_float".into();
    let exported = project_export::export(&doc, "2026-11-21", "CAD").unwrap();
    let imported = sam_exchange::project_import::preview(exported.bytes, TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&doc.settings)).unwrap().document;
    assert_eq!(imported.input.project.must_finish_by, doc.input.project.must_finish_by);
    assert!(imported.settings.ignore_external_relationships);
    assert_eq!(imported.settings.float_end_date, "all_projects");
    assert_eq!(imported.settings.total_float_method, "start_float");
}

/// Round 6 (Q-A): a project saved by an earlier build with a hidden character (U+200B) in its Project ID and in its root
/// WBS code reads its retained file back with the same WBS ID, so every export still finds the project root; the
/// retained file renamed to a clean ID exports too.
#[test]
fn a_saved_project_id_with_a_hidden_character_still_exports() {
    let hidden = "MG\u{200B}CC";
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "USD").unwrap().bytes;
    let text = String::from_utf8(bytes).unwrap();
    // The ID the way an earlier build wrote it: in PROJECT proj_short_name and in the root node's wbs_short_name.
    let (mut table, mut fields): (String, Vec<String>) = (String::new(), Vec::new());
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let ending = &line[content.len()..];
        if let Some(name) = content.strip_prefix("%T\t") {
            table = name.to_owned();
        } else if let Some(names) = content.strip_prefix("%F\t") {
            fields = names.split('\t').map(str::to_owned).collect();
        } else if content.starts_with("%R\t") {
            let mut cells: Vec<String> = content[3..].split('\t').map(str::to_owned).collect();
            let at = |name: &str| fields.iter().position(|f| f == name);
            if table == "PROJECT" {
                cells[at("proj_short_name").unwrap()] = hidden.into();
            } else if table == "PROJWBS" && cells[at("proj_node_flag").unwrap()] == "Y" {
                cells[at("wbs_short_name").unwrap()] = hidden.into();
            }
            out.push_str("%R\t");
            out.push_str(&cells.join("\t"));
            out.push_str(ending);
            continue;
        }
        out.push_str(line);
    }
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
    let imported = sam_exchange::project_import::preview(out.into_bytes(), TextEncoding::Utf8, context).unwrap().document;
    assert_eq!(imported.input.project.id, hidden);
    let root = imported.input.wbs.iter().find(|w| w.parent.is_none()).unwrap();
    assert_eq!(root.id, hidden, "the root WBS keeps the ID the file gives it, as it did when the project was saved");
    let written = sam_exchange::source_schedule::export(&imported, None).expect("a saved project with a hidden character in its ID exports");
    let written = XerDocument::parse(written.bytes, TextEncoding::Utf8).unwrap();
    let wbs = written.table("PROJWBS").unwrap();
    let (flag, code) = (wbs.field("proj_node_flag").unwrap(), wbs.field("wbs_short_name").unwrap());
    assert!(wbs.rows.iter().any(|r| r[flag] == "Y" && r[code] == hidden));
    // And the copy to a clean ID: the retained file is patched and still exports.
    let mut copy = imported.clone();
    sam_exchange::source_names::restore_project_source(&mut copy, "CLEANID", "Copy").unwrap();
    copy.input.project.id = "CLEANID".into();
    sam_exchange::source_schedule::export(&copy, None).expect("the copy to a clean ID exports");
}

/// Round 6 (Q-A): the working file of a project imported as Windows-1252 and copied to an ID outside Windows-1252 is held in
/// an encoding the store accepts, and holds the new ID.
#[test]
fn a_windows_1252_file_copied_to_an_arabic_id_is_kept_in_a_stored_encoding() {
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "USD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
    let mut doc = sam_exchange::project_import::preview(bytes, TextEncoding::Windows1252, context).unwrap().document;
    let arabic = "\u{645}\u{634}\u{631}\u{648}\u{639}";
    sam_exchange::source_names::restore_project_source(&mut doc, arabic, "Copy").unwrap();
    let working = doc.source_xer.as_ref().unwrap();
    assert_eq!(working.encoding, "utf8");
    assert_eq!(doc.original_source_xer.as_ref().unwrap().encoding, "windows1252");
    let reread = XerDocument::parse(working.bytes.clone(), TextEncoding::parse(&working.encoding).unwrap()).unwrap();
    let project = reread.table("PROJECT").unwrap();
    assert_eq!(project.rows[0][project.field("proj_short_name").unwrap()], arabic);
    sam_domain::workspace_sources::check_attachments(&doc).expect("the store accepts the copy's retained files");
}

/// Round 7 (X-B 1): the retained export of a Windows-1252 project copied to an ID outside Windows-1252 is one file in one
/// encoding: UTF-8, labelled utf8, holding the ID (it was "?" in one path and a mix of two encodings in another).
#[test]
fn the_export_of_a_windows_1252_project_with_an_arabic_id_is_utf8_and_keeps_the_id() {
    let original = document();
    let bytes = project_export::export(&original, "2026-11-07", "USD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&original.settings);
    let mut doc = sam_exchange::project_import::preview(bytes, TextEncoding::Windows1252, context).unwrap().document;
    let arabic = "\u{645}\u{634}\u{631}\u{648}\u{639}";
    sam_exchange::source_names::restore_project_source(&mut doc, arabic, "Copy").unwrap();
    doc.input.project.id = arabic.into();
    let written = sam_exchange::source_schedule::export(&doc, None).expect("the copy exports");
    assert_eq!(written.report.encoding, "utf8");
    assert!(written.report.warnings.iter().any(|w| w.contains("UTF-8")));
    let reread = XerDocument::parse_as_compat_loads(written.bytes, TextEncoding::Utf8).expect("the file is valid UTF-8").0;
    let project = reread.table("PROJECT").unwrap();
    assert_eq!(project.rows[0][project.field("proj_short_name").unwrap()], arabic);
}
