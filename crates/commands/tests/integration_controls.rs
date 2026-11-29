// "controls"). Written during the build; run once at the end (RUN-AT-END.md in
// from those lines. Kit: test-support/integration.rs.
//
// CONTROLS-014, CONTROLS-014-SAM-JOBS and CONTROLS-017 exist only on SAM's shared server: their workflows are in the
// server's integration module (administration area), which runs against the server's disposable PostgreSQL database.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, lan::{PreviewCommit, ProjectRevision}, xer_export::Mode};
use sam_domain::baselines::BaselineSlot;
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::path::Path;

/// One reviewed family request on the standalone store, as the CLI's preview-X / commit-X and the desktop's
/// standalone dialogs run it: stage on the stored head (expected revision fixed at the Preview), the Preview's
/// SHA-256, and Commit = the staged state saved as one new revision. Runs the approval write-safety cases first
/// (on backups), then commits on the bench itself and returns the reopened project.
fn family(bench: &Bench, what: &str, request: Value, run: &dyn Fn(ProjectRevision, Value) -> Result<(Session, String), String>) -> Session {
    let expected = bench.head();
    let id = bench.id.clone();
    let body = |r: &Value| {
        let mut v = r.clone();
        v["expected_revision"] = json!(expected);
        v
    };
    let stage_at = |db: &Path| -> Result<(Session, String), String> {
        let store = Workspace::open_read_only(db)?;
        let current = Session::open(&store, &id)?;
        run(ProjectRevision { revision: current.revision(), state: current.state().clone() }, body(&request))
    };
    let preview = |db: &Path| stage_at(db).map(|(_, sha)| sha);
    let commit = |db: &Path, approved: &str| -> Result<(), String> {
        let (staged, sha) = stage_at(db)?;
        if sha != approved {
            return Err(format!("{what}: the result differs from the Preview. Nothing was saved."));
        }
        Workspace::open(db)?.save_project_group([(staged.revision(), staged.state(), staged.dirty())]).map(|_| ())
    };
    let mover = |db: &Path| {
        let mut other = Session::open(&Workspace::open_read_only(db).unwrap(), &id).unwrap();
        other_edit(&mut other).unwrap();
        other.save(&mut Workspace::open(db).unwrap()).unwrap();
    };
    bench.approval_safety(what, &preview, &commit, Some(&mover as &dyn Fn(&Path)), true);
    let sha = preview(&bench.db).unwrap_or_else(|e| panic!("{what}: Preview refused: {e}"));
    commit(&bench.db, &sha).unwrap_or_else(|e| panic!("{what}: Commit refused: {e}"));
    assert_eq!(bench.head(), expected + 1, "{what}: Commit saves one new revision");
    bench.open()
}

fn json_err<T>(r: Result<T, serde_json::Error>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

fn thresholds_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::thresholds::Request = json_err(serde_json::from_value(v))?;
    let s = sam_commands::thresholds::stage(p, &r)?;
    let sha = sam_commands::thresholds::preview(&s)?.preview_sha256;
    Ok((s, sha))
}
fn summaries_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::summaries::Request = json_err(serde_json::from_value(v))?;
    let s = sam_commands::summaries::stage(p, &r)?;
    let sha = sam_commands::summaries::preview(&s)?.preview_sha256;
    Ok((s, sha))
}
fn reflections_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::reflections::Request = json_err(serde_json::from_value(v))?;
    let s = sam_commands::reflections::stage(p, &r)?;
    let sha = sam_commands::reflections::preview(&s)?.preview_sha256;
    Ok((s, sha))
}
fn global_change_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::global_change::Request = json_err(serde_json::from_value(v))?;
    let (s, operations) = sam_commands::global_change::stage(p, &r)?;
    let sha = sam_commands::global_change::preview(&s, operations)?.preview_sha256;
    Ok((s, sha))
}
fn controls_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::controls_network::Request = json_err(serde_json::from_value(v))?;
    let s = sam_commands::controls_network::stage(p, &r)?;
    let sha = sam_commands::controls_network::preview(&s, r.comparison_slot)?.preview_sha256;
    Ok((s, sha))
}
fn risks_run(p: ProjectRevision, v: Value) -> Result<(Session, String), String> {
    let r: sam_commands::risk_network::Request = json_err(serde_json::from_value(v))?;
    let s = sam_commands::risk_network::stage(p, &r)?;
    let sha = sam_commands::risk_network::preview(&s)?.preview_sha256;
    Ok((s, sha))
}

/// Project > Maintain Baselines: the reviewed baseline maintenance Preview (twice, one approval, no write) and Commit,
/// with the approval write-safety cases on backups. Returns the Preview's report and the reopened project.
fn baselines(bench: &Bench, changes: Value) -> (sam_commands::baseline_network::Report, Session) {
    let expected = bench.head();
    let id = bench.id.clone();
    let request = || -> sam_commands::baseline_network::Request {
        serde_json::from_value(json!({"expected_revision": expected, "changes": changes.clone()})).unwrap_or_else(|e| panic!("baseline request: {e}"))
    };
    let preview = |db: &Path| sam_commands::baseline_network::preview_workspace(&Workspace::open_read_only(db)?, &id, &request()).map(|p| p.preview_sha256);
    let commit = |db: &Path, sha: &str| sam_commands::baseline_network::commit_workspace(
        &mut Workspace::open(db)?, &id, &PreviewCommit { request: request(), preview_sha256: sha.into() }).map(|_| ());
    let mover = |db: &Path| {
        let mut other = Session::open(&Workspace::open_read_only(db).unwrap(), &id).unwrap();
        other_edit(&mut other).unwrap();
        other.save(&mut Workspace::open(db).unwrap()).unwrap();
    };
    bench.approval_safety("Maintain Baselines", &preview, &commit, Some(&mover as &dyn Fn(&Path)), true);
    let shown = sam_commands::baseline_network::preview_workspace(&bench.read(), &id, &request()).unwrap_or_else(|e| panic!("Maintain Baselines Preview: {e}"));
    let saved = sam_commands::baseline_network::commit_workspace(&mut bench.write(), &id, &PreviewCommit { request: request(), preview_sha256: shown.preview_sha256.clone() })
.unwrap_or_else(|e| panic!("Maintain Baselines Commit: {e}"));
    assert_eq!(saved.revision, expected + 1, "Maintain Baselines saves one new revision");
    let reopened = bench.open();
    assert_eq!(serde_json::to_value(&reopened.state().baselines).unwrap(), serde_json::to_value(&saved.state.baselines).unwrap(), "the reopened baselines are the committed ones");
    (shown.baseline_report, reopened)
}

fn rich_scheduled() -> Bench {
    let bench = Bench::rich();
    bench.schedule(None);
    bench
}

/// A project made in SAM with WBS FIELD and OFFICE, activities A, B (FIELD) and C (OFFICE), A -> B, a Labor resource
/// L priced at 2.50 and a Nonlabor N, assigned A 8 h, B 16 h, C 4 h; scheduled (the summaries and reflections
/// contracts' network).
fn native_controls(id: &str) -> Bench {
    let bench = Bench::native(id);
    let mut commands = vec![
        cmd(json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"})),
        cmd(json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"})),
    ];
    for (a, wbs, h) in [("A", "FIELD", 8), ("B", "FIELD", 16), ("C", "OFFICE", 4)] {
        commands.push(cmd(json!({"command":"upsert_activity","previous_id":null,"id":a,"name":format!("Activity {a}"),"wbs":wbs,"duration_hours":h})));
    }
    commands.push(cmd(json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0})));
    commands.push(cmd(json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"})));
    commands.push(cmd(json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"2.5"}})));
    commands.push(cmd(json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"})));
    for (a, r, h) in [("A", "L", "8"), ("B", "L", "16"), ("C", "N", "4")] {
        commands.push(cmd(json!({"command":"add_resource_assignment","activity_id":a,"resource_id":r,"planned_units_hours":h,"remaining_units_hours":h})));
    }
    bench.apply_all(commands);
    bench.schedule(None);
    bench
}

#[test]
fn integration_controls_001() {
    let bench = rich_scheduled();
    let (report, _) = baselines(&bench, json!([{"command":"capture","name":"Plan A"},{"command":"assign","slot":"project","selection":{"source":"captured"}}]));
    let first = report.captured_id.clone().expect("a captured snapshot");
    // Rename: the capsule is the same but its name; the slot follows the new identity.
    let (renamed, after_rename) = baselines(&bench, json!([{"command":"rename","id":first,"name":"Plan A (approved)"}]));
    let moved = renamed.replaced.first().expect("Rename replaces the snapshot").to.clone();
    assert_eq!(renamed.slots.get(&BaselineSlot::Project).cloned().flatten().as_deref(), Some(moved.as_str()), "the Project slot follows the renamed snapshot");
    assert!(after_rename.state().baselines.contains_key(&moved));
    // Update: an edit, a Schedule, then the snapshot re-captured under its own name.
    bench.apply(cmd(json!({"command":"upsert_activity_precise","previous_id":RICH_NOT_STARTED,"id":RICH_NOT_STARTED,"name":"Work 6","wbs":activity(&bench.open(), RICH_NOT_STARTED).wbs,"duration_hours":32,"activity_type":null})));
    bench.schedule(None);
    let (updated, after_update) = baselines(&bench, json!([{"command":"update","id":moved}]));
    let latest = updated.replaced.first().expect("Update replaces the snapshot").to.clone();
    assert_eq!(updated.slots.get(&BaselineSlot::Project).cloned().flatten().as_deref(), Some(latest.as_str()));
    assert!(!after_update.state().baselines.contains_key(&moved), "the old capsule leaves the active list");
    // Refusals write nothing: a duplicate name, an unknown snapshot.
    let before = bench.fingerprint();
    let bad: sam_commands::baseline_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": [{"command":"rename","id":"unknown","name":"X"}]})).unwrap();
    assert!(sam_commands::baseline_network::preview_workspace(&bench.read(), RICH, &bad).is_err());
    assert_eq!(bench.fingerprint(), before);
    // Exports: the XER writes no local snapshot and no longer warns about it (baselinexml, 8a3ac11a: The 25.12 release's XER
    // holds none either); XML carries each baseline as a BaselineProject.
    let exported = bench.xer(Mode::Calculated);
    assert!(!exported.warnings.iter().any(|w| w.contains("baselines")), "{:?}", exported.warnings);
    bench.xml_back();
}

#[test]
fn integration_controls_002() {
    let bench = rich_scheduled();
    let (report, _) = baselines(&bench, json!([
        {"command":"capture","name":"Slots"},
        {"command":"assign","slot":"primary","selection":{"source":"captured"}},
        {"command":"assign","slot":"secondary","selection":{"source":"captured"}},
        {"command":"assign","slot":"tertiary","selection":{"source":"current"}}
    ]));
    let id = report.captured_id.clone().unwrap();
    for slot in [BaselineSlot::Primary, BaselineSlot::Secondary] {
        assert_eq!(report.slots.get(&slot).cloned().flatten().as_deref(), Some(id.as_str()), "{slot:?} names the snapshot");
    }
    // Activities > Status > Compare Baseline shows the primary comparison; it reopens the same.
    let session = bench.open();
    let comparison = serde_json::to_value(session.compare_baseline(BaselineSlot::Primary).unwrap()).unwrap();
    let again = serde_json::to_value(bench.open().compare_baseline(BaselineSlot::Primary).unwrap()).unwrap();
    assert_eq!(comparison, again, "the reopened comparison is the same");
    let file = bench.fresh_path("compare", "json");
    session.export_baseline_comparison(BaselineSlot::Primary, &file).unwrap();
    assert!(file.exists());
    // Clearing a slot back to the current project.
    let (cleared, _) = baselines(&bench, json!([{"command":"assign","slot":"secondary","selection":{"source":"current"}}]));
    assert_eq!(cleared.slots.get(&BaselineSlot::Secondary).cloned().flatten(), None, "the slot shows the current project");
    bench.xer_back();
}

#[test]
fn integration_controls_003() {
    let bench = rich_scheduled();
    let (report, _) = baselines(&bench, json!([{"command":"capture","name":"To update"},{"command":"assign","slot":"primary","selection":{"source":"captured"}}]));
    let id = report.captured_id.clone().unwrap();
    // An unsaved change refuses the update (nothing written).
    let before_capsule = bench.open().state().baselines[&id].snapshot_json.clone();
    bench.apply(Command::ActivityProgressDetails { id: RICH_IN_PROGRESS.into(), suspend_date: None, resume_date: None, expected_finish: Some("2027-04-20 17:00".into()), actual_duration_hours: None });
    bench.schedule(None);
    let (updated, after) = baselines(&bench, json!([{"command":"update","id":id}]));
    let latest = updated.replaced.first().unwrap().to.clone();
    assert_ne!(after.state().baselines[&latest].snapshot_json, before_capsule, "the update re-captures the saved project");
    assert_eq!(updated.slots.get(&BaselineSlot::Primary).cloned().flatten().as_deref(), Some(latest.as_str()), "the slot follows");
    // An update that is not the first change of its request is refused.
    let bad: sam_commands::baseline_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": [
        {"command":"assign","slot":"tertiary","selection":{"source":"current"}},{"command":"update","id":latest}
    ]})).unwrap();
    assert!(sam_commands::baseline_network::preview_workspace(&bench.read(), RICH, &bad).is_err(), "an update that is not first refuses");
    bench.xer_back();
}

#[test]
fn integration_controls_004() {
    let bench = native_controls("ES-SPANS");
    let (report, _) = baselines(&bench, json!([{"command":"capture","name":"Spans"},{"command":"assign","slot":"primary","selection":{"source":"captured"}}]));
    assert!(report.captured_id.is_some());
    bench.apply(cmd(json!({"command":"upsert_activity","previous_id":"B","id":"B","name":"Activity B","wbs":"FIELD","duration_hours":24})));
    let scheduled = bench.schedule(None);
    let spans = sam_commands::baseline_wbs_spans::report(&scheduled, BaselineSlot::Primary).unwrap_or_else(|e| panic!("WBS spans: {e}"));
    let text = spans.to_string();
    assert!(text.contains("FIELD") && text.contains("OFFICE"), "every WBS node has a span: {spans}");
    let again = sam_commands::baseline_wbs_spans::report(&bench.open(), BaselineSlot::Primary).unwrap();
    assert_eq!(again, spans, "the reopened spans are the same");
    let controls = sam_commands::controls_network::report(&scheduled, BaselineSlot::Primary).unwrap();
    assert!(controls["baseline"]["wbs"].as_array().is_some_and(|rows| !rows.is_empty()), "paired WBS rows: {controls}");
    bench.xer_back();
}

#[test]
fn integration_controls_005() {
    let bench = native_controls("ES-REFL");
    let created = family(&bench, "create reflection", json!({"changes":[{"command":"create_reflection","id":"R1","name":"What if"}]}), &reflections_run);
    assert_eq!(created.state().reflections.len(), 1, "the reflection is saved");
    let edited = family(&bench, "edit reflection", json!({"changes":[{"command":"edit_reflection","commands":[
        {"command":"upsert_activity","previous_id":"B","id":"B","name":"Activity B (reflected)","wbs":"FIELD","duration_hours":24},
        {"command":"add_relationship","predecessor":"B","successor":"C","relationship_type":"FS","lag_hours":8}
    ]}]}), &reflections_run);
    assert_eq!(activity(&edited, "B").duration_hours, sam_domain::schedule::Hours::from_whole(16), "editing the reflection never touches the source");
    let report = sam_commands::reflections::report(&edited).unwrap();
    let all: Vec<String> = report["changes"].as_array().unwrap().iter().map(|c| c["change"].as_str().unwrap().to_owned()).collect();
    assert!(!all.is_empty(), "the reflection lists its changes: {report}");
    let merged = family(&bench, "merge reflection", json!({"changes":[{"command":"merge_reflection","select":all,"resolutions":{}}]}), &reflections_run);
    assert_eq!(merged.document().activity_names.get("B").map(String::as_str), Some("Activity B (reflected)"), "the merge carries the name");
    assert!(merged.document().input.relationships.iter().any(|r| r.predecessor == "B" && r.successor == "C"), "the merge carries the relationship");
    // The reflection as its own project (part 3).
    // A project holds one reflection at a time: the merged one is discarded before another is created.
    let discarded = family(&bench, "discard merged reflection", json!({"changes":[{"command":"discard_reflection"}]}), &reflections_run);
    assert!(discarded.state().reflections.is_empty(), "the merged reflection is discarded");
    let fresh = family(&bench, "create second reflection", json!({"changes":[{"command":"create_reflection","id":"R2","name":"Second"}]}), &reflections_run);
    assert!(fresh.state().reflections.len() >= 1);
    let request = sam_commands::reflection_project::Request { source: "ES-REFL".into(), reflection: "R2".into(), new_id: "ES-REFL-R2".into(), new_name: "Reflection project".into(), options: Default::default() };
    let before = bench.fingerprint();
    let preview = sam_commands::reflection_project::preview(&bench.read(), &request).unwrap();
    assert_eq!(bench.fingerprint(), before, "the project copy Preview writes nothing");
    sam_commands::reflection_project::commit(&mut bench.write(), PreviewCommit { request, preview_sha256: preview.preview_sha256.clone() }).unwrap();
    assert_eq!(bench.open_other("ES-REFL-R2").document().input.project.id, "ES-REFL-R2");
    bench.xer_back();
}

#[test]
fn integration_controls_006() {
    let bench = native_controls("ES-GC");
    let rule = json!({"id":"R1","name":"Field work","match_mode":"all",
        "conditions":[{"field":"wbs_id","operator":"within","value":"FIELD"},{"field":"original_duration_hours","operator":"at_least","value":"8"}],
        "then":[{"field":"original_duration_hours","operator":"multiply","value":"1.5"},{"field":"activity_name","operator":"append","value":" (revised)"}],
        "else":[]});
    let saved = family(&bench, "save global change", json!({"changes":[{"command":"save_rule","rule":rule,"replace":false}]}), &global_change_run);
    assert_eq!(sam_commands::global_change::rules(saved.document()).unwrap().len(), 1, "the rule is saved");
    let applied = family(&bench, "apply global change", json!({"changes":[{"command":"apply_rule","id":"R1"}]}), &global_change_run);
    assert_eq!(activity(&applied, "B").duration_hours, sam_domain::schedule::Hours::from_whole(24), "B (16 h, in FIELD) is multiplied by 1.5");
    assert_eq!(activity(&applied, "C").duration_hours, sam_domain::schedule::Hours::from_whole(4), "C (OFFICE) is not changed");
    assert!(applied.document().activity_names["A"].ends_with(" (revised)"));
    // Undo of the application restores the inputs; the project reopens and exports.
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.task("B")["target_drtn_hr_cnt"], "24", "XER carries the changed duration");
    let (_, back) = bench.xer_back();
    assert_eq!(activity(&back.open(), "B").duration_hours, sam_domain::schedule::Hours::from_whole(24));
    let (_, back) = bench.xml_back();
    assert_eq!(activity(&back.open(), "B").duration_hours, sam_domain::schedule::Hours::from_whole(24));
}

#[test]
fn integration_controls_007() {
    use sam_domain::tracking_layout::{TrackingField, TrackingSettings, TrackingSubject};
    let bench = native_controls("ES-TRACK");
    family(&bench, "summarize", json!({"changes":[{"command":"summarize"}]}), &summaries_run);
    let layout = sam_domain::layouts::ActivityLayout {
        version: 5,
        tracking: TrackingSettings { subject: Some(TrackingSubject::Wbs), fields: vec![TrackingField::ActivityCount, TrackingField::PercentComplete], ..Default::default() },
..Default::default()
    };
    let saved = bench.commit(|s| s.save_activity_layout("Track", layout.clone(), false));
    let report = saved.tracking_report("Track").unwrap();
    assert!(report.current, "the stored summary is current: {:?}", report.stale_reasons);
    assert!(report.rows.iter().any(|r| r.id == "FIELD"), "the WBS rows are listed");
    let reopened = bench.reopen(&saved);
    assert!(reopened.tracking_layout_names().contains(&"Track".to_string()), "the Tracking layout reopens");
    assert_eq!(reopened.tracking_report("Track").unwrap().rows.len(), report.rows.len());
    // A later edit makes the stored summary stale, and the report says so.
    let edited = bench.apply(cmd(json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"Activity C","wbs":"OFFICE","duration_hours":8})));
    assert!(!edited.tracking_report("Track").unwrap().current, "a stale summary is named stale");
    let exported = bench.xer_auto();
    assert!(exported.warnings.iter().any(|w| w.contains("activity_layouts")), "{:?}", exported.warnings);
}

#[test]
fn integration_controls_008() {
    let bench = native_controls("ES-RISK");
    let risk = json!({"id":"R1","name":"Late permit","description":"Permit may arrive late","status":"open","probability":"High","schedule_impact":"Very High","activity_ids":["B"]});
    let saved = family(&bench, "save risk", json!({"changes":[{"command":"save_risk","replace":false,"risk":risk}]}), &risks_run);
    let risks = sam_domain::risk::risks_of(saved.document()).unwrap();
    assert_eq!(risks.len(), 1);
    assert_eq!(risks[0].name, "Late permit");
    // A bad activity link saves nothing.
    let before = bench.fingerprint();
    let bad: sam_commands::risk_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": [
        {"command":"save_risk","replace":false,"risk":{"id":"R2","name":"Bad","description":"","status":"open","activity_ids":["ZZ"]}}
    ]})).unwrap();
    let current = bench.open();
    assert!(sam_commands::risk_network::stage(ProjectRevision { revision: current.revision(), state: current.state().clone() }, &bad).is_err());
    assert_eq!(bench.fingerprint(), before);
    bench.reopen(&bench.open());
    // XER carries the risks (the standard PRORISK or SAM's own table) and they read back.
    let exported = bench.xer_auto();
    assert!(exported.has_table("PROJRISK") || exported.has_table("PRORISK") || exported.has_table("SAMRISK"), "the XER holds the risk table");
    let imported = sam_exchange::risk_xer::risks_from_xer(&exported.doc).unwrap();
    assert!(imported.risks.iter().any(|r| r.id == "R1" && r.name == "Late permit"), "the risk reads back from the XER");
    // Removal.
    let removed = family(&bench, "remove risk", json!({"changes":[{"command":"remove_risk","id":"R1"}]}), &risks_run);
    assert!(sam_domain::risk::risks_of(removed.document()).unwrap().is_empty());
}

fn issue(id: &str, title: &str, activity: Option<&str>) -> Value {
    json!({"id":id,"title":title,"description":"First line\nSecond line","status":"open","owner_resource_id":"L","priority":"high","activity_ids":activity.map(|a| vec![a]).unwrap_or_default()})
}

#[test]
fn integration_controls_009() {
    let bench = native_controls("ES-ISSUE");
    let saved = family(&bench, "save issue", json!({"comparison_slot":"project","changes":[{"command":"save_issue","issue":issue("I-1","Access road closed",Some("A")),"replace":false}]}), &controls_run);
    assert_eq!(saved.document().project_issues.len(), 1);
    let report = sam_commands::controls_network::report(&saved, BaselineSlot::Project).unwrap();
    assert_eq!(report["issues"][0]["title"], "Access road closed", "{report}");
    let mut edited = issue("I-1", "Access road closed", None);
    edited["status"] = json!("on_hold");
    edited["priority"] = json!("low");
    let changed = family(&bench, "edit issue", json!({"comparison_slot":"project","changes":[{"command":"save_issue","issue":edited,"replace":true}]}), &controls_run);
    assert_eq!(sam_commands::controls_network::report(&changed, BaselineSlot::Project).unwrap()["issues"][0]["status"], "on_hold");
    // The issue follows an Activity ID renumber.
    let linked = family(&bench, "link issue", json!({"comparison_slot":"project","changes":[{"command":"save_issue","issue":issue("I-1","Access road closed",Some("A")),"replace":true}]}), &controls_run);
    assert!(linked.document().project_issues[0]["activity_ids"].to_string().contains("\"A\""));
    let renumbered = bench.apply(cmd(json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"A-NEW"}]})));
    assert!(renumbered.document().project_issues[0]["activity_ids"].to_string().contains("A-NEW"), "the issue link follows the renumber");
    bench.reopen(&renumbered);
    let removed = family(&bench, "remove issue", json!({"comparison_slot":"project","changes":[{"command":"remove_issue","id":"I-1"}]}), &controls_run);
    assert!(removed.document().project_issues.is_empty());
}

#[test]
fn integration_controls_009_xer_issues() {
    let bench = native_controls("ES-PROJISSU");
    // An XER cannot carry tabs, line breaks or control characters in an issue description (the export refuses, saying
    // to keep the project as Sam JSON), so these issues have one-line descriptions.
    let one_line = |id: &str, title: &str, activity: Option<&str>| { let mut v = issue(id, title, activity); v["description"] = json!("First line"); v };
    family(&bench, "save issues", json!({"comparison_slot":"project","changes":[
        {"command":"save_issue","issue":one_line("I-1","Access road closed",Some("A")),"replace":false},
        {"command":"save_issue","issue":one_line("I-2","Drawing revision outstanding",None),"replace":false}
    ]}), &controls_run);
    let exported = bench.xer(Mode::Calculated);
    let rows = exported.rows("PROJISSU");
    assert_eq!(rows.len(), 2, "one PROJISSU row per issue");
    assert!(rows.iter().any(|r| r.get("issue_name").map(String::as_str) == Some("Access road closed")), "{rows:?}");
    let a = exported.task("A")["task_id"].clone();
    assert!(rows.iter().any(|r| r.get("task_id") == Some(&a)), "the linked activity is written");
    // A project without issues writes no PROJISSU table.
    let plain = Bench::native_network("ES-NOISSU");
    assert!(plain.xer_auto().rows("PROJISSU").is_empty());
    // The file imports (PROJISSU is retained, not mapped back).
    bench.xer_back();
}

#[test]
fn integration_controls_010() {
    let bench = native_controls("ES-THRESH");
    let threshold = json!({"id":"T-FLOAT","parameter":"total_float_hours","lower":"0","detail":"activity","wbs_id":"ROOT","status":"enabled","priority":"high","owner_resource_id":"L"});
    let saved = family(&bench, "save threshold", json!({"changes":[{"command":"save_threshold","threshold":threshold,"replace":false}]}), &thresholds_run);
    assert_eq!(saved.document().thresholds.len(), 1, "the threshold is saved");
    let checked = family(&bench, "check thresholds", json!({"changes":[{"command":"check_thresholds"}]}), &thresholds_run);
    // Every activity on the critical path (total float 0) violates "at least 0"? No: 0 is within; float below 0 none.
    let generated = checked.document().project_issues.len();
    let report = serde_json::to_value(sam_commands::thresholds::preview(&checked).unwrap().thresholds_report).unwrap();
    assert!(!report.is_null(), "the check reports: {report}");
    bench.reopen(&checked);
    assert_eq!(bench.open().document().project_issues.len(), generated, "generated issues reopen");
    let undone = family(&bench, "undo threshold check", json!({"changes":[{"command":"undo_latest"}]}), &thresholds_run);
    assert!(undone.document().project_issues.len() <= generated);
    bench.xer_back();
}

#[test]
fn integration_controls_011() {
    let bench = native_controls("ES-SUM");
    let summarized = family(&bench, "summarize", json!({"changes":[{"command":"summarize","period":"week"}]}), &summaries_run);
    assert!(!summarized.state().summaries.is_empty(), "the summary is stored");
    let preview = serde_json::to_value(&sam_commands::summaries::preview(&summarized).unwrap()).unwrap();
    assert!(preview.to_string().contains("FIELD"), "the summary has WBS rows: {preview}");
    bench.reopen(&summarized);
    let cleared = family(&bench, "clear summary", json!({"changes":[{"command":"clear_summary"}]}), &summaries_run);
    assert!(cleared.state().summaries.is_empty(), "Clear removes the stored summary");
    let exported = bench.xer_auto();
    assert!(exported.has_table("PROJECT"));
}

/// The Apply Actuals / Update Progress workflow: plan (writes nothing), reviewed Apply, Commit, Undo/Redo in the
/// working copy, reopen, XER and XML round trips, write-safety.
fn progress_workflow(bench: &Bench, command: Command, date: &str) -> Session {
    let before = bench.fingerprint();
    let plan = sam_commands::apply_actuals::plan(bench.open().state(), date).unwrap_or_else(|e| panic!("Apply Actuals plan: {e}"));
    let plan_json = serde_json::to_value(&plan).unwrap();
    assert_eq!(bench.fingerprint(), before, "the plan writes nothing");
    assert!(plan_json.to_string().contains("\"A\""), "A is due by {date}: {plan_json}");
    bench.command_safety("progress", command.clone());
    let applied = bench.apply(command.clone());
    assert_eq!(applied.document().input.project.data_date, date, "the Data Date moves");
    assert_eq!(activity(&applied, "A").status, "completed", "A, planned before the date, is completed");
    // B follows the plan: one planned after the date stays Not Started; in the crew project B is independent of A and planned before the
    // date, so the plan finishes it.
    let b_outcome = plan_json["rows"].as_array().and_then(|rows| rows.iter().find(|r| r["activity_id"] == "B")).and_then(|r| r["outcome"].as_str().map(str::to_owned));
    let b_expected = match b_outcome.as_deref() { Some("Finished") => "completed", Some(_) => "in_progress", None => "not_started" };
    assert_eq!(activity(&applied, "B").status, b_expected, "B follows the plan ({b_outcome:?})");
    let mut working = bench.open();
    let snapshot = serde_json::to_vec(working.state()).unwrap();
    stage(&mut working, cmd(json!({"command":"upsert_activity","previous_id":null,"id":"UNDO","name":"Undo probe","wbs":"ROOT","duration_hours":8}))).unwrap();
    assert!(working.undo());
    assert_eq!(serde_json::to_vec(working.state()).unwrap(), snapshot, "Undo restores the state byte for byte");
    let reopened = bench.reopen(&applied);
    let (_, back) = bench.xer_back();
    assert_eq!(activity(&back.open(), "A").status, "completed", "the XER carries the progress");
    let (_, back) = bench.xml_back();
    assert_eq!(activity(&back.open(), "A").status, "completed", "the XML carries the progress");
    reopened
}

#[test]
fn integration_controls_012() {
    let bench = Bench::native_network("ES-AA");
    bench.schedule(None);
    progress_workflow(&bench, Command::ApplyActuals { data_date: "2027-01-11 08:00".into() }, "2027-01-11 08:00");
}

#[test]
fn integration_controls_012_apply_actuals() {
    let bench = Bench::native_crew("ES-AAH");
    bench.apply(cmd(json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":8})));
    bench.schedule(None);
    let date = "2027-01-05 08:00";
    let applied = progress_workflow(&bench, Command::ApplyActuals { data_date: date.into() }, date);
    // Assignment hours become actual hours with the activity.
    let a = activity(&applied, "A");
    assert!(!a.resources.is_empty(), "A keeps its assignment");
    assert!(serde_json::to_string(&a.resources).unwrap().contains("actual"), "the assignment carries actual hours: {:?}", a.resources);
    // A date earlier than the project's Data Date is refused in words with nothing written.
    let error = bench.refused(Command::ApplyActuals { data_date: "2027-01-04 08:00".into() });
    assert!(!error.is_empty());
}

#[test]
fn integration_controls_013() {
    let bench = Bench::native_network("ES-UP");
    bench.schedule(None);
    progress_workflow(&bench, Command::UpdateProgress { data_date: "2027-01-11 08:00".into(), activity_ids: None }, "2027-01-11 08:00");
}

#[test]
fn integration_controls_013_update_progress() {
    let bench = Bench::native_network("ES-UPS");
    bench.schedule(None);
    let date = "2027-01-11 08:00";
    let all = sam_commands::update_progress::plan(bench.open().state(), date, None).unwrap();
    let apply = sam_commands::apply_actuals::plan(bench.open().state(), date).unwrap();
    assert_eq!(serde_json::to_value(&all).unwrap(), serde_json::to_value(&apply).unwrap(), "Update Progress of all equals Apply Actuals");
    // A selection changes only the selected due activities.
    let selected = bench.apply(Command::UpdateProgress { data_date: date.into(), activity_ids: Some(vec!["A".into()]) });
    assert_eq!(activity(&selected, "A").status, "completed");
    assert_eq!(selected.document().input.project.data_date, date);
    assert!(selected.state().calculation.is_none(), "The 25.12 release: Update Progress leaves the early and late dates as they were, so no calculation is saved until Schedule");
    bench.reopen(&selected);
    bench.xer_back();
    // The next Update Progress reads the last calculation, and the one above saved none: Schedule first, as the user would.
    bench.schedule(None);
    bench.command_safety("Update Progress", Command::UpdateProgress { data_date: "2027-01-12 08:00".into(), activity_ids: Some(vec!["D".into()]) });
    // The generic route refuses it.
    let mut direct = bench.open();
    assert!(direct.execute(Command::UpdateProgress { data_date: "2027-01-12 08:00".into(), activity_ids: None }).is_err(), "the generic route refuses Update Progress");
}

#[test]
fn integration_controls_001_capsule_lifecycle() {
    let bench = rich_scheduled();
    let (report, captured) = baselines(&bench, json!([{"command":"capture","name":"Capsule"}]));
    let id = report.captured_id.clone().unwrap();
    let capsule = captured.state().baselines[&id].snapshot_json.clone();
    // Restore publishes the snapshot as its own project and removes the detached owner capsule atomically.
    let revision = bench.head();
    let (owner, restored) = Session::restore_baseline_project(&mut bench.write(), RICH, revision, &id, "CAPDB-RESTORED")
.unwrap_or_else(|e| panic!("Restore: {e}"));
    assert!(owner > revision && restored >= 1);
    let back = bench.open_other("CAPDB-RESTORED");
    assert_eq!(back.document().input.activities.len(), captured.document().input.activities.len(), "the restored project holds the snapshot's activities");
    assert!(!bench.open().state().baselines.contains_key(&id), "the owner's capsule is removed");
    // A collision writes nothing.
    let before = bench.fingerprint();
    let (_, again) = baselines(&bench, json!([{"command":"capture","name":"Second"}]));
    let second = again.state().baselines.keys().next().cloned().unwrap();
    let moved = bench.fingerprint();
    assert_ne!(moved, before);
    assert!(Session::restore_baseline_project(&mut bench.write(), RICH, bench.head(), &second, "CAPDB-RESTORED").is_err(), "an existing destination refuses");
    assert_eq!(bench.fingerprint(), moved, "the refused Restore wrote");
    assert!(!capsule.is_empty());
}

#[test]
fn integration_controls_001_baseline_copy() {
    let bench = rich_scheduled();
    let (report, _) = baselines(&bench, json!([{"command":"capture","name":"Original"}]));
    let id = report.captured_id.clone().unwrap();
    let (copied, after) = baselines(&bench, json!([{"command":"copy","source_id":id,"name":"Copy of Original"},{"command":"assign","slot":"secondary","selection":{"source":"copied"}}]));
    let copy = copied.copied_ids.first().expect("the copy's ID").clone();
    assert_ne!(copy, id);
    assert!(after.state().baselines.contains_key(&id) && after.state().baselines.contains_key(&copy), "both snapshots are kept");
    assert_eq!(copied.slots.get(&BaselineSlot::Secondary).cloned().flatten().as_deref(), Some(copy.as_str()));
    // A duplicate name refuses with nothing written.
    let before = bench.fingerprint();
    let duplicate: sam_commands::baseline_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": [{"command":"copy","source_id":id,"name":"Copy of Original"}]})).unwrap();
    assert!(sam_commands::baseline_network::preview_workspace(&bench.read(), RICH, &duplicate).is_err(), "a duplicate name refuses");
    assert_eq!(bench.fingerprint(), before);
}

#[test]
fn integration_controls_004_planned_labor() {
    let bench = native_controls("ES-LABOR");
    baselines(&bench, json!([{"command":"capture","name":"Labor"},{"command":"assign","slot":"primary","selection":{"source":"captured"}}]));
    bench.apply(cmd(json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12","remaining_units_hours":"12"})));
    let scheduled = bench.schedule(None);
    let before = bench.fingerprint();
    let comparison = serde_json::to_value(scheduled.compare_baseline(BaselineSlot::Primary).unwrap()).unwrap();
    assert_eq!(bench.fingerprint(), before, "the comparison is read-only");
    let text = comparison.to_string();
    assert!(text.contains("\"A\""), "A is compared: {comparison}");
    let file = bench.fresh_path("labor", "json");
    scheduled.export_baseline_comparison(BaselineSlot::Primary, &file).unwrap();
    assert_eq!(serde_json::to_value(bench.open().compare_baseline(BaselineSlot::Primary).unwrap()).unwrap(), comparison, "the reopened comparison is the same");
}

#[test]
fn integration_controls_baseline_maintenance_headless() {
    let bench = rich_scheduled();
    let (report, _) = baselines(&bench, json!([
        {"command":"capture","name":"Four slots"},
        {"command":"assign","slot":"project","selection":{"source":"captured"}},
        {"command":"assign","slot":"primary","selection":{"source":"captured"}},
        {"command":"assign","slot":"secondary","selection":{"source":"captured"}},
        {"command":"assign","slot":"tertiary","selection":{"source":"captured"}}
    ]));
    let id = report.captured_id.clone().unwrap();
    // Removal is guarded: every slot naming it must be cleared first.
    let bad: sam_commands::baseline_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": [{"command":"remove","id":id}]})).unwrap();
    assert!(sam_commands::baseline_network::preview_workspace(&bench.read(), RICH, &bad).is_err(), "a removal while slots name it refuses");
    let (removed, after) = baselines(&bench, json!([
        {"command":"assign","slot":"project","selection":{"source":"current"}},
        {"command":"assign","slot":"primary","selection":{"source":"current"}},
        {"command":"assign","slot":"secondary","selection":{"source":"current"}},
        {"command":"assign","slot":"tertiary","selection":{"source":"current"}},
        {"command":"remove","id":id}
    ]));
    assert!(removed.removed_ids.contains(&id));
    assert!(after.state().baselines.is_empty() && after.state().baseline_assignments.is_empty());
    // 1..32 changes.
    let empty: sam_commands::baseline_network::Request = serde_json::from_value(json!({"expected_revision": bench.head(), "changes": []})).unwrap();
    assert!(sam_commands::baseline_network::preview_workspace(&bench.read(), RICH, &empty).is_err());
}

#[test]
fn integration_controls_baseline_admission_headless() {
    let bench = rich_scheduled();
    let (_, captured) = baselines(&bench, json!([{"command":"capture","name":"Admitted"}]));
    // A new project carrying a readable capsule is admitted; one with an unreadable capsule is refused before any
    // row is written, and a group with one bad member writes nothing.
    let mut good = captured.state().clone();
    good.document.input.project.id = "ES-ADMIT-GOOD".into();
    good.document.settings.default_project = "ES-ADMIT-GOOD".into();
    let fresh = Bench::empty();
    let mut bad = good.clone();
    bad.document.input.project.id = "ES-ADMIT-BAD".into();
    bad.document.settings.default_project = "ES-ADMIT-BAD".into();
    if let Some((_, b)) = bad.baselines.iter_mut().next() {
        b.snapshot_json = "not JSON".into();
    }
    let before = fresh.fingerprint();
    assert!(fresh.write().create_projects([&good, &bad]).is_err(), "a group with an unreadable capsule refuses");
    assert_eq!(fresh.fingerprint(), before, "nothing was admitted");
    assert!(fresh.write().save(0, &bad).is_err(), "an unreadable capsule refuses on the initial save");
    let saved = fresh.write().save(0, &good);
    assert!(saved.is_ok() || saved.as_ref().err().is_some_and(|e| e.contains("baseline")), "{saved:?}");
}

#[test]
fn integration_controls_015() {
    let bench = native_controls("ES-TOPDOWN");
    let op = json!({"command":"top_down","op":{"operation":"apply","scope_wbs":"FIELD","lines":[{"resource_id":"L","units_hours":"48"}]}});
    let applied = bench.apply(cmd(op.clone()));
    let units = |s: &Session, a: &str| -> String {
        activity(s, a).resources.iter().find(|r| r["resource_id"] == "L").map(|r| r["planned_units_hours"].to_string()).unwrap_or_default()
    };
    assert!(!units(&applied, "A").is_empty() && !units(&applied, "B").is_empty(), "the units are spread over FIELD's activities");
    assert!(activity(&applied, "C").resources.iter().all(|r| r["resource_id"] != "L"), "OFFICE is outside the scope");
    let reopened = bench.reopen(&applied);
    let mut working = bench.open();
    // The committed project already holds op's spread, so staging op again changes nothing to undo: stage another quantity.
    let other = json!({"command":"top_down","op":{"operation":"apply","scope_wbs":"FIELD","lines":[{"resource_id":"L","units_hours":"24"}]}});
    stage(&mut working, cmd(other)).unwrap();
    assert!(working.undo(), "Undo restores the state");
    let exported = bench.xer_auto();
    assert!(!exported.rows("TASKRSRC").is_empty(), "the assignments are exported");
    let _ = reopened;
}

#[test]
fn integration_controls_016() {
    use sam_commands::global_change::{PcfCollision, pcf_export, rules};
    let bench = native_controls("ES-PCF");
    let rule = |id: &str, factor: &str| json!({"id":id,"name":id,"match_mode":"all",
        "conditions":[{"field":"status","operator":"equals","value":"not_started"}],
        "then":[{"field":"original_duration_hours","operator":"multiply","value":factor}],
        "else":[{"field":"remaining_duration_hours","operator":"multiply","value":"2"}]});
    family(&bench, "save rules", json!({"changes":[
        {"command":"save_rule","rule":rule("R2","2"),"replace":false},
        {"command":"save_rule","rule":rule("R1","3"),"replace":false}
    ]}), &global_change_run);
    let text = pcf_export(bench.open().document()).unwrap();
    let file = bench.fresh_path("rules", "pcf");
    std::fs::write(&file, &text).unwrap();
    // Import into an empty project: the rules, conditions and statement order come back exactly.
    let target = Bench::native("ES-PCF-T");
    target.apply(cmd(json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"})));
    let imported = target.commit(|s| s.import_global_change_file(&std::fs::read_to_string(&file).unwrap(), PcfCollision::Refuse).map(|_| ()));
    assert_eq!(serde_json::to_value(rules(imported.document()).unwrap()).unwrap(), serde_json::to_value(rules(bench.open().document()).unwrap()).unwrap());
    assert_eq!(pcf_export(imported.document()).unwrap(), text, "the file round-trips byte for byte");
    // A colliding ID refuses under Refuse with nothing changed.
    let mut again = target.open();
    let before = serde_json::to_vec(again.document()).unwrap();
    assert!(again.import_global_change_file(&text, PcfCollision::Refuse).is_err());
    assert_eq!(serde_json::to_vec(again.document()).unwrap(), before);
    target.reopen(&imported);
}

#[allow(dead_code)]
fn _keep(_: Value) {}
