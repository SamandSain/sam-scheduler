#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_domain::sha256;
use serde_json::{Value, json};
use std::{fs, process::Command};

fn xer(project: &str, ids: &[&str], extra_project: &str) -> String {
    let tasks: String = ids
.iter()
.map(|id| {
            format!("%R\t101\t{id}\t start \tend\tlate start\tlate end\t0.00\t1.50\t16.000\n")
        })
.collect();
    format!(
        "ERMHDR\t22.12\tSYNTHETIC\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t101\t{project}\n{extra_project}%T\tTASK\n%F\tproj_id\ttask_code\tearly_start_date\tearly_end_date\tlate_start_date\tlate_end_date\ttotal_float_hr_cnt\tfree_float_hr_cnt\tremain_drtn_hr_cnt\n{tasks}%E\n"
)
}
#[test]
fn xer_snapshot_checks_association_before_output() {
    let _test_temp = test_temp::TempDir::new();
    let root =
        _test_temp.path().join("xer");
    fs::create_dir_all(&root).unwrap();
    let input: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap();
    let settings: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap();
    let source = xer("SAMREF-001", &["A1000", "A1010"], "");
    let run = |name: &str, raw: &str, inp: &str, cfg: &str, existing: bool| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        let x = dir.join("source.xer");
        let i = dir.join("input.json");
        let s = dir.join("settings.json");
        let o = dir.join("out.json");
        let _ = fs::remove_file(&o);
        fs::write(&x, raw).unwrap();
        fs::write(&i, inp).unwrap();
        fs::write(&s, cfg).unwrap();
        if existing {
            fs::write(&o, b"sentinel").unwrap();
        }
        let status = Command::new(env!("CARGO_BIN_EXE_sam-scheduler"))
.arg("snapshot-xer")
.arg(&x)
.arg("utf8")
.arg(&i)
.arg(&s)
.arg("asserted build")
.arg(&o)
.status()
.unwrap();
        (status.success(), o)
    };
    let inp = input.to_string();
    let cfg = settings.to_string();
    let (ok, output) = run("valid", &source, &inp, &cfg, false);
    assert!(ok);
    let result: Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
    assert_eq!(result["input_sha256"], sha256(inp.as_bytes()));
    assert_eq!(result["settings_sha256"], sha256(cfg.as_bytes()));
    assert_eq!(result["source_sha256"], sha256(source.as_bytes()));
    assert_eq!(
        result["activities"][0]["values"],
        json!({"early_start_date":" start ","early_end_date":"end","late_start_date":"late start","late_end_date":"late end","total_float_hr_cnt":"0.00","free_float_hr_cnt":"1.50","remain_drtn_hr_cnt":"16.000"})
);
    let mut wrong_settings = settings.clone();
    wrong_settings["default_project"] = json!("OTHER");
    let mut duplicate = input.clone();
    let activity = duplicate["activities"][0].clone();
    duplicate["activities"]
.as_array_mut()
.unwrap()
.push(activity);
    let cases = vec![
        ("bad-input", source.clone(), "{".into(), cfg.clone()),
        ("bad-settings", source.clone(), inp.clone(), "{}".into()),
        (
            "settings-project",
            source.clone(),
            inp.clone(),
            wrong_settings.to_string(),
),
        (
            "duplicate",
            source.clone(),
            duplicate.to_string(),
            cfg.clone(),
),
        (
            "wrong-project",
            xer("OTHER", &["A1000", "A1010"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "missing",
            xer("SAMREF-001", &["A1000"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "extra",
            xer("SAMREF-001", &["A1000", "A1010", "A1020"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "second-project",
            xer("SAMREF-001", &["A1000", "A1010"], "%R\t102\tOTHER\n"),
            inp.clone(),
            cfg.clone(),
),
        (
            "empty-second-project",
            xer("SAMREF-001", &["A1000", "A1010"], "%R\t\t\n"),
            inp.clone(),
            cfg.clone(),
),
        (
            "no-project",
            source.replace("%R\t101\tSAMREF-001\n", ""),
            inp.clone(),
            cfg.clone(),
),
    ];
    for (name, raw, input, settings) in cases {
        for existing in [false, true] {
            let (ok, out) = run(name, &raw, &input, &settings, existing);
            assert!(!ok, "{name}");
            if existing {
                assert_eq!(fs::read(out).unwrap(), b"sentinel");
            } else {
                assert!(!out.exists());
            }
        }
    }
    let mut unsupported = settings.clone();
    unsupported["progress_mode"] = json!("not-an-engine-profile");
    assert!(
        run(
            "unsupported-profile",
            &source,
            &inp,
            &unsupported.to_string(),
            false
)
.0
);
}
