//! The calculation and layout rules follow the release. The same input, a 22.12 release file
//!, is scheduled and exported under each release's profile:
//! - The 22.12 release: milestones keep the input's estimated weight (806 of 806 milestones of the 270 receipts), PROJECT has no
//!   base_proj_id columns;
//! - The 25.12 release: milestones write estimated weight 0 (806 of 806 in the 25.12 release's exports of the same inputs), PROJECT has
//!   base_proj_id, base_proj_id1 and base_proj_id2.
//! One test, because the release is set for the whole process (`set_release_override`).
use sam_commands::Session;
use sam_domain::compat_version::{P22_12, P25_12, set_release_override};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
    source_schedule,
};

/// The release is set for the whole process, so the tests of this file take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn export(release: Option<sam_domain::compat_version::Release>) -> XerDocument {
    set_release_override(release);
    let input = include_bytes!("fixtures/xer-compat-layout/dd-mixed-calendars-02.input.xer");
    let context = ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = project_import::preview_source(input.to_vec(), TextEncoding::Windows1252, context).unwrap();
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let calc = session.state().calculation.as_ref().unwrap();
    let out = source_schedule::export(session.document(), Some(calc)).unwrap();
    XerDocument::parse(out.bytes, TextEncoding::Windows1252).unwrap()
}

fn milestone_weights(xer: &XerDocument) -> Vec<String> {
    let t = xer.table("TASK").unwrap();
    let (kind, weight) = (t.field("task_type").unwrap(), t.field("est_wt").unwrap());
    t.rows
.iter()
.filter(|r| matches!(r[kind].as_str(), "TT_Mile" | "TT_FinMile"))
.map(|r| r[weight].clone())
.collect()
}

#[test]
fn each_release_calculates_and_writes_by_its_own_rules() {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // No override: the file's own stamp (22.12) names the release.
    let by_stamp = export(None);
    let old = export(Some(P22_12));
    let new = export(Some(P25_12));
    set_release_override(None);

    assert_eq!(milestone_weights(&old), ["1", "1"], "22.12 keeps the input's weight");
    assert_eq!(milestone_weights(&new), ["0", "0"], "25.12 writes 0");
    assert_eq!(milestone_weights(&by_stamp), milestone_weights(&old), "a 22.12 file follows 22.12");

    let has_base = |x: &XerDocument| x.table("PROJECT").unwrap().fields.iter().any(|f| f == "base_proj_id");
    assert!(!has_base(&old) && !has_base(&by_stamp));
    assert!(has_base(&new));
    let sep = |x: &XerDocument| { let t = x.table("PROJECT").unwrap(); t.rows[0][t.field("name_sep_char").unwrap()].clone() };
    assert_eq!((sep(&old).as_str(), sep(&new).as_str()), (",", "."));

    // Nothing else differs: every other column of every table is the same (the two layouts differ only in PROJECT's three).
    for table in &new.tables {
        let o = old.table(&table.name).unwrap_or_else(|e| panic!("{e}"));
        let common: Vec<&String> = table.fields.iter().filter(|f| o.fields.contains(f)).collect();
        for field in common {
            // The release rule (est_wt) and the new database default of a column the input lacked (name_sep_char).
            if (table.name == "TASK" && field == "est_wt") || (table.name == "PROJECT" && field == "name_sep_char") {
                continue;
            }
            let (a, b) = (table.field(field).unwrap(), o.field(field).unwrap());
            let left: Vec<&String> = table.rows.iter().map(|r| &r[a]).collect();
            let right: Vec<&String> = o.rows.iter().map(|r| &r[b]).collect();
            assert_eq!(left, right, "{}.{field}", table.name);
        }
    }
}

/// The new-database seed names the base currency as the release's own new database
/// does: "Dollar" in both.
#[test]
fn the_new_database_seed_follows_the_release() {
    use sam_exchange::project_import::GlobalData;
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for (release, name) in [(P22_12, "Dollar"), (P25_12, "Dollar")] {
        set_release_override(Some(release));
        let text = serde_json::to_string(&GlobalData::compat_new_database()).unwrap();
        assert!(text.contains(&format!("\"curr_type\":\"{name}\"")), "{release:?}: {text}");
    }
    set_release_override(None);
}
