//! Original files as other tools write them, read the way the 22.12 release loads them
//!. Each file here is hand-written.
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// A file from another tool: version 8.4, no SCHEDOPTIONS or CALENDAR, no
/// project calendar, root flag, durations' types or remaining durations; a
/// planned start with no time; a column the standard behaviour does not have; a field header
/// ending in a tab, a short row, blank lines, an unprefixed relationship type
/// and no %E.
const OTHER_TOOL: &str = "ERMHDR\t8.4\t2026-11-01\tProject\n\
%T\tPROJECT\n\
%F\tproj_id\tproj_short_name\tplan_start_date\n\
%R\t7\tRAW-1\t2026-11-02\n\
\n\
%T\tPROJWBS\n\
%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\t\n\
%R\t70\t7\t\tRAW-1\tRaw project\n\
%R\t71\t7\t70\tW1\tWork\n\
%T\tTASK\n\
%F\ttask_id\tproj_id\twbs_id\ttask_code\ttask_name\ttarget_drtn_hr_cnt\tstatus_code\tconstraint_type\n\
%R\t1\t7\t71\tA\tFirst\t16\tTK_NotStart\tCS_MSO\n\
%R\t2\t7\t71\tB\tSecond\t8\tTK_NotStart\n\
\n\
%T\tTASKPRED\n\
%F\ttask_pred_id\tpred_proj_id\tpred_task_id\ttask_id\tpred_type\tlag_hr_cnt\tproj_id\n\
%R\t1\t7\t1\t2\tSS\t0\t7\n";

#[test]
fn a_file_from_another_tool_loads_and_schedules_as_compat_reads_it() {
    // The strict reader still refuses it.
    assert!(XerDocument::parse(OTHER_TOOL.as_bytes().to_vec(), TextEncoding::Windows1252).is_err());
    let p = project_import::preview(
        OTHER_TOOL.as_bytes().to_vec(),
        TextEncoding::Windows1252,
        context(),
)
.unwrap();
    assert!(
        p.report.calculation_blockers.is_empty(),
        "{:?}",
        p.report.calculation_blockers
);
    let notes = p.report.notes.join("\n");
    for expected in [
        "no %E",
        "ending in tabs",
        "rows shorter than their %F",
        "blank lines",
        "TASK.constraint_type",
        "SCHEDOPTIONS left out",
        "the default calendar",
        "proj_node_flag",
        "pred_type not a valid value",
        "plan_start_date without a time",
    ] {
        assert!(
            notes.contains(expected),
            "{expected:?} not in notes:\n{notes}"
);
    }
    assert!(!notes.contains("XER version 8.4"), "{notes}");
    let doc = &p.document;
    // The standard database default: Monday to Friday 08:00-12:00 and 13:00-17:00.
    assert_eq!(doc.input.calendar.working_weekdays, vec![1, 2, 3, 4, 5]);
    assert_eq!(doc.input.calendar.work_intervals.len(), 2);
    assert_eq!(doc.input.project.planned_start, "2026-11-02 00:00");
    assert_eq!(doc.input.relationships[0].relationship_type, "FS");
    // The standard default options: total float from finish float, retained logic.
    assert_eq!(doc.settings.total_float_method, "finish_float");
    assert_eq!(doc.settings.progress_mode, "retained_logic");
    let calc = sam_engine::calculate(&doc.input, &doc.settings).unwrap();
    let dates: Vec<String> = calc
.iter()
.map(|r| {
            format!(
                "{} {} {}",
                r.key.activity, r.values["early_start_date"], r.values["early_end_date"]
)
        })
.collect();
    // B was SS in the file; the standard behaviour reads that as FS, so B follows A.
    assert_eq!(
        dates,
        [
            "A 2026-11-02 08:00 2026-11-03 17:00",
            "B 2026-11-04 08:00 2026-11-04 17:00"
        ]
);
    // The original bytes stay attached unchanged.
    assert_eq!(
        doc.source_xer.as_ref().unwrap().bytes,
        OTHER_TOOL.as_bytes()
);
}

#[test]
fn files_compat_refuses_stay_refused() {
    let with = |from: &str, to: &str| OTHER_TOOL.replacen(from, to, 1).into_bytes();
    let refused =
        |bytes: Vec<u8>| match project_import::preview(bytes, TextEncoding::Windows1252, context())
        {
            Ok(_) => panic!("imported a file the standard behaviour refuses"),
            Err(e) => e,
        };
    // Record IDs that are not whole numbers (P12).
    assert!(refused(with("%R\t7\tRAW-1", "%R\tP7\tRAW-1")).contains("not a whole number"));
    // Versions refused (N06: 0, N10: 1).
    assert!(refused(with("ERMHDR\t8.4", "ERMHDR\t1")).contains("XER version"));
    // Content after %E (P13).
    let mut after_end = OTHER_TOOL.to_owned();
    after_end.push_str("%E\n%T\tRSRC\n%F\trsrc_id\n%R\t1\n");
    assert!(refused(after_end.into_bytes()).contains("Content after %E"));
    // A row longer than its %F with values in the extra cells.
    assert!(
        refused(with(
            "\tSecond\t8\tTK_NotStart\n",
            "\tSecond\t8\tTK_NotStart\tx\textra\n"
))
.contains("Row field count")
);
}

#[test]
fn compat_reads_progress_from_actual_dates() {
    // An actual finish makes an activity complete, its actual start counted back
    // by its duration (P07); a status without actual dates is not started (P11).
    let file = OTHER_TOOL
.replace(
            "constraint_type\n",
            "constraint_type\tact_start_date\tact_end_date\n",
)
.replace(
            "TK_NotStart\tCS_MSO\n",
            "TK_NotStart\tCS_MSO\t\t2026-11-03 17:00\n",
)
.replace(
            "\tSecond\t8\tTK_NotStart\n",
            "\tSecond\t8\tTK_Active\t\t\t\n",
);
    let p =
        project_import::preview(file.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let a = &p.document.input.activities;
    assert_eq!(
        (a[0].status.as_str(), a[0].actual_start.as_deref()),
        ("completed", Some("2026-11-02 08:00"))
);
    assert_eq!(a[0].actual_finish.as_deref(), Some("2026-11-03 17:00"));
    assert_eq!(a[1].status, "not_started");
}

#[test]
fn a_completed_milestone_with_only_an_actual_start_is_read_as_compat_25_12_reads_it() {
    // act_start_date and a blank act_end_date, and the workspace import refused them
    // ("Completed requires Actual Start and Actual Finish"). E5: The 25.12 release imported each such
    // too. A finish milestone of that shape takes its one date as both actuals (the standard behaviour writes both
    // columns equal on every completed milestone it exports; no receipt for the shape).
    let with_dates = |row: &str| {
        OTHER_TOOL
.replace(
                "constraint_type\n",
                "constraint_type\ttask_type\tact_start_date\tact_end_date\n",
)
.replace("\tFirst\t16\tTK_NotStart\tCS_MSO\n", row)
    };
    let file = with_dates("\tFirst\t0\tTK_Complete\tCS_MSO\tTT_Mile\t2026-11-02 08:00\t\n");
    let p =
        project_import::preview(file.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let a = &p.document.input.activities[0];
    assert_eq!((a.activity_type.as_str(), a.status.as_str()), ("start_milestone", "not_started"));
    assert_eq!((a.actual_start.as_deref(), a.actual_finish.as_deref()), (None, None));
    let notes = p.report.notes.join("\n");
    assert!(notes.contains("Activity A: a completed start milestone with an actual start 2026-11-02 08:00 and no actual finish is read as Not Started"), "{notes}");
    let file = with_dates("\tFirst\t0\tTK_Complete\tCS_MSO\tTT_FinMile\t2026-11-02 08:00\t\n");
    let p =
        project_import::preview(file.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let a = &p.document.input.activities[0];
    assert_eq!((a.activity_type.as_str(), a.status.as_str()), ("finish_milestone", "completed"));
    assert_eq!(a.actual_start.as_deref(), Some("2026-11-02 08:00"));
    assert_eq!(a.actual_finish.as_deref(), Some("2026-11-02 08:00"));
    let notes = p.report.notes.join("\n");
    assert!(notes.contains("Activity A: actual finish 2026-11-02 08:00 taken from its actual start"), "{notes}");
    // A completed task with only an actual start gets no invented finish (no rule is known
    // for it); the workspace import still refuses it.
    let task = with_dates("\tFirst\t16\tTK_Complete\tCS_MSO\tTT_Task\t2026-11-02 08:00\t\n");
    let p =
        project_import::preview(task.into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(p.document.input.activities[0].actual_finish, None);
}

#[test]
fn a_wbs_code_may_repeat_under_different_parents() {
    // The standard behaviour allows one code under different parents; siblings must differ (gen1).
    let file = OTHER_TOOL.replace(
        "%R\t71\t7\t70\tW1\tWork\n",
        "%R\t71\t7\t70\tW1\tWork\n%R\t72\t7\t70\tW2\tMore\n%R\t73\t7\t71\tA\tFirst A\n%R\t74\t7\t72\tA\tSecond A\n",
);
    let p = project_import::preview(
        file.clone().into_bytes(),
        TextEncoding::Windows1252,
        context(),
)
.unwrap();
    let ids: Vec<&str> = p.document.input.wbs.iter().map(|w| w.id.as_str()).collect();
    assert!(ids.contains(&"W1.A") && ids.contains(&"W2.A"), "{ids:?}");
    let siblings = file.replace("%R\t74\t7\t72\tA", "%R\t74\t7\t71\tA");
    let e = match project_import::preview(
        siblings.into_bytes(),
        TextEncoding::Windows1252,
        context(),
) {
        Ok(_) => panic!("imported repeated sibling codes"),
        Err(e) => e,
    };
    assert!(e.contains("sibling WBS codes"), "{e}");
}

/// r19: the calculated-route writer gives the file as the standard behaviour writes it (CRLF line ends, the export day in the ERMHDR date field), so
/// compare it with the source in that form.
fn compat_form(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if let Some(first) = lines.first_mut() {
        let mut fields: Vec<&str> = first.split('\t').collect();
        if fields.len() > 2 {
            fields[2] = "DATE";
        }
        *first = fields.join("\t");
    }
    lines.join("\n")
}

/// The text without the PROJWBS seq_num column (its header name and each row's cell).
fn without_seq_num(text: &str) -> String {
    let mut drop: Option<usize> = None;
    let mut in_wbs = false;
    let mut out = Vec::new();
    for line in text.split('\n') {
        let mut cells: Vec<&str> = line.split('\t').collect();
        if cells[0] == "%T" {
            in_wbs = cells.get(1) == Some(&"PROJWBS");
            drop = None;
        } else if in_wbs && cells[0] == "%F" {
            drop = cells.iter().position(|c| *c == "seq_num");
        }
        if in_wbs && cells[0] != "%T" {
            if let Some(i) = drop.filter(|i| *i < cells.len()) {
                cells.remove(i);
            }
        }
        out.push(cells.join("\t"));
    }
    out.join("\n")
}

#[test]
fn wbs_parent_edit_preserves_tolerant_source_and_combines_with_numbering() {
    let opaque = OTHER_TOOL.replace("%R\t71\t7\t70\tW1\tWork\n", "%R\t71\t7\t70\tW1\tWork\n%R\t72\t7\t70\tW2\tMore\n");
    let mut opaque_doc = project_import::preview(opaque.as_bytes().to_vec(), TextEncoding::Windows1252, context()).unwrap().document;
    opaque_doc.input.wbs.iter_mut().find(|w| w.id == "W1").unwrap().parent = Some("W2".into());
    assert_eq!(sam_exchange::source_names::export(&opaque_doc).unwrap().bytes, opaque.replace("%R\t71\t7\t70\tW1\tWork", "%R\t71\t7\t72\tW1\tWork").as_bytes());
    let file = OTHER_TOOL
.replace("\tstatus_code\tconstraint_type\n", "\tstatus_code\n")
.replace("\tTK_NotStart\tCS_MSO\n", "\tTK_NotStart\n")
.replace("%F\tproj_id\tproj_short_name\tplan_start_date\n", "%F\tproj_id\tproj_short_name\tplan_start_date\t\t\n")
.replace("%R\t71\t7\t70\tW1\tWork\n", "%R\t71\t7\t70\tW1\tWork\n%R\t72\t7\t70\tW2\tMore\n");
    let original = file.as_bytes().to_vec();
    let mut doc = project_import::preview(original.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(sam_exchange::source_names::export(&doc).unwrap().bytes, original);
    assert_eq!(sam_exchange::source_codes::export(&doc).unwrap().bytes, original);
    assert_eq!(compat_form(&sam_exchange::source_schedule::export(&doc, None).unwrap().bytes), compat_form(&original));
    let mut finish_only = doc.clone();
    finish_only.input.project.must_finish_by = Some("2026-11-30 17:00".into());
    let finish_out = sam_exchange::source_names::export(&finish_only).unwrap();
    let finish_import = project_import::preview(finish_out.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(finish_import.input.project.must_finish_by.as_deref(), Some("2026-11-30 17:00"));
    assert_eq!(finish_import.input.project.data_date, doc.input.project.data_date);
    doc.input.wbs.iter_mut().find(|w| w.id == "W1").unwrap().parent = Some("W2".into());
    let edited = sam_exchange::source_names::export(&doc).unwrap();
    assert_eq!(edited.bytes, file.replace("%R\t71\t7\t70\tW1\tWork", "%R\t71\t7\t72\tW1\tWork").as_bytes());
    assert_eq!(sam_exchange::source_codes::export(&doc).unwrap().bytes, edited.bytes);
    // r19: after a parent edit the calculated-route writer numbers the siblings (seq_num, the standard WBS sibling order), which the names writer
    // leaves out; apart from that column the two files are the same.
    assert_eq!(without_seq_num(&compat_form(&sam_exchange::source_schedule::export(&doc, None).unwrap().bytes)), without_seq_num(&compat_form(&edited.bytes)));
    doc.activity_numbering = Some(sam_domain::workspace::ActivityNumbering { prefix: "JOB-".into(), base: "0010".into(), step: "5".into() });
    doc.input.project.data_date = "2026-11-03 08:00".into();
    doc.input.project.must_finish_by = Some("2026-11-30 17:00".into());
    let combined = sam_exchange::source_names::export(&doc).unwrap();
    let imported = project_import::preview(combined.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(imported.input.wbs.iter().find(|w| w.id == "W1").unwrap().parent.as_deref(), Some("W2"));
    assert_eq!(imported.activity_numbering.unwrap().base, "0010");
    assert_eq!(imported.input.project.data_date, "2026-11-03 08:00");
    assert_eq!(imported.input.project.must_finish_by.as_deref(), Some("2026-11-30 17:00"));
    let mut with_id = doc.clone();
    with_id.input.activities.iter_mut().find(|a| a.id == "A").unwrap().id = "NEW-A".into();
    let name = with_id.activity_names.remove("A").unwrap();
    with_id.activity_names.insert("NEW-A".into(), name);
    with_id.activity_source_codes.insert("NEW-A".into(), "A".into());
    for relationship in &mut with_id.input.relationships {
        if relationship.predecessor == "A" { relationship.predecessor = "NEW-A".into(); }
        if relationship.successor == "A" { relationship.successor = "NEW-A".into(); }
    }
    let combined_ids = sam_exchange::source_codes::export(&with_id).unwrap();
    let imported_ids = project_import::preview(combined_ids.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert!(imported_ids.input.activities.iter().any(|a| a.id == "NEW-A" && a.wbs == "W1"));
    assert_eq!(imported_ids.input.wbs.iter().find(|w| w.id == "W1").unwrap().parent.as_deref(), Some("W2"));
    assert_eq!(imported_ids.activity_numbering.unwrap().base, "0010");
    assert_eq!(doc.source_xer.as_ref().unwrap().bytes, original);
    // Some standard-loadable files omit the parent column entirely; all non-root
    // nodes initially fall back to the root. Adding it must preserve that
    // fallback for untouched rows and the retained source bytes.
    let no_parent = file
.replace("%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name", "%F\twbs_id\tproj_id\twbs_short_name")
.replace("wbs_short_name\twbs_name\t\n", "wbs_short_name\twbs_name\tproj_node_flag\t\n")
.replace("%R\t70\t7\t\tRAW-1", "%R\t70\t7\tRAW-1")
.replace("%R\t71\t7\t70\tW1", "%R\t71\t7\tW1")
.replace("%R\t72\t7\t70\tW2", "%R\t72\t7\tW2")
.replace("%R\t70\t7\tRAW-1\tRaw project\n", "%R\t70\t7\tRAW-1\tRaw project\tY\n")
.replace("%R\t71\t7\tW1\tWork\n", "%R\t71\t7\tW1\tWork\tN\n")
.replace("%R\t72\t7\tW2\tMore\n", "%R\t72\t7\tW2\tMore\tN\n");
    let mut flat = project_import::preview(no_parent.as_bytes().to_vec(), TextEncoding::Windows1252, context()).unwrap().document;
    flat.input.wbs.iter_mut().find(|w| w.id == "W1").unwrap().parent = Some("W2".into());
    let out = sam_exchange::source_names::export(&flat).unwrap();
    let reimport = project_import::preview(out.bytes.clone(), TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reimport.input.wbs.iter().find(|w| w.id == "W1").unwrap().parent.as_deref(), Some("W2"));
    assert_eq!(reimport.input.wbs.iter().find(|w| w.id == "W2").unwrap().parent.as_deref(), Some("RAW-1"));
    assert_eq!(sam_exchange::source_codes::export(&flat).unwrap().bytes, out.bytes);
    assert_eq!(without_seq_num(&compat_form(&sam_exchange::source_schedule::export(&flat, None).unwrap().bytes)), without_seq_num(&compat_form(&out.bytes))); // r19: file form, sibling order column aside
    let mut flat_combined = flat.clone();
    flat_combined.activity_numbering = Some(sam_domain::workspace::ActivityNumbering { prefix: "JOB-".into(), base: "0010".into(), step: "5".into() });
    flat_combined.input.project.data_date = "2026-11-03 08:00".into();
    flat_combined.input.activities.iter_mut().find(|a| a.id == "A").unwrap().id = "NEW-A".into();
    let name = flat_combined.activity_names.remove("A").unwrap();
    flat_combined.activity_names.insert("NEW-A".into(), name);
    flat_combined.activity_source_codes.insert("NEW-A".into(), "A".into());
    for relationship in &mut flat_combined.input.relationships {
        if relationship.predecessor == "A" { relationship.predecessor = "NEW-A".into(); }
        if relationship.successor == "A" { relationship.successor = "NEW-A".into(); }
    }
    let combined = sam_exchange::source_codes::export(&flat_combined).unwrap();
    let reread = project_import::preview(combined.bytes, TextEncoding::Windows1252, context()).unwrap().document;
    assert_eq!(reread.input.wbs.iter().find(|w| w.id == "W1").unwrap().parent.as_deref(), Some("W2"));
    assert!(reread.input.activities.iter().any(|a| a.id == "NEW-A" && a.wbs == "W1"));
    assert_eq!(reread.activity_numbering.unwrap().base, "0010");
    assert_eq!(reread.input.project.data_date, "2026-11-03 08:00");
    assert_eq!(flat.source_xer.unwrap().bytes, no_parent.as_bytes());
}

#[test]
fn long_generated_wbs_path_retains_numeric_identity_and_activity_membership() {
    let long_parent = "P".repeat(40);
    let added = format!("%R\t71\t7\t70\tW1\tWork\n%R\t72\t7\t70\t{long_parent}\tLong\n%R\t73\t7\t70\tW2\tOther\n%R\t74\t7\t72\tA\tFirst A\n%R\t75\t7\t73\tA\tSecond A\n");
    let source = OTHER_TOOL.replace("%R\t71\t7\t70\tW1\tWork\n", &added).replace("%R\t1\t7\t71\tA\tFirst", "%R\t1\t7\t74\tA\tFirst");
    let preview = project_import::preview(source.as_bytes().to_vec(), TextEncoding::Windows1252, context()).unwrap();
    let alias = &preview.report.identity_maps["PROJWBS"]["74"];
    assert!(alias.starts_with("WBS-"));
    assert_eq!(&preview.document.input.activities[0].wbs, alias);
    assert_eq!(preview.document.input.wbs.iter().find(|w| &w.id == alias).unwrap().parent.as_deref(), Some(long_parent.as_str()));
    assert_eq!(sam_exchange::source_names::export(&preview.document).unwrap().bytes, source.as_bytes());
}

#[test]
fn unchanged_import_with_unresolved_wbs_cycle_keeps_original_bytes() {
    let source = OTHER_TOOL.replace("%R\t71\t7\t70\tW1\tWork\n", "%R\t71\t7\t72\tW1\tWork\n%R\t72\t7\t71\tW2\tMore\n");
    let preview = project_import::preview(source.as_bytes().to_vec(), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(sam_exchange::source_names::export(&preview.document).unwrap().bytes, source.as_bytes());
}
