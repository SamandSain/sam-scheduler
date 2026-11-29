//! A8-DETAILS: steps leave through TASKPROC; step templates stay out.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{new_document, Session};
use serde_json::json;

fn base() -> Session {
    let mut s = Session::new(new_document("STEPX", "Steps", "2026-11-09 08:00").unwrap()).unwrap();
    for id in ["A100", "B100"] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    s
}
fn text(s: &Session) -> Result<String, String> {
    let e = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD")?;
    Ok(String::from_utf8(e.bytes).unwrap())
}
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().expect("table present");
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

#[test]
fn legacy_and_weighted_steps_export_as_taskproc_in_order() {
    let mut s = base();
    reviewed_seed::run(&mut s, json!({"command":"save_step","step":{"activity_id":"A100","id":"L1","name":"Legacy","completed":true},"replace":false}));
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"A100","id":"W1","name":"Weighted","weight":3,"completed":false}}}));
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"B100","id":"W2","name":"Other","weight":2,"completed":true}}}));
    let xer = text(&s).unwrap();
    let (fields, rows) = table(&xer, "TASKPROC");
    let col = |n: &str| fields.iter().position(|f| f == n).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][col("proc_name")], "Legacy");
    assert_eq!(rows[0][col("proc_wt")], "1");
    assert_eq!(rows[0][col("complete_flag")], "Y");
    assert_eq!(rows[0][col("seq_num")], "0");
    assert_eq!(rows[1][col("proc_name")], "Weighted");
    assert_eq!(rows[1][col("proc_wt")], "3");
    assert_eq!(rows[1][col("seq_num")], "1");
    assert_eq!(rows[1][col("task_id")], rows[0][col("task_id")]);
    assert_eq!(rows[2][col("seq_num")], "0");
    assert_ne!(rows[2][col("task_id")], rows[0][col("task_id")]);
}

#[test]
fn a_project_without_steps_writes_no_taskproc_table() {
    assert!(!text(&base()).unwrap().contains("%T\tTASKPROC"));
}

#[test]
fn a_projects_own_step_templates_stay_out_of_the_xer_and_the_report_says_so() {
    // template a project still holds itself is left out with a warning instead of refusing the export.
    let mut s = base();
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T1","name":"T","steps":[{"id":"S1","name":"One","weight":1}]}}}));
    let e = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap();
    assert!(e.report.warnings.iter().any(|w| w.starts_with("1 step templates the project still holds itself are not written")), "{:?}", e.report.warnings);
    assert!(!String::from_utf8(e.bytes).unwrap().contains("%T	TASKPROC"));
}

#[test]
fn a_step_name_longer_than_compat_holds_is_refused() {
    let mut s = base();
    let name = "x".repeat(121);
    reviewed_seed::run(&mut s, json!({"command":"save_step","step":{"activity_id":"A100","id":"L1","name":name,"completed":false},"replace":false}));
    assert!(text(&s).unwrap_err().contains("Step name"));
}
