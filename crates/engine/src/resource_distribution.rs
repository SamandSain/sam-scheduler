//! Independently authored exact piecewise-linear density integration over work hours.
use crate::{calendar::{effective_instant as date,WorkCalendar,HORIZON_DAYS},resource_usage::Ratio};
use chrono::TimeDelta;
use sam_domain::{assignments::ResourceAssignment,resource_distribution::{AssignmentDistribution,AssignmentReport,Interval,Report},workspace::{ProjectDocument,ResourceType}};
use std::collections::BTreeMap;
const ZERO:Ratio=Ratio(0,1);
fn clean(doc:&ProjectDocument)->Result<sam_domain::schedule::ProjectSnapshot,String>{without_distribution(&doc.input)}
/// The snapshot with every assignment's saved distribution plan removed (the flat basis).
pub fn without_distribution(snapshot:&sam_domain::schedule::ProjectSnapshot)->Result<sam_domain::schedule::ProjectSnapshot,String>{
    let mut input=snapshot.clone();
    for a in &mut input.activities {for v in &mut a.resources {
        if ResourceAssignment::recognized(v){let mut r=ResourceAssignment::read(v)?;r.distribution=None;*v=serde_json::to_value(r).map_err(|e|e.to_string())?;}
    }}
    Ok(input)
}
pub fn basis(doc:&ProjectDocument)->Result<String,String>{
    basis_of(&doc.input,&doc.settings,&doc.resource_directory)
}
/// The same basis hash from the three parts (Level works on a snapshot, not a document).
pub(crate) fn basis_of(input:&sam_domain::schedule::ProjectSnapshot,settings:&sam_domain::schedule::ScheduleSettings,directory:&[sam_domain::workspace::LocalResource])->Result<String,String>{
    Ok(sam_domain::sha256(&serde_json::to_vec(&(without_distribution(input)?,settings,directory)).map_err(|e|e.to_string())?))
}
/// Share of working hour `j` (0-based) of an assignment spread over `n` working hours by a curve, exact.
///
/// The 22.12 release's rule, as captured in reference cases: the 21 curve
/// points are shares of the units (the standard pct_usage_0..20, any positive total). Point 0 is a lump on the activity's
/// first working day, spread evenly over that day's `first_day` working hours (all of them for a one-day activity);
/// points 1 to 20 are each spread evenly over a successive 5% of the activity's working time. A day's share is the
/// cumulative difference at its boundaries, so per-day sums reproduce the expected result (Front 700 over 7 days: 403, 133, 71, 40,
/// 20, 20, 13). The `n` shares sum to exactly 1.
pub(crate) fn fraction(weights:&[u32],j:usize,n:usize,first_day:usize)->Result<Ratio,String>{
    if weights.len()!=21||n==0||j>=n{return Err("Curve spread needs 21 points and an hour inside the activity".into());}
    let total:u128=weights.iter().map(|w|u128::from(*w)).sum();
    if total==0{return Err("Curve requires a positive total".into());}
    let (j,n)=(j as u128,n as u128);
    let first=(first_day as u128).clamp(1,n);
    let mut share=ZERO;
    if j<first{share=share.add(Ratio(u128::from(weights[0]),1).multiply(Ratio::new(1,first)?)?)?;}
    // Measured in twentieths of an hour: slot j is [20j, 20j+20), segment k is [(k-1)n, kn).
    for k in 1..=20u128 {
        let l=(20*j).max((k-1)*n);let r=(20*(j+1)).min(k*n);
        if r<=l{continue;}
        share=share.add(Ratio(u128::from(weights[k as usize]),1).multiply(Ratio::new(r-l,n)?)?)?;
    }
    share.multiply(Ratio::new(1,total)?)
}

/// Working hours on the first working day of an hourly slot list (the curve lump's day).
pub(crate) fn first_day_hours(slots:&[chrono::NaiveDateTime])->usize{
    slots.first().map_or(0,|f|slots.iter().take_while(|s|s.date()==f.date()).count())
}
pub fn report(doc:&ProjectDocument)->Result<Report,String>{
    if !doc.interproject_relationships.is_empty(){return Err("Distribution planning of linked projects requires a reviewed group workflow".into());}
    if doc.source_xer.is_some()||doc.original_source_xer.is_some(){return Err("Resource distributions are available only on a project made in SAM, not on one imported from a file. The imported file is unchanged".into());}
    let basis=basis(doc)?;
    let mut report=Report{kind:"sam_assignment_distribution_v1".into(),document_sha256:sam_domain::sha256(&serde_json::to_vec(doc).map_err(|e|e.to_string())?),engine_source_sha256:crate::source_hash(),basis_sha256:basis.clone(),scope:"Planning-only whole-hour unstarted Task Dependent Labor/Nonlabor, fixed-duration types. Curve density snapshots and explicit complete manual work-hour grids; exact planned/remaining conservation. No ordinary Schedule/usage/cost/Level admission while plans are attached; no actual/EV/native numeric parity.".into(),assignments:vec![]};
    if !sam_domain::resource_distribution::present(&doc.input){return Ok(report);}
    let input=clean(doc)?;let calculated=crate::calculate_with_resources(&input,&doc.settings,&doc.resource_directory)?;
    let results:BTreeMap<_,_>=calculated.iter().map(|r|(r.key.activity.as_str(),r)).collect();
    // fuzzfix1 (reffuzz2 seeds 4060678, 7202070, 5375150, 8156372; check against the expected result rows 34 to 58): a Data Date or an activity
    // window with minutes has no whole-hour grid to spread a curve over, so a curve plan stays flat there (as for a
    // started activity); only a manual plan, which pins hours, still needs whole hours.
    let all_curves=doc.input.activities.iter().flat_map(|a|&a.resources).all(|v|ResourceAssignment::read(v).map_or(true,|r|r.distribution.as_ref().is_none_or(|p|matches!(p,AssignmentDistribution::Curve{..}))));
    let start=match date(&input.project.data_date){Ok(s)=>s,Err(_) if all_curves=>return Ok(report),Err(e)=>return Err(e)};let horizon=start.checked_add_signed(TimeDelta::days(HORIZON_DAYS)).ok_or("Distribution horizon overflow")?;
    let mut visits=0i64;
    for a in &doc.input.activities {for v in &a.resources {
        let row=ResourceAssignment::read(v)?;let Some(plan)=&row.distribution else{continue;};plan.validate()?;
        // CURVES-3 (B17): a curve respreads over the current dates (the standard behaviour, reference cases); a manual plan stays pinned.
        let curve=matches!(plan,AssignmentDistribution::Curve{..});
        if !curve&&plan.basis()!=basis{return Err("Distribution basis changed; explicitly clear plans before changing project, calendar, assignment, resource or settings inputs".into());}
        // A started activity keeps its curve; its remaining units stay flat over the remaining work (SAM's rule: The standard
        // spread of started work by curve is not captured), so it has no spread row here.
        // fuzzfix1 (2 reffuzz2 files, check against the expected result rows 34 to 58): a curve on a Resource Dependent activity (or one with
        // separate remaining dates) is kept the same way, flat, instead of refusing the whole Schedule; its totals do not move.
        if curve&&(a.status!="not_started"||a.activity_type!="task_dependent"||a.actual_start.is_some()||a.actual_finish.is_some()||a.remaining_duration_hours.is_some()||a.duration_hours==sam_domain::schedule::Hours::ZERO){continue;}
        if a.activity_type!="task_dependent" || a.status!="not_started" || !matches!(a.duration_type.as_str(),"fixed_duration_and_units"|"fixed_duration"|"fixed_units"|"fixed_units_per_time") || a.actual_start.is_some()||a.actual_finish.is_some()||a.remaining_duration_hours.is_some(){return Err("Distribution planning requires unstarted Task Dependent fixed-duration assignments without actual or separate remaining dates".into());}
        let resource=doc.resource_directory.iter().find(|r|r.id==row.resource_id).ok_or("Unknown distribution resource")?;
        if resource.resource_type==ResourceType::Material{return Err("Distribution planning supports Labor/Nonlabor hours only".into());}
        let result=results.get(a.id.as_str()).ok_or("Missing distribution activity window")?;
        let window=(date(result.values.get("early_start_date").ok_or("Missing distribution start")?),date(result.values.get("early_end_date").ok_or("Missing distribution finish")?));
        let (mut at,end)=match window{(Ok(a),Ok(b))=>(a,b),_ if curve=>continue,(Err(e),_)|(_,Err(e))=>return Err(e)};
        if at<start||end>horizon||end<=at{return Err("Distribution requires positive future windows within Data Date + 3660 elapsed days".into());}
        visits=visits.checked_add((end-at).num_hours()).ok_or("Distribution visit overflow")?;
        if visits>2_000_000{return Err("Distribution exceeds 2000000 assignment civil-hour visits; no partial report".into());}
        let cal=WorkCalendar::new_minutes(input.calendar_by_id(&a.calendar).ok_or("Unknown distribution calendar")?)?;let mut slots=vec![];
        while at<end {if cal.working_at(at){slots.push(at);}at+=TimeDelta::hours(1);}
        // A curve spreads over whatever working time the activity's dates span, also when a constraint stretches them past the
        // Original Duration or the dates hold no working hour (reffuzz2 seeds 5375150 and 8156372 were refused here; the units
        if curve&&slots.is_empty(){continue;}
        if slots.is_empty()||(!curve&&slots.len() as u32!=a.duration_hours.whole().unwrap_or(0)){return Err("Distribution requires an exact whole-hour activity work grid".into());}
        let (planned,remaining)=(Ratio::parse(&row.planned_units_hours)?,Ratio::parse(&row.remaining_units_hours)?);
        let (mut total_p,mut total_r)=(ZERO,ZERO);let mut intervals=vec![];
        if let AssignmentDistribution::Manual{buckets,..}=plan {if buckets.len()!=slots.len(){return Err("Manual buckets must cover every current working hour exactly once, including explicit zero hours".into());}}
        let first_day=first_day_hours(&slots);
        for (j,at) in slots.iter().enumerate(){
            let from=at.format("%Y-%m-%d %H:%M").to_string();let to=(*at+TimeDelta::hours(1)).format("%Y-%m-%d %H:%M").to_string();
            let (p,r)=match plan {
                AssignmentDistribution::Curve{weights,..}=>{let f=fraction(weights,j,slots.len(),first_day)?;(planned.multiply(f)?,remaining.multiply(f)?)},
                AssignmentDistribution::Manual{buckets,..}=>{let b=&buckets[j];if b.start!=from||b.finish!=to{return Err("Manual bucket grid changed, overlaps or includes nonworking time; no automatic respread".into());}(Ratio::parse(&b.planned_units_hours)?,Ratio::parse(&b.remaining_units_hours)?)},
            };
            total_p=total_p.add(p)?;total_r=total_r.add(r)?;intervals.push(Interval{start:from,finish:to,planned_units_hours:p.text(),remaining_units_hours:r.text()});
        }
        if total_p!=planned||total_r!=remaining{return Err("Distribution must conserve both explicit Planned and Remaining assignment units exactly; no partial report".into());}
        let (mode,curve_id,curve_name)=match plan{AssignmentDistribution::Curve{curve_id,curve_name,..}=>("curve",Some(curve_id.clone()),Some(curve_name.clone())),_ =>("manual",None,None)};
        report.assignments.push(AssignmentReport{activity_id:a.id.clone(),resource_id:row.resource_id,mode:mode.into(),curve_id,curve_name,planned_units_hours:planned.text(),remaining_units_hours:remaining.text(),intervals});
    }}
    report.assignments.sort_by(|a,b|(&a.activity_id,&a.resource_id).cmp(&(&b.activity_id,&b.resource_id)));Ok(report)
}

// ---------------------------------------------------------------------------------------------
// Usage spreadsheet (INTERFACE-012): exact hourly planned/remaining units summed into calendar buckets.
// ---------------------------------------------------------------------------------------------
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use sam_domain::usage_grid::{Bucket, MAX_BUCKETS, Request, Row, Timescale, UsageGrid};
type HourCells = BTreeMap<NaiveDateTime, (Ratio, Ratio)>;
const GRID_CELL_LIMIT: usize = 2_000_000;
const GRID_RANGE: &str = "Usage grid exceeds checked exact rational arithmetic range";
fn grid_date(text: &str) -> Result<NaiveDate, String> {
    let d = NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| format!("Invalid grid date: {text}"))?;
    if d.format("%Y-%m-%d").to_string() != text || !(1900..=2200).contains(&d.year()) {
        return Err("Grid dates must use YYYY-MM-DD in years 1900..2200".into());
    }
    Ok(d)
}
fn month_start(year: i32, month0: i32) -> Result<NaiveDate, String> {
    let (y, m) = (year + month0.div_euclid(12), month0.rem_euclid(12) as u32 + 1);
    NaiveDate::from_ymd_opt(y, m, 1).ok_or_else(|| GRID_RANGE.to_string())
}
/// First date of the bucket containing `d`.
pub fn bucket_start(scale: Timescale, d: NaiveDate) -> Result<NaiveDate, String> {
    match scale {
        Timescale::Day => Ok(d),
        Timescale::Week => d.checked_sub_signed(TimeDelta::days(i64::from(d.weekday().num_days_from_monday()))).ok_or_else(|| GRID_RANGE.to_string()),
        Timescale::Month => month_start(d.year(), d.month0() as i32),
        Timescale::Quarter => month_start(d.year(), (d.month0() / 3 * 3) as i32),
        Timescale::Year => month_start(d.year(), 0),
    }
}
/// First date after the bucket that starts at `start`.
pub fn bucket_next(scale: Timescale, start: NaiveDate) -> Result<NaiveDate, String> {
    match scale {
        Timescale::Day => start.checked_add_signed(TimeDelta::days(1)).ok_or_else(|| GRID_RANGE.to_string()),
        Timescale::Week => start.checked_add_signed(TimeDelta::days(7)).ok_or_else(|| GRID_RANGE.to_string()),
        Timescale::Month => month_start(start.year(), start.month0() as i32 + 1),
        Timescale::Quarter => month_start(start.year(), start.month0() as i32 + 3),
        Timescale::Year => month_start(start.year() + 1, 0),
    }
}
fn bucket_label(scale: Timescale, start: NaiveDate) -> String {
    match scale {
        Timescale::Day | Timescale::Week => start.format("%Y-%m-%d").to_string(),
        Timescale::Month => start.format("%Y-%m").to_string(),
        Timescale::Quarter => format!("{} Q{}", start.year(), start.month0() / 3 + 1),
        Timescale::Year => start.year().to_string(),
    }
}
/// Hourly planned/remaining units per (resource, activity), before any bucketing.
/// With `materials`, only Material assignments (their units per hour), and no distribution plans (SUMM-3).
pub(crate) fn usage_hours(doc: &ProjectDocument, materials: bool) -> Result<BTreeMap<(String, String), HourCells>, String> {
    use sam_domain::assignments::{RESULT_FIELD, ResourceCalculation};
    let plans = if !materials && sam_domain::resource_distribution::present(&doc.input) { report(doc)?.assignments } else { vec![] };
    let planned_keys: std::collections::BTreeSet<(&str, &str)> = plans.iter().map(|a| (a.activity_id.as_str(), a.resource_id.as_str())).collect();
    let input = clean(doc)?;
    let results = crate::calculate_with_resources(&input, &doc.settings, &doc.resource_directory)?;
    let start = date(&input.project.data_date)?;
    let horizon = start.checked_add_signed(TimeDelta::days(HORIZON_DAYS)).ok_or(GRID_RANGE)?;
    let activities: BTreeMap<_, _> = input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let directory: BTreeMap<_, _> = doc.resource_directory.iter().map(|r| (r.id.as_str(), r)).collect();
    let calendars = input.calendars().map(|c| Ok((c.id.as_str(), WorkCalendar::new_minutes(c)?))).collect::<Result<BTreeMap<_, _>, String>>()?;
    let mut out: BTreeMap<(String, String), HourCells> = BTreeMap::new();
    let mut visits = 0i64;
    for result in results {
        let a = activities[result.key.activity.as_str()];
        let Some(text) = result.values.get(RESULT_FIELD) else { continue };
        let rows: Vec<ResourceCalculation> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for row in rows {
            let resource = directory.get(row.resource_id.as_str()).ok_or("Unknown resource in usage grid")?;
            if (resource.resource_type == ResourceType::Material) != materials || planned_keys.contains(&(a.id.as_str(), row.resource_id.as_str())) { continue; }
            let (planned, remaining) = (Ratio::parse(&row.planned_units_per_hour)?, Ratio::parse(&row.remaining_units_per_hour)?);
            if planned == ZERO && remaining == ZERO { continue; }
            let calendar_id = if a.activity_type == "resource_dependent" { resource.calendar_id.as_deref().ok_or("Resource calendar is missing")? } else { &a.calendar };
            let cal = calendars.get(calendar_id).ok_or("Unknown usage grid calendar")?;
            // An assignment with no dates yet (nothing scheduled for it) has no hours to show; skip it rather than fail the whole grid.
            if row.start.trim().is_empty() || row.finish.trim().is_empty() { continue; }
            let (mut at, end) = (date(&row.start)?, date(&row.finish)?);
            if at < start || end < at || end > horizon { return Err("Usage grid requires future windows within Data Date + 3660 elapsed days".into()); }
            visits = visits.checked_add((end - at).num_hours()).ok_or(GRID_RANGE)?;
            if visits > 2_000_000 { return Err("Usage grid exceeds 2000000 assignment civil-hour visits; no partial grid".into()); }
            let target = out.entry((row.resource_id.clone(), a.id.clone())).or_default();
            while at < end {
                if cal.working_at(at) {
                    let cell = target.entry(at).or_insert((ZERO, ZERO));
                    cell.0 = cell.0.add(planned)?;
                    cell.1 = cell.1.add(remaining)?;
                }
                at += TimeDelta::hours(1);
            }
        }
    }
    for plan in plans {
        let target = out.entry((plan.resource_id.clone(), plan.activity_id.clone())).or_default();
        for i in &plan.intervals {
            let cell = target.entry(date(&i.start)?).or_insert((ZERO, ZERO));
            cell.0 = cell.0.add(Ratio::parse(&i.planned_units_hours)?)?;
            cell.1 = cell.1.add(Ratio::parse(&i.remaining_units_hours)?)?;
        }
    }
    Ok(out)
}
/// Sums hourly cells into the requested calendar buckets. Exact; no rounding anywhere.
pub fn usage_grid(doc: &ProjectDocument, req: &Request) -> Result<UsageGrid, String> {
    grid_of(doc, req, false)
}
/// The usage spreadsheet's buckets for Material assignments: planned and remaining material units per
/// bucket, in each assignment's own units (SUMM-3 material spreads).
pub fn material_usage_grid(doc: &ProjectDocument, req: &Request) -> Result<UsageGrid, String> {
    grid_of(doc, req, true)
}
fn grid_of(doc: &ProjectDocument, req: &Request, materials: bool) -> Result<UsageGrid, String> {
    let (from, to) = (req.from.as_deref().map(grid_date).transpose()?, req.to.as_deref().map(grid_date).transpose()?);
    if let (Some(f), Some(t)) = (from, to) { if t < f { return Err("Usage grid window ends before it starts".into()); } }
    let hours = usage_hours(doc, materials)?;
    let inside = |at: &NaiveDateTime| from.is_none_or(|f| at.date() >= f) && to.is_none_or(|t| at.date() <= t);
    let (mut lo, mut hi): (Option<NaiveDate>, Option<NaiveDate>) = (None, None);
    for cells in hours.values() { for at in cells.keys().filter(|a| inside(a)) {
        let d = at.date();
        lo = Some(lo.map_or(d, |v| v.min(d)));
        hi = Some(hi.map_or(d, |v| v.max(d)));
    } }
    let mut starts: Vec<NaiveDate> = vec![];
    let mut buckets: Vec<Bucket> = vec![];
    if let (Some(first), Some(last)) = (from.or(lo), to.or(hi)) {
        let mut at = bucket_start(req.timescale, first)?;
        while at <= last {
            if buckets.len() >= MAX_BUCKETS { return Err("Usage grid exceeds 4000 buckets; choose a coarser timescale or a narrower window".into()); }
            let next = bucket_next(req.timescale, at)?;
            buckets.push(Bucket { start: at.format("%Y-%m-%d").to_string(), finish: next.format("%Y-%m-%d").to_string(), label: bucket_label(req.timescale, at) });
            starts.push(at);
            at = next;
        }
    }
    let resources = hours.keys().map(|k| &k.0).collect::<std::collections::BTreeSet<_>>().len();
    if (hours.len() + resources).saturating_mul(buckets.len()) > GRID_CELL_LIMIT { return Err("Usage grid exceeds 2000000 cells; choose a coarser timescale or a narrower window".into()); }
    let n = buckets.len();
    type Series = (Vec<Ratio>, Vec<Ratio>);
    let mut tree: BTreeMap<String, (Series, BTreeMap<String, Series>)> = BTreeMap::new();
    for ((resource, activity), cells) in &hours {
        let mut own: Series = (vec![ZERO; n], vec![ZERO; n]);
        for (at, (p, r)) in cells.iter().filter(|(a, _)| inside(a)) {
            let i = starts.partition_point(|s| *s <= at.date()).checked_sub(1).ok_or("Usage grid bucket lookup failed")?;
            own.0[i] = own.0[i].add(*p)?;
            own.1[i] = own.1[i].add(*r)?;
        }
        let entry = tree.entry(resource.clone()).or_insert_with(|| ((vec![ZERO; n], vec![ZERO; n]), BTreeMap::new()));
        for i in 0..n { entry.0.0[i] = entry.0.0[i].add(own.0[i])?; entry.0.1[i] = entry.0.1[i].add(own.1[i])?; }
        entry.1.insert(activity.clone(), own);
    }
    let finish = |resource: &str, activity: Option<&str>, s: &Series| -> Result<Option<Row>, String> {
        let sum = |v: &[Ratio]| v.iter().try_fold(ZERO, |a, b| a.add(*b));
        let (tp, tr) = (sum(&s.0)?, sum(&s.1)?);
        if tp == ZERO && tr == ZERO { return Ok(None); }
        let shown = |v: &[Ratio]| -> Result<Vec<String>, String> {
            let mut run = ZERO;
            v.iter().map(|x| if req.cumulative { run = run.add(*x)?; Ok(run.text()) } else { Ok(x.text()) }).collect()
        };
        Ok(Some(Row { resource_id: resource.into(), activity_id: activity.map(str::to_string), planned_units_hours: shown(&s.0)?, remaining_units_hours: shown(&s.1)?, total_planned_units_hours: tp.text(), total_remaining_units_hours: tr.text() }))
    };
    let mut rows = vec![];
    for (resource, (total, children)) in &tree {
        let Some(head) = finish(resource, None, total)? else { continue };
        rows.push(head);
        for (activity, series) in children { if let Some(r) = finish(resource, Some(activity), series)? { rows.push(r); } }
    }
    Ok(UsageGrid {
        kind: sam_domain::usage_grid::KIND.into(),
        document_sha256: sam_domain::sha256(&serde_json::to_vec(doc).map_err(|e| e.to_string())?),
        engine_source_sha256: crate::source_hash(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        scope: sam_domain::usage_grid::SCOPE.into(),
        timescale: req.timescale,
        cumulative: req.cumulative,
        from: req.from.clone(),
        to: req.to.clone(),
        buckets,
        rows,
    })
}

// ---------------------------------------------------------------------------------------------
// Curve application (RESOURCES-007/009 calculation): read-only, nothing is attached to the project.
// ---------------------------------------------------------------------------------------------
fn curve_weights(doc: &ProjectDocument, curve_id: &str) -> Result<(String, Vec<u32>), String> {
    use sam_domain::resource_details::Record;
    sam_domain::resource_details::editable(doc)?.into_iter().find_map(|r| match r {
        Record::Curve { id, name, weights } if id == curve_id => Some((name, weights)),
        _ => None,
    }).or_else(|| sam_domain::resource_distribution::standard_curve(curve_id))
.ok_or_else(|| "Unknown resource curve".to_string())
}
/// Share of an assignment's units per 5% of its duration, in percent. Exact; the 20 values sum to 100. The first
/// value carries point 0's first-day lump as well as point 1 (the standard rule, reference cases).
pub fn curve_percent_per_five(weights: &[u32]) -> Result<Vec<String>, String> {
    sam_domain::resource_distribution::validate_curve("curve", weights)?;
    let hundred = Ratio(100, 1);
    (0..20).map(|j| Ok(fraction(weights, j, 20, 1)?.multiply(hundred)?.text())).collect()
}
pub fn curve_profile(doc: &ProjectDocument, curve_id: &str) -> Result<sam_domain::resource_distribution::CurveProfile, String> {
    let (name, weights) = curve_weights(doc, curve_id)?;
    Ok(sam_domain::resource_distribution::CurveProfile { curve_id: curve_id.into(), curve_name: name, percent_per_five: curve_percent_per_five(&weights)? })
}
/// Spreads the assignment's Planned and Remaining units over its working hours by the dictionary curve
/// and sums them into calendar buckets. Same eligibility as a saved plan; the assignment keeps no snapshot.
pub fn curve_preview(doc: &ProjectDocument, req: &sam_domain::resource_distribution::CurveRequest) -> Result<sam_domain::resource_distribution::CurvePreview, String> {
    use sam_domain::resource_distribution::{CurveBucket, CurvePreview, CURVE_PREVIEW_KIND};
    if !doc.interproject_relationships.is_empty() { return Err("Curve application to linked projects requires a reviewed group workflow".into()); }
    if doc.source_xer.is_some() || doc.original_source_xer.is_some() { return Err("Curve application requires native SAM documents; retained source stays unchanged".into()); }
    let (curve_name, weights) = curve_weights(doc, &req.curve_id)?;
    sam_domain::resource_distribution::validate_curve(&curve_name, &weights)?;
    let input = clean(doc)?;
    let a = input.activities.iter().find(|a| a.id == req.activity_id).ok_or("Unknown curve activity")?;
    let value = a.resources.iter().find(|v| v["resource_id"] == req.resource_id.as_str()).ok_or("Assign recognized Labor/Nonlabor hours before applying a curve")?;
    let row = ResourceAssignment::read(value)?;
    if a.activity_type != "task_dependent" || a.status != "not_started" || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time") || a.actual_start.is_some() || a.actual_finish.is_some() || a.remaining_duration_hours.is_some() {
        return Err("Curve application requires an unstarted Task Dependent fixed-duration assignment without actual or separate remaining dates".into());
    }
    let resource = doc.resource_directory.iter().find(|r| r.id == row.resource_id).ok_or("Unknown curve resource")?;
    if resource.resource_type == ResourceType::Material { return Err("Curve application supports Labor/Nonlabor hours only".into()); }
    let calculated = crate::calculate_with_resources(&input, &doc.settings, &doc.resource_directory)?;
    let result = calculated.iter().find(|r| r.key.activity == a.id).ok_or("Missing curve activity window")?;
    let start = date(&input.project.data_date)?;
    let horizon = start.checked_add_signed(TimeDelta::days(HORIZON_DAYS)).ok_or("Curve horizon overflow")?;
    let (mut at, end) = (date(result.values.get("early_start_date").ok_or("Missing curve start")?)?, date(result.values.get("early_end_date").ok_or("Missing curve finish")?)?);
    if at < start || end > horizon || end <= at { return Err("Curve application requires a positive future window within Data Date + 3660 elapsed days".into()); }
    let cal = WorkCalendar::new_minutes(input.calendar_by_id(&a.calendar).ok_or("Unknown curve calendar")?)?;
    let mut slots = vec![];
    while at < end { if cal.working_at(at) { slots.push(at); } at += TimeDelta::hours(1); }
    if slots.is_empty() || slots.len() as u32 != a.duration_hours.whole().unwrap_or(0) { return Err("Curve application requires an exact whole-hour activity work grid".into()); }
    let (planned, remaining) = (Ratio::parse(&row.planned_units_hours)?, Ratio::parse(&row.remaining_units_hours)?);
    let mut starts: Vec<NaiveDate> = vec![];
    let mut sums: Vec<(Ratio, Ratio)> = vec![];
    let (mut total_p, mut total_r) = (ZERO, ZERO);
    let first_day = first_day_hours(&slots);
    for (j, hour) in slots.iter().enumerate() {
        let f = fraction(&weights, j, slots.len(), first_day)?;
        let (p, r) = (planned.multiply(f)?, remaining.multiply(f)?);
        total_p = total_p.add(p)?;
        total_r = total_r.add(r)?;
        let first = bucket_start(req.timescale, hour.date())?;
        if starts.last() != Some(&first) {
            // Slots ascend, so each new bucket start lies at or after the next one; empty buckets in between stay listed.
            let mut next = match starts.last() { Some(last) => bucket_next(req.timescale, *last)?, None => first };
            while next <= first {
                if starts.len() >= sam_domain::usage_grid::MAX_BUCKETS { return Err("Curve preview exceeds 4000 buckets; choose a coarser timescale".into()); }
                starts.push(next);
                sums.push((ZERO, ZERO));
                next = bucket_next(req.timescale, next)?;
            }
        }
        let last = sums.len() - 1;
        sums[last].0 = sums[last].0.add(p)?;
        sums[last].1 = sums[last].1.add(r)?;
    }
    if total_p != planned || total_r != remaining { return Err("Curve application must conserve both Planned and Remaining units exactly; no partial preview".into()); }
    let buckets = starts.iter().zip(&sums).map(|(s, (p, r))| Ok(CurveBucket {
        bucket: Bucket { start: s.format("%Y-%m-%d").to_string(), finish: bucket_next(req.timescale, *s)?.format("%Y-%m-%d").to_string(), label: bucket_label(req.timescale, *s) },
        planned_units_hours: p.text(),
        remaining_units_hours: r.text(),
    })).collect::<Result<Vec<_>, String>>()?;
    Ok(CurvePreview {
        kind: CURVE_PREVIEW_KIND.into(),
        activity_id: a.id.clone(),
        resource_id: row.resource_id,
        curve_id: req.curve_id.clone(),
        curve_name,
        percent_per_five: curve_percent_per_five(&weights)?,
        planned_units_hours: planned.text(),
        remaining_units_hours: remaining.text(),
        buckets,
    })
}

// ---------------------------------------------------------------------------------------------
// Resource and activity usage profiles (INTERFACE-011): one subject's series out of the usage grid.
// ---------------------------------------------------------------------------------------------
const PROFILE_RANGE: &str = "Usage profile exceeds checked exact rational arithmetic range";
/// Half-up whole-unit display of an exact value (the 22.12 release spreadsheet rule, reference cases): floor(n/d + 1/2).
fn display_half_up(r: Ratio) -> Result<String, String> {
    let twice = r.0.checked_mul(2).and_then(|v| v.checked_add(r.1)).ok_or(PROFILE_RANGE)?;
    Ok((twice / r.1.checked_mul(2).ok_or(PROFILE_RANGE)?).to_string())
}
/// Builds one resource's or one activity's profile from the usage spreadsheet (same buckets, window and bounds).
pub fn usage_profile(doc: &ProjectDocument, req: &sam_domain::usage_profile::ProfileRequest) -> Result<sam_domain::usage_profile::Profile, String> {
    use sam_domain::usage_profile::{Contributor, Measure, Point, Profile, Subject, DISPLAY_NOTE, KIND, SCOPE};
    // Role profile: the resources whose primary role it is (Material resources never carry usage).
    let mut role_members: Vec<String> = Vec::new();
    match &req.subject {
        Subject::Role { role_id } => {
            let records = sam_domain::resource_details::read(doc)?;
            if !records.iter().any(|r| matches!(r, sam_domain::resource_details::Record::Role { id, .. } if id == role_id)) { return Err("Unknown usage profile role".into()); }
            for r in &records {
                if let sam_domain::resource_details::Record::PrimaryRole { resource_id, role_id: held } = r {
                    let Some(res) = doc.resource_directory.iter().find(|x| x.id == *resource_id) else { return Err("Primary role refers to a resource outside the supplied directory".into()) };
                    if held == role_id && res.resource_type != ResourceType::Material { role_members.push(resource_id.clone()); }
                }
            }
        }
        Subject::Resource { resource_id } => {
            let r = doc.resource_directory.iter().find(|r| r.id == *resource_id).ok_or("Unknown usage profile resource")?;
            if r.resource_type == ResourceType::Material { return Err("Usage profiles cover Labor and Nonlabor resources only".into()); }
        }
        Subject::Activity { activity_id } => {
            if !doc.input.activities.iter().any(|a| a.id == *activity_id) { return Err("Unknown usage profile activity".into()); }
        }
    }
    let mut grid_request = Request::new(req.timescale);
    grid_request.from = req.from.clone();
    grid_request.to = req.to.clone();
    let grid = usage_grid(doc, &grid_request)?;
    let mut series = vec![ZERO; grid.buckets.len()];
    let mut contributors: BTreeMap<String, Ratio> = BTreeMap::new();
    for row in &grid.rows {
        let (values, total) = match req.measure {
            Measure::Planned => (&row.planned_units_hours, &row.total_planned_units_hours),
            Measure::Remaining => (&row.remaining_units_hours, &row.total_remaining_units_hours),
        };
        // Resource profile: the resource's total row is the series, its activity rows name the contributors.
        // Activity profile: every row of that activity (one per resource) is summed and names its resource.
        let (feeds, contributor) = match (&req.subject, &row.activity_id) {
            (Subject::Resource { resource_id }, None) if row.resource_id == *resource_id => (true, None),
            (Subject::Resource { resource_id }, Some(a)) if row.resource_id == *resource_id => (false, Some(a.clone())),
            (Subject::Activity { activity_id }, Some(a)) if a == activity_id => (true, Some(row.resource_id.clone())),
            (Subject::Role { .. }, None) if role_members.contains(&row.resource_id) => (true, Some(row.resource_id.clone())),
            _ => continue,
        };
        if feeds { for (i, v) in values.iter().enumerate() { series[i] = series[i].add(Ratio::parse(v)?)?; } }
        if let Some(id) = contributor {
            let t = Ratio::parse(total)?;
            if t != ZERO { let e = contributors.entry(id).or_insert(ZERO); *e = e.add(t)?; }
        }
    }
    let mut points = Vec::with_capacity(series.len());
    let mut run = ZERO;
    for (b, v) in grid.buckets.iter().zip(&series) {
        run = run.add(*v)?;
        points.push(Point { start: b.start.clone(), finish: b.finish.clone(), label: b.label.clone(), units_hours: v.text(), cumulative_units_hours: run.text(), display: display_half_up(*v)?, cumulative_display: display_half_up(run)? });
    }
    Ok(Profile {
        kind: KIND.into(),
        document_sha256: grid.document_sha256,
        engine_source_sha256: grid.engine_source_sha256,
        project_id: grid.project_id,
        data_date: grid.data_date,
        scope: SCOPE.into(),
        subject: req.subject.clone(),
        measure: req.measure,
        timescale: req.timescale,
        from: req.from.clone(),
        to: req.to.clone(),
        points,
        total_units_hours: run.text(),
        total_display: display_half_up(run)?,
        display_note: DISPLAY_NOTE.into(),
        contributors: contributors.into_iter().map(|(id, t)| Contributor { id, total_units_hours: t.text() }).collect(),
        limit_hours: None,
        over_limit: Vec::new(),
    })
}

#[cfg(test)]
mod compat_curve_rule_tests {
    //! reference cases worked examples: The 22.12 release's per-day units, shown as whole
    use super::*;
    const FRONT: [u32; 21] = [20, 16, 13, 10, 8, 6, 5, 4, 3, 3, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 0];
    const PLATEAU: [u32; 21] = [0, 0, 0, 0, 0, 0, 0, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 0, 0, 0, 0];

    fn days(weights: &[u32; 21], units: u128, days: usize, hours_per_day: usize) -> Vec<u128> {
        let n = days * hours_per_day;
        (0..days)
.map(|d| {
                let mut sum = ZERO;
                for h in 0..hours_per_day {
                    let f = fraction(weights, d * hours_per_day + h, n, hours_per_day).unwrap();
                    sum = sum.add(Ratio(units, 1).multiply(f).unwrap()).unwrap();
                }
                (2 * sum.0 + sum.1) / (2 * sum.1)
            })
.collect()
    }

    #[test]
    fn front_700_over_7_days_matches_compat() {
        assert_eq!(days(&FRONT, 700, 7, 8), vec![403, 133, 71, 40, 20, 20, 13]);
    }

    #[test]
    fn plateau_700_over_7_days_matches_compat() {
        assert_eq!(days(&PLATEAU, 700, 7, 8), vec![0, 0, 180, 200, 200, 120, 0]);
    }

    #[test]
    fn front_2300_over_23_days_matches_compat() {
        assert_eq!(days(&FRONT, 2300, 23, 8), vec![780, 269, 218, 178, 144, 115, 98, 80, 61, 60, 47, 40, 33, 20, 20, 20, 20, 20, 20, 20, 20, 17, 0]);
    }

    #[test]
    fn a_one_day_activity_takes_everything() {
        assert_eq!(days(&FRONT, 100, 1, 8), vec![100]);
    }

    #[test]
    fn the_hourly_shares_sum_to_exactly_one() {
        let mut s = ZERO;
        for j in 0..56 {
            s = s.add(fraction(&FRONT, j, 56, 8).unwrap()).unwrap();
        }
        assert!(s == Ratio(1, 1));
    }
}
