use sam_commands::{Command, Session, new_document};
use sam_storage::Workspace;
use serde_json::json;

fn setup(durations: &[u32]) -> Session {
    let mut s = Session::new(new_document("LAG", "Lag", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in ["A", "B", "C"].iter().zip(durations) {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: (*id).into(),
            name: (*id).into(),
            wbs: "ROOT".into(),
            duration_hours: *hours,
        })
.unwrap();
    }
    s
}
fn add(lag_hours: i32) -> Command {
    Command::AddRelationship {
        relationship_type: "FS".into(),
        predecessor: "A".into(),
        successor: "B".into(),
        lag_hours,
    }
}
fn edit(lag_hours: i32) -> Command {
    Command::SetRelationshipLag {
        predecessor: "A".into(),
        successor: "B".into(),
        lag_hours,
    }
}
fn expect(s: &Session, id: &str, expected: [&str; 6]) {
    let row = s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == id)
.unwrap();
    for (field, value) in [
        "early_start_date",
        "early_end_date",
        "late_start_date",
        "late_end_date",
        "total_float_hr_cnt",
        "free_float_hr_cnt",
    ]
.iter()
.zip(expected)
    {
        assert_eq!(row.values[*field], value, "{id}: {field}");
    }
}
#[test]
fn signed_lag_positive_branch_and_backward_float() {
    let mut s = setup(&[16, 8, 40]);
    s.execute(add(4)).unwrap();
    s.schedule().unwrap();
    expect(
        &s,
        "A",
        [
            "2026-11-09 08:00",
            "2026-11-10 17:00",
            "2026-11-10 13:00",
            "2026-11-12 12:00",
            "12",
            "0",
        ],
);
    expect(
        &s,
        "B",
        [
            "2026-11-11 13:00",
            "2026-11-12 12:00",
            "2026-11-13 08:00",
            "2026-11-13 17:00",
            "12",
            "12",
        ],
);
    expect(
        &s,
        "C",
        [
            "2026-11-09 08:00",
            "2026-11-13 17:00",
            "2026-11-09 08:00",
            "2026-11-13 17:00",
            "0",
            "0",
        ],
);
    let mut doc = s.document().clone();
    doc.input.activities.reverse();
    let mut reversed = Session::new(doc).unwrap();
    reversed.schedule().unwrap();
    assert_eq!(
        json!(s.state().calculation.as_ref().unwrap().activities),
        json!(reversed.state().calculation.as_ref().unwrap().activities)
);
}
#[test]
fn signed_lag_negative_overlap_start_clamp_and_global_finish_cap() {
    let mut s = setup(&[16, 8]);
    s.execute(add(-12)).unwrap();
    s.schedule().unwrap();
    expect(
        &s,
        "A",
        [
            "2026-11-09 08:00",
            "2026-11-10 17:00",
            "2026-11-09 08:00",
            "2026-11-10 17:00",
            "0",
            "0",
        ],
);
    expect(
        &s,
        "B",
        [
            "2026-11-09 13:00",
            "2026-11-10 12:00",
            "2026-11-10 08:00",
            "2026-11-10 17:00",
            "4",
            "4",
        ],
);
    s.execute(edit(-24)).unwrap();
    s.schedule().unwrap();
    // free float is the gap to the successor's bound and is not capped by total float: A's
    // bound into B is Thursday and B starts at the data date, 8 working hours
    // later.
    expect(
        &s,
        "A",
        [
            "2026-11-09 08:00",
            "2026-11-10 17:00",
            "2026-11-09 08:00",
            "2026-11-10 17:00",
            "0",
            "8",
        ],
);
    expect(
        &s,
        "B",
        [
            "2026-11-09 08:00",
            "2026-11-09 17:00",
            "2026-11-10 08:00",
            "2026-11-10 17:00",
            "8",
            "8",
        ],
);
}
#[test]
fn signed_lag_atomic_history_reopen_conflict_and_source_preservation() {
    let mut s = setup(&[16, 8]);
    s.execute(Command::Link {
        predecessor: "A".into(),
        successor: "B".into(),
    })
.unwrap();
    let source = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let doc = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context.clone(),
)
.unwrap()
.document;
    let mut imported = Session::new(doc).unwrap();
    imported.execute(edit(4)).unwrap();
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        source
);
    assert!(sam_exchange::source_names::export(imported.document()).is_err());
    assert!(sam_exchange::source_codes::export(imported.document()).is_err());
    assert!(
        sam_exchange::project_export::export(imported.document(), "2026-11-07", "CAD").is_err()
);
    s.schedule().unwrap();
    let path = std::env::temp_dir().join(format!("relationship-lag-{}.db", std::process::id()));
    let mut db = Workspace::create(&path).unwrap();
    s.save(&mut db).unwrap();
    let mut stale = Session::open(&db, "LAG").unwrap();
    // Setup: this stale session replays the family edit to prove the revision conflict; the generic route no longer admits it.
    stale.allow_direct_family_editing();
    let before = json!(s.state());
    s.execute(edit(-12)).unwrap();
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.save(&mut db).unwrap();
    stale.execute(edit(4)).unwrap();
    assert!(stale.save(&mut db).unwrap_err().contains("conflict"));
    let mut opened = Session::open(&db, "LAG").unwrap();
    // Setup: the reopened session replays relationship edits; the generic route no longer admits them.
    opened.allow_direct_family_editing();
    assert_eq!(opened.document().input.relationships[0].lag_hours, sam_domain::schedule::SignedHours::from_whole(-12));
    opened.execute(edit(-12)).unwrap();
    assert!(!opened.dirty());
    assert!(!opened.can_undo());
    opened.schedule().unwrap();
    // EXCH-007 admitted native signed FS lag export after this test was authored.
    let exported = sam_exchange::project_export::export(opened.document(), "2026-11-07", "CAD").unwrap();
    let roundtrip = sam_exchange::project_import::preview(exported.bytes,
        sam_exchange::TextEncoding::Windows1252, context).unwrap();
    assert_eq!(roundtrip.document.input.relationships[0].lag_hours,
        sam_domain::schedule::SignedHours::from_whole(-12));
    opened.execute(edit(0)).unwrap();
    opened.schedule().unwrap();
    assert!(sam_exchange::project_export::export(opened.document(), "2026-11-07", "CAD").is_ok());
    drop(db);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn signed_lag_refusals_preserve_complete_state_and_unknown_types() {
    let mut s = setup(&[16, 8]);
    s.execute(add(4)).unwrap();
    s.schedule().unwrap();
    for command in [
        add(0),
        edit(i32::MIN),
        edit(i32::MAX),
        Command::AddRelationship {
            relationship_type: "FS".into(),
            predecessor: "B".into(),
            successor: "A".into(),
            lag_hours: -4,
        },
        Command::AddRelationship {
            relationship_type: "FS".into(),
            predecessor: "A".into(),
            successor: "A".into(),
            lag_hours: 0,
        },
        Command::AddRelationship {
            relationship_type: "FS".into(),
            predecessor: "A".into(),
            successor: "MISSING".into(),
            lag_hours: 0,
        },
        Command::SetRelationshipLag {
            predecessor: "B".into(),
            successor: "A".into(),
            lag_hours: 0,
        },
    ] {
        let before = json!(s.state());
        assert!(s.execute(command).is_err());
        assert_eq!(json!(s.state()), before);
    }
    let mut doc = s.document().clone();
    doc.input.relationships[0].relationship_type = "OPAQUE".into();
    let mut s = Session::new(doc).unwrap();
    let before = json!(s.state());
    assert!(
        s.execute(edit(0))
.unwrap_err()
.contains("original type retained")
);
    assert_eq!(json!(s.state()), before);
    assert!(s.schedule().is_err());
    let mut doc = s.document().clone();
    doc.input.relationships[0].relationship_type = "FS".into();
    doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_minutes(i32::MIN);
    assert!(sam_engine::calculate(&doc.input, &doc.settings).is_err());
    doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(4);
    // All four lag calendars are options since B33 LAG-CALENDAR; an unknown one is refused.
    doc.settings.lag_calendar = "unknown".into();
    assert!(sam_engine::calculate(&doc.input, &doc.settings).is_err());
}

#[test]
fn imported_signed_lag_is_independent_input_not_reference_result() {
    let mut s = setup(&[16, 8]);
    s.execute(add(0)).unwrap();
    let native = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")
.unwrap()
.bytes;
    // Original synthetic ASCII fixture: change only the named TASKPRED lag cell.
    // This is not a consumer result or permission to export edited imports.
    let text = String::from_utf8(native).unwrap();
    let mut in_links = false;
    let mut column = None;
    let mut changed = 0;
    let mut lines = Vec::new();
    for line in text.split("\r\n") {
        if line.starts_with("%T\t") {
            in_links = line == "%T\tTASKPRED";
        }
        let mut cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
        if in_links && line.starts_with("%F\t") {
            column = cells.iter().position(|s| s == "lag_hr_cnt");
        }
        if in_links && line.starts_with("%R\t") {
            cells[column.unwrap()] = "-12".into();
            changed += 1;
        }
        lines.push(cells.join("\t"));
    }
    assert_eq!(changed, 1);
    let source = lines.join("\r\n").into_bytes();
    let context = sam_exchange::project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = sam_exchange::project_import::preview(
        source.clone(),
        sam_exchange::TextEncoding::Windows1252,
        context.clone(),
)
.unwrap();
    assert!(preview.report.calculation_blockers.is_empty());
    let mut imported = Session::new(preview.document).unwrap();
    assert!(imported.state().calculation.is_none());
    imported.schedule().unwrap();
    expect(
        &imported,
        "B",
        [
            "2026-11-09 13:00",
            "2026-11-10 12:00",
            "2026-11-10 08:00",
            "2026-11-10 17:00",
            "4",
            "4",
        ],
);
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        source
);
    imported.execute(edit(4)).unwrap();
    assert!(sam_exchange::source_names::export(imported.document()).is_err());
    assert!(sam_exchange::source_codes::export(imported.document()).is_err());
}
