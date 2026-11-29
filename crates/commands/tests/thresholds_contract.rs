#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session, lan::ProjectRevision, new_document, thresholds as th};
use sam_domain::baselines::BaselineSlot;
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn task(s: &mut Session, id: &str, previous: Option<&str>, hours: u32, wbs: &str) {
    command(s, json!({"command":"upsert_activity","previous_id":previous,"id":id,"name":id,"wbs":wbs,"duration_hours":hours}));
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    th::stage(current(s), &serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap())
}
fn save(t: Value, replace: bool) -> Value {
    json!({"command":"save_threshold","threshold":t,"replace":replace})
}
fn float() -> Value {
    json!({"id":"T-FLOAT","parameter":"total_float_hours","lower":"0","detail":"activity","wbs_id":"FIELD","status":"enabled","priority":"high","owner_resource_id":"PM"})
}
fn late() -> Value {
    json!({"id":"T-LATE","parameter":"start_variance_hours","lower":"-8","detail":"activity","wbs_id":"ROOT","status":"enabled"})
}
fn check() -> Value {
    json!({"command":"check_thresholds"})
}
fn issues(s: &Session) -> Vec<String> {
    s.document().project_issues.iter().map(|v| v["id"].as_str().unwrap().to_owned()).collect()
}
fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}

/// FIELD holds A -> B -> C (8 h each, zero float); OFFICE holds D (4 h, 20 h float).
fn project(w: &mut sam_storage::Workspace) -> Session {
    let mut s = Session::new(new_document("TH", "Thresholds", "2025-01-06 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}));
    for (id, wbs, h) in [("A", "FIELD", 8), ("B", "FIELD", 8), ("C", "FIELD", 8), ("D", "OFFICE", 4)] {
        task(&mut s, id, None, h, wbs);
    }
    command(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    command(&mut s, json!({"command":"link","predecessor":"B","successor":"C"}));
    command(&mut s, json!({"command":"add_resource","id":"PM","name":"Manager","resource_type":"labor"}));
    s.schedule().unwrap();
    s.save(w).unwrap();
    s
}

#[test]
fn definitions_check_preview_commit_reopen_recheck_and_durable_undo() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("th.db")).unwrap();
    let s = project(&mut w);
    let saved = bytes(&s);
    // A check needs a definition; definitions are reviewed like any change.
    assert!(stage(&s, json!([check()])).err().unwrap().contains("Add or enable a threshold"));
    let mut staged = stage(&s, json!([save(float(), false), check()])).unwrap();
    let preview = th::preview(&staged).unwrap();
    assert_eq!(bytes(&Session::open(&w, "TH").unwrap()), saved, "preview writes nothing");
    let newest = &preview.thresholds_report["newest"];
    let generated: Vec<_> = newest["generated"].as_array().unwrap().iter().map(|r| r["issue"]["activity_ids"][0].as_str().unwrap().to_owned()).collect();
    assert_eq!(generated, ["A", "B", "C"]);
    let first = &newest["generated"][0];
    assert_eq!(first["issue"]["id"], "TH1-1");
    assert_eq!(first["issue"]["priority"], "high");
    assert_eq!(first["issue"]["owner_resource_id"], "PM");
    assert_eq!(first["provenance"]["value_hours"], "0");
    assert_eq!(first["provenance"]["source_revision"], json!(s.revision()));
    assert_eq!(first["provenance"]["data_date"], "2025-01-06 08:00");
    assert_eq!(first["provenance"]["current_start"], "2025-01-06 08:00");
    assert_eq!(newest["record"]["thresholds"][0]["within_bounds"], 0);
    assert_eq!(newest["record"]["thresholds"][0]["activities_in_scope"], 3);
    // Commit equals Preview and a fresh open equals both.
    let again = th::preview(&stage(&s, json!([save(float(), false), check()])).unwrap()).unwrap();
    assert_eq!(again.preview_sha256, preview.preview_sha256);
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "TH").unwrap();
    assert_eq!(bytes(&reopened), serde_json::to_vec(&preview.project.state).unwrap());
    // Re-check: no duplicates; the existing issues are reported.
    let mut recheck = stage(&reopened, json!([check()])).unwrap();
    let report = th::report(&recheck).unwrap();
    assert_eq!(report["newest"]["record"]["thresholds"][0]["already_reported"].as_array().unwrap().len(), 3);
    assert!(report["newest"]["generated"].as_array().unwrap().is_empty());
    assert_eq!(issues(&recheck), ["TH1-1", "TH1-2", "TH1-3"]);
    recheck.save(&mut w).unwrap();
    // Durable undo removes only the newest check (no issues), then the first check's issues.
    let mut undo = stage(&recheck, json!([{"command":"undo_latest"}, {"command":"undo_latest"}])).unwrap();
    assert!(issues(&undo).is_empty());
    assert_eq!(th::report(&undo).unwrap()["thresholds"].as_array().unwrap().len(), 1);
    // In-session Undo restores the issues and their provenance exactly.
    assert!(undo.undo());
    assert_eq!(issues(&undo), ["TH1-1", "TH1-2", "TH1-3"]);
    assert!(undo.redo());
    undo.save(&mut w).unwrap();
    assert!(issues(&Session::open(&w, "TH").unwrap()).is_empty());
    // An edited generated issue blocks durable undo with zero change.
    let mut checked = stage(&undo, json!([check()])).unwrap();
    checked.save(&mut w).unwrap();
    let mut edited: Value = checked.document().project_issues[0].clone();
    edited.as_object_mut().unwrap().remove("kind");
    edited["status"] = json!("closed");
    let mut closed = sam_commands::controls_network::stage(current(&checked), &serde_json::from_value(json!({"expected_revision":checked.revision(),"comparison_slot":"primary","changes":[{"command":"save_issue","issue":edited,"replace":true}]})).unwrap()).unwrap();
    closed.save(&mut w).unwrap();
    let before = bytes(&closed);
    assert!(stage(&closed, json!([{"command":"undo_latest"}])).err().unwrap().contains("changed after threshold check"));
    assert_eq!(bytes(&Session::open(&w, "TH").unwrap()), before);
    // A closed generated issue still counts as reported on a re-check.
    let report = th::report(&stage(&closed, json!([check()])).unwrap()).unwrap();
    assert_eq!(report["newest"]["record"]["thresholds"][0]["already_reported"].as_array().unwrap().len(), 3);
}

#[test]
fn variance_sign_window_disable_stale_and_refusals() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("var.db")).unwrap();
    let mut s = project(&mut w);
    // Variance needs an assigned primary baseline.
    let mut defined = stage(&s, json!([save(late(), false)])).unwrap();
    defined.save(&mut w).unwrap();
    assert!(stage(&defined, json!([check()])).err().unwrap().contains("primary baseline"));
    s = defined;
    let id = s.capture_baseline("Plan").unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    task(&mut s, "A", Some("A"), 16, "FIELD");
    task(&mut s, "E", None, 8, "ROOT");
    s.save(&mut w).unwrap();
    // A stale calculation is refused before anything is written.
    assert!(stage(&s, json!([check()])).err().unwrap().contains("Schedule and save"));
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let staged = stage(&s, json!([check()])).unwrap();
    let report = th::report(&staged).unwrap();
    let rows = report["newest"]["generated"].as_array().unwrap();
    // B and C start 24 elapsed hours late: baseline minus current is -24 h.
    assert_eq!(rows.iter().map(|r| (r["provenance"]["activity_id"].as_str().unwrap(), r["provenance"]["value_hours"].as_str().unwrap())).collect::<Vec<_>>(), [("B", "-24"), ("C", "-24")]);
    assert_eq!(rows[0]["provenance"]["baseline_date"], "2025-01-07 08:00");
    assert_eq!(rows[0]["provenance"]["baseline_id"], json!(id));
    assert_eq!(report["newest"]["record"]["thresholds"][0]["within_bounds"], 2);
    assert_eq!(report["newest"]["record"]["thresholds"][0]["without_value"], 1);
    assert_eq!(report["newest"]["record"]["thresholds"][0]["activities_in_scope"], 5);
    // A window override skips activities outside it; a disabled threshold generates nothing.
    let windowed = th::report(&stage(&s, json!([{"command":"check_thresholds","window":{"to":"2025-01-08 08:00"}}])).unwrap()).unwrap();
    let ids: Vec<_> = windowed["newest"]["generated"].as_array().unwrap().iter().map(|r| r["provenance"]["activity_id"].clone()).collect();
    assert_eq!(ids, [json!("B")]);
    assert_eq!(windowed["newest"]["record"]["thresholds"][0]["outside_window"], 1);
    let mut off = late();
    off["status"] = json!("disabled");
    assert!(stage(&s, json!([save(off, true), check()])).err().unwrap().contains("Add or enable"));
    // Unsupported parameters, unknown detail, unknown WBS/owner, bad bounds and duplicates refuse.
    let before = bytes(&s);
    for (patch, needle) in [
        (json!({"parameter":"cost_varience"}), "Unsupported threshold parameter"),
        (json!({"parameter":"duration_percent_of_original","lower":"1.001"}), "canonical signed decimals"),
        (json!({"parameter":"cost_variance","lower":"1.001"}), "canonical signed decimals"),
        (json!({"tracking_layout":"Nope"}), "not a saved Tracking layout"),
        (json!({"responsible_user":" pm"}), "Responsible user"),
        (json!({"wbs_id":"NOPE"}), "unknown WBS NOPE"),
        (json!({"owner_resource_id":"NOBODY"}), "saved project resource"),
        (json!({"lower":"8","upper":"8"}), "below its upper"),
        (json!({"lower":"100000.5"}), "limited to 100000 hours"),
        (json!({"id":"t-late"}), "explicitly replace"),
    ] {
        // A new ID, so each case reaches its own refusal rather than the duplicate-ID one.
        let mut t = late();
        t["id"] = json!("T-NEW");
        for (k, v) in patch.as_object().unwrap() { t[k] = v.clone(); }
        let error = stage(&s, json!([save(t, false)])).err().unwrap_or_default();
        assert!(error.contains(needle), "{needle}: {error}");
    }
    assert!(serde_json::from_value::<th::Request>(json!({"expected_revision":0,"changes":[{"command":"save_threshold","threshold":late(),"replace":false,"future":1}]})).is_err());
    // Generic command files cannot carry threshold commands.
    for c in [json!({"command":"check_thresholds","window":null}), json!({"command":"undo_thresholds"}), json!({"command":"remove_threshold","id":"T-LATE"})] {
        assert!(serde_json::from_value::<sam_commands::Command>(c).is_err());
    }
    assert_eq!(bytes(&s), before);
}

#[test]
fn removal_restores_by_identity_and_references_follow_renumber() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("rm.db")).unwrap();
    let s = project(&mut w);
    let mut checked = stage(&s, json!([save(float(), false), check()])).unwrap();
    checked.save(&mut w).unwrap();
    let with_issues = bytes(&checked);
    // Removing the threshold removes its generated issues and provenance; Undo restores them exactly.
    let removed = stage(&checked, json!([{"command":"remove_threshold","id":"t-float"}])).unwrap();
    assert!(issues(&removed).is_empty());
    let report = th::report(&removed).unwrap();
    assert!(report["thresholds"].as_array().unwrap().is_empty() && report["generated"].as_array().unwrap().is_empty());
    let mut removed = removed;
    removed.save(&mut w).unwrap();
    let mut restored = stage(&removed, json!([{"command":"undo_latest"}])).unwrap();
    let expected: Value = serde_json::from_slice(&with_issues).unwrap();
    let actual = serde_json::to_value(restored.state()).unwrap();
    assert_eq!(actual["document"], expected["document"]);
    let clash = json!({"id":"th1-1","title":"Manual","description":"","status":"open"});
    let mut manual = sam_commands::controls_network::stage(current(&removed), &serde_json::from_value(json!({"expected_revision":removed.revision(),"comparison_slot":"primary","changes":[{"command":"save_issue","issue":clash,"replace":false}]})).unwrap()).unwrap();
    assert!(stage(&manual, json!([{"command":"undo_latest"}])).err().unwrap().contains("Issue TH1-1 exists again"));
    assert!(manual.undo());
    restored.save(&mut w).unwrap();
    // A re-added threshold with the same ID blocks undo of the removal.
    let mut again = stage(&restored, json!([{"command":"remove_threshold","id":"T-FLOAT"}, save(float(), false)])).unwrap();
    again.save(&mut w).unwrap();
    assert!(stage(&again, json!([{"command":"undo_latest"}])).err().unwrap().contains("exists again"));
    // Renumber carries both the issue link and the provenance; delete and single ID edits refuse.
    let mut renumbered = Session::open(&w, "TH").unwrap();
    renumbered = stage(&renumbered, json!([{"command":"remove_threshold","id":"T-FLOAT"}])).unwrap();
    renumbered.save(&mut w).unwrap();
    let mut s2 = stage(&renumbered, json!([save(float(), false), check()])).unwrap();
    s2.save(&mut w).unwrap();
    command(&mut s2, json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"B"},{"original":"B","proposed":"A"}]}));
    let report = th::report(&s2).unwrap();
    let pairs: Vec<_> = report["generated"].as_array().unwrap().iter().map(|r| (r["provenance"]["activity_id"].clone(), r["issue"]["activity_ids"][0].clone(), r["unchanged_since_generation"].clone())).collect();
    assert!(pairs.iter().all(|(p, i, u)| p == i && u == &json!(true)), "{pairs:?}");
    assert!(s2.execute(serde_json::from_value(json!({"command":"delete_activity","id":"C"})).unwrap()).is_err());
    // Removing a generated issue through the ordinary issue path drops its provenance.
    let issue = s2.document().project_issues[0]["id"].as_str().unwrap().to_owned();
    command(&mut s2, json!({"command":"remove_issue","id":issue}));
    let report = th::report(&s2).unwrap();
    assert_eq!(report["generated"].as_array().unwrap().len(), 2);
    assert!(report["generated"].as_array().unwrap().iter().all(|r| r["provenance"]["issue_id"] != json!(issue)));
}

#[test]
fn generated_issue_limit_is_reached_and_refused_at_preview() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("limit.db")).unwrap();
    let mut s = Session::new(new_document("BIG", "Limit", "2025-01-06 08:00").unwrap()).unwrap();
    for i in 0..201 {
        task(&mut s, &format!("X{i:03}"), None, 8, "ROOT");
    }
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let all = json!({"id":"ALL","parameter":"total_float_hours","upper":"0","detail":"activity","wbs_id":"ROOT","status":"enabled"});
    let mut defined = stage(&s, json!([save(all.clone(), false)])).unwrap();
    defined.save(&mut w).unwrap();
    let before = bytes(&defined);
    let error = stage(&defined, json!([check()])).err().unwrap();
    assert!(error.contains("more than 200 issues"), "{error}");
    assert_eq!(bytes(&Session::open(&w, "BIG").unwrap()), before);
    command(&mut defined, json!({"command":"delete_activity","id":"X200"}));
    defined.schedule().unwrap();
    defined.save(&mut w).unwrap();
    let staged = stage(&defined, json!([check()])).unwrap();
    assert_eq!(staged.document().project_issues.len(), 200);
    let request = serde_json::to_vec(&json!({"expected_revision":defined.revision(),"changes":[check()]})).unwrap();
    assert!(request.len() < 16 * 1024);
}

#[test]
fn import_recovery_and_baseline_restore_cannot_bring_in_or_change_threshold_records() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("adm.db")).unwrap();
    let s = project(&mut w);
    let plain = s.revision();
    let mut defined = stage(&s, json!([save(float(), false)])).unwrap();
    defined.save(&mut w).unwrap();
    let mut checked = stage(&defined, json!([check()])).unwrap();
    checked.save(&mut w).unwrap();
    let checked_revision = checked.revision();
    let baseline = checked.capture_baseline("With thresholds").unwrap();
    checked.save(&mut w).unwrap();
    let head = checked.revision();
    let before = w.revision_payload("TH", head).unwrap();
    // A Sam JSON import carrying threshold records is refused.
    let file = temp.path().join("th.json");
    std::fs::write(&file, serde_json::to_vec(checked.document()).unwrap()).unwrap();
    assert!(sam_commands::import_project(&file).err().unwrap().contains("only through the reviewed thresholds workflow"));
    // Recovery and in-session restore refuse when threshold records would change.
    for old in [plain, defined.revision()] {
        assert!(Session::recover(&w, "TH", old).err().unwrap().contains("Recovery would change thresholds"));
        let mut open = Session::open(&w, "TH").unwrap();
        assert!(open.restore(&w, old).err().unwrap().contains("Recovery would change thresholds"));
        assert!(!open.dirty());
    }
    // A revision holding the same threshold records may still be recovered.
    assert!(Session::recover(&w, "TH", checked_revision).is_ok());
    assert!(Session::open(&w, "TH").unwrap().restore(&w, checked_revision).is_ok());
    // A baseline captured with threshold records cannot be restored as a new project.
    let error = Session::restore_baseline_project(&mut w, "TH", head, &baseline, "TH-COPY").err().unwrap();
    assert!(error.contains("only through the reviewed thresholds workflow"), "{error}");
    assert!(Session::open(&w, "TH-COPY").is_err());
    assert_eq!(w.load("TH").unwrap().revision, head);
    assert_eq!(w.revision_payload("TH", head).unwrap(), before);
}

#[test]
fn references_follow_cut_and_refuse_delete_unknown_records_source_and_xer() {
    use sam_commands::Command;
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("refs.db")).unwrap();
    let mut s = project(&mut w);
    command(&mut s, json!({"command":"add_wbs","id":"EMPTY","name":"Empty","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_resource","id":"L2","name":"Lead","resource_type":"labor"}));
    // New WBS and resources change the calculation input, so the check needs a fresh schedule.
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let empty = json!({"id":"T-EMPTY","parameter":"free_float_hours","upper":"1","detail":"activity","wbs_id":"EMPTY","status":"enabled","owner_resource_id":"L2"});
    let mut c = stage(&s, json!([save(float(), false), save(empty, false), check()])).unwrap();
    c.save(&mut w).unwrap();
    let before = bytes(&c);
    // A single delete refuses while provenance names the activity, and an ID edit is refused on the generic route; WBS and owner deletes refuse.
    for (cmd, needle) in [
        (json!({"command":"delete_activity","id":"C"}), "Activity C has threshold issue"),
        // An ID edit follows the provenance through the reviewed route only; the generic route refuses it.
        (json!({"command":"upsert_activity","previous_id":"C","id":"C2","name":"C","wbs":"FIELD","duration_hours":8}), "reviewed Preview and Commit"),
        (json!({"command":"delete_wbs","id":"EMPTY"}), "names unknown WBS EMPTY"),
        (json!({"command":"delete_resource","id":"L2"}), "owner must reference a saved project resource"),
    ] {
        let error = c.execute(serde_json::from_value(cmd).unwrap()).err().unwrap();
        assert!(error.contains(needle), "{needle}: {error}");
        assert_eq!(bytes(&c), before);
    }
    // A cut that swaps IDs is a move: issue links and provenance follow together.
    command(&mut c, json!({"command":"paste_activities","ids":["A","B"],"cut":true,"wbs":"FIELD","rows":[{"original":"A","proposed":"B"},{"original":"B","proposed":"A"}],"options":{}}));
    let report = th::report(&c).unwrap();
    assert_eq!(report["generated"].as_array().unwrap().len(), 3);
    assert!(report["generated"].as_array().unwrap().iter().all(|r| r["provenance"]["activity_id"] == r["issue"]["activity_ids"][0] && r["unchanged_since_generation"] == json!(true)));
    // The new-project XER writes thresholds (see xer_export_writes_projthrs_thrsparm_and_the_issue_link); the
    // imported-source name writer still refuses them.
    let error = c.export_xer_names(&temp.path().join("names.xer")).err().unwrap();
    assert!(error.contains("thresholds"), "{error}");
    // Unknown future records are kept and block threshold editing, deletes and renumbers.
    let mut doc = s.document().clone();
    doc.thresholds.push(json!({"kind":"future_threshold","payload":"keep"}));
    let mut u = Session::new(doc).unwrap();
    let before = bytes(&u);
    let t: sam_domain::thresholds::Threshold = serde_json::from_value(late()).unwrap();
    assert!(u.execute(Command::SaveThreshold { threshold: t, replace: false }).err().unwrap().contains("Unrecognized threshold record"));
    assert!(u.execute(serde_json::from_value(json!({"command":"delete_activity","id":"D"})).unwrap()).err().unwrap().contains("unrecognized threshold records"));
    assert!(u.execute(serde_json::from_value(json!({"command":"renumber_activities","rows":[{"original":"D","proposed":"D9"}]})).unwrap()).err().unwrap().contains("unrecognized threshold records"));
    assert_eq!(bytes(&u), before);
    assert!(th::report(&u).unwrap()["unavailable"].as_str().unwrap().contains("Unrecognized threshold record"));
    // A retained source project holds threshold records like any other.
    let mut doc = new_document("SRC", "Source", "2025-01-06 08:00").unwrap();
    doc.thresholds = s.document().thresholds.clone();
    doc.thresholds.push(sam_domain::thresholds::write_record(&sam_domain::thresholds::Record::Threshold(serde_json::from_value(json!({"id":"T","parameter":"total_float_hours","upper":"1","detail":"activity","wbs_id":"ROOT","status":"enabled"})).unwrap())).unwrap());
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(b""), bytes: vec![] });
    assert!(Session::new(doc).is_ok());
}

/// Each generated issue with the name of the activity it is linked to, after checking that
/// its link and provenance agree and that it is unchanged since generation.
fn generated_for(s: &Session) -> Vec<(String, String)> {
    let report = th::report(s).unwrap();
    let mut rows: Vec<_> = report["generated"].as_array().unwrap().iter().map(|r| {
        let id = r["provenance"]["activity_id"].as_str().unwrap();
        assert_eq!(r["issue"]["activity_ids"], json!([id]), "issue link and provenance agree");
        assert_eq!(r["unchanged_since_generation"], json!(true));
        (r["issue"]["id"].as_str().unwrap().to_owned(), s.document().activity_names[id].clone())
    }).collect();
    rows.sort();
    rows
}

fn links(s: &Session) -> Vec<(String, String)> {
    s.document().project_issues.iter().map(|v| (v["id"].as_str().unwrap().to_owned(), v["activity_ids"][0].as_str().unwrap().to_owned())).collect()
}

/// verify-24 P5-P7: records held by a threshold removal follow swaps, cut moves, renumbers
/// and single ID edits, so Undo restores each issue onto the activity it was generated for
/// and a re-check raises no duplicate; a delete invalidates them for good.
#[test]
fn removal_records_follow_moves_and_a_delete_invalidates_them() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("held.db")).unwrap();
    let mut s = stage(&project(&mut w), json!([save(float(), false), check()])).unwrap();
    s.save(&mut w).unwrap();
    let named = |pairs: [(&str, &str); 3]| pairs.map(|(i, n)| (i.to_owned(), n.to_owned())).to_vec();
    let expected = named([("TH1-1", "A"), ("TH1-2", "B"), ("TH1-3", "C")]);
    assert_eq!(generated_for(&s), expected);
    let remove = json!([{"command":"remove_threshold","id":"T-FLOAT"}]);
    let undo = json!([{"command":"undo_latest"}]);
    // The standard behaviour: remove, swap A and B, then undo: each issue returns to the activity it was generated for.
    s = stage(&s, remove.clone()).unwrap();
    s.save(&mut w).unwrap();
    command(&mut s, json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"B"},{"original":"B","proposed":"A"}]}));
    s.save(&mut w).unwrap();
    let mut undone = stage(&Session::open(&w, "TH").unwrap(), undo.clone()).unwrap();
    undone.save(&mut w).unwrap();
    s = Session::open(&w, "TH").unwrap();
    assert_eq!(bytes(&s), bytes(&undone), "commit equals the staged undo after a fresh open");
    assert_eq!(generated_for(&s), expected);
    assert_eq!(links(&s), [("TH1-1".into(), "B".into()), ("TH1-2".into(), "A".into()), ("TH1-3".into(), "C".into())]);
    // P7: the next check finds every issue already reported and raises no duplicate.
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    s = stage(&s, json!([check()])).unwrap();
    let report = th::report(&s).unwrap();
    assert!(report["newest"]["generated"].as_array().unwrap().is_empty());
    let reported = |s: &Session| -> Vec<(String, String)> {
        let report = th::report(s).unwrap();
        let check = report["history"].as_array().unwrap().iter().rev().find(|r| r["kind"] == "sam_threshold_check_v1").unwrap().clone();
        let mut rows: Vec<_> = check["thresholds"][0]["already_reported"].as_array().unwrap().iter().map(|r| (r["issue_id"].as_str().unwrap().to_owned(), s.document().activity_names[r["activity_id"].as_str().unwrap()].clone())).collect();
        rows.sort();
        rows
    };
    assert_eq!(reported(&s), expected);
    s.save(&mut w).unwrap();
    // Cut move, single ID edit and renumber after a removal; deleting an activity the
    // removal does not name leaves it undoable.
    s = stage(&s, remove.clone()).unwrap();
    s.save(&mut w).unwrap();
    command(&mut s, json!({"command":"paste_activities","ids":["B"],"cut":true,"wbs":"FIELD","rows":[{"original":"B","proposed":"X9"}],"options":{}}));
    command(&mut s, json!({"command":"upsert_activity","previous_id":"C","id":"C8","name":"C","wbs":"FIELD","duration_hours":8}));
    command(&mut s, json!({"command":"renumber_activities","rows":[{"original":"A","proposed":"A7"}]}));
    command(&mut s, json!({"command":"delete_activity","id":"D"}));
    s.save(&mut w).unwrap();
    let held = th::report(&s).unwrap()["history"].as_array().unwrap().last().unwrap().clone();
    assert!(held.get("deleted_activity").is_none(), "{held}");
    s = stage(&s, undo.clone()).unwrap();
    s.save(&mut w).unwrap();
    s = Session::open(&w, "TH").unwrap();
    assert_eq!(generated_for(&s), expected);
    assert_eq!(links(&s), [("TH1-1".into(), "X9".into()), ("TH1-2".into(), "A7".into()), ("TH1-3".into(), "C8".into())]);
    // The check record's already-reported activities followed the same moves.
    assert_eq!(reported(&s), expected);
    // P5: remove, delete the activity named C, add an unrelated activity with its ID: the
    // removal is invalidated, Undo refuses naming the activity and nothing is written.
    s = stage(&s, remove.clone()).unwrap();
    s.save(&mut w).unwrap();
    command(&mut s, json!({"command":"delete_activity","id":"C8"}));
    task(&mut s, "C8", None, 8, "OFFICE");
    s.save(&mut w).unwrap();
    let held = th::report(&s).unwrap()["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(held["deleted_activity"], "C8");
    let before = bytes(&s);
    for open in [s, Session::open(&w, "TH").unwrap()] {
        let error = stage(&open, undo.clone()).err().unwrap();
        assert!(error.contains("Activity C8") && error.contains("was deleted") && error.contains("nothing changed"), "{error}");
    }
    assert_eq!(bytes(&Session::open(&w, "TH").unwrap()), before, "the refused undo wrote nothing");
    // A marker is only ever stored when set, and an empty marker is malformed.
    let mut doc = Session::open(&w, "TH").unwrap().document().clone();
    let last = doc.thresholds.len() - 1;
    doc.thresholds[last]["deleted_activity"] = json!("");
    assert!(sam_domain::thresholds::validate_document(&doc).err().unwrap().contains("Malformed threshold removal record"));
}

/// An Activity ID edit moves live threshold provenance with the activity, exactly as a one-row
/// Renumber does, so a generated issue keeps naming the activity it was raised for.
#[test]
fn an_activity_id_edit_carries_live_threshold_provenance_like_a_renumber() {
    use sam_commands::activity_network;
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("th-id.db")).unwrap();
    let s = project(&mut w);
    let mut checked = stage(&s, json!([save(float(), false), check()])).unwrap();
    checked.save(&mut w).unwrap();
    let s = Session::open(&w, "TH").unwrap();
    let origin = |s: &Session| -> Vec<String> {
        th::report(s).unwrap()["newest"]["generated"].as_array().unwrap().iter()
.map(|r| r["provenance"]["activity_id"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(origin(&s), ["A", "B", "C"], "the check named three activities");
    let network = |changes: Value| {
        let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes, "schedule": false})).unwrap();
        activity_network::stage(current(&s), &request)
    };
    let edited = network(json!([{"command":"upsert_activity_precise","previous_id":"A","id":"Z","name":"A","wbs":"FIELD","duration_hours":8,"activity_type":null}])).unwrap();
    let renumbered = network(json!([{"command":"renumber_activities","rows":[{"original":"A","proposed":"Z"}]}])).unwrap();
    assert_eq!(origin(&edited), ["Z", "B", "C"], "an ID edit carries the provenance");
    assert_eq!(origin(&renumbered), origin(&edited));
    assert_eq!(serde_json::to_value(&edited.document().thresholds).unwrap(), serde_json::to_value(&renumbered.document().thresholds).unwrap());
    let report = th::report(&edited).unwrap();
    assert!(report["newest"]["generated"].as_array().unwrap().iter().all(|r| r["unchanged_since_generation"] == json!(true)), "the issue still names the moved activity: {report}");
    // The edit is staged only: the saved project still names A.
    assert_eq!(origin(&Session::open(&w, "TH").unwrap()), ["A", "B", "C"]);
}

#[test]
fn day_parameters_use_the_activity_calendar_and_keep_exact_values() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("days.db")).unwrap();
    let s = project(&mut w);
    // D has 20 h of float: 2.5 days of the default 8 h calendar day. A, B and C have none.
    let office = json!({"id":"T-DAYS","parameter":"total_float_days","upper":"2.5","detail":"activity","wbs_id":"OFFICE","status":"enabled"});
    let field = json!({"id":"T-ZERO","parameter":"total_float_days","lower":"0","detail":"activity","wbs_id":"FIELD","status":"enabled"});
    let report = th::report(&stage(&s, json!([save(office.clone(), false), save(field, false), check()])).unwrap()).unwrap();
    let rows = report["newest"]["generated"].as_array().unwrap();
    let got: Vec<_> = rows.iter().map(|r| (r["provenance"]["activity_id"].as_str().unwrap(), r["provenance"]["value_hours"].as_str().unwrap(), r["provenance"]["unit"].as_str().unwrap())).collect();
    assert_eq!(got, [("D", "5/2", "days"), ("A", "0", "days"), ("B", "0", "days"), ("C", "0", "days")]);
    assert!(rows[0]["issue"]["title"].as_str().unwrap().starts_with("Total float 2.5 d (threshold T-DAYS)"));
    // One line, so the issue can be written to an XER.
    assert!(!rows[0]["issue"]["description"].as_str().unwrap().contains('\n'));
    // A bound just above the value generates nothing.
    let mut above = office;
    above["upper"] = json!("2.51");
    let report = th::report(&stage(&s, json!([save(above, false), check()])).unwrap()).unwrap();
    assert!(report["newest"]["generated"].as_array().unwrap().is_empty());
    assert_eq!(report["newest"]["record"]["thresholds"][0]["within_bounds"], 1);
}

#[test]
fn cost_parameters_need_saved_performance_inputs_and_a_saved_revision() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("cost.db")).unwrap();
    let s = project(&mut w);
    let cv = json!({"id":"T-CV","parameter":"cost_variance","lower":"0","detail":"activity","wbs_id":"ROOT","status":"enabled"});
    // Saving the definition and checking in one request changes the session first: refused with the reason.
    let error = stage(&s, json!([save(cv.clone(), false), check()])).err().unwrap();
    assert!(error.contains("own request"), "{error}");
    // Defined and saved, a check on its own still needs performance inputs and the baseline they name.
    let mut defined = stage(&s, json!([save(cv, false)])).unwrap();
    defined.save(&mut w).unwrap();
    let before = bytes(&defined);
    let error = stage(&defined, json!([check()])).err().unwrap();
    assert!(error.contains("performance inputs"), "{error}");
    assert_eq!(bytes(&defined), before);
}

// CONTROLS-010: a generated issue records the day its check ran as Date Identified and leaves
#[test]
fn generated_issues_record_the_check_day_as_date_identified() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("identified.db")).unwrap();
    let s = project(&mut w);
    // The same UTC day the check reads (the workspace's chrono has no clock feature).
    let day = || {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        chrono::DateTime::from_timestamp(i64::try_from(secs).unwrap(), 0).unwrap().date_naive().format("%Y-%m-%d").to_string()
    };
    let before = day();
    let staged = stage(&s, json!([save(float(), false), check()])).unwrap();
    let after = day();
    let rows = &staged.document().project_issues;
    assert_eq!(rows.len(), 3);
    for row in rows {
        let date = row["date_identified"].as_str().unwrap();
        assert!(date == before || date == after, "{date}");
        assert!(row.get("identified_by").is_none());
    }
    // An issue saved without the fields still writes neither key.
    let clash = json!({"kind":"sam_project_issue_v1","id":"M-1","title":"Manual","description":"","status":"open"});
    let read: sam_domain::project_issues::ProjectIssue = serde_json::from_value({ let mut v = clash.clone(); v.as_object_mut().unwrap().remove("kind"); v }).unwrap();
    assert_eq!(sam_domain::project_issues::write_record(&read).unwrap(), clash);
}

#[test]
fn tracking_layout_and_responsible_user_are_kept_and_named_in_the_issue() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("track.db")).unwrap();
    let s = project(&mut w);
    let mut t = float();
    t["responsible_user"] = json!("pm.lead");
    let report = th::report(&stage(&s, json!([save(t.clone(), false), check()])).unwrap()).unwrap();
    assert_eq!(report["thresholds"][0]["threshold"]["responsible_user"], "pm.lead");
    assert!(report["newest"]["generated"][0]["issue"]["description"].as_str().unwrap().contains("Responsible user pm.lead."));
    // A layout that is not a saved Tracking layout refuses before anything is written.
    t["tracking_layout"] = json!("Weekly");
    let error = stage(&s, json!([save(t, false)])).err().unwrap();
    assert!(error.contains("not a saved Tracking layout"), "{error}");
}

#[test]
fn xer_export_writes_projthrs_thrsparm_and_the_issue_link() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("xer.db")).unwrap();
    let s = project(&mut w);
    let mut zero = float();
    zero["upper"] = json!("40");
    let checked = stage(&s, json!([save(zero, false), check()])).unwrap();
    let out = temp.path().join("out.xer");
    let report = checked.export_xer(&out, "2025-01-06", "CAD").unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("PROJTHRS")));
    assert!(report.warnings.iter().any(|w| w.contains("threshold check and removal history")));
    let text = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).to_string();
    let table = |name: &str| -> Vec<std::collections::BTreeMap<String, String>> {
        let lines: Vec<&str> = text.lines().collect();
        let at = lines.iter().position(|l| *l == format!("%T\t{name}")).unwrap_or_else(|| panic!("{name} missing"));
        let fields: Vec<&str> = lines[at + 1].split('\t').skip(1).collect();
        lines[at + 2..].iter().take_while(|l| l.starts_with("%R")).map(|l| fields.iter().map(|f| f.to_string()).zip(l.split('\t').skip(1).map(str::to_owned)).collect()).collect()
    };
    let parm = &table("THRSPARM")[0];
    assert_eq!((parm["thresh_parm_id"].as_str(), parm["thresh_parm_name"].as_str(), parm["thresh_parm_type"].as_str(), parm["task_flag"].as_str()), ("13", "Total Float", "TH_Drtn", "Y"));
    let thrs = &table("PROJTHRS")[0];
    assert_eq!((thrs["thresh_id"].as_str(), thrs["thresh_parm_id"].as_str(), thrs["status_code"].as_str(), thrs["priority_type"].as_str(), thrs["lo_parm_value"].as_str(), thrs["hi_parm_value"].as_str()), ("7001", "13", "TS_Enable", "PT_High", "0", "40"));
    // The three generated issues name the threshold, its parameter and the value that tripped it.
    let linked: Vec<_> = table("PROJISSU").into_iter().filter(|r| r["thresh_id"] == "7001").collect();
    assert_eq!(linked.len(), 3);
    assert!(linked.iter().all(|r| r["thresh_parm_id"] == "13" && r["issue_value"] == "0" && r["lo_parm_value"] == "0" && r["hi_parm_value"] == "40"));
}

/// FIELD holds A -> B (8 h each) and OFFICE holds D (4 h). The data date is Monday 13 Jan 2025; A is
/// complete from Monday 6 Jan 08:00 to Tuesday 7 Jan 17:00, two working days against an original day.
fn progressed(w: &mut sam_storage::Workspace) -> Session {
    let mut s = Session::new(new_document("THP", "Thresholds progress", "2025-01-13 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}));
    for (id, wbs, h) in [("A", "FIELD", 8), ("B", "FIELD", 8), ("D", "OFFICE", 4)] {
        task(&mut s, id, None, h, wbs);
    }
    command(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    command(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2025-01-06 08:00","actual_finish":"2025-01-07 17:00","remaining_duration_hours":0}));
    s.schedule().unwrap();
    s.save(w).unwrap();
    s
}

#[test]
fn duration_percent_of_original_counts_actual_working_time_on_the_activity_calendar() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("dur.db")).unwrap();
    let s = progressed(&mut w);
    // A worked 16 h on an 8 h original: 200 %. B and D have not started, so they have no value.
    let dur = json!({"id":"T-DUR","parameter":"duration_percent_of_original","upper":"150","detail":"activity","wbs_id":"ROOT","status":"enabled"});
    let report = th::report(&stage(&s, json!([save(dur.clone(), false), check()])).unwrap()).unwrap();
    let rows = report["newest"]["generated"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0]["provenance"]["activity_id"].as_str(), rows[0]["provenance"]["value_hours"].as_str(), rows[0]["provenance"]["unit"].as_str()), (Some("A"), Some("200"), Some("percent")));
    assert!(rows[0]["issue"]["title"].as_str().unwrap().starts_with("Duration % of Original 200 % (threshold T-DUR)"));
    let counts = &report["newest"]["record"]["thresholds"][0];
    assert_eq!((counts["activities_in_scope"].as_u64(), counts["without_value"].as_u64()), (Some(3), Some(2)));
    // The upper bound is inclusive; a bound just above the value generates nothing.
    let mut above = dur;
    above["upper"] = json!("200.01");
    let report = th::report(&stage(&s, json!([save(above, false), check()])).unwrap()).unwrap();
    assert!(report["newest"]["generated"].as_array().unwrap().is_empty());
    assert_eq!(report["newest"]["record"]["thresholds"][0]["within_bounds"], 1);
}

#[test]
fn wbs_detail_judges_each_element_as_a_whole_and_links_no_activity() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("wbs.db")).unwrap();
    let s = project(&mut w);
    // Lowest float beneath each element: ROOT and FIELD hold a zero-float chain, OFFICE holds D (20 h).
    let wbs_float = json!({"id":"T-WBS","parameter":"total_float_hours","lower":"0","detail":"wbs","wbs_id":"ROOT","status":"enabled"});
    let checked = stage(&s, json!([save(wbs_float.clone(), false), check()])).unwrap();
    let report = th::report(&checked).unwrap();
    let rows = report["newest"]["generated"].as_array().unwrap();
    let mut got: Vec<(String, String)> = rows.iter().map(|r| (r["provenance"]["wbs_id"].as_str().unwrap().to_owned(), r["provenance"]["value_hours"].as_str().unwrap().to_owned())).collect();
    got.sort();
    assert_eq!(got, vec![("FIELD".to_owned(), "0".to_owned()), ("ROOT".to_owned(), "0".to_owned())]);
    for row in rows {
        assert!(row["issue"]["activity_ids"].is_null() && row["provenance"]["activity_id"].is_null());
        assert_eq!(row["unchanged_since_generation"], json!(true));
        assert!(row["issue"]["description"].as_str().unwrap().contains("WBS element"));
    }
    // Counts are WBS elements: ROOT, FIELD and OFFICE are judged, OFFICE is within bounds.
    let counts = &report["newest"]["record"]["thresholds"][0];
    assert_eq!((counts["activities_in_scope"].as_u64(), counts["within_bounds"].as_u64()), (Some(3), Some(1)));
    // Undo removes exactly those issues; removing the threshold and undoing restores them.
    let undone = stage(&s, json!([save(wbs_float.clone(), false), check(), {"command":"undo_latest"}])).unwrap();
    assert!(issues(&undone).is_empty());
    let restored = stage(&s, json!([save(wbs_float, false), check(), {"command":"remove_threshold","id":"T-WBS"}, {"command":"undo_latest"}])).unwrap();
    assert_eq!(issues(&restored).len(), 2);
    let report = th::report(&restored).unwrap();
    assert!(report["generated"].as_array().unwrap().iter().all(|r| r["unchanged_since_generation"] == json!(true)));
}

#[test]
fn wbs_detail_sums_durations_over_the_elements_activities() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("wbsdur.db")).unwrap();
    let s = progressed(&mut w);
    // ROOT and FIELD each hold A (16 of 8 original hours: 200 %); OFFICE has nothing started.
    let dur = json!({"id":"T-WDUR","parameter":"duration_percent_of_original","upper":"150","detail":"wbs","wbs_id":"ROOT","status":"enabled"});
    let report = th::report(&stage(&s, json!([save(dur, false), check()])).unwrap()).unwrap();
    let rows = report["newest"]["generated"].as_array().unwrap();
    let mut ids: Vec<&str> = rows.iter().map(|r| r["provenance"]["wbs_id"].as_str().unwrap()).collect();
    ids.sort();
    assert_eq!(ids, ["FIELD", "ROOT"]);
    assert!(rows.iter().all(|r| r["provenance"]["value_hours"] == json!("200")));
    assert_eq!(report["newest"]["record"]["thresholds"][0]["without_value"], 1);
}
