//! Batch Reports with recipients: a batch stores saved reports and recipient addresses, is saved only after
//! its review, refuses bad or doubled entries and an unknown report, and a report in a batch cannot be deleted. Nothing is
use sam_commands::{Session, new_document};
use sam_domain::layouts::ActivityLayout;
use sam_domain::report_batches::{Recipient, ReportBatch};
use sam_domain::reports::ReportDefinition;

fn session() -> Session {
    let mut s = Session::new(new_document("BAT", "Batches", "2025-01-06 08:00").unwrap()).unwrap();
    s.save_report_definition("Weekly", ReportDefinition::new("Weekly", ActivityLayout::default()), false).unwrap();
    s
}
fn batch(address: &str) -> ReportBatch {
    ReportBatch { description: "Friday pack".into(), reports: vec!["Weekly".into()], recipients: vec![Recipient { address: address.into(), name: "Pat".into() }] }
}

#[test]
fn a_batch_is_saved_only_with_the_hash_of_its_review_and_the_project_stays_unchanged_on_refusal() {
    let mut s = session();
    let (lines, hash) = s.preview_batch_save("Friday", &batch("pat@example.com"), false).unwrap();
    assert!(lines[0].contains("Nothing is sent"));
    let before = s.revision();
    assert!(s.commit_batch_save("Friday", batch("other@example.com"), false, &hash).is_err());
    assert!(s.report_batches().is_empty() && s.revision() == before);
    s.commit_batch_save("Friday", batch("pat@example.com"), false, &hash).unwrap();
    assert_eq!(s.report_batches()["Friday"].recipients[0].address, "pat@example.com");
    // Saving again as a new batch is refused; so is replacing an unknown one.
    assert!(s.save_report_batch("Friday", batch("pat@example.com"), false).unwrap_err().contains("already exists"));
    assert!(s.save_report_batch("Nope", batch("pat@example.com"), true).unwrap_err().contains("unknown batch"));
}

#[test]
fn bad_addresses_doubled_entries_and_unknown_reports_are_refused_and_write_nothing() {
    let mut s = session();
    assert!(s.save_report_batch("A", batch("not-an-address"), false).is_err());
    let mut doubled = batch("pat@example.com");
    doubled.recipients.push(Recipient { address: "PAT@example.com".into(), name: String::new() });
    assert!(s.save_report_batch("A", doubled, false).unwrap_err().contains("twice"));
    let mut unknown = batch("pat@example.com");
    unknown.reports = vec!["Missing".into()];
    assert!(s.save_report_batch("A", unknown, false).unwrap_err().contains("not a saved report"));
    assert!(s.report_batches().is_empty());
}

#[test]
fn a_report_kept_in_a_batch_cannot_be_deleted_until_it_is_taken_out() {
    let mut s = session();
    s.save_report_batch("Friday", batch("pat@example.com"), false).unwrap();
    assert!(s.delete_report_definition("Weekly").unwrap_err().contains("part of batch"));
    assert!(s.report_definitions().contains_key("Weekly"));
    s.delete_report_batch("Friday").unwrap();
    s.delete_report_definition("Weekly").unwrap();
}
