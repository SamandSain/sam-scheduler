//! Global Change specification file (CONTROLS-016): export, import, collision policies,
//! preview/commit through the ordinary Global Change path, and an untouched project on refusal.
use sam_commands::{Session, global_change as gc, global_change::PcfCollision, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
/// A rule in the fields the standard file form carries (the name is the ID: names a global change, SAM's ID is the name
/// without spaces). `factor` multiplies the planned duration of activities not started.
fn rule(id: &str, factor: &str) -> Value {
    json!({"id":id,"name":id,"match_mode":"all",
        "conditions":[{"field":"status","operator":"equals","value":"not_started"}],
        "then":[{"field":"original_duration_hours","operator":"multiply","value":factor}],
        "else":[{"field":"remaining_duration_hours","operator":"multiply","value":"2"}]})
}
fn setup(rules: &[Value]) -> Session {
    let mut s = Session::new(new_document("PCF", "Pcf", "2025-01-06 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Pour A","wbs":"FIELD","duration_hours":8}));
    for r in rules {
        command(&mut s, json!({"command":"save_global_change","rule":r,"replace":false}));
    }
    s
}
fn ids(s: &Session) -> Vec<String> {
    gc::rules(s.document()).unwrap().into_iter().map(|r| r.id).collect()
}

#[test]
fn export_and_import_round_trip_keeps_rule_and_statement_order() {
    let source = setup(&[rule("R2", "2"), rule("R1", "3")]);
    let text = gc::pcf_export(source.document()).unwrap();
    let mut target = setup(&[]);
    let lines = target.import_global_change_file(&text, PcfCollision::Refuse).unwrap();
    assert_eq!(lines, vec!["R2: added", "R1: added"]);
    assert_eq!(gc::rules(target.document()).unwrap(), gc::rules(source.document()).unwrap());
    assert_eq!(gc::pcf_export(target.document()).unwrap(), text);
}

#[test]
fn collision_policies_replace_skip_rename_and_refuse() {
    let text = gc::pcf_export(setup(&[rule("R1", "3")]).document()).unwrap();
    let mut refuse = setup(&[rule("R1", "4")]);
    let before = serde_json::to_vec(refuse.document()).unwrap();
    assert!(refuse.import_global_change_file(&text, PcfCollision::Refuse).unwrap_err().contains("R1"));
    assert_eq!(serde_json::to_vec(refuse.document()).unwrap(), before);

    let mut replace = setup(&[rule("R1", "4")]);
    replace.import_global_change_file(&text, PcfCollision::Replace).unwrap();
    assert_eq!(gc::rules(replace.document()).unwrap()[0].then[0].value.as_deref(), Some("3"));

    let mut skip = setup(&[rule("R1", "4"), rule("R9", "5")]);
    assert!(skip.import_global_change_file(&text, PcfCollision::Skip).is_err());

    let mut rename = setup(&[rule("R1", "4")]);
    let lines = rename.import_global_change_file(&text, PcfCollision::Rename).unwrap();
    assert_eq!(lines, vec!["R1: added as R1-2"]);
    assert_eq!(ids(&rename), vec!["R1", "R1-2"]);
}

#[test]
fn a_file_compat_writes_that_sam_cannot_hold_refuses_the_whole_import_and_writes_nothing() {
    let text = gc::pcf_export(setup(&[rule("OK1", "2"), rule("OK2", "3")]).document()).unwrap();
    // The second specification names a table SAM does not read global changes for.
    let (first, second) = text.split_once("
").unwrap();
    let text = format!("{first}
{}", second.replace("table_name|TASK)", "table_name|PROJECT)"));
    let mut bare = Session::new(new_document("BARE", "Bare", "2025-01-06 08:00").unwrap()).unwrap();
    bare.allow_direct_family_editing();
    let before = serde_json::to_vec(bare.document()).unwrap();
    assert!(bare.import_global_change_file(&text, PcfCollision::Refuse).unwrap_err().contains("PROJECT"));
    assert_eq!(serde_json::to_vec(bare.document()).unwrap(), before);
}

#[test]
fn import_request_goes_through_preview_and_commit_checks() {
    let text = gc::pcf_export(setup(&[rule("R1", "3")]).document()).unwrap();
    let target = setup(&[]);
    let req = gc::pcf_import_request(&current(&target), &text, PcfCollision::Refuse, false).unwrap();
    assert_eq!(req.changes.len(), 1);
    let (staged, operations) = gc::stage(current(&target), &req).unwrap();
    let preview = gc::preview(&staged, operations).unwrap();
    assert_eq!(preview.global_change_report["operations"][0]["operation"], "save_rule");
    assert_eq!(ids(&staged), vec!["R1"]);
    assert!(ids(&target).is_empty());
}

#[test]
fn a_changed_file_is_refused_or_read_as_written_and_an_empty_project_exports_nothing() {
    let text = gc::pcf_export(setup(&[rule("R1", "3")]).document()).unwrap();
    // The standard.pcf files end each specification line with CR LF; the
    // literal is spelled out so it does not depend on the checkout's line endings.
    assert!(text.starts_with("(0||()((0||area(gchange_name|R1|table_name|TASK)())") && text.ends_with(")))))\r\n"), "The standard file form");
    let mut target = setup(&[]);
    assert!(target.import_global_change_file(&text.replace("|op|*|param_val2|3", "|op|+|param_val2|3"), PcfCollision::Refuse).unwrap_err().contains('+'));
    assert!(gc::pcf_export(setup(&[]).document()).unwrap_err().contains("no global change rules"));
}
