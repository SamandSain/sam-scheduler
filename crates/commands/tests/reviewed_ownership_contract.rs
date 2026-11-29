mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Session,Command,new_document,resource_network,resource_local_review,lan::ProjectRevision};
use serde_json::{Value,json};

fn base()->Session {
 let mut d=json!(new_document("OWNED","Ownership","2025-01-06 08:00").unwrap());
 d["resource_directory"]=json!([{"id":"L","name":"L","resource_type":"labor","calendar_id":"STANDARD-5D"},{"id":"N","name":"N","resource_type":"nonlabor"},{"id":"M","name":"M","resource_type":"material"}]);
 d["resource_details"]=json!([{"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[],"price_per_base_unit":null},{"kind":"sam_resource_role_v1","id":"ROLE","name":"Role"},{"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"ROLE","proficiency":"master"}]);
 d["cost_accounts"]=json!([{"kind":"sam_cost_account_v1","id":"C","name":"C","description":"","parent_id":null}]);
 d["input"]["activities"]=json!([{"id":"A","wbs":"ROOT","type":"task_dependent","calendar":"STANDARD-5D","duration_hours":8,"status":"not_started","duration_type":"fixed_duration_and_units","percent_complete_type":"duration","actual_start":null,"actual_finish":null,"constraints":[],"resources":[{"kind":"sam_resource_assignment_v1","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8","fixed_units_per_hour":"1"}],"expected_finish":null},{"id":"B","wbs":"ROOT","type":"task_dependent","calendar":"STANDARD-5D","duration_hours":4,"status":"not_started","duration_type":"fixed_duration_and_units","percent_complete_type":"duration","actual_start":null,"actual_finish":null,"constraints":[],"resources":[],"expected_finish":null}]);
 d["activity_names"]=json!({"A":"A","B":"B"});
 let mut s=Session::new(serde_json::from_value(d).unwrap()).unwrap();
 // Working-copy setup for the reviewed-family fixtures (Session::new is the create-only exception).
 s.execute(serde_json::from_value(json!({"command":"add_wbs","id":"W0","name":"W0","parent":"ROOT"})).unwrap()).unwrap();
 s.execute(serde_json::from_value(json!({"command":"add_wbs","id":"W9","name":"W9","parent":"ROOT"})).unwrap()).unwrap();
 for id in ["ALT","ALT2"] {let mut c=s.document().input.calendar.clone();c.id=id.into();s.execute(Command::AddCalendar{calendar:c}).unwrap();}
 s.execute(serde_json::from_value(json!({"command":"save_global_change","replace":false,"rule":{"id":"G0","name":"Rule0","match_mode":"all","conditions":[{"field":"wbs_id","operator":"within","value":"ROOT"}],"then":[{"field":"activity_name","operator":"append","value":" y"}],"else":[]}})).unwrap()).unwrap();
 for c in [
  json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":8,"replace":false}),
  json!({"command":"save_activity_code_definition","id":"EMPTY","name":"Empty","max_length":8,"replace":false}),
  json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"N","name":"North","description":""},"replace":false}),
  json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"S","name":"South","description":""},"replace":false}),
  json!({"command":"save_activity_text_field","id":"TXT","name":"Text","replace":false}),
 ] {s.execute(serde_json::from_value(c).unwrap()).unwrap();}
 s.schedule().unwrap();s
}
fn stage(s:&Session,c:Value,distribution:bool)->Session {
 let r=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[c],"schedule":false})).unwrap();
 let current=ProjectRevision{revision:s.revision(),state:s.state().clone()};
 if distribution {resource_network::stage_distribution(current,&r)} else {resource_network::stage(current,&r)}.unwrap()
}
fn detail(record:Value,replace:bool)->Value {json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":replace}})}

#[test]
fn resource_owned_families_deny_generic_but_review_commit_and_noop_are_clean() {
 // Exhaustive patterns: adding a typed resource/assignment field forces inventory review.
 // New document roots must also be classified as owned, deferred or unowned.
 let sam_domain::workspace::ProjectDocument {
  native_compat:_,
  global_changes:_,thresholds:_,finance:_,resource_cost_accounts:_,resource_details:_,
  activity_planned_finishes:_,activity_numbering:_,activity_udf_definitions:_,activity_udf_values:_,
  activity_code_assignments:_,activity_code_directory:_,structure_codes:_,subject_udfs:_,
  cost_accounts:_,expense_categories:_,activity_expenses:_,activity_steps:_,activity_notes:_,
  activity_details:_,project_issues:_,project_risks:_,top_down:_,project_record:_,resource_directory:_,schema_version:_,name:_,input:_,
  interproject_relationships:_,settings:_,activity_names:_,wbs_names:_,wbs_categories:_,wbs_details:_,activity_source_codes:_,wbs_source_codes:_,adopted_families:_,source_project_ids:_,activity_guids:_,
  source_xer:_,original_source_xer:_,assignment_pricing:_
 }=base().document().clone();
 let directory=base().document().resource_directory[0].clone();
 let sam_domain::workspace::LocalResource{dated_capacities,capacity_units_per_hour,flat_price_per_hour,dated_prices,mspdi_rates,overtime_factor,id,name,resource_type,calendar_id,shift,parent_id,active,notes,contact}=directory;
 let _=(dated_capacities,capacity_units_per_hour,flat_price_per_hour,dated_prices,mspdi_rates,overtime_factor,id,name,resource_type,calendar_id,shift,parent_id,active,notes,contact);
 let row=sam_domain::assignments::ResourceAssignment::read(&base().document().input.activities[0].resources[0]).unwrap();
 let sam_domain::assignments::ResourceAssignment{distribution,actual_cost,kind,resource_id,planned_units_hours,remaining_units_hours,actual_units_hours,fixed_units_per_hour,pricing,primary,overtime_factor,actual_overtime_units_hours,drives_activity:_,actual_start,actual_finish,remaining_units_per_hour,planned_duration_hours,remaining_duration_hours,lag_hours,planned_start:_,planned_finish:_,planned_cost:_}=row;
 let _=(distribution,actual_cost,kind,resource_id,planned_units_hours,remaining_units_hours,actual_units_hours,fixed_units_per_hour,pricing,primary,overtime_factor,actual_overtime_units_hours,actual_start,actual_finish,remaining_units_per_hour,planned_duration_hours,remaining_duration_hours,lag_hours);
 let buckets:Vec<_>=[8,9,10,11,13,14,15,16].into_iter().map(|h|json!({"start":format!("2025-01-06 {h:02}:00"),"finish":format!("2025-01-06 {:02}:00",h+1),"planned_units_hours":"1","remaining_units_hours":"1"})).collect();
 let cases=vec![
 ("directory-add",json!({"command":"add_resource","id":"X","name":"X","resource_type":"labor"}),false),
 ("directory-edit",json!({"command":"edit_resource","id":"L","name":"Changed","resource_type":"nonlabor"}),false),
 ("directory-delete",json!({"command":"delete_resource","id":"N"}),false),
 ("calendar-binding",json!({"command":"assign_resource_calendar","resource_id":"L","calendar_id":null}),false),
 // X11: resource notes are resource-owned like every other directory field.
 ("resource-notes",json!({"command":"set_resource_notes","resource_id":"L","notes":"Night work only"}),false),
 ("flat-price",json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"2.50"}}),false),
 ("dated-price",json!({"command":"set_dated_resource_prices","resource_id":"L","prices":[{"effective":"2025-01-06 08:00","price_per_hour":{"currency":"USD","amount":"2.50"}}]}),false),
 ("flat-capacity",json!({"command":"set_resource_capacity","resource_id":"L","units_per_hour":"1.5"}),false),
 ("dated-capacity",json!({"command":"set_dated_resource_capacities","resource_id":"L","capacities":[{"effective":"2025-01-06 08:00","units_per_hour":"1.5"}]}),false),
 ("hours",json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"9","remaining_units_hours":"9"}),false),
 ("fixed-rate",json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"L","units_per_hour":"2"}),false),
 ("progress-actual-remaining",json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"2","remaining_units_hours":"4"}]}),false),
 ("primary-resource",json!({"command":"set_primary_resource","activity_id":"A","resource_id":"L"}),false),
 ("actual-money",json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"USD","amount":"0"}}),false),
 ("assignment-pricing",json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"L","price_type":2,"override_price_per_hour":null}),false),
 ("assignment-overtime-hours",json!({"command":"set_assignment_overtime_hours","activity_id":"A","resource_id":"L","hours":"4"}),false),
 ("overtime-factor",json!({"command":"set_overtime_factor","resource_id":"L","activity_id":null,"factor":"1.5"}),false),
 ("material-definition",detail(json!({"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[],"price_per_base_unit":{"currency":"USD","amount":"2"}}),true),false),
 ("material-quantity",detail(json!({"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"kg","planned":"1","actual":"0","remaining":"1"}),false),false),
 ("role",detail(json!({"kind":"sam_resource_role_v1","id":"R2","name":"Role2"}),false),false),
 ("proficiency",detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"ROLE","proficiency":"expert"}),true),false),
 ("role-assignment",detail(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"ROLE","resource_id":"L","minimum_proficiency":"skilled"}),false),false),
 ("cost-link",json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"C"}),false),
 ("cost-account",json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":"C2","name":"C2","description":"","parent_id":null}}),false),
 ("expense-category",json!({"command":"save_expense_category","replace":false,"category":{"kind":"sam_expense_category_v1","id":"EC","name":"EC"}}),false),
 ("expense-money",json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"E","vendor":"","planned_units":"1","price_per_unit":{"currency":"USD","amount":"2"},"actual_cost":{"currency":"USD","amount":"0"},"remaining_cost":{"currency":"USD","amount":"1"}}}),false),
 ("curve",detail(json!({"kind":"sam_resource_curve_v1","id":"CURVE","name":"Curve","weights":vec![1;21]}),false),true),
 ("distribution",json!({"command":"edit_resource_distribution","edit":{"operation":"set_manual","activity_id":"A","resource_id":"L","buckets":buckets,"replace":false}}),true),
 ];
 for (label,command,distribution) in cases {
  let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("owned.db")).unwrap();let mut initial=base();initial.save(&mut db).unwrap();let mut s=Session::open(&db,"OWNED").unwrap();
  let before=serde_json::to_vec(s.state()).unwrap();let flags=(s.dirty(),s.can_undo(),s.can_redo());assert_eq!(flags,(false,false,false));let history=db.history("OWNED").unwrap();
  assert!(s.execute(serde_json::from_value(command.clone()).unwrap()).is_err(),"generic bypass: {label}");
  assert_eq!(serde_json::to_vec(s.state()).unwrap(),before,"{label}");assert_eq!((s.dirty(),s.can_undo(),s.can_redo()),flags,"{label}");assert_eq!(db.history("OWNED").unwrap(),history,"{label}");
  let mut reviewed=stage(&s,command,distribution);assert_ne!(serde_json::to_vec(reviewed.state()).unwrap(),before,"{label}");let approved=serde_json::to_vec(reviewed.state()).unwrap();reviewed.save(&mut db).unwrap();let mut reopened=Session::open(&db,"OWNED").unwrap();assert_eq!(serde_json::to_vec(reopened.state()).unwrap(),approved,"{label}");
  let r=reopened.document().resource_directory.iter().find(|r|r.id=="L").unwrap();let noop=json!({"command":"edit_resource","id":"L","name":r.name,"resource_type":r.resource_type});
  let old=serde_json::to_vec(reopened.state()).unwrap();let f=(reopened.dirty(),reopened.can_undo(),reopened.can_redo());reopened.execute(serde_json::from_value(noop).unwrap()).unwrap();assert_eq!(serde_json::to_vec(reopened.state()).unwrap(),old);assert_eq!((reopened.dirty(),reopened.can_undo(),reopened.can_redo()),f);
  println!("OWNED {label}: generic denied, reviewed saved/reopened, no-op clean");
 }
}

#[test]
fn future_resource_values_deny_and_reviewed_calendar_binding_keeps_scope() {
 let s=base();let mut after=s.document().clone();after.input.activities[0].resources[0]["future_owned_field"]=json!({"x":1});assert!(resource_local_review::require_review(s.document(),&after).is_err());
 after=s.document().clone();after.resource_details.push(json!({"kind":"future_resource_record","new_field":1}));assert!(resource_local_review::require_review(s.document(),&after).is_err());
 let current=Session::from_persisted_state(s.state().clone(),1).unwrap();
 let request=serde_json::from_value(json!({"expected_revision":1,"changes":[{"command":"assign_resource_calendar","resource_id":"L","calendar_id":null}],"schedule":false})).unwrap();
 let reviewed=sam_commands::calendars::stage(ProjectRevision{revision:1,state:current.state().clone()},&request).unwrap();assert!(reviewed.document().resource_directory[0].calendar_id.is_none());
}

#[test]
fn deferred_nonresource_families_are_explicit_tested_generic_gaps() {
 let gaps=vec![
 ("network-relationships",json!({"command":"link","predecessor":"A","successor":"B"})),
 ("network-name",json!({"command":"upsert_activity","previous_id":"B","id":"B","name":"Renamed","wbs":"ROOT","duration_hours":4})),
 ("notes",json!({"command":"save_note","replace":false,"note":{"activity_id":"A","topic_id":"SITE","topic":"Site","text":"Text"}})),
 ("steps",json!({"command":"save_step","replace":false,"step":{"activity_id":"A","id":"S","name":"Inspect","completed":false}})),
 ("activity-details",json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T","name":"Template","steps":[{"id":"S","name":"Step","weight":1}]}}})),
 ("issues",json!({"command":"save_issue","replace":false,"issue":{"id":"I","title":"Issue","description":"","status":"open","activity_ids":["A"]}})),
 ];
 for (family,command) in gaps {let mut s=base();let before=json!(s.state());s.execute(serde_json::from_value::<Command>(command).unwrap()).unwrap();assert_ne!(json!(s.state()),before,"deferred gap unexpectedly closed: {family}");println!("DEFERRED GAP {family}: generic mutation still permitted; not qualified/closed");}
}

#[test]
fn reviewed_final_payload_includes_optional_schedule_cache() {
 let mut initial=base().state().clone();initial.calculation=None;
 let command=json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"2"}});
 let request=serde_json::from_value(json!({"expected_revision":1,"changes":[command],"schedule":true})).unwrap();
 let small=resource_network::stage(ProjectRevision{revision:1,state:initial.clone()},&request).unwrap();
 // Since X2 the bound is the stores' project data limit (64 MiB, retained XER bytes aside), no longer the 16 MiB
 // workspace payload; the final payload, schedule result included, is checked at the limit and one byte over
 //.
 use sam_domain::workspace::{MAX_PROJECT_DATA_BYTES as LIMIT,MAX_PROJECT_DATA_MIB};
 for extra in [0,1] {
  let issues:Vec<_>=(0..LIMIT/65536+1).map(|i|json!({"kind":"sam_project_issue_v1","id":format!("P{i:04}"),"title":"Pad","description":"","status":"open"})).collect();
  let mut expected=small.state().clone();expected.document.project_issues=issues.clone();
  let mut remaining=LIMIT+extra-serde_json::to_vec(&expected).unwrap().len();
  let mut padded=initial.clone();padded.document.project_issues=issues;
  for issue in &mut padded.document.project_issues {
   let n=remaining.min(65536);issue["description"]=json!("x".repeat(n));remaining-=n;
  }
  assert_eq!(remaining,0);
  let result=resource_network::stage(ProjectRevision{revision:1,state:padded},&request);
  if extra==0 {assert_eq!(serde_json::to_vec(result.unwrap().state()).unwrap().len(),LIMIT);}
  else {let error=result.err().unwrap();assert!(error.contains(&format!("Schedule result exceeds the {MAX_PROJECT_DATA_MIB} MiB project data limit")),"{error}");}
 }
}

const ENFORCED: [&str;14]=["schedule-options","activity-progress","wbs","calendar-definitions","finance","global-change-rules","activity-codes","activity-udfs","network-relationships","activity-name","notes","steps","activity-details","issues"];

#[test]
fn registry_declares_every_family_and_classifies_every_root() {
 use sam_commands::reviewed_families::{Family,Status,Owner,root_inventory};
 let enforced:Vec<_>=Family::ALL.iter().filter(|f|f.status()==Status::Enforced).map(|f|f.label()).collect();
 let mut expected=ENFORCED.to_vec();expected.sort();let mut got=enforced.clone();got.sort();assert_eq!(got,expected);
 for f in Family::ALL {if let Status::Deferred(why)=f.status(){assert!(why.len()>20,"{}",f.label());}}
 let doc=base().document().clone();let value=json!(doc);
 let names:Vec<&str>=root_inventory(&doc).iter().map(|(n,_)|*n).collect();
 let mut sorted=names.clone();sorted.sort();sorted.dedup();assert_eq!(sorted.len(),names.len(),"duplicate root classification");
 for key in value.as_object().unwrap().keys() {
  let covered=names.contains(&key.as_str()) || (key=="input" && names.iter().any(|n|n.starts_with("input.")));
  assert!(covered,"unclassified document root {key}");
 }
 for key in value["input"].as_object().unwrap().keys() {assert!(names.contains(&format!("input.{key}").as_str()),"unclassified input root {key}");}
 for f in Family::ALL {assert!(root_inventory(&doc).iter().any(|(_,o)|*o==Owner::Family(f)),"{} owns no root",f.label());}
 println!("REGISTRY: {} families, {} enforced, {} roots classified",Family::ALL.len(),enforced.len(),names.len());
}

fn gen_stage(label:&str,s:&Session,reviewed:Value)->Session {
 let rev=s.revision();let current=ProjectRevision{revision:rev,state:s.state().clone()};
 let req=|c:Value|json!({"expected_revision":rev,"changes":[c],"schedule":false});
 match label {
  l if l.starts_with("wbs") => sam_commands::wbs::stage(current,&serde_json::from_value(req(reviewed)).unwrap()).unwrap(),
  l if l.starts_with("calendar") => sam_commands::calendars::stage(current,&serde_json::from_value(req(reviewed)).unwrap()).unwrap(),
  l if l.starts_with("activity-code") => sam_commands::activity_code_definitions::stage(current,&serde_json::from_value(json!({"expected_revision":rev,"changes":[reviewed]})).unwrap()).unwrap().session,
  l if l.starts_with("activity-udf") => sam_commands::activity_udf_definitions::stage(current,&serde_json::from_value(json!({"expected_revision":rev,"changes":[reviewed]})).unwrap()).unwrap().session,
  l if l.starts_with("global-change") => sam_commands::global_change::stage(current,&serde_json::from_value(req(reviewed)).unwrap()).unwrap().0,
  _ => resource_network::stage(current,&serde_json::from_value(req(reviewed)).unwrap()).unwrap(),
 }
}

#[test]
fn enforced_registry_families_deny_generic_but_review_commit_and_noop_are_clean() {
 let mut alt=base().document().input.calendar.clone();alt.id="NEW".into();
 let mut altered=base().document().input.calendar_by_id("ALT").unwrap().clone();altered.working_weekdays=vec![1,2,3,4];
 let rule=json!({"id":"G","name":"Rule","match_mode":"all","conditions":[{"field":"wbs_id","operator":"within","value":"ROOT"}],"then":[{"field":"activity_name","operator":"append","value":" x"}],"else":[]});
 let fin=json!({"operation":"save","replace":false,"record":{"kind":"sam_funding_source_v1","id":"F","name":"F","parent_id":null}});
 let cases=vec![
 ("wbs-add",json!({"command":"add_wbs","id":"W","name":"W","parent":"ROOT"}),json!({"command":"add_wbs","id":"W","name":"W","parent":"ROOT"})),
 ("wbs-edit",json!({"command":"edit_wbs","id":"W0","name":"Renamed","parent":"ROOT"}),json!({"command":"edit_wbs","id":"W0","name":"Renamed","parent":"ROOT"})),
 ("wbs-delete",json!({"command":"delete_wbs","id":"W9"}),json!({"command":"delete_wbs","id":"W9"})),
 ("calendar-add",json!({"command":"add_calendar","calendar":alt}),json!({"command":"add_calendar","calendar":alt})),
 ("calendar-update",json!({"command":"calendar_update","calendar":altered}),json!({"command":"calendar_update","calendar":altered})),
 ("calendar-delete",json!({"command":"delete_calendar","id":"ALT2"}),json!({"command":"delete_calendar","id":"ALT2"})),
 ("finance",json!({"command":"edit_finance","edit":fin}),json!({"command":"edit_finance","edit":fin})),
 ("activity-code-definition-add",json!({"command":"save_activity_code_definition","id":"CODE","name":"Code","max_length":8,"replace":false}),json!({"command":"save_activity_code_definition","id":"CODE","name":"Code","max_length":8,"replace":false})),
 ("activity-code-definition-edit",json!({"command":"save_activity_code_definition","id":"ZONE","name":"Area","max_length":9,"replace":true}),json!({"command":"save_activity_code_definition","id":"ZONE","name":"Area","max_length":9,"replace":true})),
 ("activity-code-definition-remove",json!({"command":"remove_activity_code_definition","id":"EMPTY"}),json!({"command":"remove_activity_code_definition","id":"EMPTY"})),
 ("activity-code-value-add",json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"E","name":"East","description":"Side"},"replace":false}),json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"E","name":"East","description":"Side"},"replace":false})),
 ("activity-code-value-parent",json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"S","parent_id":"N"}),json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"S","parent_id":"N"})),
 ("activity-code-value-remove",json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"S"}),json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"S"})),
 ("activity-udf-add",json!({"command":"save_activity_indicator_field","id":"IND","name":"Approval","replace":false}),json!({"command":"save_activity_indicator_field","id":"IND","name":"Approval","replace":false})),
 ("activity-udf-rename",json!({"command":"save_activity_text_field","id":"TXT","name":"Memo","replace":true}),json!({"command":"save_activity_text_field","id":"TXT","name":"Memo","replace":true})),
 ("activity-udf-remove",json!({"command":"remove_activity_text_field","id":"TXT"}),json!({"command":"remove_activity_text_field","id":"TXT"})),
 ("global-change-save",json!({"command":"save_global_change","replace":false,"rule":rule}),json!({"command":"save_rule","replace":false,"rule":rule})),
 ("global-change-remove",json!({"command":"remove_global_change","id":"G0"}),json!({"command":"remove_rule","id":"G0"})),
 ];
 for (label,generic,reviewed) in cases {
  let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("fam.db")).unwrap();let mut initial=base();initial.save(&mut db).unwrap();let mut s=Session::open(&db,"OWNED").unwrap();
  let before=serde_json::to_vec(s.state()).unwrap();let flags=(s.dirty(),s.can_undo(),s.can_redo());assert_eq!(flags,(false,false,false));let history=db.history("OWNED").unwrap();
  let error=s.execute(serde_json::from_value(generic.clone()).unwrap()).err().unwrap_or_else(||panic!("generic bypass: {label}"));
  assert!(error.contains("Preview and Commit"),"{label}: {error}");
  assert_eq!(serde_json::to_vec(s.state()).unwrap(),before,"{label}");assert_eq!((s.dirty(),s.can_undo(),s.can_redo()),flags,"{label}");assert_eq!(db.history("OWNED").unwrap(),history,"{label}");
  let mut staged=gen_stage(label,&s,reviewed);assert_ne!(serde_json::to_vec(staged.state()).unwrap(),before,"{label}");let approved=serde_json::to_vec(staged.state()).unwrap();staged.save(&mut db).unwrap();
  let mut reopened=Session::open(&db,"OWNED").unwrap();assert_eq!(serde_json::to_vec(reopened.state()).unwrap(),approved,"{label}");
  let r=reopened.document().resource_directory.iter().find(|r|r.id=="L").unwrap();let noop=json!({"command":"edit_resource","id":"L","name":r.name,"resource_type":r.resource_type});
  let old=serde_json::to_vec(reopened.state()).unwrap();let f=(reopened.dirty(),reopened.can_undo(),reopened.can_redo());reopened.execute(serde_json::from_value(noop).unwrap()).unwrap();assert_eq!(serde_json::to_vec(reopened.state()).unwrap(),old);assert_eq!((reopened.dirty(),reopened.can_undo(),reopened.can_redo()),f);
  println!("OWNED {label}: generic denied, reviewed saved/reopened, no-op clean");
 }
}

#[test]
fn registry_projections_are_complete_and_the_classified_exceptions_hold() {
 use sam_commands::reviewed_families::{Family,FamilySet,require};
 let s=base();
 let mut a=s.document().clone();a.finance.push(json!({"kind":"future_finance_record","new_field":1}));assert!(require(s.document(),&a,FamilySet::NONE).is_err());
 assert!(require(s.document(),&a,FamilySet::of(&[Family::FinanceFunding])).is_ok(),"the family's own authority passes");
 assert!(require(s.document(),&a,FamilySet::of(&[Family::Wbs])).is_err(),"another family's authority does not widen");
 let mut a=s.document().clone();a.global_changes.push(json!({"kind":"future_rule","x":1}));assert!(require(s.document(),&a,FamilySet::NONE).is_err());
 let mut a=s.document().clone();a.input.additional_calendars[0].exceptions.push(json!({"future":"calendar"}));assert!(require(s.document(),&a,FamilySet::NONE).is_err());
 let mut a=s.document().clone();a.wbs_names.insert("W0".into(),"Other".into());assert!(require(s.document(),&a,FamilySet::NONE).is_err());
 let mut direct=base();direct.allow_direct_family_editing();
 direct.execute(serde_json::from_value(json!({"command":"add_wbs","id":"D","name":"D","parent":"ROOT"})).unwrap()).unwrap();
 assert!(direct.execute(serde_json::from_value(json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"2.50"}})).unwrap()).is_err());
 let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("exc.db")).unwrap();let mut initial=base();assert!(initial.direct_family_editing());initial.save(&mut db).unwrap();
 assert!(!Session::open(&db,"OWNED").unwrap().direct_family_editing());
}

#[test]
fn activity_identity_edits_follow_applied_rule_history_but_rules_stay_reviewed() {
 use sam_commands::reviewed_families::{Family,FamilySet,IDENTITY_CASCADE};
 assert_eq!(IDENTITY_CASCADE,FamilySet::of(&[Family::GlobalChangeRules]));
 let tmp=test_temp::TempDir::new();let mut db=sam_storage::Workspace::create(&tmp.path().join("cascade.db")).unwrap();let mut initial=base();initial.save(&mut db).unwrap();
 let s=Session::open(&db,"OWNED").unwrap();
 let request=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[{"command":"apply_rule","id":"G0"}],"schedule":false})).unwrap();
 let (mut applied,_)=sam_commands::global_change::stage(ProjectRevision{revision:s.revision(),state:s.state().clone()},&request).unwrap();
 applied.save(&mut db).unwrap();
 let mut s=Session::open(&db,"OWNED").unwrap();
 let history=json!(s.document().global_changes);
 // A rename and a delete follow the identity inside the applied-rule undo record. They are activity
 // edits, so they stage through the reviewed activity-network route (the generic route no longer admits them).
 let reviewed=|s:&mut Session,c:Value|{let r:sam_commands::activity_network::Request=serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[c],"schedule":false})).unwrap();*s=sam_commands::activity_network::stage(ProjectRevision{revision:s.revision(),state:s.state().clone()},&r).unwrap();};
 assert!(s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":"B","id":"B2","name":"B2","wbs":"ROOT","duration_hours":4})).unwrap()).is_err(),"generic rename is refused");
 reviewed(&mut s,json!({"command":"upsert_activity_precise","previous_id":"B","id":"B2","name":"B2","wbs":"ROOT","duration_hours":4,"activity_type":null}));
 assert_ne!(json!(s.document().global_changes),history,"undo record did not follow the rename");
 s.save(&mut db).unwrap();let mut s=Session::open(&db,"OWNED").unwrap();
 reviewed(&mut s,json!({"command":"delete_activity","id":"B2"}));s.save(&mut db).unwrap();let mut s=Session::open(&db,"OWNED").unwrap();
 // The rule itself cannot be saved, removed, applied or cleared outside its reviewed route.
 for command in [json!({"command":"remove_global_change","id":"G0"}),json!({"command":"apply_global_change","id":"G0"}),json!({"command":"clear_global_change_history"})] {
  let before=serde_json::to_vec(s.state()).unwrap();assert!(s.execute(serde_json::from_value(command).unwrap()).is_err());assert_eq!(serde_json::to_vec(s.state()).unwrap(),before);
 }
}
