use sam_commands::{Session, Command, new_document, criticality};
use sam_domain::schedule::Hours;

fn scheduled(short_minutes:u32, threshold:i32, method:&str)->Session {
    let mut s=Session::new(new_document("CRIT", "Criticality", "2036-03-03 08:00").unwrap()).unwrap();
    for (id,h) in [("LONG",5),("SHORT",1)] {
        s.execute(Command::UpsertActivity{previous_id:None,id:id.into(),name:id.into(),wbs:"ROOT".into(),duration_hours:h}).unwrap();
    }
    let mut d=s.document().clone();
    d.settings.calculation_rules=Some("source_22_12".into());
    d.settings.total_float_method=method.into();
    d.settings.critical_threshold_hours=threshold;
    d.input.activities.iter_mut().find(|a|a.id=="SHORT").unwrap().duration_hours=Hours::from_minutes(short_minutes);
    let mut s=Session::new(d).unwrap();s.schedule().unwrap();s
}

#[test]
fn threshold_is_inclusive_exact_minutes_and_read_only(){
    for (duration,threshold,critical) in [(180,2,true),(179,2,false),(181,2,true),(150,2,false),(150,3,true),(300,0,true),(300,-1,false),(150,i32::MIN,false),(150,i32::MAX,true)] {
        let s=scheduled(duration,threshold,"finish_float");let before=serde_json::to_vec(s.state()).unwrap();
        let r=criticality::report(&s).unwrap();let row=r.rows.iter().find(|r|r.key.activity=="SHORT").unwrap();
        assert_eq!(row.total_float_minutes,Some(300-i64::from(duration)));
        assert_eq!(row.critical,Some(critical));assert_eq!(before,serde_json::to_vec(s.state()).unwrap());
        assert_eq!(r.threshold_hours,threshold);
    }
}

#[test]
fn selected_float_policy_is_disclosed_without_path_inference(){
    for method in ["start_float","finish_float","smallest_of_start_and_finish"] {
        let s=scheduled(150,2,method);let r=criticality::report(&s).unwrap();
        assert_eq!(r.total_float_method,method);assert_eq!(r.rows.len(),2);
        assert_eq!(r.rows[0].key.activity,"LONG");assert_eq!(r.rows[1].total_float_minutes,Some(150));
        let restored=Session::from_persisted_state(s.state().clone(),42).unwrap();
        assert_eq!(criticality::report(&restored).unwrap().revision,42);
    }
}

#[test]
fn missing_stale_and_tampered_calculations_are_not_classified(){
    let new=Session::new(new_document("EMPTY","Empty","2036-03-03 08:00").unwrap()).unwrap();
    assert!(criticality::report(&new).unwrap_err().contains("run Schedule"));
    let s=scheduled(150,2,"finish_float");
    let mut state=s.state().clone();state.calculation.as_mut().unwrap().engine_source_sha256="old".into();
    let reopened=Session::from_persisted_state(state,2).unwrap();assert!(criticality::report(&reopened).is_err());
    let mut state=s.state().clone();state.calculation.as_mut().unwrap().activities[0].values.insert("total_float_hr_cnt".into(),"999".into());
    assert!(Session::from_persisted_state(state,2).is_err());
    for (longest,multiple) in [(true,false),(false,true)] {
        let mut state=s.state().clone();state.document.settings.critical_method=if longest{"longest_path"}else{"total_float"}.into();state.document.settings.multiple_float_paths=multiple;
        // r19-cli: the refusal is in plain words now and still names the setting it needs (no path membership is inferred).
        let reopened=Session::from_persisted_state(state,2).unwrap();assert!(criticality::report(&reopened).unwrap_err().contains("found by total float with multiple float paths off"));
    }
}

#[test]
fn completed_float_is_unavailable_and_negative_float_is_critical(){
    let s=scheduled(150,0,"finish_float");let mut d=s.document().clone();
    let a=d.input.activities.iter_mut().find(|a|a.id=="SHORT").unwrap();
    a.status="completed".into();a.actual_start=Some("2036-03-03 08:00".into());a.actual_finish=Some("2036-03-03 10:30".into());
    d.input.project.must_finish_by=Some("2036-03-03 12:00".into());
    let mut s=Session::new(d).unwrap();s.schedule().unwrap();let r=criticality::report(&s).unwrap();
    let short=r.rows.iter().find(|a|a.key.activity=="SHORT").unwrap();assert_eq!(short.critical,None);assert_eq!(short.total_float_hours,None);
    let long=r.rows.iter().find(|a|a.key.activity=="LONG").unwrap();assert!(long.total_float_minutes.unwrap()<0);assert_eq!(long.critical,Some(true));
}
