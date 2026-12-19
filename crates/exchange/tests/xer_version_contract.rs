//! XER export in the standard older versions, against the 25.12.0.54843 release's own exports of the same projects
//!. Each fixture folder holds the standard "25.12 or later" export
//! (v2512.xer) and its exports at older versions; converting the first to a version must give the captured file. numbers
//! ROLELIMIT rows from a database sequence that goes on counting across exports (100, 101,... in a fresh database), so the
//! comparison masks that one number, except for 15.2, the first older export of each fixture project (fresh numbers).
use sam_exchange::xer_version::{self, DEFAULT, VERSIONS};
use std::path::PathBuf;

fn fixture(case: &str, version: &str) -> Option<Vec<u8>> {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "xer-versions", case, version].iter().collect();
    std::fs::read(p.with_extension("xer")).ok()
}

fn mask(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut in_limit = false;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        if body.starts_with("%T\t") {
            in_limit = body == "%T\tROLELIMIT";
        }
        if in_limit && body.starts_with("%R\t") {
            let rest = body.splitn(3, '\t').nth(2).unwrap_or("");
            out.push_str(&format!("%R\t#\t{rest}{}", &line[body.len()..]));
        } else {
            out.push_str(line);
        }
    }
    out
}

fn code(version: &str) -> &'static str {
    match version {
        "22.12 and later" => "v2512",
        "15.2" => "v152",
        "15.1" => "v151",
        "8.2" => "v82",
        "8.1" => "v81",
        "8.0" => "v80",
        "7.0" => "v70",
        "6.2" => "v62",
        "6.1" => "v61",
        "6.0" => "v60",
        "5.0" => "v50",
        other => panic!("{other}"),
    }
}

fn check_case(case: &str) -> usize {
    let base = fixture(case, "v2512").expect("25.12 export");
    let mut checked = 0;
    for version in VERSIONS {
        let Some(want) = fixture(case, code(version)) else { continue };
        let got = xer_version::convert_bytes(&base, version, "2026-11-22").unwrap();
        if version == DEFAULT || version == "15.2" {
            assert_eq!(got, want, "{case} {version}: exact");
        }
        assert_eq!(mask(&got), mask(&want), "{case} {version}");
        checked += 1;
    }
    checked
}

#[test]
fn roles_with_dated_rates_move_to_rolelimit_like_compat() {
    assert_eq!(check_case("xv-roles"), 11);
    assert_eq!(check_case("xv-roles2"), 11);
}

#[test]
fn a_role_with_one_rate_and_the_other_captured_cases_match_compat() {
    assert_eq!(check_case("xv-resources"), 11);
    for case in ["xv-accounts", "xv-udf", "xv-baseline"] {
        assert_eq!(check_case(case), 3, "{case}");
    }
}

#[test]
fn only_reference_versions_are_accepted() {
    let base = fixture("xv-roles", "v2512").unwrap();
    assert!(xer_version::convert_bytes(&base, "9.0", "2026-11-22").is_err());
    assert!(xer_version::is_known("5.0") && !xer_version::is_known("22.12 or later"));
    // The name before 0.4.2 still means the default entry (saved settings, old command lines), and converts the same.
    assert!(xer_version::is_known("25.12 or later"));
    assert_eq!(xer_version::canonical("25.12 or later"), DEFAULT);
    assert_eq!(
        xer_version::convert_bytes(&base, "25.12 or later", "2026-11-22").unwrap(),
        xer_version::convert_bytes(&base, DEFAULT, "2026-11-22").unwrap()
);
    assert_eq!(VERSIONS[0], DEFAULT);
}
