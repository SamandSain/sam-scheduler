#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{
    Command, Session,
    activity_network::{self, Request},
    lan::ProjectRevision,
    new_document,
};
use sam_domain::activity_details;
use serde_json::{Value, json};
fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn base() -> Session {
    let mut s =
        Session::new(new_document("DETAILS", "Details", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A100", "B100"] {
        command(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}),
);
    }
    command(
        &mut s,
        json!({"command":"add_relationship","predecessor":"A100","successor":"B100","relationship_type":"FS","lag_hours":0}),
);
    s
}
fn edit(s: &mut Session, v: Value) {
    command(s, json!({"command":"edit_activity_details","edit":v}));
}
fn populate(s: &mut Session) {
    edit(
        s,
        json!({"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T1","name":"Checks","steps":[{"id":"S1","name":"Inspect","weight":3},{"id":"S2","name":"Approve","weight":1}]}}),
);
    edit(
        s,
        json!({"operation":"apply_template","template_id":"T1","activity_id":"A100"}),
);
    edit(
        s,
        json!({"operation":"save","replace":true,"record":{"kind":"sam_weighted_step_v1","activity_id":"A100","id":"S1","name":"Inspect","weight":3,"completed":true}}),
);
    command(
        s,
        json!({"command":"save_note","replace":false,"note":{"activity_id":"A100","topic_id":"SITE","topic":"Site","text":"\u{c9}tage \u{6f22}\u{5b57} \u{1f3d7}\nline\tend"}}),
);
    edit(
        s,
        json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"R\u{e9}vision \u{6f22}\u{5b57}","location":"file:///Z:/never-open/network-plan.pdf","media_type":"application/pdf"}}),
);
    edit(
        s,
        json!({"operation":"save","replace":false,"record":{"kind":"sam_work_product_link_v1","activity_id":"A100","document_id":"D1"}}),
);
}
#[test]
fn weighted_template_percent_copy_move_renumber_and_one_step_undo() {
    let mut s = base();
    populate(&mut s);
    let report = activity_details::report(s.document()).unwrap();
    assert_eq!(report.steps[0].percent_basis_points, Some(7500));
    assert_eq!(report.steps[0].completed_weight, 3);
    assert_eq!(report.steps[0].total_weight, 4);
    let before = json!(s.state());
    command(
        &mut s,
        json!({"command":"paste_activities","ids":["A100","B100"],"cut":false,"wbs":"ROOT","rows":[{"original":"A100","proposed":"A200"},{"original":"B100","proposed":"B200"}],"options":{"relationships":true,"only_between":true,"steps":true,"specifications":true,"documents":true}}),
);
    let after = json!(s.state());
    assert_eq!(s.document().input.activities.len(), 4);
    assert_eq!(s.document().input.relationships.len(), 2);
    assert!(
        s.document()
.activity_notes
.iter()
.any(|r| r["activity_id"] == "A200"
                && r["text"] == "\u{c9}tage \u{6f22}\u{5b57} \u{1f3d7}\nline\tend")
);
    assert_eq!(
        activity_details::report(s.document())
.unwrap()
.steps
.iter()
.find(|r| r.activity_id == "A200")
.unwrap()
.percent_basis_points,
        Some(7500)
);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
    command(
        &mut s,
        json!({"command":"renumber_activities","rows":[{"original":"A200","proposed":"B200"},{"original":"B200","proposed":"A200"}]}),
);
    assert!(
        s.document()
.activity_details
.iter()
.any(|r| r["kind"] == "sam_work_product_link_v1" && r["activity_id"] == "B200")
);
    command(
        &mut s,
        json!({"command":"add_wbs","id":"FIELD","parent":"ROOT","name":"Field"}),
);
    command(
        &mut s,
        json!({"command":"paste_activities","ids":["A100"],"cut":true,"wbs":"FIELD","rows":[{"original":"A100","proposed":"A300"}],"options":{}}),
);
    assert!(!s.document().activity_names.contains_key("A100"));
    assert!(
        s.document()
.activity_notes
.iter()
.any(|r| r["activity_id"] == "A300")
);
    assert!(
        s.document()
.activity_details
.iter()
.any(|r| r["activity_id"] == "A300")
);
    s.schedule().unwrap();
    assert_eq!(
        json!(
            Session::from_persisted_state(s.state().clone(), 5)
.unwrap()
.state()
),
        json!(s.state())
);
}
#[test]
fn invalid_batches_and_opaque_records_preserve_every_input() {
    let mut s = base();
    populate(&mut s);
    let original = json!(s.state());
    for c in [
        json!({"command":"delete_activity","id":"A100"}),
        json!({"command":"edit_activity_details","edit":{"operation":"remove_document","id":"D1"}}),
        json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"T1","activity_id":"A100"}}),
        json!({"command":"renumber_activities","rows":[{"original":"A100","proposed":"B100"}]}),
    ] {
        assert!(s.execute(serde_json::from_value(c).unwrap()).is_err());
        assert_eq!(json!(s.state()), original);
    }
    let r:Request=serde_json::from_value(json!({"expected_revision":1,"changes":[{"command":"edit_activity_details","edit":{"operation":"unlink_document","activity_id":"A100","document_id":"D1"}},{"command":"delete_activity","id":"A100"}]})).unwrap();
    assert!(
        activity_network::stage(
            ProjectRevision {
                revision: 1,
                state: s.state().clone()
            },
            &r
)
.is_err()
);
    assert_eq!(json!(s.state()), original);
    let mut doc = s.document().clone();
    doc.activity_details
.push(json!({"kind":"future_detail","activity_id":"A100","payload":[1,2]}));
    let mut future = Session::new(doc).unwrap();
    let before = json!(future.state());
    assert!(
        future
.execute(Command::DeleteActivity { id: "A100".into() })
.is_err()
);
    assert_eq!(json!(future.state()), before);
    assert!(activity_details::report(future.document()).is_err());
}
#[test]
fn details_validate_zero_weight_duplicate_links_and_strict_edits() {
    let mut s = base();
    populate(&mut s);
    let original = json!(s.state());
    for record in [
        json!({"kind":"sam_weighted_step_v1","activity_id":"A100","id":"ZERO","name":"Zero","weight":0,"completed":false}),
        json!({"kind":"sam_work_product_link_v1","activity_id":"MISSING","document_id":"D1"}),
        json!({"kind":"sam_work_product_link_v1","activity_id":"A100","document_id":"MISSING"}),
    ] {
        let c = json!({"command":"edit_activity_details","edit":{"operation":"save","record":record,"replace":false}});
        assert!(s.execute(serde_json::from_value(c).unwrap()).is_err());
        assert_eq!(json!(s.state()), original);
    }
    let bad = json!({"expected_revision":1,"changes":[{"command":"edit_activity_details","edit":{"operation":"remove_document","id":"D1","read_file":true}}]});
    assert!(serde_json::from_value::<Request>(bad).is_err());
    // Activity Step Templates are enterprise data (gapsE2b, as the standard enterprise list): The standard XER carries none, so the export no
    // longer refuses a project that still holds one; it writes the rest and warns that the templates are not written.
    let exported = sam_exchange::project_export::export(s.document(), "2026-11-17", "USD").unwrap_or_else(|e| panic!("{e}"));
    assert!(exported.report.warnings.iter().any(|w| w.contains("step templates")), "{:?}", exported.report.warnings);
    let before = json!(s.state());
    edit(&mut s, json!({"operation":"remove_template","id":"T1"}));
    let after = json!(s.state());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
}

#[test]
fn captures_activity_steps_with_original_ids_and_weights_and_reopens_document_metadata() {
    let mut s = base();
    populate(&mut s);
    command(&mut s, json!({"command":"save_step","replace":false,"step":{"activity_id":"A100","id":"MANUAL","name":"Manual check","completed":true}}));
    let input = ProjectRevision { revision: 1, state: s.state().clone() };
    let path = "x".repeat(4000);
    let request: Request = serde_json::from_value(json!({"expected_revision":1,"changes":[
        {"command":"edit_activity_details","edit":{"operation":"capture_template","activity_id":"A100","id":"CAPTURE","name":"Captured"}},
        {"command":"edit_activity_details","edit":{"operation":"apply_template","activity_id":"B100","template_id":"CAPTURE"}},
        {"command":"edit_activity_details","edit":{"operation":"save","replace":true,"record":{"kind":"sam_work_product_v1","id":"D1","name":"Plan","description":"","location":path,"media_type":""}}}
    ]})).unwrap();
    let changed = activity_network::stage(input.clone(), &request).unwrap();
    let saved = Session::from_persisted_state(changed.state().clone(), 2).unwrap();
    use activity_details::Record;
    let rows = activity_details::read(saved.document()).unwrap();
    let steps: Vec<_> = rows.iter().filter_map(|row| match row {
        Record::Step { activity_id, id, weight, completed, .. } if activity_id == "B100" => Some((id.as_str(), *weight, *completed)),
        _ => None,
    }).collect();
    assert_eq!(steps, [("MANUAL", 1, false), ("S1", 3, false), ("S2", 1, false)]);
    assert!(rows.iter().any(|row| matches!(row, Record::Document { id, location, .. } if id == "D1" && location == &path)));
    assert!(rows.iter().any(|row| matches!(row, Record::Link { activity_id, document_id, .. } if activity_id == "A100" && document_id == "D1")));
    assert_eq!(input.state.document.activity_details, s.document().activity_details);
}

fn expense(s: &mut Session, id: &str, activity: &str) {
    command(
        s,
        json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":id,"activity_id":activity,"name":"Keep expense identity","vendor":"Vendor","planned_units":"2.5","price_per_unit":{"currency":"USD","amount":"7.25"},"actual_cost":null,"remaining_cost":{"currency":"USD","amount":"18.125"}}}),
);
}
#[test]
fn cut_preserves_free_expense_identity_and_full_state_undo_redo() {
    let mut s = base();
    populate(&mut s);
    expense(&mut s, "EXP", "A100");
    s.schedule().unwrap();
    let before = json!(s.state());
    command(
        &mut s,
        json!({"command":"paste_activities","ids":["A100"],"cut":true,"wbs":"ROOT","rows":[{"original":"A100","proposed":"A200"}],"options":{}}),
);
    let after = json!(s.state());
    let mut expected = before["document"]["activity_expenses"][0].clone();
    expected["activity_id"] = "A200".into();
    assert_eq!(s.document().activity_expenses, vec![expected]);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
}
#[test]
fn copy_allocates_expense_identity_only_on_collision_and_full_state_undo_redo() {
    let mut s = base();
    populate(&mut s);
    expense(&mut s, "EXP", "A100");
    expense(&mut s, "exp_1", "B100");
    s.schedule().unwrap();
    let before = json!(s.state());
    command(
        &mut s,
        json!({"command":"paste_activities","ids":["A100"],"cut":false,"wbs":"ROOT","rows":[{"original":"A100","proposed":"A200"}],"options":{"expenses":true}}),
);
    let after = json!(s.state());
    assert_eq!(s.document().activity_expenses.len(), 3);
    assert_eq!(
        json!(s.document().activity_expenses[..2]),
        before["document"]["activity_expenses"]
);
    let mut expected = before["document"]["activity_expenses"][0].clone();
    expected["activity_id"] = "A200".into();
    expected["id"] = "EXP_2".into();
    assert_eq!(s.document().activity_expenses[2], expected);
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), after);
}

#[test]
fn xer_document_locations_keep_exact_text_and_guard_target_width() {
    use sam_exchange::{TextEncoding, XerDocument, project_import::{self, ImportContext}};
    let s = base();
    let native = sam_exchange::project_export::export(s.document(), "2026-11-17", "USD").unwrap();
    let meta = XerDocument::parse(native.bytes.clone(), TextEncoding::Windows1252).unwrap();
    let tasks = meta.table("TASK").unwrap();
    let pid = &tasks.rows[0][tasks.field("proj_id").unwrap()];
    let task = &tasks.rows[0][tasks.field("task_id").unwrap()];
    let wbs = &tasks.rows[0][tasks.field("wbs_id").unwrap()];
    let encoding = TextEncoding::Utf8;
    let context = || ImportContext { automatic_scheduling: false, level_during_scheduling: false,
        recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: false };
    let make = |private: &str, public: &str| {
        let raw = String::from_utf8(native.bytes.clone()).unwrap().replace("ERMHDR\t22.12\t", "ERMHDR\t25.12\t");
        raw.replace("%E\r\n", &format!("%T\tDOCUMENT\r\n%F\tdoc_id\tproj_id\tdoc_name\tparent_doc_id\tprivate_loc\tpublic_loc\r\n%R\t51\t{pid}\tParent\t\t\t\r\n%R\t52\t{pid}\tPlan\t51\t{private}\t{public}\r\n%T\tTASKDOC\r\n%F\ttaskdoc_id\tproj_id\tdoc_id\ttask_id\twbs_id\twp_flag\r\n%R\t61\t{pid}\t52\t{task}\t{wbs}\tY\r\n%E\r\n")).into_bytes()
    };
    for width in [0, 255, 256, 4000] {
        let public = "\u{6f22}".repeat(width);
        let private = "a".repeat(width);
        let bytes = make(&private, &public);
        let doc = project_import::preview(bytes, encoding, context()).unwrap().document;
        let rows = activity_details::read(&doc).unwrap();
        assert!(matches!(&rows[1], activity_details::Record::Document {
            id, parent_document_id: Some(parent), private_location: Some(a), public_location: Some(b), ..
        } if id == "52" && parent == "51" && a == &private && b == &public));
        assert!(matches!(&rows[2], activity_details::Record::Link {
            source_id: Some(id), wbs_id: Some(_), work_product: Some(true), ..
        } if id == "61"));
        let out = sam_exchange::source_schedule::export(&doc, None).unwrap();
        let reopened = project_import::preview(out.bytes, encoding, context()).unwrap().document;
        assert_eq!(reopened.activity_details, doc.activity_details);
        assert_eq!(sam_commands::require_shared_activity_documents(&doc).is_ok(), width == 0);
    }
    // refuses the file: the project opens, the document stays in the original file only, and a note says so.
    let over = project_import::preview(make("", &"X".repeat(4001)), encoding, context()).unwrap();
    assert!(over.document.activity_details.is_empty());
    assert!(over.report.notes.iter().any(|n| n.starts_with("DOCUMENT, TASKDOC:")), "{:?}", over.report.notes);
    for (text, admits) in [("x".repeat(255), true), ("x".repeat(256), false), ("\u{6f22}".into(), false)] {
        let mut state = s.document().clone();
        state.activity_details = vec![json!({"kind":"sam_work_product_v1","id":"52","name":"Plan",
            "description":"","private_location":text,"media_type":""})];
        assert_eq!(sam_exchange::project_export::export(&state, "2026-11-17", "USD").is_ok(), admits);
    }
}

#[test]
fn long_document_edit_uses_the_activity_network_revision_and_share_guard() {
    let s = base();
    let path = "x".repeat(4000);
    let current = ProjectRevision { revision: 1, state: s.state().clone() };
    let request: Request = serde_json::from_value(json!({
        "expected_revision":1,
        "changes":[{"command":"edit_activity_details","edit":{
            "operation":"save", "replace":false,
            "record":{"kind":"sam_work_product_v1","id":"Plan","name":"Plan", "description":"",
                      "private_location":path,"public_location":"","media_type":""}
        }}]
    })).unwrap();
    let staged = activity_network::stage(current, &request).unwrap();
    assert!(s.document().activity_details.is_empty());
    assert!(sam_commands::require_shared_activity_state(staged.state()).is_err());
    let stale = ProjectRevision { revision: 2, state: staged.state().clone() };
    assert!(activity_network::stage(stale, &request).is_err());
}
