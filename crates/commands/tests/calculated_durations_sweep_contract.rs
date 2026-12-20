//! A calculated XER export, swept over every public XER fixture the repository holds (round-3 H-C, finding S2: "94 of 331 public
//! XERs change original durations"). Each activity class has its rule, read from the files calculated
//! (the updprog-compat cases, calcfix2's expected.json and the compat-xml-25.12 exports):
//! - Task Dependent activities that are started or completed, and every milestone, keep their original duration through a Schedule.
//! - A Not Started Task Dependent activity changes it only where its Expected Finish stretched or shrank the Remaining Duration
//!; the Planned Duration then follows the Remaining one. An Expected Finish ahead of
//!   nothing (before the early start) changes nothing (compat-questions8 q8-alap-lag-zero A1210 keeps 10 h).
//! - WBS Summary (the span of its members), Level of Effort (the span of its ties) and Resource Dependent (the assignments' work
//!   over the crew's calendar) activities derive their original duration, so it may change; they are the only other classes.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn xer_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            xer_files(&path, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xer")) {
            out.push(path);
        }
    }
}

fn tasks(xer: &XerDocument) -> Vec<BTreeMap<String, String>> {
    xer.table("TASK")
.map(|t| t.rows.iter().map(|row| t.fields.iter().cloned().zip(row.iter().cloned()).collect()).collect())
.unwrap_or_default()
}

/// The file imported, scheduled and exported calculated; None where SAM refuses the file at some step (not this sweep's subject).
fn calculated(tag: usize, bytes: &[u8]) -> Option<(XerDocument, XerDocument)> {
    let dir = std::env::temp_dir().join(format!("sam-calc-sweep-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let result = (|| -> Option<(XerDocument, XerDocument)> {
        let file = dir.join("input.xer");
        std::fs::write(&file, bytes).ok()?;
        let context: sam_exchange::project_import::ImportContext = serde_json::from_value(serde_json::json!({
            "automatic_scheduling": false, "level_during_scheduling": false,
            "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": false
        }))
.ok()?;
        let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context).ok()?;
        let mut store = Workspace::create(&dir.join("workspace.db")).ok()?;
        sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).ok()?;
        let id = previews.first()?.document.input.project.id.clone();
        let mut session = Session::open(&store, &id).ok()?;
        session.schedule().ok()?;
        session.save(&mut store).ok()?;
        let session = Session::open(&store, &id).ok()?;
        let out = dir.join("out.xer");
        let preview = session.preview_xer_export(&out, "2027-03-01", "USD", None, Mode::Calculated).ok()?;
        session.commit_xer_export(&out, "2027-03-01", "USD", None, Mode::Calculated, &preview.approval_sha256).ok()?;
        let exported = std::fs::read(&out).ok()?;
        Some((XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).ok()?, XerDocument::parse(exported, TextEncoding::Windows1252).ok()?))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn hours(row: &BTreeMap<String, String>, field: &str) -> f64 {
    row.get(field).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

#[test]
fn original_durations_follow_their_activity_class_across_every_public_xer() {
    let mut files = Vec::new();
    for root in ["commands", "exchange"] {
        xer_files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(root).join("tests").join("fixtures"), &mut files);
    }
    assert!(!files.is_empty(), "no public XER fixtures found");
    let (mut swept, mut derived_changes, mut expected_finish_changes) = (0usize, 0usize, 0usize);
    let mut broken = Vec::new();
    for (n, path) in files.iter().enumerate() {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Some((before, after)) = calculated(n, &bytes) else { continue };
        let (before, after) = (tasks(&before), tasks(&after));
        let mut codes = std::collections::BTreeSet::new();
        if !before.iter().all(|r| codes.insert(r["task_code"].clone())) {
            continue; // two projects share activity codes: rows cannot be paired by code
        }
        swept += 1;
        let after: BTreeMap<_, _> = after.into_iter().map(|r| (r["task_code"].clone(), r)).collect();
        for row in &before {
            let Some(out) = after.get(&row["task_code"]) else { continue };
            if (hours(row, "target_drtn_hr_cnt") - hours(out, "target_drtn_hr_cnt")).abs() < 1e-9 {
                continue;
            }
            let (kind, status) = (row["task_type"].as_str(), row["status_code"].as_str());
            let name = format!("{} {}", path.display(), row["task_code"]);
            match (kind, status) {
                ("TT_WBS" | "TT_LOE" | "TT_Rsrc", _) => derived_changes += 1,
                ("TT_Task", "TK_NotStart") => {
                    expected_finish_changes += 1;
                    if row.get("expect_end_date").is_none_or(|e| e.is_empty()) {
                        broken.push(format!("{name}: a not started Task Dependent duration changed with no Expected Finish"));
                    }
                    if (hours(out, "target_drtn_hr_cnt") - hours(out, "remain_drtn_hr_cnt")).abs() >= 1e-9 {
                        broken.push(format!("{name}: Planned Duration does not follow Remaining"));
                    }
                }
                _ => broken.push(format!("{name}: a {kind} {status} activity's original duration changed")),
            }
        }
    }
    assert!(swept >= 100, "only {swept} public files could be swept");
    assert!(derived_changes > 0 && expected_finish_changes > 0, "the sweep met no derived or Expected Finish case");
    assert!(broken.is_empty(), "{} class rule breaks:\n{}", broken.len(), broken.join("\n"));
}
