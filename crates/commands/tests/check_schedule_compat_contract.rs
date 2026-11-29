//! Check Schedule against the retained 22.12 release reports on the RLF1 fixture (three activities,
//! one Finish to Start relationship): every summary row's findings and population at the default
//! 352 hour thresholds, at 120 and at 119, and the activities each report names.
use sam_commands::{Session, check_schedule_report};
use sam_domain::check_schedule::Settings;
use sam_exchange::{TextEncoding, project_import};
use serde_json::Value;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/check-schedule/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn session() -> Session {
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = project_import::preview(fixture("RLF1.xer"), TextEncoding::Windows1252, context).unwrap();
    Session::new(preview.document).unwrap()
}
fn compat() -> Value {
    serde_json::from_slice(&fixture("compat-comparison.json")).unwrap()
}
/// summary row names in report order; SAM's single "Invalid Progress Dates" row is both of the standard.
const COMPAT_NAMES: [&str; 14] = [
    "Logic", "Negative Lags", "Positive Lags", "Long Lags", "Relationship Type", "Hard Constraints",
    "Soft Constraints", "Large Float", "Negative Float", "Large Durations",
    "Invalid Progress Before Data Date", "Invalid Progress After Data Date", "Resources/Cost", "Late Activities",
];

fn settings(threshold: &str) -> Settings {
    let mut s = Settings::default();
    s.enabled[13] = false;
    s.large_duration = threshold.into();
    s
}

#[test]
fn every_summary_row_matches_the_compat_report_at_each_duration_threshold() {
    let compat = compat();
    let session = session();
    for (key, threshold) in [("default", "352 h"), ("120", "120 h"), ("119", "119 h")] {
        let rows = check_schedule_report(session.state(), &settings(threshold)).unwrap();
        assert_eq!(rows.len(), 13, "{key}");
        let summary = &compat["reports"][key]["summary"];
        for (i, row) in rows.iter().enumerate() {
            let (name, compat_index) = if i < 10 { (COMPAT_NAMES[i], i) } else { (COMPAT_NAMES[i + 1], i + 1) };
            let expected = &summary[name];
            let found = expected["findings"].as_u64().unwrap() as usize;
            let population = expected["population"].as_u64().unwrap() as usize;
            if i == 10 {
                let after = &summary[COMPAT_NAMES[11]];
                assert_eq!(found + after["findings"].as_u64().unwrap() as usize, row.count, "{key} {name}");
            } else {
                assert_eq!(row.count, found, "{key} {name} findings");
                assert_eq!(row.total, population, "{key} {name} population");
            }
            let _ = compat_index;
            if i != 10 {
                let percent = format!("{:.2} %", row.percentage.unwrap());
                assert_eq!(percent, expected["actual"].as_str().unwrap(), "{key} {name} percent");
            }
        }
    }
}

#[test]
fn the_activities_each_report_names_match_the_compat_detail_tables() {
    let compat = compat();
    let session = session();
    for (key, threshold) in [("default", "352 h"), ("120", "120 h"), ("119", "119 h")] {
        let rows = check_schedule_report(session.state(), &settings(threshold)).unwrap();
        let details = compat["reports"][key]["details"].as_object().unwrap();
        for (name, index) in [("Logic", 0), ("Large Durations", 9), ("Resources/Cost", 11)] {
            let sam: Vec<_> = rows[index].failing_activities.iter().cloned().collect();
            let mut want: Vec<String> = details.get(name).map(|t| t.as_array().unwrap().iter().map(|r| r[1].as_str().unwrap().to_owned()).collect()).unwrap_or_default();
            want.sort();
            assert_eq!(sam, want, "{key} {name}");
        }
    }
}

#[test]
fn default_targets_and_directions_match_the_compat_default_report() {
    let compat = compat();
    let defaults = Settings::default();
    assert_eq!((defaults.long_lag.as_str(), defaults.large_float.as_str(), defaults.large_duration.as_str()), ("352 h", "352 h", "352 h"));
    let summary = &compat["reports"]["default"]["summary"];
    for i in 0..13 {
        let compat_name = if i < 10 { COMPAT_NAMES[i] } else { COMPAT_NAMES[i + 1] };
        let target = summary[compat_name]["target"].as_str().unwrap();
        let (direction, value) = target.split_once(' ').unwrap();
        let ours = format!("{} {:.2} %", if i == 4 { ">" } else { "<" }, defaults.targets[i].parse::<f64>().unwrap());
        assert_eq!(ours, format!("{direction} {value} %").replace(" % %", " %"), "{compat_name}");
    }
    assert_eq!(defaults.targets[13], "0.95");
}
