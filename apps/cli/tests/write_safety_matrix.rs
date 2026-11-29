// H5, the write-safety matrix on the standalone SQLite store. For every
// durable reviewed family with a standalone Preview/Commit pair, through the real `sam-scheduler` binary:
//   preview-commit-reopen  Preview writes nothing and is repeatable; Commit saves exactly the Preview; a fresh read
//                          equals the Preview's and the Commit's state (or the fixture's own read, for data kept
//                          outside project state).
//   result-mismatch        Commit with another approval: refused, zero writes.
//   stale-revision         another writer moves the head after Preview (or, for workspace-level data, the same
//                          approved Commit lands first and is sent again): Commit refused, zero writes.
//   lost-permission        another actor takes the project's exclusive lock after Preview (the standalone file's
//                          only write right, a SAM rule; the standard behaviour has no equivalent): Commit refused, zero writes.
// Zero writes is the whole file: SHA-256 of the database file and any -wal beside it, unchanged across the refusal.
// One test per family and case, named <family>::<case> in this test binary (family and case with `_` for `-`);
// tools/testing_round/h5_write_safety.py maps them to the matrix cells. The requests are the shared fixtures in
// test-support/write_safety/ (format in its README.md).
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
#[allow(dead_code)]
mod write_safety { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/write_safety.rs")); }

use sam_storage::{locks::LockKind, Workspace};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};
use write_safety::{Bindings, Case};

/// The actor every CLI call runs as; the lost-permission case gives the lock to someone else.
const WRITER: &str = "h5-writer";
const OTHER_HOLDER: &str = "h5-other-holder";

/// Run the binary with the section's prefix (default `workspace`) before the bound words.
fn cli(section: &Value, args: &[String]) -> (i32, String, String) {
    let prefix: Vec<String> = match section.get("prefix") {
        Some(Value::Array(words)) => words.iter().map(|w| w.as_str().unwrap_or_default().to_string()).collect(),
        _ => vec!["workspace".to_string()],
    };
    let out = Command::new(env!("CARGO_BIN_EXE_sam-scheduler"))
.args(&prefix).args(args).env("SAM_ACTOR", WRITER).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Every byte SQLite keeps for the workspace: the file and its write-ahead log when one is left beside it. An empty
/// -wal holds no frames, as an absent one does: SQLite removes it when the last read-write connection closes, so a
/// refused command's clean close is not a write.
fn fingerprint(db: &Path) -> String {
    let mut hash = Sha256::new();
    for suffix in ["", "-wal"] {
        let path = format!("{}{suffix}", db.display());
        match fs::read(&path) {
            Ok(bytes) if suffix == "-wal" && bytes.is_empty() => {}
            Ok(bytes) => { hash.update(suffix.as_bytes()); hash.update((bytes.len() as u64).to_le_bytes()); hash.update(&bytes); }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => panic!("read {path}: {e}"),
        }
    }
    format!("{:x}", hash.finalize())
}

/// Each project's stored head and state, read by a fresh connection.
fn heads(db: &Path, ids: &[String]) -> Vec<(i64, Value)> {
    let store = Workspace::open_read_only(db).unwrap();
    ids.iter().map(|id| {
        let record = store.load(id).unwrap_or_else(|e| panic!("load {id}: {e}"));
        (record.revision, serde_json::to_value(&record.state).unwrap())
    }).collect()
}

fn parse(family: &str, what: &str, text: &str) -> Value {
    serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("{family}: {what} printed no JSON ({e}): {text}"))
}

/// The value a fixture read (`revision` or `reopen`: argv plus pointer) prints.
fn read_value(family: &str, section: &Value, spec: &Value, bindings: &Bindings) -> Value {
    let argv = write_safety::argv(&spec["argv"], bindings);
    let (code, out, err) = cli(section, &argv);
    assert_eq!(code, 0, "{family}: read {argv:?} refused: {err}");
    let printed = parse(family, "the read", &out);
    let pointer = spec.get("pointer").and_then(Value::as_str).unwrap_or("");
    printed.pointer(pointer).cloned().unwrap_or_else(|| panic!("{family}: the read printed nothing at {pointer}: {printed}"))
}

fn run(fixture_text: &str, case: Case) {
    let fx = write_safety::fixture(fixture_text);
    let family = fx.family.clone();
    let section = fx.store("sqlite").clone();
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("h5.db");
    {
        let mut store = Workspace::create(&db).unwrap();
        for state in fx.seeded_states() {
            store.save(0, &state).unwrap_or_else(|e| panic!("{family}: store the seeded project: {e}"));
        }
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let request_file = temp.path().join("request.json");
    let before = heads(&db, &fx.projects);
    let mut bindings = Bindings {
        ids: fx.projects.clone(),
        revisions: before.iter().map(|(revision, _)| *revision).collect(),
        db: Some(db.display().to_string()),
        request_file: Some(request_file.display().to_string()),
        repo: Some(repo.display().to_string()),
        temp: Some(temp.path().display().to_string()),
..Bindings::default()
    };
    for (name, source) in &fx.files {
        let source = write_safety::bind(&Value::String(source.clone()), &bindings);
        fs::copy(source.as_str().unwrap(), temp.path().join(name)).unwrap_or_else(|e| panic!("{family}: copy {source} for {name}: {e}"));
    }
    if let Some(spec) = &fx.revision {
        let value = read_value(&family, &section, spec, &bindings);
        bindings.revision = Some(value.as_i64().unwrap_or_else(|| panic!("{family}: the revision read is not a number: {value}")));
    }
    let request = write_safety::bind(&fx.request, &bindings);
    fs::write(&request_file, serde_json::to_vec(&request).unwrap()).unwrap();
    bindings.request = Some(request);

    // Preview: succeeds, writes nothing, and gives the same approval twice.
    let untouched = fingerprint(&db);
    let preview_argv = write_safety::argv(&section["preview"], &bindings);
    let (code, out, err) = cli(&section, &preview_argv);
    assert_eq!(code, 0, "{family}: Preview refused: {err}");
    let preview = parse(&family, "Preview", &out);
    assert_eq!(fingerprint(&db), untouched, "{family}: a Preview wrote to the workspace");
    let sha = write_safety::approval(&section, &preview);
    let (code, again, err) = cli(&section, &preview_argv);
    assert_eq!(code, 0, "{family}: the second Preview refused: {err}");
    assert_eq!(fingerprint(&db), untouched, "{family}: the second Preview wrote to the workspace");
    if fx.preview_repeatable {
        assert_eq!(write_safety::approval(&section, &parse(&family, "Preview", &again)), sha, "{family}: the same Preview gave another approval");
    }
    bindings.preview = Some(preview.clone());

    let commit = |sha: &str| {
        let bound = Bindings { sha: Some(sha.to_string()), ..bindings.clone() };
        cli(&section, &write_safety::argv(&section["commit"], &bound))
    };
    let refused = |what: &str, result: (i32, String, String), expected_fingerprint: &str, expected_heads: &[(i64, Value)]| {
        let (code, out, err) = result;
        assert_ne!(code, 0, "{family}: Commit after {what} was not refused: {out}");
        assert!(!err.trim().is_empty(), "{family}: Commit after {what} refused without saying why");
        assert_eq!(fingerprint(&db), expected_fingerprint, "{family}: Commit after {what} wrote to the workspace ({err})");
        assert_eq!(heads(&db, &fx.projects), expected_heads, "{family}: Commit after {what} changed a stored head");
    };

    match case {
        Case::PreviewCommitReopen => {
            let read_before = fx.reopen.as_ref().filter(|spec| spec.get("preview").is_none() && spec.get("status").and_then(Value::as_u64).unwrap_or(200) == 200)
.map(|spec| read_value(&family, &section, spec, &bindings));
            let (code, out, err) = commit(&sha);
            assert_eq!(code, 0, "{family}: Commit of the approved Preview refused: {err}");
            assert_ne!(fingerprint(&db), untouched, "{family}: Commit wrote nothing");
            if !fx.project_unchanged && !fx.projects.is_empty() {
                // A Commit that retires later projects by design (a baseline conversion's source) leaves each one
                // unloadable, and only the other projects' heads are compared, as the PostgreSQL matrix does.
                for id in &fx.retired_by_commit {
                    assert!(Workspace::open_read_only(&db).unwrap().load(id).is_err(), "{family}: {id} still loads after the Commit retired it");
                }
                let kept: Vec<String> = fx.projects.iter().filter(|id| !fx.retired_by_commit.contains(id)).cloned().collect();
                let before: Vec<(i64, Value)> = fx.projects.iter().zip(&before)
.filter(|(id, _)| !fx.retired_by_commit.contains(id)).map(|(_, head)| head.clone()).collect();
                let after = heads(&db, &kept);
                assert_eq!(after[0].0, before[0].0 + 1, "{family}: Commit did not save exactly one new revision");
                for ((revision, _), (old, _)) in after.iter().zip(&before) {
                    assert!(*revision == *old || *revision == old + 1, "{family}: a project moved by more than one revision");
                }
                if let Some(state) = write_safety::at(&section, "state", &preview) {
                    write_safety::assert_same_state(&family, "the Preview's state", state, &after[0].1);
                }
                if let Ok(printed) = serde_json::from_str::<Value>(out.trim()) {
                    if let Some(state) = printed.pointer("/state").or_else(|| printed.pointer("/project/state")) {
                        write_safety::assert_same_state(&family, "the Commit's state", state, &after[0].1);
                    }
                }
                // A fresh process reads the same head back (the `show` route, not this test's connection).
                let (code, shown, err) = cli(&serde_json::json!({}), &["show".into(), db.display().to_string(), fx.projects[0].clone()]);
                assert_eq!(code, 0, "{family}: show after Commit: {err}");
                assert_eq!(parse(&family, "show", &shown)["revision"], serde_json::json!(after[0].0), "{family}: show reads another revision");
            }
            if let Some(spec) = &fx.reopen {
                let read = read_value(&family, &section, spec, &bindings);
                match (spec.get("preview").and_then(Value::as_str), read_before) {
                    (Some(pointer), _) => {
                        let previewed = preview.pointer(pointer).unwrap_or_else(|| panic!("{family}: the Preview has nothing at {pointer}"));
                        write_safety::assert_same_state(&family, "the Preview's value", previewed, &read);
                    }
                    (None, Some(old)) => assert_ne!(read, old, "{family}: the read after Commit shows no change"),
                    (None, None) => {}
                }
            }
        }
        Case::ResultMismatch => {
            let result = commit(&write_safety::wrong_approval(&sha));
            refused("a different approval", result, &untouched, &before);
        }
        Case::StaleRevision => {
            if fx.stale == "commit-twice" {
                let (code, _, err) = commit(&sha);
                assert_eq!(code, 0, "{family}: the first Commit of the approved Preview refused: {err}");
            } else {
                let mut store = Workspace::open(&db).unwrap();
                let current = store.load(&fx.projects[0]).unwrap();
                let moved = write_safety::moved_state(current.state, current.revision);
                store.save(current.revision, &moved).unwrap_or_else(|e| panic!("{family}: move the head: {e}"));
            }
            let moved_fingerprint = fingerprint(&db);
            assert_ne!(moved_fingerprint, untouched, "{family}: nothing moved before the stale Commit");
            let moved_heads = heads(&db, &fx.projects);
            let result = commit(&sha);
            refused("a stale revision", result, &moved_fingerprint, &moved_heads);
        }
        Case::LostPermission => {
            assert!(!fx.projects.is_empty(), "{family}: a standalone write right is a project lock; this family has no project");
            {
                let mut store = Workspace::open(&db).unwrap();
                for id in &fx.projects {
                    store.take_project_lock(id, LockKind::Exclusive, OTHER_HOLDER).unwrap_or_else(|e| panic!("{family}: lock {id}: {e}"));
                }
            }
            let locked_fingerprint = fingerprint(&db);
            let locked_heads = heads(&db, &fx.projects);
            assert_eq!(locked_heads, before);
            let result = commit(&sha);
            refused("a lost write right", result, &locked_fingerprint, &locked_heads);
        }
    }
}

/// One test per family and listed case; the families are the fixtures with a `sqlite` section. A case left out of a
/// family's list is reported missing by h5_write_safety.py with the fixture's `not_applicable` reason.
macro_rules! h5_sqlite {
    ($($family:ident => $file:literal [$($case:ident),* $(,)?]),* $(,)?) => { $(
        #[allow(non_snake_case)]
        mod $family {
            const FIXTURE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/write_safety/", $file));
            $( #[test] fn $case() { super::run(FIXTURE, super::Case::from_test_name(stringify!($case))) } )*
        }
)* };
}

h5_sqlite! {
    activity_codes => "activity-codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    activity_network => "activity-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    activity_udfs => "activity-udfs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    baseline_conversion => "baseline-conversion.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    baseline_maintenance => "baseline-maintenance.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    calendars => "calendars.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    codes => "codes.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    controls_network => "controls-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    cost_network => "cost-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    enterprise_codes => "enterprise-codes.json" [preview_commit_reopen, result_mismatch, stale_revision],
    finance_network => "finance-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    global_calendar => "global-calendar.json" [preview_commit_reopen, result_mismatch, stale_revision],
    global_change => "global-change.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    global_names => "global-names.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_conversion => "group-conversion.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_options => "group-options.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    group_schedule => "group-schedule.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    new => "new.json" [preview_commit_reopen, result_mismatch, stale_revision],
    new_project => "new-project.json" [preview_commit_reopen, result_mismatch, stale_revision],
    planner_profiles => "planner-profiles.json" [preview_commit_reopen, result_mismatch, stale_revision],
    reflection => "reflection.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    remove_issue => "remove-issue.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    remove_note => "remove-note.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    remove_step => "remove-step.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_availability => "resource-availability.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_distribution => "resource-distribution.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    resource_network => "resource-network.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    risks => "risks.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    save_issue => "save-issue.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    save_layout => "save-layout.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    save_note => "save-note.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    save_report => "save-report.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    save_step => "save-step.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    schedule => "schedule.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    summary => "summary.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    thresholds => "thresholds.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    udfs => "udfs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    user_preferences => "user-preferences.json" [preview_commit_reopen, result_mismatch, stale_revision],
    wbs => "wbs.json" [preview_commit_reopen, result_mismatch, stale_revision, lost_permission],
    xer => "xer.json" [preview_commit_reopen, result_mismatch, stale_revision],
}
