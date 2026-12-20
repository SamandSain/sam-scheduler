// integration1, administration area, command-line rows: the standalone project-access commands (`sam-scheduler access`)
// through the real binary on a SQLite workspace, with two actors (SAM_ACTOR=ann and bob). Written; run
// once at the end. Each test names its row in a
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

use sam_storage::Workspace;
use std::{fs, path::Path, process::Command};

const PROJECT: &str = "ESCLI";

fn access(actor: &str, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).arg("access").args(args).env("SAM_ACTOR", actor).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn ok(actor: &str, args: &[&str]) -> String {
    let (code, out, err) = access(actor, args);
    assert_eq!(code, 0, "access {args:?} as {actor} refused: {err}{out}");
    out
}

fn refused(actor: &str, args: &[&str]) -> String {
    let (code, out, err) = access(actor, args);
    assert_ne!(code, 0, "access {args:?} as {actor} was accepted: {out}");
    format!("{err}{out}")
}

/// changes a lock, a check-out or a check-in is a Preview first).
fn code_in(preview: &str) -> String {
    let at = preview.find("approval_code").unwrap_or_else(|| panic!("no approval_code in: {preview}")) + "approval_code".len();
    let after = &preview[at..];
    let start = after.find(|c: char| c.is_ascii_hexdigit()).unwrap();
    let code: String = after[start..].chars().take_while(char::is_ascii_hexdigit).collect();
    assert_eq!(code.len(), 64, "the printed approval is a SHA-256: {preview}");
    code
}

/// An access command's two steps: the Preview, then the same command with --approve and its code.
fn approved(actor: &str, args: &[&str]) -> String {
    let preview = ok(actor, args);
    let code = code_in(&preview);
    let mut with = args.to_vec();
    with.extend(["--approve", code.as_str()]);
    ok(actor, &with)
}

fn workspace(dir: &Path) -> String {
    let db = dir.join("es.db");
    let mut store = Workspace::create(&db).unwrap();
    let session = sam_commands::Session::new(sam_commands::new_document(PROJECT, "Endsuite CLI project", "2027-01-04 08:00").unwrap()).unwrap();
    store.save(0, session.state()).unwrap();
    db.display().to_string()
}

fn fingerprint(db: &str) -> Vec<u8> { fs::read(db).unwrap() }

/// Exclusive access on the command line: free, taken by ann, bob refused (take, release) while status says who
/// holds it, ann releases, bob takes, and a break by another actor ends it; refusals leave the file unchanged.
#[test]
fn integration_administration_004_sam_access_ui() {
    let temp = test_temp::TempDir::new();
    let db = workspace(temp.path());
    assert!(ok("ann", &["status", &db, PROJECT]).contains("open to everyone"));
    let taken = approved("ann", &["take-exclusive", &db, PROJECT]);
    assert!(taken.contains("ann"), "{taken}");
    let held = fingerprint(&db);
    let message = refused("bob", &["take-exclusive", &db, PROJECT]);
    assert!(message.contains("ann"), "the refusal does not name the holder: {message}");
    refused("bob", &["release", &db, PROJECT]);
    assert!(fingerprint(&db) == held, "a refused access command wrote to the workspace");
    let status = ok("bob", &["status", &db, PROJECT]);
    assert!(status.contains("ann"), "status does not name the holder: {status}");
    let released = approved("ann", &["release", &db, PROJECT]);
    assert!(released.contains("Released"), "{released}");
    assert!(ok("bob", &["status", &db, PROJECT]).contains("open to everyone"));
    approved("bob", &["take-exclusive", &db, PROJECT]);
    let broken = approved("ann", &["break", &db, PROJECT]);
    assert!(broken.contains("Broke the lock") && broken.contains("bob"), "{broken}");
    assert!(ok("ann", &["status", &db, PROJECT]).contains("open to everyone"));
}

/// Check-out and check-in on the command line: Preview first (nothing written, an approval printed), a wrong
/// approval refused, the exact approval writes the copy and locks the project, another actor is refused, check-in
/// with its own approval frees the project.
#[test]
fn integration_administration_005_sam_checkout_ui() {
    let temp = test_temp::TempDir::new();
    let db = workspace(temp.path());
    let copy = temp.path().join("work.json").display().to_string();
    let untouched = fingerprint(&db);
    let preview = ok("ann", &["check-out", &db, PROJECT, &copy]);
    assert!(preview.contains("approval_code"), "{preview}");
    assert!(fingerprint(&db) == untouched, "the check-out Preview wrote to the workspace");
    assert!(!Path::new(&copy).exists(), "the check-out Preview wrote the copy");
    let sha = code_in(&preview);
    refused("ann", &["check-out", &db, PROJECT, &copy, "--approve", &"0".repeat(64)]);
    assert!(fingerprint(&db) == untouched, "a wrong approval wrote to the workspace");
    let out = ok("ann", &["check-out", &db, PROJECT, &copy, "--approve", &sha]);
    assert!(out.contains("Checked out"), "{out}");
    assert!(Path::new(&copy).exists(), "the editable copy was not written");
    let status = ok("bob", &["status", &db, PROJECT]);
    assert!(status.contains("ann"), "{status}");
    refused("bob", &["take-exclusive", &db, PROJECT]);
    let held = fingerprint(&db);
    let in_preview = ok("ann", &["check-in", &db, &copy]);
    assert!(in_preview.contains("approval_code"), "{in_preview}");
    assert!(fingerprint(&db) == held, "the check-in Preview wrote to the workspace");
    let in_sha = code_in(&in_preview);
    refused("bob", &["check-in", &db, &copy, "--approve", &in_sha]);
    let done = ok("ann", &["check-in", &db, &copy, "--approve", &in_sha]);
    assert!(done.contains("Checked in"), "{done}");
    assert!(ok("bob", &["status", &db, PROJECT]).contains("open to everyone"), "check-in did not free the project");
}
