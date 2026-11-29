//! XER import of the standard older file versions. Each fixture folder holds the 25.12 release's own export
//! (v2512.xer) and its exports at the older versions of the same project (captured,
//! for what the older format cannot carry: ROLERATE keeps one price per role (the price in effect on the export date), so
//! the older dates' prices are the file's one price (the standard "current date Role rate being set for all effective dates").
use sam_exchange::{TextEncoding, XerDocument, project_import::{ImportContext, preview_source}};
use std::{collections::BTreeSet, path::PathBuf};

const CODES: [&str; 10] = ["v152", "v151", "v82", "v81", "v80", "v70", "v62", "v61", "v60", "v50"];

fn fixture(case: &str, code: &str) -> Option<Vec<u8>> {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "xer-versions", case, code].iter().collect();
    std::fs::read(p.with_extension("xer")).ok()
}

fn context() -> ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn read(bytes: &[u8]) -> XerDocument {
    XerDocument::parse_as_compat_loads(bytes.to_vec(), TextEncoding::Windows1252).unwrap().0
}

/// The dated role limits of a document: (role, start, max per hour) of every ROLERATE row.
fn limits(doc: &XerDocument) -> BTreeSet<(String, String, String)> {
    let Ok(t) = doc.table("ROLERATE") else { return BTreeSet::new() };
    let (r, s, m) = (t.field("role_id").unwrap(), t.field("start_date").unwrap(), t.field("max_qty_per_hr").unwrap());
    t.rows.iter().map(|x| (x[r].clone(), x[s].clone(), x[m].clone())).collect()
}

/// The first place two JSON values differ, for the failure message.
fn first_diff(a: &serde_json::Value, b: &serde_json::Value, path: &str) -> Option<String> {
    use serde_json::Value::*;
    match (a, b) {
        (Object(x), Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                // The case id is the hash of the file's own bytes, which differ by version.
                if path.is_empty() && k == "case_id" {
                    continue;
                }
                if let Some(d) = first_diff(x.get(k).unwrap_or(&Null), y.get(k).unwrap_or(&Null), &format!("{path}/{k}")) {
                    return Some(d);
                }
            }
            None
        }
        (Array(x), Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (p, q))| first_diff(p, q, &format!("{path}[{i}]"))),
        _ => (a != b).then(|| format!("{path}: {a} vs {b}")),
    }
}

fn same_input(older: &sam_exchange::project_import::Preview, base: &sam_exchange::project_import::Preview, what: &str) {
    let (a, b) = (serde_json::to_value(&older.document.input).unwrap(), serde_json::to_value(&base.document.input).unwrap());
    if let Some(d) = first_diff(&a, &b, "") {
        panic!("{what}: {d}");
    }
}

fn code_version(code: &str) -> &'static str {
    match code {
        "v152" => "15.2", "v151" => "15.1", "v82" => "8.2", "v81" => "8.1", "v80" => "8.0", "v70" => "7.0",
        "v62" => "6.2", "v61" => "6.1", "v60" => "6.0", "v50" => "5.0", other => panic!("{other}"),
    }
}

fn check_case(case: &str) -> usize {
    let base_bytes = fixture(case, "v2512").expect("25.12 export");
    let base = read(&base_bytes);
    let base_preview = preview_source(base_bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    let mut checked = 0;
    for code in CODES {
        let Some(bytes) = fixture(case, code) else { continue };
        let doc = read(&bytes);
        assert_ne!(doc.header[1], base.header[1], "{case} {code}: an older stamp");
        // Every table of the 25.12 reading is there, with the same columns; ROLELIMIT is read into ROLERATE.
        assert!(doc.table("ROLELIMIT").is_err(), "{case} {code}: ROLELIMIT is folded into ROLERATE");
        for t in &base.tables {
            let got = doc.table(&t.name).unwrap_or_else(|e| panic!("{case} {code}: {e}"));
            assert_eq!(got.fields, t.fields, "{case} {code} {}", t.name);
            if t.name != "ROLERATE" {
                assert_eq!(got.rows, t.rows, "{case} {code} {}", t.name);
            }
        }
        // Dated limits survive as dated rates.
        assert_eq!(limits(&doc), limits(&base), "{case} {code}: dated role limits");
        // The semantic import (activities, relationships, calendars, settings) is the 25.12 import's.
        let preview = preview_source(bytes, TextEncoding::Windows1252, context()).unwrap();
        same_input(&preview, &base_preview, &format!("{case} {code}: the project input"));
        assert_eq!(preview.report.source_version, code_version(code));
        checked += 1;
    }
    checked
}

#[test]
fn roles_with_dated_rates_are_read_back_as_dated_rates() {
    assert_eq!(check_case("xv-roles"), 10);
    assert_eq!(check_case("xv-roles2"), 10);
    // xv-roles2: three dated rates; the 15.2 file's single ROLERATE row is the 2024 one.
    let doc = read(&fixture("xv-roles2", "v152").unwrap());
    let t = doc.table("ROLERATE").unwrap();
    assert_eq!(t.rows.len(), 3);
    let (s, c) = (t.field("start_date").unwrap(), t.field("cost_per_qty").unwrap());
    let mut rows: Vec<_> = t.rows.iter().map(|r| (r[s].clone(), r[c].clone())).collect();
    rows.sort();
    assert!(rows.iter().all(|(_, cost)| cost == "41.0000"), "{rows:?}");
}

#[test]
fn the_other_captured_cases_read_the_same_as_25_12() {
    assert_eq!(check_case("xv-resources"), 10);
    for case in ["xv-accounts", "xv-udf", "xv-baseline"] {
        assert_eq!(check_case(case), 2, "{case}");
    }
}

#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn every_captured_file_on_disk_is_read_when_the_evidence_folder_is_there() {
    let root = PathBuf::from(r"compat-reference\compat-reference/");
    let Ok(cases) = std::fs::read_dir(&root) else { return };
    let mut files = 0;
    for case in cases.flatten() {
        let Ok(base_bytes) = std::fs::read(case.path().join("compat-export-v2512.xer")) else { continue };
        let base_preview = preview_source(base_bytes, TextEncoding::Windows1252, context());
        for code in CODES {
            let Ok(bytes) = std::fs::read(case.path().join(format!("compat-export-{code}.xer"))) else { continue };
            let preview = preview_source(bytes, TextEncoding::Windows1252, context());
            match (&base_preview, &preview) {
                (Ok(b), Ok(p)) => same_input(p, b, &format!("{:?} {code}", case.file_name())),
                (Err(b), Err(p)) => assert_eq!(b, p, "{:?} {code}: the same refusal", case.file_name()),
                (b, p) => panic!("{:?} {code}: 25.12 {:?} but older {:?}", case.file_name(), b.as_ref().err(), p.as_ref().err()),
            }
            files += 1;
        }
    }
    assert!(files > 0);
    eprintln!("read {files} captured older-version files");
}
