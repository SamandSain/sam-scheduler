//! r38: what the command line says at its edges. `version` and `--version` print the version; a wrong command
//! prints only its own usage; a second import of a stored project names the command that chooses Replace or Create New; a
//! missing file, a file that is not JSON and an unknown project each say which and what to do. Invented data only.
//! Written, not run; tested at the end of the build.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session};
use std::path::Path;
use std::process::Command as Process;

const CTX: &str = r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}"#;

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Process::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

fn write_xer(file: &str, id: &str) {
    let mut session = Session::new(sam_commands::new_document(id, "Edge case", "2026-11-09 08:00").unwrap()).unwrap();
    session
.execute(Command::UpsertActivity { previous_id: None, id: "A1000".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 })
.unwrap();
    let xer = sam_exchange::project_export::export(session.document(), "2026-11-07", "CAD").unwrap().bytes;
    std::fs::write(file, xer).unwrap();
}

#[test]
fn version_and_dash_dash_version_print_the_programs_version() {
    for word in ["version", "--version"] {
        let (code, out, _) = run(&[word]);
        assert_eq!(code, 0, "{word}");
        assert_eq!(out.trim(), format!("sam-scheduler {}", env!("CARGO_PKG_VERSION")), "{word}");
    }
    assert!(run(&["help"]).1.contains("version"), "the overview names the version command");
}

#[test]
fn a_wrong_command_prints_only_its_own_usage_and_where_to_see_all() {
    let (code, _, err) = run(&["workspace", "export-xer"]);
    assert_eq!(code, 2);
    assert!(err.lines().count() < 25, "short, not the whole help: {} lines", err.lines().count());
    assert!(err.contains("workspace export-xer DB"), "{err}");
    assert!(err.contains("help all"), "{err}");
    let (code, _, err) = run(&["frobnicate"]);
    assert_eq!(code, 2);
    assert!(err.lines().count() < 6, "{err}");
    assert!(err.contains("frobnicate") && err.contains("is not a command"), "{err}");
    let (code, _, err) = run(&["workspace", "no-such-step"]);
    assert_eq!(code, 2);
    assert!(err.lines().count() < 6 && err.contains("help all"), "{err}");
}

#[test]
fn a_second_import_of_a_stored_project_names_the_command_that_chooses() {
    let dir = test_temp::TempDir::new();
    let (db, xer, ctx) = (path(dir.path(), "w.db"), path(dir.path(), "a.xer"), path(dir.path(), "ctx.json"));
    std::fs::write(&ctx, CTX).unwrap();
    write_xer(&xer, "EDGE-1");
    assert_eq!(run(&["workspace", "create", &db]).0, 0);
    let (code, preview, err) = run(&["workspace", "import-xer", &db, &xer, "windows1252", &ctx]);
    assert_eq!(code, 0, "{err}");
    let sha = serde_json::from_str::<serde_json::Value>(&preview).unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    let (code, _, err) = run(&["workspace", "import-xer", &db, &xer, "windows1252", &ctx, &sha]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(&["workspace", "import-xer", &db, &xer, "windows1252", &ctx]);
    assert_eq!(code, 2);
    assert!(err.contains("import-xer-actions") && err.contains("replace") && err.contains("create_new"), "{err}");
    let all = run(&["help", "all"]).1;
    assert!(all.contains("import-xer-actions DB XER ENCODING CONTEXT_JSON CHOICES_JSON"), "help names the command");
    assert!(all.contains("create_new") && all.contains("\"replace\""), "help describes CHOICES_JSON with an example");
}

#[test]
fn messages_name_the_file_and_the_project() {
    let dir = test_temp::TempDir::new();
    let (db, ctx, bad) = (path(dir.path(), "w.db"), path(dir.path(), "ctx.json"), path(dir.path(), "bad.json"));
    std::fs::write(&ctx, CTX).unwrap();
    std::fs::write(&bad, "this is not json").unwrap();
    assert_eq!(run(&["workspace", "create", &db]).0, 0);
    // A missing file is named.
    let missing = path(dir.path(), "nothing-here.xer");
    let (code, _, err) = run(&["workspace", "preview-xer", &missing, "windows1252", &ctx]);
    assert_eq!(code, 2);
    assert!(err.contains("nothing-here.xer") && err.contains("was not found"), "{err}");
    // A context file that is not JSON is named and called what it is.
    let xer = path(dir.path(), "a.xer");
    write_xer(&xer, "EDGE-2");
    let (code, _, err) = run(&["workspace", "preview-xer", &xer, "windows1252", &bad]);
    assert_eq!(code, 2);
    assert!(err.contains("bad.json") && err.contains("is not valid JSON"), "{err}");
    // An unknown project says so and lists the IDs the workspace holds.
    let (code, preview, err) = run(&["workspace", "import-xer", &db, &xer, "windows1252", &ctx]);
    assert_eq!(code, 0, "{err}");
    let sha = serde_json::from_str::<serde_json::Value>(&preview).unwrap()["preview_sha256"].as_str().unwrap().to_owned();
    assert_eq!(run(&["workspace", "import-xer", &db, &xer, "windows1252", &ctx, &sha]).0, 0);
    let (code, _, err) = run(&["workspace", "source-report", &db, "NOPE"]);
    assert_eq!(code, 2);
    assert!(err.contains("no project with the ID NOPE") && err.contains("EDGE-2"), "{err}");
    assert!(!err.contains("Query returned no rows"), "{err}");
}
