//! SCHEDULE-002 (MULTI-2): the External Relationships report lists each link to another project with
//! what Schedule would do with it, writes nothing, and agrees with the calculation's own refusals.
//! Written to be run at the end of the whole build.
use sam_commands::{Session, external_report::{external_report, external_report_for}, new_document};
use sam_domain::workspace::InterprojectRelationship;

// Session::new refuses links without the original XER packet).
fn session_with_link(relationship_type: &str, lag: i64, ignore: bool) -> sam_domain::workspace::ProjectDocument {
    let mut doc = new_document("LOCAL", "Local", "2027-01-04 08:00").unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.ignore_external_relationships = ignore;
    let mut s = Session::new(doc).unwrap();
    s.execute(
        serde_json::from_value(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":"L1","name":"L1","wbs":"ROOT","duration_hours":8}))
.unwrap(),
)
.unwrap();
    let mut doc = s.document().clone();
    let relationship: InterprojectRelationship = serde_json::from_value(serde_json::json!({
        "source_id": "R1",
        "predecessor": {"project": "OTHER", "activity": "P1", "source_project_id": "9", "source_activity_id": "90"},
        "successor": {"project": "LOCAL", "activity": "L1", "source_project_id": "1", "source_activity_id": "10"},
        "relationship_type": relationship_type, "lag_hours": lag
    }))
.unwrap();
    doc.interproject_relationships.push(relationship);
    doc
}

#[test]
fn a_link_with_no_saved_peer_dates_is_refused_with_the_open_both_projects_reason() {
    let s = session_with_link("FS", 0, false);
    let report = external_report_for(&s, 1, None).unwrap();
    assert_eq!(report.rows.len(), 1);
    let row = &report.rows[0];
    assert_eq!((row.peer_role, row.local_activity.as_str(), row.peer_project.as_str()), ("predecessor", "L1", "OTHER"));
    assert_eq!(row.status, "refused");
    assert!(row.reason.as_deref().unwrap().contains("Open both endpoint projects"));
}

#[test]
fn ignore_external_relationships_reports_every_link_as_ignored_without_reading_the_peer() {
    let report = external_report_for(&session_with_link("FS", 0, true), 1, None).unwrap();
    assert!(report.ignore_external_relationships);
    assert_eq!(report.rows[0].status, "ignored");
    assert!(report.rows[0].dates_from.is_none() && report.rows[0].early.is_none());
}

#[test]
fn a_nonzero_lag_or_another_type_is_refused_before_any_peer_date_is_looked_for() {
    for (kind, lag) in [("FS", 8), ("SS", 0)] {
        let report = external_report_for(&session_with_link(kind, lag, false), 1, None).unwrap();
        assert_eq!(report.rows[0].status, "refused", "{kind} lag {lag}");
        assert_eq!(report.rows[0].reason.as_deref(), Some(sam_engine::compat::CLOSED_PEER_REFUSAL));
    }
}

#[test]
fn a_project_with_no_links_reports_no_rows() {
    let doc = new_document("LOCAL", "Local", "2027-01-04 08:00").unwrap();
    let report = external_report(&Session::new(doc).unwrap(), None).unwrap();
    assert!(report.rows.is_empty());
}
