//! Activity table (TASK), the activity refusals and the activity ID order.
//! Edited by: X-A1 (progress, constraints), A7-NETWORK (milestones), RES-PRIMARY
//! (TASK.rsrc_id) and any later activity-column bundle.
use super::{constraints, field, milestones, Ctx, Record};
use chrono::NaiveDateTime;
use sam_domain::{schedule::Activity, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// Refusals: every activity ID and name fits its field.
pub(super) fn check_names(doc: &ProjectDocument) -> Result<(), String> {
    for a in &doc.input.activities {
        field(&a.id, 40, "XER Activity ID")?;
        field(
            &doc.activity_names[&a.id],
            crate::MAX_ACTIVITY_NAME,
            "XER Activity Name",
)?;
    }
    Ok(())
}

/// Activities ordered by Sam activity ID.
pub(super) fn ordered(doc: &ProjectDocument) -> Vec<&Activity> {
    let mut tasks: Vec<_> = doc.input.activities.iter().collect();
    tasks.sort_by_key(|a| &a.id);
    tasks
}

/// task IDs in `ordered` order, starting at 10001.
pub(super) fn ids<'a>(tasks: &[&'a Activity]) -> BTreeMap<&'a str, usize> {
    tasks
.iter()
.enumerate()
.map(|(i, a)| (a.id.as_str(), 10001 + i))
.collect()
}

/// A date cell: exactly `YYYY-MM-DD HH:MM`, a real date and time.
pub(super) fn exact_date(value: &str, label: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.ok()
.filter(|d| d.format("%Y-%m-%d %H:%M").to_string() == value)
.ok_or_else(|| format!("{label}: use a valid YYYY-MM-DD HH:MM date"))
}

/// The progress columns of one activity, already checked by `check_progress`.
struct Progress {
    status: &'static str,
    remaining: String,
    actual_start: String,
    actual_finish: String,
    expected_finish: String,
}

/// Refusals: the status, actual dates, remaining duration and expected finish of
/// every activity are one of the three states the standard behaviour writes (Not Started, In
/// Progress, Completed), and every constraint is one release can carry.
pub(super) fn check_progress(doc: &ProjectDocument) -> Result<(), String> {
    for a in &doc.input.activities {
        milestones::check(a)?;
        progress(a)?;
        constraints::columns(a)?;
    }
    Ok(())
}

fn progress(a: &Activity) -> Result<Progress, String> {
    let id = &a.id;
    let date = |value: &Option<String>, what: &str| -> Result<Option<(NaiveDateTime, String)>, String> {
        value
.as_deref()
.map(|v| exact_date(v, &format!("Activity {id} {what}")).map(|d| (d, v.to_owned())))
.transpose()
    };
    let start = date(&a.actual_start, "actual start")?;
    let finish = date(&a.actual_finish, "actual finish")?;
    let expected = date(&a.expected_finish, "expected finish")?;
    let text = |d: &Option<(NaiveDateTime, String)>| d.as_ref().map(|(_, v)| v.clone()).unwrap_or_default();
    let planned = a.remaining_duration_hours.unwrap_or(a.duration_hours);
    Ok(match a.status.as_str() {
        "not_started" => {
            // An Expected Finish is kept: the database lets it be entered before the activity starts
            // (only the primary resource may edit it once started), SAM's own entry rule allows
            // it (sam_engine::compat::validate_expected_finish_entry), and the 22.12 release writes it back on
            //.
            if start.is_some() || finish.is_some() {
                return Err(format!("Activity {id}: a not started activity has no actual dates"));
            }
            Progress { status: "TK_NotStart", remaining: planned.to_string(), actual_start: String::new(), actual_finish: String::new(), expected_finish: text(&expected) }
        }
        "in_progress" => {
            let Some(remaining) = a.remaining_duration_hours else {
                return Err(format!("Activity {id}: an in progress activity needs its remaining duration"));
            };
            if start.is_none() || finish.is_some() {
                return Err(format!("Activity {id}: an in progress activity needs an actual start and no actual finish"));
            }
            Progress { status: "TK_Active", remaining: remaining.to_string(), actual_start: text(&start), actual_finish: String::new(), expected_finish: text(&expected) }
        }
        "completed" => {
            let (Some((from, _)), Some((to, _))) = (&start, &finish) else {
                return Err(format!("Activity {id}: a completed activity needs an actual start and an actual finish"));
            };
            if to < from || expected.is_some() || a.remaining_duration_hours.is_some_and(|r| r.minutes() != 0) {
                return Err(format!("Activity {id}: a completed activity finishes after it starts, with no remaining duration and no expected finish"));
            }
            Progress { status: "TK_Complete", remaining: "0".into(), actual_start: text(&start), actual_finish: text(&finish), expected_finish: String::new() }
        }
        other => return Err(format!("Activity {id}: status {other:?} cannot be exported")),
    })
}

pub(super) fn task(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let doc = ctx.doc;
    let zero = [String::from("0"), String::from("0"), String::from("0"), String::from("0")];
    let mut rows = vec![];
    // The top-down estimation weight (CONTROLS-015); 1 where none was set.
    let weights = sam_domain::top_down::read(doc)?.activity_weights;
    for a in &ctx.tasks {
        let q = ctx.resources.task_quantities.get(&a.id).unwrap_or(&zero);
        // The activity's actual labor and nonlabor units from its assignments (B08).
        let no_actuals = [String::from("0"), String::from("0")];
        let act = ctx.resources.task_actuals.get(&a.id).unwrap_or(&no_actuals);
        let progress = progress(a)?;
        milestones::check_unassigned(a, ctx.resources.task_quantities.get(&a.id), ctx.resources.primary_resources.contains_key(&a.id))?;
        let [cstr_type, cstr_date, cstr_type2, cstr_date2] = constraints::columns(a)?;
        rows.push(row![
        "task_id"=>ctx.task_ids[a.id.as_str()],"proj_id"=>1000,"wbs_id"=>ctx.wbs_ids[a.wbs.as_str()],"clndr_id"=>ctx.calendar_ids[a.calendar.as_str()],
        "task_code"=>a.id,"task_name"=>doc.activity_names[&a.id],"rsrc_id"=>ctx.resources.primary_resources.get(&a.id).map(|r|r.to_string()).unwrap_or_default(),"task_type"=>milestones::task_type(a),
        "duration_type"=>match a.duration_type.as_str() { "fixed_duration" => "DT_FixedDrtn", "fixed_units" => "DT_FixedQty", "fixed_units_per_time" => "DT_FixedRate", _ => "DT_FixedDUR2" },"status_code"=>progress.status,"complete_pct_type"=>match a.percent_complete_type.as_str() { "physical" => "CP_Phys", "units" => "CP_Units", _ => "CP_Drtn" },
        "target_drtn_hr_cnt"=>a.duration_hours,"remain_drtn_hr_cnt"=>progress.remaining,"phys_complete_pct"=>a.physical_percent_complete.as_deref().unwrap_or("0"),
        "act_work_qty"=>act[0],"act_equip_qty"=>act[1],"target_work_qty"=>q[0],"remain_work_qty"=>q[1],"target_equip_qty"=>q[2],"remain_equip_qty"=>q[3],
        "est_wt"=>weights.get(a.id.as_str()).map_or(sam_domain::top_down::DEFAULT_WEIGHT,String::as_str),"auto_compute_act_flag"=>if a.auto_compute_actuals { "Y" } else { "N" },"rev_fdbk_flag"=>"N","lock_plan_flag"=>"N","priority_type"=>a.leveling_priority.compat_code(),
        "cstr_type"=>cstr_type,"cstr_date"=>cstr_date,"cstr_type2"=>cstr_type2,"cstr_date2"=>cstr_date2,
        "act_start_date"=>progress.actual_start,"act_end_date"=>progress.actual_finish,"expect_end_date"=>progress.expected_finish
,"suspend_date"=>a.suspend_date.as_deref().unwrap_or(""),"resume_date"=>a.resume_date.as_deref().unwrap_or(""),"external_early_start_date"=>a.external_early_start.as_deref().unwrap_or(""),
        "external_late_end_date"=>a.external_late_finish.as_deref().unwrap_or("")
        ]);
    }
    Ok(rows)
}
