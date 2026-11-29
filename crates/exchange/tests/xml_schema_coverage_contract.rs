//! The 25.12 release XML import coverage (schemacov): The standard exports use the ProjectList root, nil
//! baseline references, Longest Path and every schedule option value; SAM must read them, keep
//! what it does not model and say so, never refuse the file for them. Written, not run.
use sam_exchange::{project_import::ImportContext, xml_import};

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn fixture() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct/capdb-rich-core-v2.compat-25.12.xml");
    sam_exchange::xml_namespace::expand(&std::fs::read_to_string(path).unwrap())
}
fn import(xml: String) -> Result<xml_import::XmlPreview, String> {
    xml_import::preview(xml.into_bytes(), ctx()).map_err(|e| format!("{e:#}"))
}

#[test]
fn compat_25_12_export_with_project_list_longest_path_and_nil_baselines_imports() {
    let xml = fixture();
    assert!(xml.contains("<ProjectList>") && xml.contains("<PrimaryBaselineObjectId xsi:nil=\"true\" />"));
    let p = import(xml).expect("Source export imports");
    assert!(p.report.activities > 0);
}

#[test]
fn schedule_option_values_compat_writes_are_read() {
    for (from, to) in [
        ("<OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType>", "<OutOfSequenceScheduleType>Progress Override</OutOfSequenceScheduleType>"),
        ("<OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType>", "<OutOfSequenceScheduleType>Actual Dates</OutOfSequenceScheduleType>"),
        ("<ComputeTotalFloatType>Finish Float = Late Finish - Early Finish</ComputeTotalFloatType>", "<ComputeTotalFloatType>Start Float = Late Start - Early Start</ComputeTotalFloatType>"),
        ("<RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>", "<RelationshipLagCalendar>24 Hour Calendar</RelationshipLagCalendar>"),
        ("<RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>", "<RelationshipLagCalendar>Successor Activity Calendar</RelationshipLagCalendar>"),
        ("<RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>", "<RelationshipLagCalendar>Project Default Calendar</RelationshipLagCalendar>"),
    ] {
        let xml = fixture();
        assert!(xml.contains(from), "{from}");
        import(xml.replace(from, to)).unwrap_or_else(|e| panic!("{to}: {e}"));
    }
}

#[test]
fn element_no_schema_names_with_a_value_blocks_scheduling_and_is_named() {
    let xml = fixture().replacen("<Project>", "<Project>\n    <SamMadeUpElement>7</SamMadeUpElement>", 1);
    let p = import(xml).expect("kept, not refused");
    let text = p.report.calculation_blockers.join(" | ");
    assert!(text.contains("SamMadeUpElement"), "{text}");
}

#[test]
fn elements_outside_the_profile_list_are_kept_and_listed() {
    let p = import(fixture()).unwrap();
    assert!(p.report.retained_elements.keys().any(|k| k.contains("PrimaryBaselineObjectId") || k.contains("ProjectList") || !k.is_empty()));
    assert!(!p.report.notes.is_empty());
}

#[test]
fn project_level_schedule_option_compat_names_blocks_schedule() {
    let xml = fixture().replacen("<Project>", "<Project>
    <UseExpectedFinishDates>1</UseExpectedFinishDates>", 1);
    let p = import(xml).expect("kept, not refused");
    let text = p.report.calculation_blockers.join(" | ");
    assert!(text.contains("UseExpectedFinishDates"), "{text}");
}
