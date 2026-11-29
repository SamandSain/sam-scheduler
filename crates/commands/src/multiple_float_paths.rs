//! Read-only float paths. Requests name one complete state, never a live ID catalog.
use crate::{Session, Result, json};
use sam_domain::{ActivityKey, work_time::parse_minutes};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const PROFILE: &str = "Single independent source-rule unstarted positive Task Dependent network, zero-lag FS, Retained Logic/Each Project, one root, at most one split and one merge, all branches rejoin if a merge exists, and no constraints except Finish On or Before";

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub state_sha256: String,
    pub method: String,
    pub path_count: u32,
    pub endpoint: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Context {
    pub revision: i64,
    pub state_sha256: String,
    pub activities: Vec<ActivityKey>,
}
#[derive(Debug, Serialize)]
pub struct Row {
    pub key: ActivityKey,
    pub path: Option<u32>,
    pub order: Option<usize>,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub kind: &'static str,
    pub revision: i64,
    pub state_sha256: String,
    pub calculation_sha256: String,
    pub engine_source_sha256: String,
    pub method: &'static str,
    pub requested_endpoint: Option<String>,
    pub primary_endpoint: Option<ActivityKey>,
    pub requested_count: u32,
    pub returned_count: usize,
    pub rows: Vec<Row>,
}
pub fn context(s: &Session) -> Result<Context> {
    if s.dirty() { return Err("Save before selecting a float path context; staged identities are not persistent".into()); }
    let mut activities: Vec<_> = s.document().input.activities.iter().map(|a| ActivityKey {
        project: s.document().input.project.id.clone(), activity: a.id.clone(),
    }).collect();
    activities.sort();
    Ok(Context { revision: s.revision(), state_sha256: sam_domain::sha256(&json(s.state())?), activities })
}

pub fn report(s: &Session, request: &Request) -> Result<Report> {
    let ctx = context(s)?;
    if request.expected_revision != ctx.revision || request.state_sha256 != ctx.state_sha256 {
        return Err("Float path request is stale; reopen the context and select the endpoint again".into());
    }
    if request.path_count == 0 { return Err("Float path count must be in 1..4294967295".into()); }
    let d = s.document();
    let calc = s.state().calculation.as_ref().ok_or("Float path report requires Schedule first")?;
    if d.settings.multiple_float_paths
        && let Some(settings) = &d.settings.float_paths
        && settings.method == request.method
        && settings.endpoint == request.endpoint
    {
        if !crate::current(d, calc)? || crate::verify_saved_calculation(d, calc)? != Some(true) {
            return Err("Float path report requires a current replay-verified calculation; run Schedule first.".into());
        }
        if settings.limit_paths && request.path_count > settings.max_paths {
            return Err("The requested path count exceeds the saved limit. Schedule with a higher limit first.".into());
        }
        return saved_report(s, request, &ctx, calc);
    }
    if request.method != "free_float" {
        return Err("Schedule the project with the same float path method and end activity first, then report those paths.".into());
    }
    crate::criticality::report(s)?;
    if d.settings.calculation_rules.as_deref() != Some("source_22_12")
        || d.settings.progress_mode != "retained_logic" || d.settings.float_end_date != "each_project"
        || s.state().accepted_leveling.is_some() || calc.open_project_finishes_v1.is_some()
        || !d.interproject_relationships.is_empty()
        || calc.linked_schedule_v1.is_some() || calc.closed_links_v1.as_ref().is_some_and(|v| !v.is_empty())
        || d.input.activities.iter().any(|a| a.activity_type != "task_dependent" || a.status != "not_started"
            || a.duration_hours.minutes() <= 0 || a.remaining_duration_hours.is_some_and(|v| v != a.duration_hours)
            || a.actual_start.is_some() || a.actual_finish.is_some() || a.resume_date.is_some()
            || a.expected_finish.is_some() || a.external_early_start.is_some() || a.external_late_finish.is_some()
            || a.constraints.iter().any(|v| v["kind"] != "sam_finish_on_or_before_v1"))
        || d.input.relationships.iter().any(|e| e.relationship_type != "FS" || e.lag_hours.minutes() != 0) {
        return Err(format!("Float path report requires {PROFILE}"));
    }
    let acts = &d.input.activities;
    let n = acts.len();
    let ids: BTreeMap<_, _> = acts.iter().enumerate().map(|(i,a)| (a.id.as_str(),i)).collect();
    let mut pred = vec![vec![]; n]; let mut succ = vec![vec![]; n];
    for e in &d.input.relationships {
        let p = *ids.get(e.predecessor.as_str()).ok_or("Unknown path predecessor")?;
        let q = *ids.get(e.successor.as_str()).ok_or("Unknown path successor")?;
        succ[p].push(q); pred[q].push(p);
    }
    let roots: Vec<_> = (0..n).filter(|i| pred[*i].is_empty()).collect();
    let forks: Vec<_> = (0..n).filter(|i| succ[*i].len()>1).collect();
    let joins: Vec<_> = (0..n).filter(|i| pred[*i].len()>1).collect();
    if roots.len()!=1 || forks.len()>1 || joins.len()>1 { return Err(format!("Float path report requires {PROFILE}")); }
    let mut seen = BTreeSet::new();
    let mut prefix = vec![]; let mut at = roots[0];
    loop {
        if !seen.insert(at) { return Err("Float path network cycle".into()); }
        prefix.push(at);
        if succ[at].len()!=1 { break; }
        at=succ[at][0];
    }
    let mut arms: Vec<Vec<usize>> = vec![]; let mut tail = vec![];
    if let Some(&fork) = forks.first() {
        if at!=fork { return Err(format!("Float path report requires {PROFILE}")); }
        for &start in &succ[fork] {
            let mut arm=vec![]; at=start;
            loop {
                if joins.first()==Some(&at) { break; }
                if !seen.insert(at) { return Err(format!("Float path report requires {PROFILE}")); }
                arm.push(at);
                match succ[at].as_slice() { []=>break, [next]=>at=*next, _=>return Err(format!("Float path report requires {PROFILE}")) }
            }
            if arm.is_empty() || (joins.first().is_some() && joins.first()!=Some(&at)) { return Err(format!("Float path report requires nonempty branches that all rejoin; {PROFILE}")); }
            arms.push(arm);
        }
        if let Some(&join)=joins.first() {
            at=join;
            loop {
                if !seen.insert(at) { return Err(format!("Float path report requires {PROFILE}")); }
                tail.push(at);
                match succ[at].as_slice() { []=>break, [next]=>at=*next, _=>return Err(format!("Float path report requires {PROFILE}")) }
            }
        }
    }
    if seen.len()!=n { return Err(format!("Float path report requires {PROFILE}")); }
    let endpoint = request.endpoint.as_deref().map(|id| ids.get(id).copied().ok_or("Unknown float path endpoint")).transpose()?;
    let mut paths: Vec<Vec<usize>> = vec![];
    if let Some(pos)=endpoint.and_then(|i| prefix.iter().position(|p| *p==i)) {
        paths.push(prefix[..=pos].to_vec());
    } else if let Some((arm,pos))=endpoint.and_then(|i| arms.iter().enumerate().find_map(|(a,v)| v.iter().position(|p|*p==i).map(|p|(a,p)))) {
        let mut p=prefix.clone();p.extend_from_slice(&arms[arm][..=pos]);paths.push(p);
    } else if arms.is_empty() {
        paths.push(prefix.clone());
    } else {
        let results: BTreeMap<_,_> = calc.activities.iter().map(|r|(r.key.activity.as_str(),r)).collect();
        let calendar=&acts[*arms[0].last().ok_or("Empty path")?].calendar;
        if arms.iter().any(|a| &acts[*a.last().unwrap()].calendar!=calendar) {
            return Err("Float path report requires branch ends to share one calendar".into());
        }
        let mut scores=vec![];
        for (i,a) in arms.iter().enumerate() {
            let row=results[acts[*a.last().unwrap()].id.as_str()];
            // At a merge, compare exact free slack on the common branch-end calendar.
            // Separate ends rank by latest early finish, as in retained FPMF.
            let score=if tail.is_empty() {
                let value=row.values.get("early_end_date").ok_or("Missing path finish")?;
                -chrono::NaiveDateTime::parse_from_str(value,"%Y-%m-%d %H:%M").map_err(|e|e.to_string())?.and_utc().timestamp()
            } else { parse_minutes(row.values.get("free_float_hr_cnt").ok_or("Missing path free float")?)? };
            scores.push((score,i));
        }
        scores.sort_unstable();
        if scores.windows(2).any(|p|p[0].0==p[1].0) { return Err("Float path report cannot rank tied branches; native tie rules are not qualified".into()); }
        let tail_end=endpoint.map(|i| tail.iter().position(|p|*p==i).ok_or("Unknown float path endpoint")).transpose()?;
        for (_,i) in scores.into_iter().take(request.path_count as usize) {
            let mut path=if paths.is_empty() {prefix.clone()} else {vec![]};
            path.extend_from_slice(&arms[i]);
            if paths.is_empty() { path.extend_from_slice(&tail[..tail_end.map_or(tail.len(),|p|p+1)]); }
            paths.push(path);
        }
    }
    let primary=*paths[0].last().ok_or("Empty float path")?;
    let mut rows: Vec<_> = acts.iter().map(|a|Row{key:ActivityKey{project:d.input.project.id.clone(),activity:a.id.clone()},path:None,order:None}).collect();
    for (p,path) in paths.iter().enumerate() { for (o,&i) in path.iter().enumerate() { rows[i].path=Some((p+1) as u32);rows[i].order=Some(o+1); } }
    rows.sort_by(|a,b|a.key.cmp(&b.key));
    Ok(Report{kind:"sam_free_float_path_report_v1",revision:s.revision(),state_sha256:ctx.state_sha256,
        calculation_sha256:sam_domain::sha256(&json(calc)?),engine_source_sha256:calc.engine_source_sha256.clone(),method:"free_float",
        requested_endpoint:request.endpoint.clone(),primary_endpoint:Some(ActivityKey{project:d.input.project.id.clone(),activity:acts[primary].id.clone()}),
        requested_count:request.path_count,returned_count:paths.len(),rows})
}

fn saved_report(
    s: &Session, request: &Request, ctx: &Context, calc: &sam_domain::workspace::CalculatedSchedule,
) -> Result<Report> {
    use sam_domain::schedule::{FLOAT_PATH_FREE_FLOAT, FLOAT_PATH_TOTAL_FLOAT};
    let method = match request.method.as_str() {
        FLOAT_PATH_FREE_FLOAT => FLOAT_PATH_FREE_FLOAT,
        FLOAT_PATH_TOTAL_FLOAT => FLOAT_PATH_TOTAL_FLOAT,
        _ => return Err("Unknown float path method".into()),
    };
    let mut rows = Vec::with_capacity(calc.activities.len());
    let mut returned = BTreeSet::new();
    let mut endpoint = None;
    for result in &calc.activities {
        let parse = |field: &str| -> Result<Option<u32>> {
            result.values.get(field).map(|v| v.parse::<u32>().ok().filter(|n| *n > 0)
.ok_or_else(|| format!("Invalid saved {field} for {}", result.key.activity))).transpose()
        };
        let rank = match (parse("float_path")?, parse("float_path_order")?) {
            (None, None) => None,
            (Some(path), Some(order)) => Some((path, order)),
            _ => return Err(format!("Incomplete saved float path for {}", result.key.activity)),
        }.filter(|(path, _)| *path <= request.path_count);
        if let Some((path, order)) = rank {
            returned.insert(path);
            if path == 1 && endpoint.as_ref().is_none_or(|(last, _)| order > *last) {
                endpoint = Some((order, result.key.clone()));
            }
        }
        rows.push(Row { key: result.key.clone(), path: rank.map(|(path, _)| path), order: rank.map(|(_, order)| order as usize) });
    }
    rows.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(Report {
        kind: "sam_saved_float_path_report_v1", revision: s.revision(), state_sha256: ctx.state_sha256.clone(),
        calculation_sha256: sam_domain::sha256(&json(calc)?), engine_source_sha256: calc.engine_source_sha256.clone(),
        method, requested_endpoint: request.endpoint.clone(), primary_endpoint: endpoint.map(|(_, key)| key),
        requested_count: request.path_count, returned_count: returned.len(), rows,
    })
}
