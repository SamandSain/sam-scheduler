use sam_compare::{Verdict, compare};
use sam_domain::*;
use std::collections::BTreeMap;
fn case() -> ComparisonCase {
    ComparisonCase {
        schema_version: 1,
        id: "unit-contract".into(),
        kind: CaseKind::Synthetic,
        input: "input.json".into(),
        settings: "settings.json".into(),
        reference: "ref.json".into(),
        candidate: "sam.json".into(),
        required_fields: vec!["start".into(), "float".into()],
        compat_build: "22.12.0.45756".into(),
        evidence: vec![],
    }
}
fn run() -> RunOutput {
    RunOutput {
        schema_version: 1,
        producer: Producer::Synthetic,
        version: "self-check".into(),
        calculation: Calculation::Synthetic,
        input_sha256: sha256(b"input"),
        settings_sha256: sha256(b"settings"),
        source_sha256: None,
        activities: vec![ActivityResult {
            key: ActivityKey {
                project: "P".into(),
                activity: "A".into(),
            },
            values: BTreeMap::from([
                ("start".into(), "2026-11-09 08:00".into()),
                ("float".into(), "0.000000".into()),
            ]),
        }],
    }
}
#[test]
fn exact_match_is_never_automatically_compat_verified() {
    let r = compare(&case(), &run(), &run());
    assert_eq!(r.verdict, Verdict::Match);
    assert_eq!(r.compared_values, 2);
    assert!(!r.compat_parity_verified);
}
#[test]
fn a_wholly_empty_required_field_is_blocked_and_empty_pairs_are_not_matches() {
    let mut reference = run();
    reference.activities[0]
.values
.insert("float".into(), String::new());
    let r = compare(&case(), &reference, &reference);
    assert_eq!(r.verdict, Verdict::Blocked);
    assert_eq!(r.compared_values, 1);
    assert_eq!(r.empty_pairs, 1);
    assert!(
        r.blockers
.iter()
.any(|b| b.contains("Required field") && b.contains("float"))
);

    let mut second = run().activities.remove(0);
    second.key.activity = "B".into();
    reference.activities.push(second);
    let r = compare(&case(), &reference, &reference);
    assert_eq!(r.verdict, Verdict::Match);
    assert_eq!(r.compared_values, 3);
    assert_eq!(r.empty_pairs, 1);

    let mut candidate = reference.clone();
    candidate.activities[0]
.values
.insert("float".into(), "0".into());
    let r = compare(&case(), &reference, &candidate);
    assert_eq!(r.verdict, Verdict::Mismatch);
    assert_eq!(r.compared_values, 4);
    assert_eq!(r.empty_pairs, 0);
    assert_eq!(r.difference_count, 1);
}
#[test]
fn precision_and_date_changes_are_not_hidden() {
    for value in ["0", "0.000001"] {
        let mut candidate = run();
        candidate.activities[0]
.values
.insert("float".into(), value.into());
        let r = compare(&case(), &run(), &candidate);
        assert_eq!(r.verdict, Verdict::Mismatch);
        assert_eq!(r.difference_count, 1);
    }
}
#[test]
fn missing_extra_and_duplicate_activities_do_not_pass() {
    let reference = run();
    let mut candidate = run();
    candidate.activities.clear();
    assert_eq!(
        compare(&case(), &reference, &candidate).verdict,
        Verdict::Blocked
);
    candidate = run();
    candidate.activities[0].key.activity = "B".into();
    assert_eq!(compare(&case(), &reference, &candidate).difference_count, 2);
    candidate = run();
    candidate.activities.push(candidate.activities[0].clone());
    assert_eq!(
        compare(&case(), &reference, &candidate).verdict,
        Verdict::Blocked
);
}
#[test]
fn empty_missing_and_undeclared_fields_are_blocked() {
    let mut c = case();
    c.required_fields.clear();
    assert_eq!(compare(&c, &run(), &run()).verdict, Verdict::Blocked);
    for op in 0..3 {
        let mut candidate = run();
        match op {
            0 => {
                candidate.activities[0].values.remove("start");
            }
            1 => {
                candidate.activities[0]
.values
.insert("extra".into(), "ignored?".into());
            }
            _ => {
                for v in candidate.activities[0].values.values_mut() {
                    v.clear();
                }
            }
        };
        assert_eq!(
            compare(&case(), &run(), &candidate).verdict,
            Verdict::Blocked
);
    }
}
#[test]
fn imported_dates_and_different_settings_are_blocked() {
    let mut c = case();
    c.kind = CaseKind::CompatReference;
    let mut r = run();
    r.producer = Producer::CompatExport;
    r.calculation = Calculation::ExternalExport;
    r.version = c.compat_build.clone();
    let mut candidate = run();
    candidate.producer = Producer::SamEngine;
    candidate.calculation = Calculation::ImportedDates;
    assert_eq!(compare(&c, &r, &candidate).verdict, Verdict::Blocked);
    candidate = run();
    candidate.settings_sha256 = sha256(b"changed");
    assert_eq!(
        compare(&case(), &run(), &candidate).verdict,
        Verdict::Blocked
);
}
#[test]
fn import_read_accepts_only_labelled_imported_reads() {
    let mut c = case();
    c.kind = CaseKind::CompatImportRead;
    let mut r = run();
    r.producer = Producer::CompatExport;
    r.calculation = Calculation::ExternalExport;
    r.version = c.compat_build.clone();
    let mut candidate = run();
    candidate.producer = Producer::SamEngine;
    candidate.calculation = Calculation::ImportedDates;
    let report = compare(&c, &r, &candidate);
    assert_eq!(report.verdict, Verdict::Match);
    assert!(!report.compat_parity_verified);
    // An independent calculation is not an import read, and a read is not a calculation.
    candidate.calculation = Calculation::Independent;
    assert_eq!(compare(&c, &r, &candidate).verdict, Verdict::Blocked);
    r.version = "25.12".into();
    candidate.calculation = Calculation::ImportedDates;
    assert_eq!(compare(&c, &r, &candidate).verdict, Verdict::Blocked);
}
#[test]
fn reordering_is_harmless_and_identity_is_project_scoped() {
    let mut r = run();
    let mut second = r.activities[0].clone();
    second.key.project = "P2".into();
    r.activities.push(second);
    let mut candidate = r.clone();
    candidate.activities.reverse();
    assert_eq!(compare(&case(), &r, &candidate).verdict, Verdict::Match);
}

#[test]
fn duplicate_json_fields_cannot_be_silently_replaced() {
    let data =
        r#"{"key":{"project":"P","activity":"A"},"values":{"start":"wrong","start":"right"}}"#;
    assert!(
        serde_json::from_str::<ActivityResult>(data)
.unwrap_err()
.to_string()
.contains("Duplicate result field")
);
}
