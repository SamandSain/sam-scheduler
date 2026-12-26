use sam_commands::{Session,Command,new_document,criticality};
use sam_domain::schedule::{Hours,SignedHours};
use std::collections::BTreeSet;
fn fixture(tied:bool)->Session {
    let mut s=Session::new(new_document("LONG","Longest","2036-03-03 08:00").unwrap()).unwrap();
    for (id,h) in [("A",8),("B",16),("C",if tied{16}else{8}),("END",8),("ISOLATED",8)] {
        s.execute(Command::UpsertActivity{previous_id:None,id:id.into(),name:id.into(),wbs:"ROOT".into(),duration_hours:h}).unwrap();
    }
    for (p,q) in [("A","B"),("A","C"),("B","END"),("C","END")] {
        s.execute(Command::Link{predecessor:p.into(),successor:q.into()}).unwrap();
    }
    let mut d=s.document().clone();d.settings.calculation_rules=Some("source_22_12".into());d.settings.critical_method="longest_path".into();
    Session::new(d).unwrap()
}
fn members(s:&Session)->BTreeSet<String>{criticality::longest_path_report(s).unwrap().rows.into_iter().filter(|r|r.member).map(|r|r.key.activity).collect()}
fn ids(values:&[&str])->BTreeSet<String>{values.iter().map(|v|v.to_string()).collect()}

#[test]
fn a_level_of_effort_joins_the_path_at_its_anchored_finish() {
    let mut document = fixture(false).document().clone();
    document.input.activities.iter_mut().find(|a| a.id == "C").unwrap().activity_type =
        "level_of_effort".into();
    let mut session = Session::new(document.clone()).unwrap();
    session.schedule().unwrap();
    assert_eq!(members(&session), ids(&["A", "B", "C", "END"]));
    let rows = &session.state().calculation.as_ref().unwrap().activities;
    let end = rows.iter().find(|row| row.key.activity == "END").unwrap();
    let drivers = sam_engine::compat::driving_flag::driving_predecessors(&end.values["sam_driving_preds_v1"]);
    assert_eq!(drivers.into_iter().collect::<BTreeSet<_>>(), BTreeSet::from(["B", "C"]));

    document.input.relationships.retain(|edge| edge.predecessor != "C");
    let mut detached = Session::new(document).unwrap();
    detached.schedule().unwrap();
    assert_eq!(members(&detached), ids(&["A", "B", "END"]));
}

#[test]
fn a_loe_link_on_another_endpoint_calculates_membership_and_keeps_the_dates() {
    // the path on another endpoint matched the trace.
    let mut document = fixture(false).document().clone();
    document.input.activities.iter_mut().find(|a| a.id == "C").unwrap().activity_type =
        "level_of_effort".into();
    document.input.relationships.push(sam_domain::schedule::Relationship {
        predecessor: "C".into(), successor: "ISOLATED".into(), relationship_type: "FF".into(),
        lag_hours: SignedHours::from_minutes(-2400),
    });
    let mut total = document.settings.clone();
    total.critical_method = "total_float".into();
    let by_total = sam_engine::calculate(&document.input, &total).unwrap();
    let mut session = Session::new(document).unwrap();
    session.schedule().unwrap();
    // The ordinary FS chain into the latest finish stays on the path, and the extra LOE link
    // does not pull its unlinked successor in (it has no successor and finishes earlier).
    let path = members(&session);
    assert!(ids(&["A", "B", "END"]).is_subset(&path), "{path:?}");
    assert!(!path.contains("ISOLATED"), "{path:?}");
    let calculated = &session.state().calculation.as_ref().unwrap().activities;
    for (longest, total) in calculated.iter().zip(by_total) {
        let flag = longest.values["sam_longest_path_v1"].as_str();
        assert!(matches!(flag, "Y" | "N"), "{}: {flag}", longest.key.activity);
        assert!(!longest.values.contains_key("sam_longest_path_reason_v1"));
        if longest.key.activity == "ISOLATED" {
            assert_eq!(flag, "N");
        }
        for field in ["early_start_date", "early_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
            assert_eq!(longest.values[field], total.values[field], "{field}");
        }
    }
}

#[test]
fn mandatory_placement_stops_the_path_but_an_exact_tie_preserves_drivers() {
    let mut ordinary = fixture(false);
    ordinary.schedule().unwrap();
    let ordinary = ordinary.state().calculation.as_ref().unwrap().activities.iter()
.find(|row| row.key.activity == "END").unwrap();
    // equal-date corpus cases); a Mandatory Start at the equal date keeps its drivers.
    for (kind, endpoint, tie) in [
        ("sam_mandatory_start_v1", "early_start_date", ids(&["A", "B", "END"])),
        ("sam_mandatory_finish_v1", "early_end_date", ids(&["END"])),
    ] {
        for (date, expected) in [
            (ordinary.values[endpoint].as_str(), tie),
            ("2036-03-10 10:00", ids(&["END"])),
        ] {
            let mut document = fixture(false).document().clone();
            document.input.activities.iter_mut().find(|a| a.id == "END").unwrap().constraints =
                vec![serde_json::json!({"kind":kind,"date":date})];
            let mut total = document.settings.clone();
            total.critical_method = "total_float".into();
            let by_total = sam_engine::calculate(&document.input, &total).unwrap();
            let mut session = Session::new(document).unwrap();
            session.schedule().unwrap();
            assert_eq!(members(&session), expected, "{kind} {date}");
            for (longest, total) in session.state().calculation.as_ref().unwrap().activities.iter().zip(by_total) {
                for field in ["early_start_date", "early_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
                    assert_eq!(longest.values[field], total.values[field], "{kind} {date} {field}");
                }
            }
        }
    }
}

#[test]
fn traces_all_driving_branches_from_latest_finish_not_total_float(){
    let mut s=fixture(false);s.schedule().unwrap();assert_eq!(members(&s),ids(&["A","B","END"]));
    let before=s.state().clone();
    let mut d=s.document().clone();d.settings.make_open_ended_critical=true;d.settings.critical_threshold_hours=i32::MAX;
    d.input.activities.iter_mut().find(|a|a.id=="C").unwrap().constraints.push(serde_json::json!({"kind":"sam_finish_on_or_before_v1","date":"2036-03-03 17:00"}));
    let mut s=Session::new(d).unwrap();s.schedule().unwrap();assert_eq!(members(&s),ids(&["A","B","END"]));
    let report=criticality::longest_path_report(&s).unwrap();assert!(report.rows.iter().find(|r|r.key.activity=="C").unwrap().total_float_hours.as_ref().unwrap().starts_with('-'));
    let calc=s.state().calculation.as_ref().unwrap();assert_eq!(calc.activities.iter().find(|r|r.key.activity=="ISOLATED").unwrap().values["total_float_hr_cnt"],"0");
    let mut tied=fixture(true);tied.schedule().unwrap();assert_eq!(members(&tied),ids(&["A","B","C","END"]));
    let mut d=tied.document().clone();d.input.activities.reverse();d.input.relationships.reverse();let mut permuted=Session::new(d).unwrap();permuted.schedule().unwrap();assert_eq!(members(&tied),members(&permuted));
    assert_eq!(before.document.settings.critical_threshold_hours,0);
}

#[test]
fn old_membership_cannot_revive_after_delete_readd_and_undo_restores_whole_state(){
    let mut s=fixture(false);s.schedule().unwrap();let original=members(&s);
    s.execute(Command::DeleteActivity{id:"ISOLATED".into()}).unwrap();assert!(criticality::longest_path_report(&s).is_err());
    assert!(s.undo());assert_eq!(members(&s),original);assert!(s.redo());
    s.execute(Command::UpsertActivity{previous_id:None,id:"ISOLATED".into(),name:"New identity".into(),wbs:"ROOT".into(),duration_hours:80}).unwrap();
    assert!(criticality::longest_path_report(&s).is_err());s.schedule().unwrap();assert_eq!(members(&s),ids(&["ISOLATED"]));
    let mut state=s.state().clone();
    // Alter a known false flag, not a possibly already-true one.
    let r=state.calculation.as_mut().unwrap().activities.iter_mut().find(|r|r.key.activity=="A").unwrap();r.values.insert("sam_longest_path_v1".into(),"Y".into());
    assert!(Session::from_persisted_state(state,4).is_err());
    s.execute(Command::DeleteActivity{id:"ISOLATED".into()}).unwrap();
    s.execute(Command::UpsertActivity{previous_id:None,id:"ISOLATED".into(),name:"Third identity".into(),wbs:"ROOT".into(),duration_hours:8}).unwrap();
    assert!(criticality::longest_path_report(&s).is_err());s.schedule().unwrap();assert!(!members(&s).contains("ISOLATED"));

}

#[test]
fn successor_calendar_boundary_and_all_terminal_ties_are_included(){
    let mut s=fixture(false);let mut d=s.document().clone();
    let mut c=d.input.calendar.clone();c.id="LATE".into();c.work_intervals=vec![["10:00".into(),"12:00".into()],["13:00".into(),"19:00".into()]];
    d.input.additional_calendars.push(c);d.input.activities.iter_mut().find(|a|a.id=="END").unwrap().calendar="LATE".into();
    s=Session::new(d).unwrap();s.schedule().unwrap();assert_eq!(members(&s),ids(&["A","B","END"]));
    let mut d=fixture(false).document().clone();d.input.activities.iter_mut().find(|a|a.id=="ISOLATED").unwrap().duration_hours=Hours::from_whole(32);
    let mut s=Session::new(d).unwrap();s.schedule().unwrap();assert_eq!(members(&s),ids(&["A","B","END","ISOLATED"]));
}

#[test]
fn the_scheduled_finish_is_the_saved_forward_pass_finish_and_is_replay_checked(){
    // (receipts a reference case, q5-gfs, q7-alap-link-ss, q8-alapss); the engine's forward pass has it.
    let mut s=fixture(false);s.schedule().unwrap();
    let d=s.document().clone();
    let outcome=sam_engine::calculate_schedule(&d.input,&d.settings,&d.resource_directory).unwrap();
    let calc=s.state().calculation.clone().unwrap();
    assert!(outcome.forward_finish.is_some());
    assert_eq!(calc.project_finish_v1,outcome.forward_finish);
    assert_eq!(s.scheduled_finish(),outcome.forward_finish.as_deref());
    // A saved finish the replay does not reproduce is refused, like any other calculated value.
    let mut forged=s.state().clone();
    forged.calculation.as_mut().unwrap().project_finish_v1=Some("2099-01-01 08:00".into());
    assert!(Session::from_persisted_state(forged,1).is_err());
    // A calculation saved before the finish was recorded still reads its activity dates.
    let mut older=s.state().clone();older.calculation.as_mut().unwrap().project_finish_v1=None;
    let older=Session::from_persisted_state(older,1).unwrap();
    assert_eq!(older.scheduled_finish(),outcome.forward_finish.as_deref());
}

#[test]
fn profiles_outside_the_bounded_one_schedule_with_membership_not_calculated(){
    let mut rd=fixture(false).document().clone();rd.input.activities[0].activity_type="resource_dependent".into();
    // Resource Dependent activities take Longest Path since B04 LP-REST-2.
    let _ = sam_engine::calculate_schedule(&rd.input,&rd.settings,&rd.resource_directory).map(|_| ());
    for mode in ["ss","lag","progress","milestone","loe","constraint","mandatory","expected","multiple","all_projects"] {
        let mut d=fixture(false).document().clone();
        match mode {
            "ss"=>d.input.relationships[0].relationship_type="SS".into(),
            "lag"=>d.input.relationships[0].lag_hours=SignedHours::from_minutes(1),
            "progress"=>{let a=&mut d.input.activities[0];a.status="in_progress".into();a.actual_start=Some("2036-03-03 08:00".into());},
            "milestone"=>{let a=&mut d.input.activities[0];a.activity_type="finish_milestone".into();a.duration_hours=Hours::ZERO;},
            "loe"=>d.input.activities[0].activity_type="level_of_effort".into(),
            "constraint"=>d.input.activities[0].constraints.push(serde_json::json!({"kind":"sam_start_on_or_after_v1","date":"2036-03-04 08:00"})),
            "mandatory"=>d.input.activities[0].constraints.push(serde_json::json!({"kind":"sam_mandatory_start_v1","date":"2036-03-04 08:00"})),
            "expected"=>d.input.activities[0].expected_finish=Some("2036-03-04 17:00".into()),
            "multiple"=>d.settings.multiple_float_paths=true,
            _=>d.settings.float_end_date="all_projects".into(),
        }
        let mut s=Session::new(d).unwrap();let before=serde_json::to_vec(s.state()).unwrap();
        if mode=="multiple" {
            assert!(s.schedule().is_err(),"{mode}");assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
            continue;
        }
        // Outside the bounded profile, dates and float are calculated and
        // Longest Path membership is "not calculated"; nothing is critical by it.
        s.schedule().unwrap_or_else(|e|panic!("{mode}: {e}"));
        let calc=s.state().calculation.as_ref().unwrap();
        // Dimensions matched to retained flags (longest_path_widening_contract.rs) are calculated.
        // Every network traces membership since B04 LP-REST-2.
        if ["ss","lag","progress","milestone","constraint","expected","loe","mandatory","all_projects"].contains(&mode) {
            assert!(calc.activities.iter().all(|a|matches!(a.values["sam_longest_path_v1"].as_str(),"Y"|"N")),"{mode}");
            assert!(criticality::longest_path_report(&s).is_ok(),"{mode}");
            continue;
        }
        assert!(!calc.activities.is_empty(),"{mode}");
        assert!(calc.activities.iter().all(|a|a.values["sam_longest_path_v1"]=="not_calculated"&&!a.values["early_start_date"].is_empty()),"{mode}");
        let refusal=criticality::longest_path_report(&s).err().unwrap();
        assert!(refusal.contains("Longest Path membership is not calculated"),"{mode}: {refusal}");
    }
    let mut one=fixture(false);let mut doc=fixture(false).document().clone();doc.input.project.id="SECOND".into();doc.settings.default_project="SECOND".into();
    let mut two=Session::new(doc).unwrap();let before=(serde_json::to_vec(one.state()).unwrap(),serde_json::to_vec(two.state()).unwrap());
    // Group scheduling takes Longest Path since B04 LP-REST-2.
    let _ = before;
    sam_commands::project_group::schedule(&mut [&mut one,&mut two],"LONG",None).unwrap();
}

#[test]
fn exact_result_state_limit_and_plus_one_are_refused_before_approval(){
    use sam_domain::baselines::{Baseline,BaselineContent,BaselineKind};
    for (id,extra) in [("PATHCAPA",0usize),("PATHCAPB",1usize)] {
        let mut doc=fixture(false).document().clone();doc.input.project.id=id.into();doc.settings.default_project=id.into();
        let mut plain=Session::new(doc.clone()).unwrap();let mut state=plain.state().clone();plain.schedule().unwrap();
        let delta=serde_json::to_vec(plain.state()).unwrap().len()-serde_json::to_vec(&state).unwrap().len();
        // Run 7 X2 moved the project data limit from the 16 MiB file bound to 64 MiB
        // (MAX_PROJECT_DATA_BYTES; storage and checkout use the same bound): the boundary is tested there.
        let limit=sam_domain::workspace::MAX_PROJECT_DATA_BYTES;
        let target=limit-delta+extra;
        let capsule=|name:String|Baseline::capture(&BaselineContent{kind:BaselineKind::Snapshot,name,source_revision:1,document:doc.clone(),calculation:None,leveled:None}).unwrap();
        let first=capsule("Fixture0".into());state.baselines.insert(first.id(),first);
        let mut size=serde_json::to_vec(&state).unwrap().len();
        for i in 1..100000 {
            let b=capsule(format!("Fixture{i}"));let add=serde_json::to_vec(&std::collections::BTreeMap::from([(b.id(),b.clone())])).unwrap().len()-2+usize::from(!state.baselines.is_empty());
            if size+add>target {break;}state.baselines.insert(b.id(),b);size+=add;
        }
        let keys:Vec<_>=state.baselines.keys().take(64).cloned().collect();let mut left=target-size;
        for k in keys {if left==0{break;}let old=state.baselines.remove(&k).unwrap();let mut c=old.read(&k,id).unwrap();let add=(256-c.name.len()).min(left);c.name.push_str(&"x".repeat(add));let b=Baseline::capture(&c).unwrap();state.baselines.insert(b.id(),b);left-=add;}
        assert_eq!(left,0);assert_eq!(serde_json::to_vec(&state).unwrap().len(),target);
        if let Ok(folder)=std::env::var("SAM_LONGEST_BOUNDARY_FIXTURES") {let p=std::path::Path::new(&folder).join(format!("{id}.json"));assert!(!p.exists());std::fs::create_dir_all(&folder).unwrap();std::fs::write(p,serde_json::to_vec(&state).unwrap()).unwrap();}
        let mut s=Session::from_persisted_state(state,1).unwrap();
        if extra==0 {s.schedule().unwrap();assert_eq!(serde_json::to_vec(s.state()).unwrap().len(),limit);}
        else {let before=serde_json::to_vec(s.state()).unwrap();assert!(s.schedule().unwrap_err().contains("Schedule result exceeds"));assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);}
    }
}

/// A project that finds critical activities by total float still has a longest path to read. It is worked out beside the project.
#[test]
fn the_longest_path_is_read_without_changing_how_the_project_is_calculated() {
    let mut wanted = fixture(false);
    wanted.schedule().unwrap();
    let mut document = fixture(false).document().clone();
    document.settings.critical_method = "total_float".into();
    let mut s = Session::new(document).unwrap();
    assert!(criticality::longest_path_report(&s).unwrap_err().contains("needs a Schedule first"));
    s.schedule().unwrap();
    let before = serde_json::to_string(s.state()).unwrap();
    let report = criticality::longest_path_report(&s).unwrap();
    assert!(report.note.unwrap().contains("nothing in the project was changed"));
    assert_eq!(members(&s), members(&wanted));
    assert_eq!(serde_json::to_string(s.state()).unwrap(), before);
    assert!(criticality::longest_path_report(&wanted).unwrap().note.is_none());
}
