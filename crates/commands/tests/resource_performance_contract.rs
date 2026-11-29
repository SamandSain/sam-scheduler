#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/reviewed_seed.rs"
));
}
mod test_temp {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/temp_dir.rs"
));
}

use sam_commands::{
    Session,
    baseline_fields::{Report, Subject, field_by_id},
    new_document,
    project_payload::{self, Content, Object, Request as PayloadRequest},
    usage_grid,
};
use sam_domain::{
    baselines::BaselineSlot,
    layouts::{ActivityColumn, compare_exact_hours},
    resource_usage::DatedCapacity,
    usage_grid::{Request, Timescale},
    user_preferences::RoleLimitSource,
};
use serde_json::json;

#[test]
fn role_limit_uses_dated_capacity_of_active_primary_resources() {
    let mut s = Session::new(new_document("ROLES", "Roles", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["ACTIVE", "INACTIVE", "SECONDARY"] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
);
    }
    let mut d = s.document().clone();
    let calendar = &mut d.input.calendar;
    assert_eq!(calendar.working_weekdays, [1, 2, 3, 4, 5]);
    calendar.work_intervals = vec![["08:00".into(), "16:00".into()]];
    for r in &mut d.resource_directory {
        r.calendar_id = Some(calendar.id.clone());
        r.active = Some(r.id != "INACTIVE");
        if r.id == "ACTIVE" {
            r.dated_capacities = vec![
                DatedCapacity {
                    effective: "2025-01-01 00:00".into(),
                    units_per_hour: "1.5".into(),
                },
                DatedCapacity {
                    effective: "2025-01-06 12:00".into(),
                    units_per_hour: "2".into(),
                },
            ];
        } else {
            r.capacity_units_per_hour = Some("4".into());
        }
        d.resource_details.push(json!({"kind":"sam_resource_proficiency_v1","role_id":"R","resource_id":r.id,"proficiency":"expert"}));
        if r.id != "SECONDARY" {
            d.resource_details.push(
                json!({"kind":"sam_resource_primary_role_v1","role_id":"R","resource_id":r.id}),
);
        }
    }
    d.resource_details
.push(json!({"kind":"sam_resource_role_v1","id":"R","name":"Role"}));
    d.resource_details.push(json!({"kind":"sam_role_rates_v1","role_id":"R","rates":[
        {"effective":"2025-01-01 00:00","price_per_hour":{"currency":"CAD","amount":"1"},"max_units_per_hour":"1"}
    ]}));
    let request = Request {
        timescale: Timescale::Day,
        from: Some("2025-01-06".into()),
        to: Some("2025-01-07".into()),
        cumulative: false,
    };
    let manual =
        usage_grid::role_limits::report(&d, &request, RoleLimitSource::Dictionary).unwrap();
    let calculated = sam_commands::usage_profile::role_limits(
        &d,
        &request,
        RoleLimitSource::ActivePrimaryResources,
)
.unwrap();
    assert_eq!(manual.buckets, calculated.buckets);
    assert_eq!(
        manual.lines[0].limit_hours,
        [Some("8".into()), Some("8".into())]
);
    assert_eq!(
        calculated.lines[0].limit_hours,
        [Some("14".into()), Some("16".into())]
);
}

fn field(
    report: &Report,
    subject: Subject,
    id: &str,
    activity: Option<&str>,
    key: &str,
) -> Option<String> {
    let row = report
.rows
.iter()
.find(|row| {
            row.subject == subject && row.id == id && row.activity_id.as_deref() == activity
        })
.unwrap();
    let field = field_by_id(key).unwrap();
    row.cell(field).map(|value| value.display(field.unit))
}

#[test]
fn estimates_use_exact_activity_assignment_and_aggregate_operands() {
    let temp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&temp.path().join("estimates.db")).unwrap();
    let mut s =
        Session::new(new_document("ETC", "Estimates", "2025-01-06 08:00").unwrap()).unwrap();
    for wbs in ["EAST", "WEST", "EMPTY"] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"add_wbs","id":wbs,"name":wbs,"parent":"ROOT"}),
);
    }
    for (id, name, duration) in [("A", "EAST", 8), ("B", "WEST", 16)] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":name,"duration_hours":duration}),
);
    }
    for (id, kind) in [("L", "labor"), ("N", "nonlabor")] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"add_resource","id":id,"name":id,"resource_type":kind}),
);
        reviewed_seed::run(
            &mut s,
            json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"CAD","amount":"1"}}),
);
    }
    for (a, resource, hours) in [("A", "L", "8"), ("A", "N", "4"), ("B", "L", "16")] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":a,"resource_id":resource,"planned_units_hours":hours,"remaining_units_hours":hours}),
);
    }
    s.schedule().unwrap();
    s.save(&mut db).unwrap();
    let baseline = s.capture_baseline("Original").unwrap();
    s.assign_baseline(BaselineSlot::Project, Some(&baseline))
.unwrap();
    s.save(&mut db).unwrap();
    s.schedule_at("2025-01-06 12:00").unwrap();
    s.save(&mut db).unwrap();
    let mut request =
        serde_json::from_value::<sam_domain::earned_value::EarnedValueRequest>(json!({
            "baseline_id":baseline,"expected_revision":s.revision(),"data_date":"2025-01-06 12:00",
            "performance":[{"activity_id":"A","percent":"25"},{"activity_id":"B","percent":"50"}]
        }))
.unwrap();
    s.stage_performance_inputs(&request, false).unwrap();
    s.save(&mut db).unwrap();

    let report = s.baseline_fields(BaselineSlot::Project, None).unwrap();
    let time = "current.estimate_time_to_complete";
    let labor = "current.etc_labor_units";
    assert_eq!(
        field(&report, Subject::Activity, "A", None, time).as_deref(),
        Some("16 h")
);
    assert_eq!(
        field(&report, Subject::Assignment, "L", Some("A"), labor).as_deref(),
        Some("16 h")
);
    assert_eq!(
        field(&report, Subject::Assignment, "N", Some("A"), time).as_deref(),
        Some("16 h")
);
    assert!(field(&report, Subject::Assignment, "N", Some("A"), labor).is_none());
    assert_eq!(
        field(&report, Subject::Wbs, "WEST", None, time).as_deref(),
        Some("8 h")
);
    assert_eq!(
        field(&report, Subject::Project, "ETC", None, time).as_deref(),
        Some("160/11 h")
);
    assert!(
        field(
            &report,
            Subject::Wbs,
            "EMPTY",
            None,
            "current.planned_duration"
)
.is_none()
);
    assert!(
        report
.performance_csv()
.unwrap()
.contains("\"Estimate Time to Complete\",\"h\",\"160/11\"")
);
    let mut layout = sam_domain::layouts::ActivityLayout::default();
    layout.version = sam_domain::layouts::BASE_VERSION;
    layout.columns.push(ActivityColumn::EtcLaborUnits);
    let layout = s.activity_report_for_layout(Some(&layout)).unwrap();
    assert_eq!(
        layout
.rows
.iter()
.find(|row| row.activity_id == "A")
.unwrap()
.estimates[&ActivityColumn::EtcLaborUnits],
        "16"
);
    assert!(compare_exact_hours("160/11", "14.5").unwrap().is_gt());

    let stage = sam_commands::summaries::stage(
        sam_commands::lan::ProjectRevision {
            revision: s.revision(),
            state: s.state().clone(),
        },
        &sam_commands::summaries::Request {
            expected_revision: s.revision(),
            changes: vec![sam_commands::summaries::Change::Summarize {
                period: None,
                financial_calendar: None,
            }],
        },
)
.unwrap();
    let approval = sam_commands::summaries::preview(&stage).unwrap();
    assert_eq!(
        approval.summary_report["stored"]["values"]["project"]["performance"]["estimate_time_to_complete_hours"],
        "160/11"
);
    assert_eq!(
        approval.summary_report["stored"]["values"]["project"]["performance"]["planned_duration_minutes"],
        960
);
    assert_eq!(
        sam_commands::summaries::preview(&stage)
.unwrap()
.preview_sha256,
        approval.preview_sha256
);
    db.save_project_group([(stage.revision(), stage.state(), stage.dirty())])
.unwrap();
    let mut s = Session::open(&db, "ETC").unwrap();
    assert_eq!(
        sam_commands::summaries::report(&s).unwrap()["current"],
        true
);

    request.expected_revision = s.revision();
    request.performance[0].percent = Some("0".into());
    s.stage_performance_inputs(&request, true).unwrap();
    s.save(&mut db).unwrap();
    let report = s.baseline_fields(BaselineSlot::Project, None).unwrap();
    assert!(field(&report, Subject::Activity, "A", None, time).is_none());
    assert!(field(&report, Subject::Activity, "A", None, labor).is_none());
}

#[test]
fn addressed_detail_reads_preserve_the_full_revision_and_refuse_stale_requests() {
    let temp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&temp.path().join("payload.db")).unwrap();
    let mut s =
        Session::new(new_document("DETAIL", "Details", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}),
);
        reviewed_seed::run(
            &mut s,
            json!({"command":"save_note","replace":false,
            "note":{"activity_id":id,"topic_id":"TOPIC","topic":"Topic","text":format!("Text for {id}")}}),
);
    }
    s.save(&mut db).unwrap();
    let original = db.revision_payload("DETAIL", s.revision()).unwrap();
    let mut request = PayloadRequest {
        version: 1,
        expected_revision: s.revision(),
        object: Object::Notebook {
            activity_id: "A".into(),
        },
    };
    let payload = project_payload::read(&db, "DETAIL", &request).unwrap();
    assert!(
        matches!(payload.content, Content::Notebook(rows) if rows.len() == 1 && rows[0].text == "Text for A")
);

    let old_revision = s.revision();
    reviewed_seed::run(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"B","id":"B",
        "name":"Edited B","wbs":"ROOT","duration_hours":8}),
);
    s.save(&mut db).unwrap();
    assert!(
        project_payload::read(&db, "DETAIL", &request)
.unwrap_err()
.contains("revision")
);
    request.expected_revision = s.revision();
    assert!(
        matches!(project_payload::read(&db, "DETAIL", &request).unwrap().content,
        Content::Notebook(rows) if rows.len() == 1 && rows[0].text == "Text for A")
);
    request.object = Object::Calendar {
        id: s.document().input.calendar.id.clone(),
    };
    assert!(
        matches!(project_payload::read(&db, "DETAIL", &request).unwrap().content,
        Content::Calendar(calendar) if calendar == s.document().input.calendar)
);
    assert_eq!(
        db.revision_payload("DETAIL", old_revision).unwrap(),
        original
);
}

/// N32: a deferred open withholds each notebook and feedback text, lists exactly those objects with their sizes, keeps
/// rows SAM does not recognize unchanged, and each object then reads whole from the full revision and is accepted only
/// for the same project, revision, object and kind. Not run yet.
#[test]
fn deferred_open_withholds_large_text_and_each_object_reads_whole_at_its_revision() {
    use sam_domain::activity_details::{FeedbackKind, Record};
    let mut s = Session::new(new_document("DEFER", "Deferred", "2025-01-06 08:00").unwrap()).unwrap();
    let mut empty = s.document().clone();
    assert!(project_payload::defer(&mut empty, 1).objects.is_empty(), "nothing to defer: the server sends a plain full read");
    for id in ["A", "B"] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}),
);
    }
    reviewed_seed::run(
        &mut s,
        json!({"command":"save_note","replace":false,
        "note":{"activity_id":"A","topic_id":"TOPIC","topic":"Topic","text":"Pour the slab"}}),
);
    let mut full = s.document().clone();
    full.activity_details.push(
        serde_json::to_value(Record::Feedback {
            activity_id: "B".into(),
            id: "F1".into(),
            direction: FeedbackKind::ResourceFeedback,
            resource_id: String::new(),
            text: "Forms ready".into(),
            unread: true,
        })
.unwrap(),
);
    let revision = 7;
    let mut deferred = full.clone();
    let deferral = project_payload::defer(&mut deferred, revision);
    assert_eq!((deferral.project_id.as_str(), deferral.revision), ("DEFER", revision));
    assert_eq!(
        deferral.objects.iter().map(|d| d.object.clone()).collect::<Vec<_>>(),
        vec![Object::Notebook { activity_id: "A".into() }, Object::ResourceFeedback { activity_id: "B".into() }]
);
    assert_eq!(deferral.bytes(), ("Pour the slab".len() + "Forms ready".len()) as u64);
    assert!(deferred.activity_notes.iter().all(|row| row["text"] == project_payload::NOT_LOADED));
    assert!(deferred.activity_details.iter().any(|row| row["text"] == project_payload::NOT_LOADED));
    assert!(!serde_json::to_string(&deferred).unwrap().contains("Pour the slab"), "no withheld text is sent");
    assert_eq!(
        serde_json::to_value(&deferred.source_xer).unwrap(),
        serde_json::to_value(&full.source_xer).unwrap(),
        "a retained source is never changed"
);
    assert!(deferral.request(&Object::Notebook { activity_id: "B".into() }).is_err(), "only a deferred object is read");

    let request = deferral.request(&Object::Notebook { activity_id: "A".into() }).unwrap();
    assert_eq!(request.expected_revision, revision);
    let notebook = project_payload::materialized(&full, revision, &request).unwrap();
    assert!(matches!(&notebook.content, Content::Notebook(rows) if rows.len() == 1 && rows[0].text == "Pour the slab"));
    deferral.accepts(&notebook).unwrap();
    let feedback_request = deferral.request(&Object::ResourceFeedback { activity_id: "B".into() }).unwrap();
    let feedback = project_payload::materialized(&full, revision, &feedback_request).unwrap();
    assert!(matches!(&feedback.content, Content::ResourceFeedback(rows)
        if matches!(rows.as_slice(), [Record::Feedback { text, unread: true, .. }] if text == "Forms ready")));
    deferral.accepts(&feedback).unwrap();
    let mut stale = notebook.clone();
    stale.revision = revision + 1;
    assert!(deferral.accepts(&stale).is_err(), "an answer for another revision is refused");
    let mut other_kind = notebook.clone();
    other_kind.content = feedback.content.clone();
    assert!(deferral.accepts(&other_kind).is_err(), "an answer of another kind is refused");
    assert!(project_payload::materialized(&full, revision + 1, &request).is_err(), "a moved project refuses the old request");

    let mut state = s.state().clone();
    state.document = deferred.clone();
    let wire = serde_json::to_string(&project_payload::DeferredRevision { revision, state, large_text: deferral.clone() }).unwrap();
    let back: project_payload::DeferredRevision = serde_json::from_str(&wire).unwrap();
    assert_eq!(back.large_text, deferral);

    let mut future = full.clone();
    future.activity_notes.push(json!({"kind":"sam_activity_note_v9","activity_id":"A","text":"future"}));
    let unknown = future.activity_notes.last().cloned();
    project_payload::defer(&mut future, revision);
    assert_eq!(future.activity_notes.last().cloned(), unknown, "a row SAM does not recognize is never changed");
}

/// N32: an imported project's notebook, notes to resources, feedback and resource notes come from its retained
/// source, one object at a time. Not run yet.
#[test]
fn source_backed_details_read_one_object_from_the_retained_xer() {
    use sam_domain::{activity_details::{FeedbackKind, Record}, workspace::XerSource};
    let mut s = Session::new(new_document("P1", "Imported", "2025-01-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A1000","name":"Slab","wbs":"ROOT","duration_hours":8}),
);
    let bytes = concat!(
        "ERMHDR\t22.12\n",
        "%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t7\tP1\n",
        "%T\tRSRC\n%F\trsrc_id\trsrc_short_name\trsrc_notes\n%R\t1\tCRANE\tBook early\n",
        "%T\tTASK\n%F\ttask_id\tproj_id\ttask_code\n%R\t10\t7\tA1000\n",
        "%T\tMEMOTYPE\n%F\tmemo_type_id\tmemo_type\n%R\t9\tNote\n",
        "%T\tTASKMEMO\n%F\tmemo_id\ttask_id\tmemo_type_id\tproj_id\ttask_memo\n%R\t1\t10\t9\t7\tPour slab\n",
        "%T\tTASKNOTE\n%F\ttask_id\tproj_id\ttask_notes\n%R\t10\t7\tCheck the forms\n",
        "%T\tTASKFDBK\n%F\ttask_id\tproj_id\ttask_fdbk\n%R\t10\t7\tForms ready\n",
        "%E\n",
)
.as_bytes()
.to_vec();
    let mut doc = s.document().clone();
    doc.source_xer = Some(XerSource { sha256: sam_domain::sha256(&bytes), encoding: "utf8".into(), bytes });
    let read = |object: Object| {
        project_payload::materialized(&doc, 3, &PayloadRequest { version: 1, expected_revision: 3, object })
    };
    assert!(matches!(read(Object::Notebook { activity_id: "A1000".into() }).unwrap().content,
        Content::Notebook(rows) if rows.len() == 1 && rows[0].text == "Pour slab"));
    let feedback = read(Object::ResourceFeedback { activity_id: "A1000".into() }).unwrap();
    assert!(matches!(&feedback.content, Content::ResourceFeedback(rows) if matches!(rows.as_slice(), [
        Record::Feedback { direction: FeedbackKind::NoteToResource, text: a, unread: false, .. },
        Record::Feedback { direction: FeedbackKind::ResourceFeedback, text: b, unread: false, .. },
    ] if a == "Check the forms" && b == "Forms ready")));
    assert!(matches!(read(Object::ResourceNotes { resource_id: "CRANE".into() }).unwrap().content,
        Content::ResourceNotes(notes) if notes.format == project_payload::NotesFormat::Html && notes.text.contains("Book early")));
    assert!(read(Object::ResourceNotes { resource_id: "NOBODY".into() }).is_err());
    let mut local = s.document().clone();
    local.source_xer = None;
    assert!(project_payload::materialized(&local, 3, &PayloadRequest { version: 1, expected_revision: 3,
        object: Object::ResourceNotes { resource_id: "CRANE".into() } }).is_err(),
        "without the retained source, notes come from SAM's own resources (X11), and this project holds no CRANE");
}
