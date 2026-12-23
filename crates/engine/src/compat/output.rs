//! The saved results: dates, float, remaining duration, Longest Path values and the activity
//! updates a Level of Effort or WBS Summary needs.
use super::*;

const MANDATORY_RELATIONSHIP_DIAGNOSTIC: &str =
    "SAM Mandatory constraint compatibility: relationship warnings use the scheduled early and late dates.";

/// SAM's existing relationship warning fields for the bounded whole-hour,
/// unstarted Mandatory profile. The warnings describe the pass's output.
fn mandatory_conflicts(m: &Model<'_>, d: &Dates) -> Result<BTreeMap<usize, Vec<sam_domain::RelationshipConflict>>> {
    let mut conflicts = BTreeMap::new();
    if m.projects.len() != 1 || !m.acts.iter().any(|activity|
        activity.has(Cstr::MandatoryStart).is_some() || activity.has(Cstr::MandatoryFinish).is_some()
) {
        return Ok(conflicts);
    }
    for edge in &m.edges {
        let supported = |index| {
            let activity: &Act<'_> = &m.acts[index];
            activity.status == Status::NotStarted
                && matches!(activity.kind, Kind::Task | Kind::StartMilestone | Kind::FinishMilestone)
        };
        if edge.lag % 60 != 0 || !supported(edge.pred) || !supported(edge.succ) {
            continue;
        }
        let kind = match edge.link {
            Link::Fs => "FS",
            Link::Ss => "SS",
            Link::Ff => "FF",
            Link::Sf => "SF",
        };
        for (phase, starts, finishes) in [("Early", &d.es, &d.ef), ("Late", &d.ls, &d.lf)] {
            let predecessor = if edge.link.from_start() { starts[edge.pred] } else { finishes[edge.pred] };
            let successor = if edge.link.to_start() { starts[edge.succ] } else { finishes[edge.succ] };
            if let (Some(predecessor), Some(actual)) = (predecessor, successor) {
                // The diagnostic is optional at the calendar horizon. The
                // scheduling pass itself has already validated its dates.
                let Ok(required) = m.lag_cal(edge).add(predecessor, edge.lag) else { continue };
                if actual >= required { continue; }
                let warning = sam_domain::RelationshipConflict {
                    phase: phase.into(),
                    predecessor: m.acts[edge.pred].id.into(),
                    successor: m.acts[edge.succ].id.into(),
                    relationship_type: kind.into(),
                    lag_hours: i32::try_from(edge.lag / 60).map_err(|_| "Relationship lag exceeds whole hours")?,
                    required: required.format("%Y-%m-%d %H:%M").to_string(),
                    actual: actual.format("%Y-%m-%d %H:%M").to_string(),
                };
                conflicts.entry(edge.pred).or_insert_with(Vec::new).push(warning.clone());
                conflicts.entry(edge.succ).or_insert_with(Vec::new).push(warning);
            }
        }
    }
    Ok(conflicts)
}

pub(super) fn assemble(
    m: &Model<'_>,
    d: &Dates,
    fin: &float::Finishes,
    plan: &longest_path::Plan,
    member_options: Option<&BTreeMap<&str, &ScheduleSettings>>,
) -> Result<Vec<crate::ScheduleOutcome>> {
    let Model { projects, inputs, windows, acts, .. } = m;
    let conflicts = mandatory_conflicts(m, d)?;
    let (es, ef, ls, lf) = (&d.es, &d.ef, &d.ls, &d.lf);
    let finishes = &fin.finishes;
    let mut outcomes: Vec<_> = windows.iter().zip(finishes).map(|(window, finish)| crate::ScheduleOutcome {
        activities: Vec::with_capacity(window.activities.len()),
        updated_activities: BTreeMap::new(),
        forward_finish: Some(finish.format("%Y-%m-%d %H:%M").to_string()),
    }).collect();
    let endpoints = driving_flag::endpoints(m, d).ok();
    let relationship_dates = relationship_dates::per_successor(m, d);
    // Each activity's remaining dates as written (restart, reend), for the WBS Summaries below.
    let mut remaining_spans: Vec<(String, String)> = vec![(String::new(), String::new()); m.n()];
    for i in 0..m.n() {
        let a = &acts[i];
        let (total, mut free) = float::total_and_free(m, d, i, &fin.scheduled_finishes)?;
        // As Late As Possible consumes the free float: without Calculate Multiple Float Paths the 25.12 release writes 0 for every
        // unfinished ALAP activity, whatever room its successors leave. With the option on it writes the room the
        // successors leave from the moved dates (the float-path pass recomputes it). Corpus fit (nightcalc alapff2.py, all
        // 558 cx25 exports): Resource Dependent ALAP 409 of 413 Not Started and 45 of 55 In Progress match this, 222 + 22
        // of them without the option all 0 where SAM wrote the crew-calendar residual (a reference case ZZ-CPP-QB1 F 4 h, a reference case
        // ZB5 F 64 h; a reference case KG1, option on, FB0 1 h and FG1 2 h); Task ALAP 0 in all 260.
        let multiple_paths = member_options
.and_then(|options| options.get(projects[a.project].project.id.as_str()))
.map_or(m.s.multiple_float_paths, |settings| settings.multiple_float_paths);
        if !multiple_paths
            && a.status != Status::Completed
            && !matches!(a.kind, Kind::LevelOfEffort | Kind::WbsSummary)
            && a.has(Cstr::AsLateAsPossible).is_some()
        {
            free = free.map(|_| 0);
        }
        let fmt = |d: Option<Dt>| d.map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        let remaining = exported_remaining(m, d, i)?;
        let outcome = &mut outcomes[a.project];
        if a.kind == Kind::LevelOfEffort {
            loe_wbs::loe_update(a, inputs[i].1, remaining, outcome)?;
        } else if let Some(members) = m.summary_members.get(&i) {
            loe_wbs::summary_update(m, d, i, members, remaining, outcome)?;
        }
        let mut values: BTreeMap<String, String> = [
            ("early_start_date", fmt(es[i])),
            ("early_end_date", fmt(ef[i])),
            ("late_start_date", fmt(ls[i])),
            ("late_end_date", fmt(lf[i])),
            ("total_float_hr_cnt", total.map(hours).unwrap_or_default()),
            ("free_float_hr_cnt", free.map(hours).unwrap_or_default()),
            ("remain_drtn_hr_cnt", hours(remaining)),
        ]
.into_iter()
.map(|(k, v)| (k.to_owned(), v))
.collect();
        let longest_project = member_options.is_none_or(|options| options.get(projects[a.project].project.id.as_str())
.is_some_and(|settings| settings.critical_method == "longest_path"));
        if longest_project {
            longest_path::annotate(plan, i, &mut values);
            driving_flag::annotate(plan, i, &mut values);
        }
        longest_path::annotate_flag(plan, i, &mut values);
        // Trace9 (r12, the 25.12 release fuzz fz-s6809816: three projects, the first asks for the Longest Path, the other two are Total Float
        // projects; 14 flags SAM left blank): the one combined run traces every project, so a Total Float project beside a requesting
        // one takes its saved flag from that trace (the separate flag-only trace belongs to a run without a request).
        if !longest_project && plan.requested && !plan.outside_profile && plan.flag_member.is_none() && let Some(member) = plan.member.get(i) {
            values.insert(longest_path::DRIVING_PATH_FLAG_KEY.into(), if *member { "Y" } else { "N" }.into());
        }
        if let Some(row_late) = d.loe_row_late.get(&i) {
            values.insert(sam_domain::assignments::LOE_ROW_LATE_FIELD.into(), fmt(Some(*row_late)));
        }
        if let Some(flags) = &endpoints {
            values.insert(sam_domain::check_schedule::DRIVING_ENDPOINTS.into(), flags[i].to_string());
        }
        if !relationship_dates[i].is_empty() {
            values.insert(
                sam_domain::relationship_dates::RESULT_FIELD.into(),
                serde_json::to_string(&relationship_dates[i]).map_err(|e| e.to_string())?,
);
        }
        if let Some(warnings) = conflicts.get(&i) {
            values.insert("relationship_conflicts_v1".into(), sam_domain::RelationshipConflict::encode(warnings)?);
            values.insert(crate::SCHEDULE_COMPATIBILITY_FIELD.into(), MANDATORY_RELATIONSHIP_DIAGNOSTIC.into());
        }
        resource_dependent::annotate(m, d, i, &mut values)?;
        remaining_spans[i] = (
            values.get("restart_date").cloned().unwrap_or_else(|| fmt(es[i])),
            values.get("reend_date").cloned().unwrap_or_else(|| fmt(ef[i])),
);
        outcome.activities.push(ActivityResult {
            key: ActivityKey {
                project: projects[a.project].project.id.clone(),
                activity: a.id.to_owned(),
            },
            values,
        });
    }
    // Nightcalc: a WBS Summary's remaining dates span its unfinished members' remaining dates (their restart and reend), which
    // A1220: reend Wed 16 Dec 07:00 from A1040's crew, early end Tue 15 Dec 18:00; SAM wrote the early end).
    for (&i, members) in &m.summary_members {
        let open: Vec<usize> = members.iter().copied().filter(|&j| acts[j].status != Status::Completed && !remaining_spans[j].0.is_empty()).collect();
        let (Some(start), Some(finish)) = (open.iter().map(|&j| remaining_spans[j].0.clone()).min(), open.iter().map(|&j| remaining_spans[j].1.clone()).max()) else { continue };
        let fmt = |d: Option<Dt>| d.map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        if start == fmt(es[i]) && finish == fmt(ef[i]) {
            continue;
        }
        let key = (projects[acts[i].project].project.id.as_str(), acts[i].id);
        if let Some(r) = outcomes[acts[i].project].activities.iter_mut().find(|r| (r.key.project.as_str(), r.key.activity.as_str()) == key) {
            // Its Remaining Duration is that span and its finish float runs from the remaining finish (wbsre2.py: Remaining
            // Duration = restart to reend in 10 of 11, total float = late finish less reend in 8 of 11, the others on start float;
            // a reference case a reference case: 10 h, total float 103.5 and free float 66 where SAM wrote 9, 104.5 and 67).
            let cal = &m.cals[acts[i].cal];
            let parse = |t: &str| Dt::parse_from_str(t, "%Y-%m-%d %H:%M").ok();
            if let (Some(rs), Some(re), Some(e_f), Some(l_f)) = (parse(&start), parse(&finish), ef[i], lf[i])
                && let (Ok(prs), Ok(pre), Ok(pef), Ok(plf)) = (cal.pos(rs), cal.pos(re), cal.pos(e_f), cal.pos(l_f))
            {
                r.values.insert("remain_drtn_hr_cnt".into(), hours((pre - prs).max(0)));
                let delta = pre - pef;
                let minutes = |v: Option<&String>| v.and_then(|t| t.parse::<f64>().ok()).map(|h| (h * 60.0).round() as i64);
                if delta != 0 && minutes(r.values.get("total_float_hr_cnt")) == Some(plf - pef) {
                    r.values.insert("total_float_hr_cnt".into(), hours(plf - pre));
                    if let Some(free) = minutes(r.values.get("free_float_hr_cnt")) {
                        r.values.insert("free_float_hr_cnt".into(), hours((free - delta).max(0)));
                    }
                }
            }
            r.values.insert("restart_date".into(), start);
            r.values.insert("reend_date".into(), finish);
        }
    }
    for outcome in &mut outcomes {
        outcome.activities.sort_by(|a, b| a.key.cmp(&b.key));
    }
    Ok(outcomes)
}

/// The Remaining Duration saved for activity `i` (minutes): none once completed, a Level of Effort's or WBS
/// Summary's span on its calendar, otherwise the remaining work as scheduled.
pub(super) fn exported_remaining(m: &Model<'_>, d: &Dates, i: usize) -> Result<i64> {
    let a = &m.acts[i];
    let cal = &m.cals[a.cal];
    Ok(match (a.kind, d.es[i], d.ef[i]) {
        _ if a.status == Status::Completed => 0,
        (Kind::LevelOfEffort | Kind::WbsSummary, Some(x), Some(y)) => cal.pos(y)? - cal.pos(x)?,
        // A summary over completed activities only (q12).
        (Kind::WbsSummary, None, _) => 0,
        _ => d.rem[i],
    })
}

pub(super) fn opt_format(date: Option<Dt>) -> Option<String> {
    date.map(|d| d.format("%Y-%m-%d %H:%M").to_string())
}

/// Minutes as decimal hours, exact for whole and quarter hours.
pub(super) fn hours(minutes: i64) -> String {
    if minutes % 60 == 0 {
        return (minutes / 60).to_string();
    }
    let text = format!("{:.6}", minutes as f64 / 60.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
