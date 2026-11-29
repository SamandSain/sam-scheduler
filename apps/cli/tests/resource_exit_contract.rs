#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use std::{
    fs,
    process::{Command, Output},
};
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sam-scheduler"))
.args(args)
.output()
.unwrap()
}
#[test]
fn resource_exit_contract() {
    let _test_temp = test_temp::TempDir::new();
    let dir = _test_temp.path()

.join(format!("test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("input.xer");
    let path = file.to_str().unwrap();
    let inspect = || run(&["inspect-resources", path, "utf8"]);
    let success = b"ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\n%E\n";
    fs::write(&file, success).unwrap();
    let out = inspect();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["source_sha256"], sam_domain::sha256(success));
    let warnings = b"ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\tfuture_field\n%R\t1\tunknown\n%E\n";
    fs::write(&file, warnings).unwrap();
    let out = inspect();
    assert_eq!(out.status.code(), Some(0));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!report["diagnostics"].as_array().unwrap().is_empty());
    assert!(
        report["diagnostics"]
.as_array()
.unwrap()
.iter()
.all(|d| d["severity"] != "error")
);
    let invalid = b"ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\tot_factor\tfuture_field\n%R\t1\t1e3\tunknown\n%R\t2\t+0001.2300\tmore\n%E\n";
    fs::write(&file, invalid).unwrap();
    let out = inspect();
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["source_sha256"], sam_domain::sha256(invalid));
    assert_eq!(report["resources"].as_array().unwrap().len(), 2);
    assert_eq!(report["resources"][0]["ot_factor"]["value"], "1e3");
    assert_eq!(report["resources"][1]["ot_factor"]["value"], "+0001.2300");
    assert_eq!(
        report["resources"][0]["unknown_columns"]["future_field"],
        "unknown"
);
    assert_eq!(fs::read(&file).unwrap(), invalid);
    for bytes in [
        &b"ERMHDR\t22.12\n\xff\n%E\n"[..],
        &b"ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\n%R\t1\textra\n%E\n"[..],
    ] {
        fs::write(&file, bytes).unwrap();
        let out = inspect();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
    fs::remove_file(&file).unwrap();
    let out = inspect();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    let out = run(&["inspect-resources"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    let out = run(&["--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(
        String::from_utf8(out.stdout)
.unwrap()
.contains("4 resource report contains errors")
);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    fs::remove_dir(&dir).unwrap();
}
