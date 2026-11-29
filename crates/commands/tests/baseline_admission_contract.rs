use sam_commands::{Session, new_document};
use sam_domain::{baselines, workspace::ProjectState};
use sam_storage::Workspace;
use serde_json::json;
use std::{path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};
static NEXT: AtomicUsize=AtomicUsize::new(0);
fn path()->PathBuf {std::env::temp_dir().join(format!("baseline-admission-{}-{}.db",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)))}
fn fixture(id:&str)->ProjectState {
    let mut s=Session::new(new_document(id,"Admission","2036-03-03 08:00").unwrap()).unwrap();
    let mut db=Workspace::create(&path()).unwrap();s.save(&mut db).unwrap();s.capture_baseline("Snapshot").unwrap();s.state().clone()
}
fn unreadable(mut state:ProjectState,kind:&str)->ProjectState {
    let (_,mut b)=state.baselines.pop_first().unwrap();
    let mut v:serde_json::Value=serde_json::from_str(&b.snapshot_json).unwrap();
    match kind {
        "future_schema"=>v["future_extension"]=json!(true),
        "future_kind"=>v["kind"]=json!("sam_local_baseline_v999"),
        "wrong_owner"=>v["document"]["input"]["project"]["id"]=json!("OTHER"),
        "malformed"=>{},
        _=>panic!("unknown fixture"),
    }
    b.snapshot_json=if kind=="malformed" {"not JSON".into()} else {serde_json::to_string(&v).unwrap()};
    state.baselines.insert(b.id(),b);state
}
fn emit(name:&str,state:&ProjectState) {
    if let Some(root)=std::env::var_os("SAM_BASELINE_ADMISSION_EVIDENCE") {
        let p=PathBuf::from(root).join(format!("{name}.json"));assert!(!p.exists());std::fs::write(p,serde_json::to_vec(state).unwrap()).unwrap();
    }
}
#[test]
fn full_read_not_only_checksum_verification_is_required() {
    let good=fixture("VALID");baselines::require_readable_admission(&good).unwrap();emit("VALID",&good);
    for (kind,id) in [("future_schema","FUTURE_SCHEMA"),("future_kind","FUTURE_KIND"),("wrong_owner","WRONG_OWNER"),("malformed","MALFORMED")] {
        let state=unreadable(fixture(id),kind);let (key,b)=state.baselines.first_key_value().unwrap();
        if kind=="future_schema" {b.verify(key,id).unwrap();}
        assert!(baselines::require_readable_admission(&state).unwrap_err().contains("New project admission requires readable baseline capsules"));emit(id,&state);
    }
    // A readable historical capsule is not rejected merely for having no current engine calculation.
    let mut inherited=fixture("INHERITED");for b in inherited.baselines.values_mut(){b.inherited_from=Some("INHERITED".into());}
    inherited.document.input.project.id="DESTINATION".into();inherited.document.settings.default_project="DESTINATION".into();
    baselines::require_readable_admission(&inherited).unwrap();
}
#[test]
fn sqlite_initial_create_and_late_group_failure_are_atomic() {
    let good=fixture("A_GOOD");let bad=unreadable(fixture("Z_BAD"),"future_schema");let mut db=Workspace::create(&path()).unwrap();
    for kind in ["future_schema","future_kind","wrong_owner","malformed"] {
        let state=unreadable(fixture("REFUSED"),kind);
        assert!(db.save(0,&state).unwrap_err().contains("New project admission requires readable baseline capsules"));assert!(db.list().unwrap().is_empty());
        let c=rusqlite::Connection::open(db.path()).unwrap();assert_eq!(c.query_row("SELECT count(*) FROM revisions",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    assert!(db.create_projects([&good,&bad]).is_err());assert!(db.list().unwrap().is_empty());
    assert_eq!(db.save(0,&good).unwrap(),1);assert_eq!(db.load("A_GOOD").unwrap().state.baselines,good.baselines);
    let mut edited=good.clone();edited.document.name="Must roll back".into();
    assert!(db.save_project_group([(1,&edited,true),(0,&bad,true)]).is_err());
    assert_eq!(db.load("A_GOOD").unwrap().revision,1);assert_eq!(db.load("A_GOOD").unwrap().state.document.name,good.document.name);
}
#[test]
fn existing_unreadable_sqlite_history_remains_editable_and_exact() {
    let good=fixture("LEGACY");let bad=unreadable(good.clone(),"future_schema");let mut db=Workspace::create(&path()).unwrap();db.save(0,&good).unwrap();
    let raw=serde_json::to_string(&bad).unwrap();let hash=sam_domain::sha256(raw.as_bytes());let c=rusqlite::Connection::open(db.path()).unwrap();
    for table in ["projects","revisions"] {c.execute(&format!("UPDATE {table} SET payload=?1,sha256=?2 WHERE project_id='LEGACY'"),rusqlite::params![raw,hash]).unwrap();}drop(c);
    let mut s=Session::open(&db,"LEGACY").unwrap();s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"NEW","name":"Live edit","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.save(&mut db).unwrap();assert_eq!(db.load("LEGACY").unwrap().state.baselines,bad.baselines);
}
