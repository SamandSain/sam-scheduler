#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_domain::sha256;
use serde_json::{Value, json};
use std::{fs, process::Command};

fn xml(project: &str, ids: &[&str], extra: &str) -> String {
    let activities: String = ids.iter().enumerate().map(|(i, id)| format!("<Activity><Id>{id}</Id><ObjectId>{}</ObjectId><ProjectObjectId>1</ProjectObjectId><RemainingEarlyStartDate> start </RemainingEarlyStartDate><RemainingEarlyFinishDate>finish</RemainingEarlyFinishDate><RemainingLateStartDate>late start</RemainingLateStartDate><RemainingLateFinishDate>late finish</RemainingLateFinishDate><RemainingDuration>16.00</RemainingDuration></Activity>", i + 10)).collect();
    format!(
        "<APIBusinessObjects xmlns=\"{ns}\"><Project><Id>{project}</Id><ObjectId>1</ObjectId>{activities}</Project>{extra}</APIBusinessObjects>", ns = sam_exchange::xml_namespace::namespace("22.12")
)
}
#[test]
fn validates_association_before_writing() {
    let _test_temp = test_temp::TempDir::new();
    let root =
        _test_temp.path().join("xml");
    fs::create_dir_all(&root).unwrap();
    let input: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap();
    let settings: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap();
    let valid_xml = xml("SAMREF-001", &["A1000", "A1010"], "");
    let run = |name: &str, source: &str, inp: &str, cfg: &str, existing: bool| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        let x = dir.join("source.xml");
        let i = dir.join("input.json");
        let s = dir.join("settings.json");
        let o = dir.join("out.json");
        let _ = fs::remove_file(&o);
        fs::write(&x, source).unwrap();
        fs::write(&i, inp).unwrap();
        fs::write(&s, cfg).unwrap();
        if existing {
            fs::write(&o, b"sentinel").unwrap();
        }
        let status = Command::new(env!("CARGO_BIN_EXE_sam-scheduler"))
.arg("snapshot-xml")
.arg(&x)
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
    let (ok, output) = run("valid", &valid_xml, &inp, &cfg, false);
    assert!(ok);
    let result: Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
    assert_eq!(result["input_sha256"], sha256(inp.as_bytes()));
    assert_eq!(result["settings_sha256"], sha256(cfg.as_bytes()));
    assert_eq!(result["source_sha256"], sha256(valid_xml.as_bytes()));
    assert_eq!(
        result["activities"][0]["values"]["RemainingDuration"],
        "16.00"
);
    assert_eq!(
        result["activities"][0]["values"]["RemainingEarlyStartDate"],
        " start "
);
    let mut bad_settings = settings.clone();
    bad_settings["default_project"] = json!("OTHER");
    let mut duplicate = input.clone();
    let activity = duplicate["activities"][0].clone();
    duplicate["activities"]
.as_array_mut()
.unwrap()
.push(activity);
    let cases = vec![
        ("bad-input", valid_xml.clone(), "{".into(), cfg.clone()),
        ("bad-settings", valid_xml.clone(), inp.clone(), "{}".into()),
        (
            "settings-project",
            valid_xml.clone(),
            inp.clone(),
            bad_settings.to_string(),
),
        (
            "duplicate",
            valid_xml.clone(),
            duplicate.to_string(),
            cfg.clone(),
),
        (
            "wrong-project",
            xml("OTHER", &["A1000", "A1010"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "missing",
            xml("SAMREF-001", &["A1000"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "extra",
            xml("SAMREF-001", &["A1000", "A1010", "A1020"], ""),
            inp.clone(),
            cfg.clone(),
),
        (
            "second-project",
            xml(
                "SAMREF-001",
                &["A1000", "A1010"],
                "<Project><Id>OTHER</Id><ObjectId>2</ObjectId></Project>",
),
            inp.clone(),
            cfg.clone(),
),
    ];
    for (name, source, input, settings) in cases {
        for existing in [false, true] {
            let (ok, out) = run(name, &source, &input, &settings, existing);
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
            &valid_xml,
            &inp,
            &unsupported.to_string(),
            false
)
.0
);
}
