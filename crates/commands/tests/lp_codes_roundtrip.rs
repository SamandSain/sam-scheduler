#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session};
use serde_json::{json, Value};

fn cmd(v: Value) -> Command { serde_json::from_value(v).unwrap() }

fn shape(s: &Session) -> String {
    let d = s.document();
    let (defs, vals) = sam_commands::activity_custom_fields(d).unwrap();
    format!(
        "CODES {}\nASSIGN {}\nUDFDEFS {}\nUDFVALS {}",
        serde_json::to_string(&d.activity_code_directory).unwrap(),
        serde_json::to_string(&d.activity_code_assignments).unwrap(),
        serde_json::to_string(&defs).unwrap(),
        serde_json::to_string(&vals).unwrap(),
)
}

#[test]
fn zone_and_budget_survive_xer_and_xml() {
    let bench = Bench::native("LP-ZB");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Activity A".into(), wbs: "ROOT".into(), duration_hours: 8 },
        Command::UpsertActivity { previous_id: None, id: "B".into(), name: "Activity B".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":12,"replace":false})),
        cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"N","name":"North","description":""},"replace":false})),
        cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"S","name":"South","description":""},"replace":false})),
        cmd(json!({"command":"assign_activity_code","activity_id":"A","code_id":"ZONE","value_id":"N","replace":false})),
        cmd(json!({"command":"assign_activity_code","activity_id":"B","code_id":"ZONE","value_id":"S","replace":false})),
        Command::SaveActivityTextField { id: "BUDGET".into(), name: "Budget".into(), replace: false },
        Command::SetActivityFieldText { activity_id: "A".into(), field_id: "BUDGET".into(), text: "100".into(), replace: false },
        Command::SetActivityFieldText { activity_id: "B".into(), field_id: "BUDGET".into(), text: "200".into(), replace: false },
    ]);
    let tables = |b: &Bench| {
        let x = b.xer_auto();
        let mut out = String::new();
        for t in ["ACTVTYPE", "ACTVCODE", "TASKACTV", "UDFTYPE", "UDFVALUE"] {
            out.push_str(&format!("{t} {:?}
", x.rows(t)));
        }
        out
    };
    let before = tables(&bench);
    let xer = bench.xer_back().1;
    let xml = bench.xml_back().1;
    let (a, b) = (tables(&xer), tables(&xml));
    println!("BEFORE
{before}
XER
{a}
XML
{b}
SHAPES
{}
{}", shape(&xer.open()), shape(&xml.open()));
    for (label, got) in [("XER", &a), ("XML", &b)] {
        for needle in ["Zone", "North", "South", "Budget", "100", "200"] {
            assert!(got.contains(needle), "{label} round trip lost {needle}:
{got}");
        }
    }
}

fn subject_udfs(changes: Vec<Value>, revision: i64) -> Command {
    Command::EditSubjectUdfs { changes: changes.into_iter().map(|c| serde_json::from_value(c.clone()).unwrap_or_else(|e| panic!("{c}: {e}"))).collect(), revision }
}

/// One user field per subject area XML carries them for survives XER and XML: Project, WBS, Resource, Resource Assignment
/// and (night pass) Activity Step, Activity Expense, Project Issue, Project Risk and Work Products and Documents.
#[test]
fn a_field_of_every_subject_survives_xer_and_xml() {
    let bench = Bench::native("LP-SUBJ");
    bench.apply_all(vec![
        Command::AddWbs { id: "W1".into(), name: "Civil".into(), parent: "ROOT".into() },
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Activity A".into(), wbs: "W1".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"labor"})),
        cmd(json!({"command":"set_resource_price","resource_id":"R1","price":{"currency": CURRENCY, "amount": "10"}})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"8","remaining_units_hours":"8"})),
        cmd(json!({"command":"save_step","step":{"activity_id":"A","id":"S1","name":"Pour","completed":false},"replace":false})),
        cmd(json!({"command":"save_expense","expense":{"kind":"sam_activity_expense_v1","id":"E1","activity_id":"A","name":"Permit fee","vendor":"City",
            "planned_units":"1","price_per_unit":{"currency": CURRENCY, "amount":"100"},"actual_cost":null,"remaining_cost":{"currency": CURRENCY, "amount":"100"}},"replace":false})),
        cmd(json!({"command":"save_issue","issue":{"id":"ISS1","title":"Access blocked","description":"Gate locked","status":"open"},"replace":false})),
        cmd(json!({"command":"save_risk","risk":{"id":"R1","name":"Late permit","description":"","status":"open"},"replace":false})),
        cmd(json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"","location":"file:///Z:/never-open/plan.pdf","media_type":"application/pdf"}}})),
    ]);
    let changes = vec![
        json!({"command":"save_field","subject":"project","id":"REF","name":"Reference","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"wbs","id":"COUNT","name":"Count","data_type":"integer","replace":false}),
        json!({"command":"save_field","subject":"resource","id":"COST","name":"Cost","data_type":"cost","replace":false}),
        json!({"command":"save_field","subject":"assignment","id":"NOTE","name":"Assignment note","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"step","id":"SNOTE","name":"Step note","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"expense","id":"ENOTE","name":"Expense note","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"issue","id":"INOTE","name":"Issue note","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"risk","id":"RNOTE","name":"Risk note","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"work_product","id":"DNOTE","name":"Document note","data_type":"text","replace":false}),
        json!({"command":"set_value","subject":"project","subject_id":"LP-SUBJ","field_id":"REF","value":"P-1","replace":false}),
        json!({"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"COUNT","value":"7","replace":false}),
        json!({"command":"set_value","subject":"resource","subject_id":"R1","field_id":"COST","value":"12.50","replace":false}),
        json!({"command":"set_value","subject":"assignment","subject_id":"A/R1","field_id":"NOTE","value":"hand over","replace":false}),
        json!({"command":"set_value","subject":"step","subject_id":"A/S1","field_id":"SNOTE","value":"step-text","replace":false}),
        json!({"command":"set_value","subject":"expense","subject_id":"E1","field_id":"ENOTE","value":"expense-text","replace":false}),
        json!({"command":"set_value","subject":"issue","subject_id":"ISS1","field_id":"INOTE","value":"issue-text","replace":false}),
        json!({"command":"set_value","subject":"risk","subject_id":"R1","field_id":"RNOTE","value":"risk-text","replace":false}),
        json!({"command":"set_value","subject":"work_product","subject_id":"D1","field_id":"DNOTE","value":"document-text","replace":false}),
    ];
    let revision = bench.head();
    bench.apply(subject_udfs(changes, revision));
    let udf_rows = |b: &Bench| {
        let x = b.xer_auto();
        let mut rows: Vec<String> = x.rows("UDFVALUE").iter().map(|r| format!("{}|{}|{}|{}", r["udf_text"], r["udf_number"], r["udf_date"], r["proj_id"].is_empty())).collect();
        rows.sort();
        (x.rows("UDFTYPE").iter().map(|r| format!("{}:{}", r["table_name"], r["udf_type_label"])).collect::<std::collections::BTreeSet<_>>(), rows)
    };
    let before = udf_rows(&bench);
    assert_eq!(before.1.len(), 9, "{before:?}");
    let xer = bench.xer_back().1;
    let xml = bench.xml_back().1;
    for (label, got) in [("XER", udf_rows(&xer)), ("XML", udf_rows(&xml))] {
        assert_eq!(got.0, before.0, "{label} round trip changed the field definitions");
        assert_eq!(got.1.len(), 9, "{label} round trip lost values: {got:?} (before {before:?})");
        for needle in ["P-1", "7", "12.5", "hand over", "step-text", "expense-text", "issue-text", "risk-text", "document-text"] {
            assert!(got.1.iter().any(|r| r.contains(needle)), "{label} lost {needle}: {got:?}");
        }
    }
}

/// The standard risk register is written to XML and read back from
/// it with the same risks, whether or not they carry user fields; the XML import makes every Risk a PRORISK row.
#[test]
fn compat_risks_survive_xer_to_xml_and_back() {
    let bench = Bench::rich();
    let fields = ["risk_code", "risk_name", "risk_desc", "risk_cause", "risk_effect", "add_date", "status_code", "notes"];
    let table = |b: &Bench| {
        let x = b.xer_auto();
        let types: std::collections::BTreeMap<String, String> = x.rows("RISKTYPE").iter().map(|t| (t["risk_type_id"].clone(), t["risk_type"].clone())).collect();
        let register = if x.rows("PROJRISK").is_empty() { x.rows("PRORISK") } else { x.rows("PROJRISK") };
        let mut out: Vec<String> = register.iter().map(|r| {
            let cells: Vec<String> = fields.iter().map(|f| r[*f].clone()).collect();
            format!("{}|{}", cells.join("|"), types.get(&r["risk_type_id"]).cloned().unwrap_or_default())
        }).collect();
        out.sort();
        out
    };
    let before = table(&bench);
    assert_eq!(before.len(), 2, "{before:?}");
    let xml = bench.xml_back().1;
    assert_eq!(table(&xml), before, "the risks read back from SAM's XML");
    let xer = xml.xer_back().1;
    assert_eq!(table(&xer), before, "and through an XER written from them");
}
