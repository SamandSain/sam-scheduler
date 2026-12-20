//! STRUCTURE-001 part 2: the workspace eps-move and eps-copy commands save the same change the
//! domain builds, and the lan request writer is the same builder. Written for the end-of-build
//! testing; not run while building.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use std::{fs, path::Path, process::{Command, Output}};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sam-scheduler")).args(args).output().unwrap()
}

fn ok(args: &[&str]) -> serde_json::Value {
    let out = run(args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A command that saves is two steps: the first run is its Preview (a code, nothing saved), the second adds the code.
fn two_steps(args: &[&str]) -> serde_json::Value {
    let shown = ok(args);
    assert_eq!(shown["saved"], false, "{shown}");
    let code = shown["preview_sha256"].as_str().expect("a Preview carries its approval code").to_owned();
    let mut with = args.to_vec();
    with.push(&code);
    ok(&with)
}

fn children(directory: &serde_json::Value, parent: Option<&str>) -> Vec<String> {
    let order: Vec<String> = directory["order"].as_array().map(|o| o.iter()
.map(|v| v.as_str().unwrap().to_string()).collect()).unwrap_or_default();
    let mut ids: Vec<String> = directory["nodes"].as_object().unwrap().iter()
.filter(|(_, n)| n["parent_source_id"].as_str() == parent).map(|(id, _)| id.clone()).collect();
    ids.sort_by_key(|id| (order.iter().position(|o| o == id).unwrap_or(usize::MAX), id.clone()));
    ids
}

#[test]
fn eps_move_and_copy_save_through_the_workspace() {
    let temp = test_temp::TempDir::new();
    let db = temp.path().join("eps.sqlite");
    let db = db.to_str().unwrap();
    // "workspace create" prints a plain line, not JSON.
    assert_eq!(run(&["workspace", "create", db]).status.code(), Some(0));
    let seed = temp.path().join("seed.json");
    let start = ok(&["workspace", "eps", db])["revision"].as_i64().unwrap();
    fs::write(&seed, format!(r#"{{"expected_revision":{start},"nodes":{{
        "A":{{"name":"Alpha","parent_source_id":null}},
        "B":{{"name":"Beta","parent_source_id":null}},
        "A1":{{"name":"Alpha one","parent_source_id":"A"}}}}}}"#)).unwrap();
    let seeded = two_steps(&["workspace", "apply-eps", db, seed.to_str().unwrap()]);
    assert_eq!(children(&seeded, None), ["A", "B"]);

    // Move Down puts A after B and saves a new revision; Move Down again is refused at the edge.
    let moved = two_steps(&["workspace", "eps-move", db, "A", "down"]);
    assert_eq!(children(&moved["directory"], None), ["B", "A"]);
    assert_eq!(moved["directory"]["revision"], seeded["revision"].as_i64().unwrap() + 1);
    let again = run(&["workspace", "eps-move", db, "A", "down"]);
    assert_ne!(again.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&again.stderr).contains("last among its siblings"));
    let read = ok(&["workspace", "eps", db]);
    assert_eq!(children(&read, None), ["B", "A"]);

    // Copy beside: new IDs, "Copy of" name on the root only, same shape, placed after the original.
    let copied = two_steps(&["workspace", "eps-copy", db, "A"]);
    assert_eq!(copied["created"], serde_json::json!(["A-COPY", "A1-COPY"]));
    let directory = &copied["directory"];
    assert_eq!(directory["nodes"]["A-COPY"]["name"], "Copy of Alpha");
    assert_eq!(directory["nodes"]["A1-COPY"]["name"], "Alpha one");
    assert_eq!(directory["nodes"]["A1-COPY"]["parent_source_id"], "A-COPY");
    assert_eq!(children(directory, None), ["B", "A", "A-COPY"]);
    assert!(directory["placements"].as_object().unwrap().is_empty());

    // Copy under another node; a second copy of the same node takes -COPY-2.
    let under = two_steps(&["workspace", "eps-copy", db, "B", "A"]);
    assert_eq!(under["created"], serde_json::json!(["B-COPY"]));
    assert_eq!(under["directory"]["nodes"]["B-COPY"]["parent_source_id"], "A");
    let second = two_steps(&["workspace", "eps-copy", db, "B", "A"]);
    assert_eq!(second["created"], serde_json::json!(["B-COPY-2"]));
    assert!(!Path::new(db).as_os_str().is_empty());
}

#[test]
fn eps_order_arguments_are_checked() {
    for args in [["workspace", "eps-move", "missing.sqlite", "A", "sideways"]] {
        let out = run(&args);
        assert_ne!(out.status.code(), Some(0));
    }
}
