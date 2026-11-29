#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, new_document};
use sam_domain::project_issues::{IssueStatus, ProjectIssue};
use serde_json::json;

fn row(id: &str) -> ProjectIssue {
    ProjectIssue {
        id: id.into(),
        title: "Access".into(),
        description: "Check gate".into(),
        status: IssueStatus::Open,
            owner_resource_id: None, priority: Default::default(), activity_ids: vec![], identified_by: None, date_identified: None, tracking: Default::default(),
    }
}

#[test]
fn issue_commands_are_guarded_and_atomic() {
    let doc = new_document("ISSDEV", "Development", "2150-01-01 08:00").unwrap();
    let input = json!(doc.input);
    let mut session = Session::new(doc.clone()).unwrap();
    session
.execute(Command::SaveIssue {
            issue: row("A"),
            replace: false,
        })
.unwrap();
    let saved = session.document().project_issues.clone();
    assert!(
        session
.execute(Command::SaveIssue {
                issue: row("a"),
                replace: false
            })
.is_err()
);
    assert_eq!(session.document().project_issues, saved);
    assert_eq!(json!(session.document().input), input);
    assert!(session.undo());
    assert!(session.document().project_issues.is_empty());
    assert!(session.redo());
    assert_eq!(session.document().project_issues, saved);

    let mut opaque = doc;
    let future = json!({"kind":"future", "payload": 7});
    opaque.project_issues.push(future.clone());
    let mut session = Session::new(opaque).unwrap();
    assert!(
        session
.execute(Command::SaveIssue {
                issue: row("A"),
                replace: false
            })
.is_err()
);
    assert_eq!(session.document().project_issues, vec![future]);
    let mut invalid = session.document().clone();
    invalid.project_issues = vec![
        json!({"kind":"sam_project_issue_v1", "id":"A", "title":"Access", "description":"", "status":"open", "future":true}),
    ];
    assert!(Session::new(invalid).is_err());
}

#[test]
fn source_and_storage_guards() {
    let mut doc = new_document("ISSSTORE", "Development", "2150-01-01 08:00").unwrap();
    let bytes = b"retained source".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf-8".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    // An imported project's issues are edited like any other: they are typed from its file.
    assert!(sam_domain::project_issues::edit_document(&doc).is_ok());
    doc.project_issues
.push(sam_domain::project_issues::write_record(&row("A")).unwrap());
    assert!(sam_domain::project_issues::validate_document(&doc).is_ok());
    assert_eq!(doc.source_xer.unwrap().bytes, bytes);

    let _test_temp = test_temp::TempDir::new();
    let path = _test_temp.path()

.join(format!(
            "development-{}.db",
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut store = sam_storage::Workspace::create(&path).unwrap();
    let mut session =
        Session::new(new_document("ISSSTORE", "Development", "2150-01-01 08:00").unwrap()).unwrap();
    session
.execute(Command::SaveIssue {
            issue: row("A"),
            replace: false,
        })
.unwrap();
    let xer = path.with_extension("xer");
    // Issues are written as PROJISSU rows.
    assert!(session.export_xer(&xer, "2150-01-01", "USD").is_ok());
    assert!(xer.exists());
    session.save(&mut store).unwrap();
    assert_eq!(
        Session::open(&store, "ISSSTORE")
.unwrap()
.document()
.project_issues,
        session.document().project_issues
);
}

#[test]
fn reserved_issue_consumer_stale_backup_undo_and_reopen() {
    let _test_temp = test_temp::TempDir::new();
    let dir = _test_temp.path()

.join(format!(
            "reserved-{}",
            std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    std::fs::create_dir(&dir).unwrap();
    let mut store = sam_storage::Workspace::create(&dir.join("workspace.db")).unwrap();
    let mut s =
        Session::new(new_document("ISSRES70", "Reserved consumer", "2149-03-08 08:00").unwrap())
.unwrap();
    s.save(&mut store).unwrap();
    let backup = dir.join("backup.db");
    store.backup(&backup).unwrap();
    let backup_bytes = std::fs::read(&backup).unwrap();
    let mut stale = Session::open(&store, "ISSRES70").unwrap();
    // Setup: this stale session replays the family edit to prove the revision conflict; the generic route no longer admits it.
    stale.allow_direct_family_editing();
    let original = s.document().clone();
    let first = ProjectIssue {
        id: "GATE-7".into(),
        title: "Gate access".into(),
        description: "First line\nSecond line".into(),
        status: IssueStatus::Open,
            owner_resource_id: None, priority: Default::default(), activity_ids: vec![], identified_by: None, date_identified: None, tracking: Default::default(),
    };
    let second = ProjectIssue {
        id: "RISK-8".into(),
        title: "Late delivery".into(),
        description: "Track manually".into(),
        status: IssueStatus::Closed,
            owner_resource_id: None, priority: Default::default(), activity_ids: vec![], identified_by: None, date_identified: None, tracking: Default::default(),
    };
    s.execute(Command::SaveIssue {
        issue: first.clone(),
        replace: false,
    })
.unwrap();
    s.execute(Command::SaveIssue {
        issue: second,
        replace: false,
    })
.unwrap();
    let rows = s.document().project_issues.clone();
    s.save(&mut store).unwrap();
    let mut changed = first.clone();
    changed.status = IssueStatus::Closed;
    s.execute(Command::SaveIssue {
        issue: changed,
        replace: true,
    })
.unwrap();
    assert!(s.undo());
    assert_eq!(s.document().project_issues, rows);
    assert!(s.redo());
    let final_doc = s.document().clone();
    s.save(&mut store).unwrap();
    stale
.execute(Command::SaveIssue {
            issue: first,
            replace: false,
        })
.unwrap();
    assert!(stale.save(&mut store).is_err());
    let reopened = Session::open(&store, "ISSRES70").unwrap();
    assert_eq!(json!(reopened.document()), json!(final_doc));
    assert_eq!(json!(reopened.document().input), json!(original.input));
    assert_eq!(std::fs::read(&backup).unwrap(), backup_bytes);
    let backup_store = sam_storage::Workspace::open(&backup).unwrap();
    assert!(
        Session::open(&backup_store, "ISSRES70")
.unwrap()
.document()
.project_issues
.is_empty()
);

    let mut opaque = original.clone();
    opaque
.project_issues
.push(json!({"kind":"future_issue", "data":[1,2,3]}));
    let mut guarded = Session::new(opaque.clone()).unwrap();
    assert!(
        guarded
.execute(Command::RemoveIssue {
                id: "GATE-7".into()
            })
.is_err()
);
    assert_eq!(json!(guarded.document()), json!(opaque));
    let bytes = b"independent retained source bytes".to_vec();
    let mut source = original;
    source.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "utf8".into(),
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.clone(),
    });
    let before_source = json!(source);
    assert!(sam_domain::project_issues::edit_document(&source).is_ok());
    assert_eq!(json!(source), before_source);
    assert_eq!(source.source_xer.as_ref().unwrap().bytes, bytes);
}

/// UI-06: an issue's WBS link, threshold parameter and Tracking layout round-trip; history notes are only added;
/// a WBS delete that would orphan the link is refused with the issue named and leaves the document unchanged.
#[test]
fn issue_links_and_history_are_kept_and_guard_wbs_delete() {
    use sam_domain::project_issues::IssueNote;
    let mut s = Session::new(new_document("ISSTRACK", "Tracking", "2150-01-01 08:00").unwrap()).unwrap();
    s.execute(Command::AddWbs { id: "W1".into(), name: "Work".into(), parent: "ROOT".into() }).unwrap();
    let mut issue = row("T-1");
    issue.tracking.wbs_id = Some("W1".into());
    issue.tracking.threshold_parameter = Some(sam_domain::thresholds::Parameter::TotalFloatHours.name().into());
    issue.tracking.tracking_layout = Some("Float watch".into());
    issue.tracking.history.push(IssueNote { at: "2150-01-02 09:00".into(), by: "planner".into(), text: "Raised".into() });
    s.execute(Command::SaveIssue { issue: issue.clone(), replace: false }).unwrap();
    let stored = sam_domain::project_issues::edit_document(s.document()).unwrap();
    assert_eq!(stored, vec![issue.clone()]);

    let mut grown = issue.clone();
    grown.tracking.history.push(IssueNote { at: "2150-01-03 10:30".into(), by: "planner".into(), text: "Chased supplier".into() });
    s.execute(Command::SaveIssue { issue: grown.clone(), replace: true }).unwrap();
    let before = json!(s.document());
    let mut dropped = grown.clone();
    dropped.tracking.history.remove(0);
    assert!(s.execute(Command::SaveIssue { issue: dropped, replace: true }).unwrap_err().contains("history"));
    assert_eq!(json!(s.document()), before);

    let refused = s.execute(Command::DeleteWbs { id: "W1".into() }).unwrap_err();
    assert!(refused.contains("T-1"), "{refused}");
    assert_eq!(json!(s.document()), before);
    assert!(s.undo());
    assert_eq!(sam_domain::project_issues::edit_document(s.document()).unwrap(), vec![issue]);
}
