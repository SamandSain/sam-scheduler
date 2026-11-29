mod test_temp {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/temp_dir.rs"
));
}

use sam_commands::{Command, Session, cpp_export, lan::ProjectRevision, new_document, summaries};
use sam_domain::cpp::{Change, Edit, Field, Mapping, Template};
use sam_storage::Workspace;
use serde_json::json;

fn template() -> Template {
    let mut template = Template::draft("2026-11-16".into());
    template.name = "Weekly CPP".into();
    template.parsid = "PARS-01".into();
    template.fields.insert(
        Field::Cam,
        Mapping::Constant {
            value: "Doe Jane".into(),
        },
);
    template
}

#[test]
fn local_template_preview_reopens_and_rejects_wrong_approval_and_stale_edit() {
    let temp = test_temp::TempDir::new();
    let path = temp.path().join("cpp.db");
    let mut db = Workspace::create(&path).unwrap();
    let create = Change {
        expected_revision: 0,
        edit: Edit::Create {
            template: template(),
        },
    };
    let preview = db.preview_cpp_templates(&create).unwrap();
    assert_eq!(db.cpp_templates().unwrap(), preview.before);
    assert!(db.commit_cpp_templates(&create, "different").is_err());
    assert_eq!(db.cpp_templates().unwrap(), preview.before);
    db.commit_cpp_templates(&create, &preview.preview_sha256)
.unwrap();
    assert_eq!(
        Workspace::open_read_only(&path)
.unwrap()
.cpp_templates()
.unwrap(),
        preview.after
);
    assert!(
        db.commit_cpp_templates(&create, &preview.preview_sha256)
.is_err()
);

    let mut edited = template();
    edited.fields.insert(
        Field::WbsId,
        Mapping::ActivityCode {
            id: "wp".into(),
            full_path: true,
        },
);
    let edit = Change {
        expected_revision: 1,
        edit: Edit::Replace {
            name: "Weekly CPP".into(),
            template: edited.clone(),
        },
    };
    let reviewed = db.preview_cpp_templates(&edit).unwrap();
    assert_eq!(
        db.commit_cpp_templates(&edit, &reviewed.preview_sha256)
.unwrap(),
        reviewed.after
);
    assert_eq!(db.cpp_templates().unwrap().templates["weekly cpp"], edited);
    let delete = Change {
        expected_revision: 2,
        edit: Edit::Delete {
            name: "Weekly CPP".into(),
        },
    };
    let reviewed = db.preview_cpp_templates(&delete).unwrap();
    db.commit_cpp_templates(&delete, &reviewed.preview_sha256)
.unwrap();
    assert!(
        Workspace::open_read_only(&path)
.unwrap()
.cpp_templates()
.unwrap()
.templates
.is_empty()
);
}

#[test]
fn export_requires_saved_summary_and_approval_then_creates_only_one_new_zip() {
    let temp = test_temp::TempDir::new();
    let path = temp.path().join("cpp.db");
    let mut db = Workspace::create(&path).unwrap();
    let mut session = Session::new(new_document("P1", "CPP", "2026-11-16 08:00").unwrap()).unwrap();
    session
.execute(Command::UpsertActivity {
            previous_id: None,
            id: "A100".into(),
            name: "Install".into(),
            wbs: "ROOT".into(),
            duration_hours: 8,
        })
.unwrap();
    session.schedule().unwrap();
    session.save(&mut db).unwrap();
    let request = cpp_export::Request {
        expected_revision: session.revision(),
        baseline_id: None,
        template: template(),
    };
    assert!(
        session
.plan_cpp(&request)
.err()
.unwrap()
.contains("Summarize")
);
    let current = ProjectRevision {
        revision: session.revision(),
        state: session.state().clone(),
    };
    let mut summarized = summaries::stage(
        current,
        &serde_json::from_value(json!({
            "expected_revision":session.revision(), "changes":[{"command":"summarize"}]
        }))
.unwrap(),
)
.unwrap();
    summarized.save(&mut db).unwrap();

    let revision = summarized.revision();
    let request = cpp_export::Request {
        expected_revision: revision,
..request
    };
    let path = temp.path().join("cpp.zip");
    let plan = summarized.plan_cpp(&request).unwrap();
    assert!(!path.exists());
    assert!(plan.approved_bytes("different").is_err());
    assert!(!path.exists());
    assert!(
        summarized
.plan_cpp(&cpp_export::Request {
                expected_revision: revision - 1,
..request.clone()
            })
.is_err()
);
    let bytes = plan.approved_bytes(&plan.preview.preview_sha256).unwrap();
    assert_eq!(plan.preview.report.sha256, sam_domain::sha256(bytes));
    cpp_export::publish(&path, bytes).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(cpp_export::publish(&path, b"replace").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let reopened = Session::open(&db, "P1").unwrap();
    assert_eq!(reopened.revision(), revision);
    assert_eq!(
        reopened.plan_cpp(&request).unwrap().preview.preview_sha256,
        plan.preview.preview_sha256
);
}
