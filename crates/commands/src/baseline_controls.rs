//! Paired activity and WBS control totals over immutable baseline content.
use crate::{Session, cost_network};
use sam_domain::{baselines::BaselineSlot, workspace::{ProjectDocument, CalculatedSchedule}, costs};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn cost_view(doc:&ProjectDocument, calc:Option<&CalculatedSchedule>) -> Result<cost_network::Report,String> {
    let mut state=Session::new(doc.clone())?.state().clone();
    state.calculation=calc.cloned();
    cost_network::report(&Session::from_persisted_state(state,1)?)
}
pub(crate) fn exact_difference(after:&str,before:&str)->Result<String,String> {
    fn gcd(mut a:u128,mut b:u128)->u128 {while b!=0 {(a,b)=(b,a%b);}a}
    let parse=|s:&str|->Result<(u128,u128),String>{
        if let Some((n,d))=s.split_once('/') {let n=n.parse::<u128>().map_err(|_|"Invalid numerator")?;let d=d.parse::<u128>().map_err(|_|"Invalid denominator")?;if d==0{return Err("Zero denominator".into());}Ok((n,d))}
        else {let (n,scale)=costs::decimal(s)?;Ok((n,10u128.checked_pow(scale).ok_or("Exact delta range")?))}
    };
    let (a,ad)=parse(after)?;let (b,bd)=parse(before)?;let g=gcd(ad,bd);
    let a=a.checked_mul(bd/g).ok_or("Exact delta range")?;let b=b.checked_mul(ad/g).ok_or("Exact delta range")?;let d=ad.checked_mul(bd/g).ok_or("Exact delta range")?;
    let (negative,n)=if a<b {(true,b-a)}else{(false,a-b)};let g=gcd(n,d);let n=n/g;let d=d/g;
    Ok(format!("{}{}{}",if negative{"-"}else{""},n,if d==1{String::new()}else{format!("/{d}")}))
}
fn money_delta(a:&Value,b:&Value)->Value {
    if a["currency"] != b["currency"] {return Value::Null;}
    match (a["currency"].as_str(),a["amount"].as_str(),b["amount"].as_str()) {
        (Some(c),Some(a),Some(b))=>exact_difference(b,a).map(|v|json!({"currency":c,"amount":v})).unwrap_or(Value::Null),
        _=>Value::Null,
    }
}
fn summary(values:Vec<Option<sam_domain::dated_costs::ExactMoney>>)->Result<Value,String> {
    let unknown=values.iter().filter(|v|v.is_none()).count();
    let mut groups:BTreeMap<String,Vec<String>>=BTreeMap::new();
    let count=values.len();
    for v in values.into_iter().flatten(){groups.entry(v.currency).or_default().push(v.amount);}
    let known=groups.into_iter().map(|(c,v)|Ok(json!({"currency":c,"amount":sam_engine::sum_exact_cost_amounts(&v)?}))).collect::<Result<Vec<_>,String>>()?;
    Ok(json!({"item_count":count,"unknown_items":unknown,"currency_conflict":known.len()>1,"total":if unknown==0 && known.len()==1 {known[0].clone()}else{Value::Null},"known_by_currency":known}))
}
fn side(doc:&ProjectDocument, ids:&BTreeSet<String>, report:&Result<cost_network::Report,String>, comparison:&Value, before:bool)->Result<Value,String> {
    // An imported project's units and materials are read on the assignments its file holds (resource_copy::view_detached).
    let viewed=crate::resource_copy::view_detached(doc);
    let doc=&viewed;
    let activities=doc.input.activities.iter().filter(|a|ids.contains(&a.id)).collect::<Vec<_>>();
    let duration:i64=activities.iter().map(|a|i64::from(a.duration_hours.minutes())).sum();
    let remaining=activities.iter().map(|a|i64::from(a.remaining_duration_hours.unwrap_or(if a.status=="completed" {sam_domain::schedule::Hours::from_minutes(0)}else{a.duration_hours}).minutes())).sum::<i64>();
    let mut hours:BTreeMap<String,Vec<(String,String,Option<String>)>>=BTreeMap::new();
    let mut units_error=doc.source_xer.as_ref().map(|_|"Retained source units require reviewed admission".to_string());
    for a in &activities {for v in &a.resources {
        match sam_domain::assignments::ResourceAssignment::read(v) {
            Ok(r)=>{
                let resource=doc.resource_directory.iter().find(|x|x.id==r.resource_id).ok_or("Missing unit resource")?;
                let key=match resource.resource_type {sam_domain::workspace::ResourceType::Labor=>"labor_hours",sam_domain::workspace::ResourceType::Nonlabor=>"nonlabor_hours",_=>return Err("Material quantities must use explicit material records".into())};
                hours.entry(key.into()).or_default().push((r.planned_units_hours,r.remaining_units_hours,r.actual_units_hours));
            },
            Err(e)=>units_error=Some(e),
        }
    }}
    let mut units=BTreeMap::new();
    for key in ["labor_hours","nonlabor_hours"] {
        let rows=hours.get(key).cloned().unwrap_or_default();
        let sum=|which:usize|->Result<Option<String>,String>{
            if units_error.is_some(){return Ok(None);}
            let mut total="0".to_string();
            for r in &rows { let amount=match which {0=>Some(&r.0),1=>Some(&r.1),_=>r.2.as_ref()};let Some(amount)=amount else{return Ok(None)};total=costs::sum(&total,amount)?; }
            Ok(Some(total))
        };
        units.insert(key,json!({"planned":sum(0)?,"remaining":sum(1)?,"actual":sum(2)?}));
    }
    let materials=sam_domain::resource_details::report(doc).map(|r|r.materials.into_iter().filter(|m|ids.contains(&m.activity_id)).collect::<Vec<_>>());
    let mut material_totals:BTreeMap<(String,String),Vec<&sam_domain::resource_details::MaterialResult>>=BTreeMap::new();
    if let Ok(rows)=&materials {for r in rows {material_totals.entry((r.resource_id.clone(),r.base_unit.clone())).or_default().push(r);}}
    let material_totals=material_totals.into_iter().map(|((id,unit),rows)|{
        let sum=|f:fn(&sam_domain::resource_details::MaterialResult)->&String| rows.iter().try_fold(String::from("0"),|s,r|costs::sum(&s,f(r)));
        Ok(json!({"resource_id":id,"base_unit":unit,"planned":sum(|r|&r.planned_base_quantity)?,"actual":sum(|r|&r.actual_base_quantity)?,"remaining":sum(|r|&r.remaining_base_quantity)?}))
    }).collect::<Result<Vec<_>,String>>()?;
    let (costs,cost_unavailable)=match report {
        Ok(r)=>{
            let lines=r.lines.iter().filter(|l|ids.contains(&l.activity_id)).collect::<Vec<_>>();
            (json!({"planned":summary(lines.iter().map(|r|r.planned.clone()).collect())?,"actual":summary(lines.iter().map(|r|r.actual.clone()).collect())?,"remaining":summary(lines.iter().map(|r|r.remaining.clone()).collect())?,"at_completion":summary(lines.iter().map(|r|r.at_completion.clone()).collect())?}),None)
        },
        Err(e)=>(Value::Null,Some(e.clone())),
    };
    let rows=comparison["rows"].as_array().ok_or("Missing comparison rows")?;
    let key=if before {"baseline"}else{"current"};
    let date=|field:&str,min:bool| {
        let values=activities.iter().map(|a|rows.iter().find(|r|r["activity_id"]==a.id).and_then(|r|r[key][field].as_str())).collect::<Vec<_>>();
        if values.is_empty()||values.iter().any(|v|v.is_none()){return None;}
        if min {values.into_iter().flatten().min().map(str::to_owned)}else{values.into_iter().flatten().max().map(str::to_owned)}
    };
    let start=date("remaining_start",true);let finish=date("remaining_finish",false);
    Ok(json!({"activity_ids":activities.iter().map(|a|&a.id).collect::<Vec<_>>(),"planned_duration_sum_minutes":duration,"remaining_duration_sum_minutes":remaining,"remaining_start":start,"remaining_finish":finish,"hour_units":units,"units_unavailable":units_error,"materials":material_totals,"materials_unavailable":materials.err(),"costs":costs,"costs_unavailable":cost_unavailable}))
}
fn pair(a:Option<Value>,b:Option<Value>,date_comparable:bool)->Value {
    let mut deltas=serde_json::Map::new();
    if let (Some(a),Some(b))=(&a,&b) {
        for field in ["planned_duration_sum_minutes","remaining_duration_sum_minutes"] {deltas.insert(field.into(),json!(b[field].as_i64().zip(a[field].as_i64()).map(|(b,a)|b-a)));}
        for group in ["labor_hours","nonlabor_hours"] {for field in ["planned","remaining","actual"] {
            let delta=a["hour_units"][group][field].as_str().zip(b["hour_units"][group][field].as_str()).and_then(|(a,b)|costs::difference(b,a).ok());
            deltas.insert(format!("{group}_{field}"),json!(delta));
        }}
        let empty=vec![];
        let aa=a["materials"].as_array().unwrap_or(&empty);let bb=b["materials"].as_array().unwrap_or(&empty);
        let keys=aa.iter().chain(bb).filter_map(|r|Some((r["resource_id"].as_str()?.to_string(),r["base_unit"].as_str()?.to_string()))).collect::<BTreeSet<_>>();
        let material_deltas=keys.iter().map(|(id,unit)|{
            let before=aa.iter().find(|r|r["resource_id"]==*id&&r["base_unit"]==*unit);let after=bb.iter().find(|r|r["resource_id"]==*id&&r["base_unit"]==*unit);
            let mut row=json!({"resource_id":id,"base_unit":unit});
            for field in ["planned","remaining","actual"] {row[field]=json!(before.and_then(|r|r[field].as_str()).zip(after.and_then(|r|r[field].as_str())).and_then(|(a,b)|costs::difference(b,a).ok()));}row
        }).collect::<Vec<_>>();deltas.insert("materials".into(),json!(material_deltas));
        for field in ["planned","remaining","actual","at_completion"] {deltas.insert(format!("{field}_cost"),money_delta(&a["costs"][field]["total"],&b["costs"][field]["total"]));}
        for field in ["remaining_start","remaining_finish"] {
            let d=if date_comparable {a[field].as_str().zip(b[field].as_str()).and_then(|(a,b)|{let a=chrono::NaiveDateTime::parse_from_str(a,"%Y-%m-%d %H:%M").ok()?;let b=chrono::NaiveDateTime::parse_from_str(b,"%Y-%m-%d %H:%M").ok()?;Some((b-a).num_minutes())})}else{None};
            deltas.insert(format!("{field}_elapsed_minutes"),json!(d));
        }
    }
    json!({"baseline":a,"current":b,"current_minus_baseline":deltas,"date_comparable":date_comparable})
}
pub fn report(s:&Session,slot:BaselineSlot)->Result<Value,String> {
    let mut comparison=serde_json::to_value(s.compare_baseline(slot)?).map_err(|e|e.to_string())?;
    // Queries have stable content across Preview/Commit/reopen. Input revision is in the Preview project.
    comparison.as_object_mut().unwrap().remove("current_revision");comparison.as_object_mut().unwrap().remove("current_dirty");
    let frozen=s.state().baseline_assignments.get(&slot).map(|id|s.baseline(id)).transpose()?;
    if frozen.is_none(){comparison.as_object_mut().unwrap().remove("baseline_revision");}
    let old=frozen.as_ref().map_or(s.document(),|b|&b.document);
    let old_cost=cost_view(old,frozen.as_ref().map_or(s.state().calculation.as_ref(),|b|b.calculation.as_ref()));
    let new_cost=cost_view(s.document(),s.state().calculation.as_ref());
    let old_ids=old.input.activities.iter().map(|a|a.id.clone()).collect::<BTreeSet<_>>();
    let new_ids=s.document().input.activities.iter().map(|a|a.id.clone()).collect::<BTreeSet<_>>();
    let comparable=|ids:&BTreeSet<String>|ids.iter().all(|id|comparison["rows"].as_array().unwrap().iter().find(|r|r["activity_id"]==*id).is_some_and(|r|r["delta_unavailable"].is_null()&&r["start_delta_elapsed_minutes"].is_number()));
    let mut activities=vec![];
    for id in old_ids.union(&new_ids) {
        let ids=BTreeSet::from([id.clone()]);
        activities.push(json!({"activity_id":id,"values":pair(if old_ids.contains(id){Some(side(old,&ids,&old_cost,&comparison,true)?)}else{None},if new_ids.contains(id){Some(side(s.document(),&ids,&new_cost,&comparison,false)?)}else{None},comparable(&ids))}));
    }
    let nodes=old.input.wbs.iter().chain(&s.document().input.wbs).map(|w|w.id.clone()).collect::<BTreeSet<_>>();
    let members=|doc:&ProjectDocument,id:&str,subtree:bool|->BTreeSet<String>{
        doc.input.activities.iter().filter(|a|{let mut at=Some(a.wbs.as_str());while let Some(w)=at {if w==id{return true;}if !subtree {break;}at=doc.input.wbs.iter().find(|n|n.id==w).and_then(|n|n.parent.as_deref());}false}).map(|a|a.id.clone()).collect()
    };
    let mut wbs=vec![];
    for id in nodes {for subtree in [false,true] {
        let a=members(old,&id,subtree);let b=members(s.document(),&id,subtree);let ids=a.union(&b).cloned().collect();
        let exists_a=old.input.wbs.iter().any(|w|w.id==id);let exists_b=s.document().input.wbs.iter().any(|w|w.id==id);
        wbs.push(json!({"wbs_id":id,"scope":if subtree{"subtree"}else{"direct"},"baseline_parent":old.input.wbs.iter().find(|w|w.id==id).and_then(|w|w.parent.clone()),"current_parent":s.document().input.wbs.iter().find(|w|w.id==id).and_then(|w|w.parent.clone()),"values":pair(if exists_a{Some(side(old,&a,&old_cost,&comparison,true)?)}else{None},if exists_b{Some(side(s.document(),&b,&new_cost,&comparison,false)?)}else{None},a==b&&comparable(&ids))}));
    }}
    let wbs_spans=crate::baseline_wbs_spans::report(s,slot)?;
    Ok(json!({"comparison":comparison,"activities":activities,"wbs":wbs,"wbs_spans":wbs_spans,"disclosure":"Exact-ID activity/WBS union. Duration totals sum task input minutes; they are not WBS calendar-span durations (those are in wbs_spans, from the 22.12 release help, uncaptured). WBS dates envelope ordinary CPM remaining dates only when all members have dates; deltas require matched membership and compatible activity comparisons. Hour units separate Labor/Nonlabor; material quantities retain resource/base-unit identity. Costs reuse admitted flat/hourly/material/expense rules, never funding or budgets. Unknown amounts, mixed currencies and unsupported source data remain unavailable. No FX, earned cost, leveled dates, imported resource admission or native UI parity."}))
}

