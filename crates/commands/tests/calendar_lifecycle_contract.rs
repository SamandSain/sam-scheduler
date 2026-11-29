#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, new_document, calendars::{self, Change, Request}, lan::ProjectRevision};
use sam_domain::schedule::Hours;
use serde_json::json;

fn fixture() -> ProjectRevision {
    let mut session = Session::new(new_document("CAL", "Calendar lab", "2025-01-06 08:00").unwrap()).unwrap();
    session.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    reviewed_seed::run(&mut session, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    ProjectRevision { revision: 7, state: session.state().clone() }
}
fn request(changes: Vec<Change>) -> Request { Request { expected_revision: 7, changes, schedule: false } }
fn copy() -> Change { Change::CopyCalendar { source_id: "STANDARD-5D".into(), new_id: "NIGHT".into() } }

#[test]
fn whole_calendar_batch_reuses_existing_commands_and_keeps_late_failure_atomic() {
    let current = fixture();
    let original = serde_json::to_value(&current.state).unwrap();
    let copied = calendars::stage(current.clone(), &request(vec![copy()])).unwrap();
    let mut calendar = copied.document().input.calendar_by_id("NIGHT").unwrap().clone();
    calendar.work_intervals = vec![["07:00".into(), "12:00".into()], ["13:00".into(), "16:00".into()]];
    calendar.exceptions = vec![serde_json::to_value(sam_domain::schedule::DatedCalendarOverride::new("2025-01-07".into(), vec![])).unwrap()];
    let staged = calendars::stage(current.clone(), &request(vec![copy(), Change::CalendarUpdate { calendar },
        Change::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "NIGHT".into() },
        Change::AssignResourceCalendar { resource_id: "R".into(), calendar_id: Some("NIGHT".into()) },
        Change::CalendarConversions { calendar_id: "NIGHT".into(), hours_per_day: Hours::from_minutes(510),
            hours_per_week: Hours::from_minutes(2550), hours_per_month: Hours::from_whole(170), hours_per_year: Hours::from_whole(2040) },
        Change::AssignedCalendarConversions { enabled: false },
    ])).unwrap();
    assert_eq!(staged.document().input.activities[0].calendar, "NIGHT");
    assert_eq!(staged.document().resource_directory[0].calendar_id.as_deref(), Some("NIGHT"));
    assert_eq!(staged.document().input.calendar_by_id("NIGHT").unwrap().hours_per_day.minutes(), 510);
    let calendar = staged.document().input.calendar_by_id("NIGHT").unwrap();
    assert_eq!(sam_commands::parse_check_duration("1 d", calendar).unwrap(), 510);
    assert_eq!(sam_commands::parse_check_duration("0.5 w", calendar).unwrap(), 1275);
    assert_eq!(calendar.exceptions.len(), 1);
    assert!(!staged.document().settings.admin_use_assigned_calendar_conversions);
    assert_eq!(serde_json::to_value(&current.state).unwrap(), original);
    for changes in [vec![copy(), Change::DeleteCalendar { id: "STANDARD-5D".into() }],
        vec![copy(), copy()], vec![copy(), Change::AssignActivityCalendar { activity_id: "missing".into(), calendar_id: "NIGHT".into() }],
        vec![Change::CalendarConversions { calendar_id: "STANDARD-5D".into(), hours_per_day: Hours::ZERO,
            hours_per_week: Hours::from_whole(40), hours_per_month: Hours::from_whole(160), hours_per_year: Hours::from_whole(1920) }],
    ] {
        assert!(calendars::stage(current.clone(), &request(changes)).is_err());
        assert_eq!(serde_json::to_value(&current.state).unwrap(), original);
    }
    let mut stale = request(vec![copy()]); stale.expected_revision = 6;
    assert!(calendars::stage(current.clone(), &stale).is_err());
    assert!(calendars::stage(current, &request(vec![])).is_err());
}

#[test]
fn strict_calendar_protocol_cannot_smuggle_activity_edits() {
    for change in [json!({"command":"delete_activity","id":"A"}),
        json!({"command":"delete_calendar","id":"NIGHT","force":true}),
        json!({"command":"assign_resource_calendar","resource_id":"R"})] {
        assert!(serde_json::from_value::<Request>(json!({"expected_revision":7,"changes":[change]})).is_err());
    }
    assert!(serde_json::from_value::<calendars::CatalogRequest>(json!({"calendar_id":"G","expected_catalog_revision":0,"bindings":{},"expected_revisions":{}})).is_err());
}

#[test]
fn combined_calendar_schedule_cannot_bypass_the_peer_aware_scheduler() {
    use sam_domain::workspace::{InterprojectRelationship,InterprojectEndpoint};
    let mut current=fixture();
    let endpoint=|project:&str,activity:&str|InterprojectEndpoint {project:project.into(),activity:activity.into(),source_project_id:project.into(),source_activity_id:activity.into()};
    current.state.document.interproject_relationships.push(InterprojectRelationship {
        source_id:"LINK".into(),predecessor:endpoint("PEER","B"),successor:endpoint("CAL","A"),relationship_type:"FS".into(),lag_hours:sam_domain::schedule::SignedHours::ZERO,
    });
    let before=serde_json::to_value(&current.state).unwrap();
    let mut req=request(vec![copy()]);req.schedule=true;
    assert!(calendars::stage(current.clone(),&req).err().unwrap().contains("standard Schedule"));
    assert_eq!(serde_json::to_value(&current.state).unwrap(),before);
}

#[test]
fn tagged_calendar_roundtrip_retains_weekday_specific_intervals() {
    let mut current = fixture();
    current.state.document.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    let mut calendar = current.state.document.input.calendar.clone();
    calendar.weekday_intervals.insert(5, vec![["08:30".into(), "12:30".into()]]);
    let req = request(vec![Change::CalendarUpdate { calendar }]);
    let bytes = serde_json::to_vec(&req).unwrap();
    let decoded: Request = sam_domain::strict_json::parse(&bytes).unwrap();
    let session = calendars::stage(current, &decoded).unwrap();
    assert_eq!(session.document().input.calendar.weekday_intervals[&5], [["08:30", "12:30"]]);
    for key in ["0", "8", "05", "friday"] {
        let mut value = serde_json::to_value(&req).unwrap();
        value["changes"][0]["calendar"]["weekday_intervals"] = json!({key:[["08:00","12:00"]]});
        assert!(serde_json::from_value::<Request>(value).is_err());
    }
}

#[test]
fn conversions_are_explicit_exact_and_read_only_for_duration_lag_and_units() {
    use sam_commands::calendars::{ConversionRequest, Quantity};
    let current = fixture();
    let before = serde_json::to_value(&current.state).unwrap();
    for (quantity, value, minutes) in [(Quantity::Duration,"1 d",480),
        (Quantity::Lag,"-0.5 w",-1200),(Quantity::Units,"2.25 h",135)] {
        let request = ConversionRequest { expected_revision:7, calendar_id:"STANDARD-5D".into(), quantity, value:value.into() };
        let result=calendars::convert(&current,&request).unwrap();
        assert_eq!(result.minutes,minutes);
        let calendar=&current.state.document.input.calendar;
        for (unit,text) in result.display {
            assert_eq!(sam_commands::parse_check_duration(&format!("{} {unit}",text.trim_start_matches('-')),calendar).unwrap(),minutes.abs());
        }
    }
    for value in ["-1 d","0.001 h","NaN h","1 fortnight","9999999999 y"] {
        assert!(calendars::convert(&current,&ConversionRequest { expected_revision:7,calendar_id:"STANDARD-5D".into(),quantity:Quantity::Duration,value:value.into() }).is_err());
    }
    assert_eq!(serde_json::to_value(&current.state).unwrap(),before);
}

#[test]
fn global_catalog_projects_atomically_guards_bound_edits_and_prevents_revision_aba() {
    use sam_commands::calendars::{CatalogRequest, stage_catalog};
    use sam_storage::Workspace;
    use std::collections::BTreeMap;
    let path=std::env::temp_dir().join(format!("sam-calendar-{}-{}.db",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut store=Workspace::create(&path).unwrap();
    for id in ["P","Q"] {
        let session=Session::new(new_document(id,id,"2025-01-06 08:00").unwrap()).unwrap();
        assert_eq!(store.save(0,session.state()).unwrap(),1);
    }
    let mut calendar=store.load("P").unwrap().state.document.input.calendar;
    let mut oversized=calendar.clone();oversized.id="TOO-LARGE".into();
    let start=chrono::NaiveDate::from_ymd_opt(1900,1,1).unwrap();
    oversized.exceptions=(0..250_000).map(|offset|serde_json::to_value(
        sam_domain::schedule::DatedCalendarOverride::new((start+chrono::TimeDelta::days(offset)).to_string(),vec![])
).unwrap()).collect();
    assert!(store.save_global_calendar("TOO-LARGE",0,Some(&oversized),&BTreeMap::new(),std::iter::empty::<(i64,&sam_domain::workspace::ProjectState,bool)>()).is_err());
    assert!(store.global_calendars().unwrap().is_empty());
    assert_eq!(store.load("P").unwrap().revision,1);
    drop(oversized);
    calendar.id="GLOBAL".into();calendar.hours_per_day=Hours::from_minutes(450);
    let mut request=CatalogRequest { calendar_id:"GLOBAL".into(),expected_catalog_revision:0,calendar:Some(calendar),copy:None,
        bindings:BTreeMap::from([("P".into(),"STANDARD-5D".into()),("Q".into(),"STANDARD-5D".into())]),
        expected_revisions:BTreeMap::from([("P".into(),1),("Q".into(),1)]),schedule:false };
    let stage=stage_catalog(&store,&request).unwrap();
    let commit=store.save_global_calendar(&request.calendar_id,0,request.calendar.as_ref(),&request.bindings,
        stage.sessions.iter().map(|s|(s.revision(),s.state(),s.dirty()))).unwrap();
    assert_eq!(commit,(1,vec![2,2]));
    request.expected_catalog_revision=1;request.expected_revisions.insert("P".into(),2);request.expected_revisions.insert("Q".into(),2);
    let stage=stage_catalog(&store,&request).unwrap();
    assert!(stage.sessions.iter().all(|s|!s.dirty()));
    assert_eq!(store.save_global_calendar("GLOBAL",1,request.calendar.as_ref(),&request.bindings,
        stage.sessions.iter().map(|s|(s.revision(),s.state(),s.dirty()))).unwrap(),(1,vec![2,2]));
    let p=store.load("P").unwrap();let mut session=Session::from_persisted_state(p.state,p.revision).unwrap();
    let mut changed=session.document().input.calendar.clone();changed.hours_per_day=Hours::from_whole(9);
    session.allow_direct_family_editing();
    session.execute(Command::CalendarUpdate {calendar:changed}).unwrap();
    assert!(store.save(2,session.state()).is_err());
    assert_eq!(store.load("P").unwrap().revision,2);
    // The complete preview is stale if a target has advanced, including a target
    // that would otherwise be a no-op. The catalog and other target stay exact.
    let mut changed=store.load("Q").unwrap().state;changed.document.name="Rival".into();
    assert_eq!(store.save(2,&changed).unwrap(),3);
    assert!(store.save_global_calendar("GLOBAL",1,request.calendar.as_ref(),&request.bindings,
        stage.sessions.iter().map(|s|(s.revision(),s.state(),s.dirty()))).is_err());
    assert_eq!(store.global_calendar("GLOBAL").unwrap().unwrap().revision,1);
    assert_eq!(store.load("P").unwrap().revision,2);
    request.calendar=None;request.bindings.clear();request.expected_revisions.insert("Q".into(),3);
    let stage=stage_catalog(&store,&request).unwrap();
    assert_eq!(store.save_global_calendar("GLOBAL",1,None,&request.bindings,
        stage.sessions.iter().map(|s|(s.revision(),s.state(),s.dirty()))).unwrap(),(2,vec![2,3]));
    assert!(store.global_calendar("GLOBAL").unwrap().unwrap().calendar.is_none());
    request.expected_catalog_revision=0;
    assert!(stage_catalog(&store,&request).is_err());
    drop(store);
    let reopened=Workspace::open_read_only(&path).unwrap();
    assert_eq!(reopened.global_calendar("GLOBAL").unwrap().unwrap().revision,2);
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_calendar_copies_reopen_in_all_three_destinations_with_source_pinned() {
    use sam_commands::calendars::{CatalogCopy, CatalogRequest, CopySource, UsageKind};
    use sam_domain::{calendars::CalendarType, schedule::DatedCalendarOverride};
    use sam_storage::Workspace;

    mod temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
    let temp = temp::TempDir::new();
    let path = temp.path().join("copy.db");
    let mut store = Workspace::create(&path).unwrap();
    for id in ["SOURCE", "TARGET"] {
        let mut doc = new_document(id, id, "2025-01-06 08:00").unwrap();
        if id == "SOURCE" {
            doc.input.calendar.calendar_type = Some(CalendarType::Project);
            doc.input.calendar.hours_per_day = Hours::from_minutes(450);
            doc.input.calendar.exceptions.push(json!(DatedCalendarOverride::new("2025-01-07".into(), vec![])));
        }
        store.save(0, Session::new(doc).unwrap().state()).unwrap();
    }
    let source = store.load("SOURCE").unwrap();
    let pin = CopySource { project_id: "SOURCE".into(), expected_revision: 1, calendar_id: source.state.document.input.calendar.id.clone() };
    let request = Request { expected_revision: 1, schedule: false, changes: vec![Change::CopyProjectCalendar {
        source: pin.clone(), new_id: "COPIED".into(), destination_type: CalendarType::Project,
    }] };
    let preview = calendars::preview_workspace(&store, "TARGET", &request).unwrap();
    assert!(calendars::commit_workspace(&path, "TARGET", &request, "wrong").is_err());
    assert_eq!(store.load("TARGET").unwrap().revision, 1);
    let saved = calendars::commit_workspace(&path, "TARGET", &request, &preview.preview_sha256).unwrap();
    let reopened = store.load("TARGET").unwrap();
    assert_eq!(json!(reopened.state), json!(saved.state));
    assert_eq!(json!(saved.state), json!(preview.project.state));
    assert!(calendars::commit_workspace(&path, "TARGET", &request, &preview.preview_sha256).is_err());

    for destination in [CalendarType::Global, CalendarType::Resource] {
        let id = destination.label();
        let request = CatalogRequest {
            calendar_id: id.into(), expected_catalog_revision: 0, calendar: None,
            copy: Some(CatalogCopy { source: pin.clone(), destination_type: destination }),
            bindings: Default::default(), expected_revisions: Default::default(), schedule: false,
        };
        let staged = calendars::stage_catalog(&store, &request).unwrap();
        assert!(calendars::commit_catalog(&path, &request, "wrong").is_err());
        assert!(store.global_calendar(id).unwrap().is_none());
        let approved = calendars::commit_catalog(&path, &request, &staged.preview_sha256).unwrap();
        assert_eq!(approved["approved"], staged.preview);
        let actual = Workspace::open_read_only(&path).unwrap().global_calendar(id).unwrap().unwrap().calendar.unwrap();
        assert_eq!(Some(&actual), staged.calendar.as_ref());
        assert_eq!(actual.calendar_type, Some(destination));
        assert_eq!(actual.hours_per_day.minutes(), 450);
        assert_eq!(actual.exceptions, source.state.document.input.calendar.exceptions);
        assert!(calendars::catalog_used_by(&store, id).unwrap().is_empty());
    }

    let unchanged = store.load("SOURCE").unwrap();
    assert_eq!(json!(unchanged.state), json!(source.state));
    assert_eq!(unchanged.revision, 1);
    let rows = calendars::used_by(&source.state.document, &pin.calendar_id);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].kind, rows[0].id.as_str()), (UsageKind::ProjectDefault, "SOURCE"));
    let mut edited = source.state;
    edited.document.name = "Changed".into();
    store.save(1, &edited).unwrap();
    let stale = CatalogRequest {
        calendar_id: "STALE".into(), expected_catalog_revision: 0, calendar: None,
        copy: Some(CatalogCopy { source: pin, destination_type: CalendarType::Global }),
        bindings: Default::default(), expected_revisions: Default::default(), schedule: false,
    };
    assert!(calendars::stage_catalog(&store, &stale).is_err());
    assert!(store.global_calendar("STALE").unwrap().is_none());
}

#[test]
fn typed_copies_preserve_local_base_and_materialize_effective_time_for_catalog() {
    use sam_commands::calendars::CopySource;
    use sam_domain::{calendars::CalendarType, schedule::DatedCalendarOverride};
    let mut source = fixture();
    let input = &mut source.state.document.input;
    let mut base = input.calendar.clone();
    base.calendar_type = Some(CalendarType::Global);
    base.id = "BASE".into();
    base.exceptions.push(json!(DatedCalendarOverride::new("2025-01-07".into(), vec![])));
    input.calendar.calendar_type = Some(CalendarType::Project);
    input.calendar.working_weekdays = vec![1];
    input.calendar.weekday_intervals.insert(2, vec![]);
    input.calendar.base_calendar_id = Some(base.id.clone());
    input.additional_calendars.push(base);
    let pin = CopySource { project_id: "CAL".into(), expected_revision: 7, calendar_id: input.calendar.id.clone() };
    let local = calendars::copy_definition(&source, &pin, "LOCAL", CalendarType::Project, true).unwrap();
    assert_eq!(local.base_calendar_id.as_deref(), Some("BASE"));
    assert_eq!(local.weekday_intervals[&2].len(), 0);
    let catalog = calendars::copy_definition(&source, &pin, "CATALOG", CalendarType::Global, false).unwrap();
    assert!(catalog.base_calendar_id.is_none());
    assert_eq!(catalog.working_weekdays, [1, 3, 4, 5]);
    assert_eq!(catalog.work_intervals, source.state.document.input.calendar.work_intervals);
    assert!(catalog.weekday_intervals.is_empty());
    assert_eq!(catalog.exceptions.len(), 1);
}
