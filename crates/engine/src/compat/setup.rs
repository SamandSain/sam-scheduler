//! Builds the `Model`: options, project windows, activities, links, calendars and horizon, the Level of
//! Effort progress transitions and the topological order. Refusals here keep their original order.
use super::*;

pub(super) fn build<'a>(
    projects: &'a [&'a ProjectSnapshot],
    s: &'a ScheduleSettings,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    directories: &[&[sam_domain::workspace::LocalResource]],
) -> Result<Model<'a>> {
    build_with(projects, s, group_finish, interproject_relationships, closed_links, directories, &[])
}

/// `build`, with Not Started Levels of Effort that the first forward pass showed starts at the given times (activity index, actual
/// start): see `loe_wbs::post_forward_starts`.
pub(super) fn build_with<'a>(
    projects: &'a [&'a ProjectSnapshot],
    s: &'a ScheduleSettings,
    group_finish: Option<Dt>,
    interproject_relationships: &[InterprojectRelationship],
    closed_links: &[ClosedProjectLink],
    directories: &[&[sam_domain::workspace::LocalResource]],
    forced_loe_starts: &[(usize, Dt)],
) -> Result<Model<'a>> {
    let options = options::parse(s)?;
    let Options { retained, lag_calendar, .. } = options;
    // Calendars share one origin and horizon. Calendar and activity identifiers
    // are scoped to the owning project.
    let mut cal_index = BTreeMap::new();
    let mut project_index = BTreeMap::new();
    let mut windows = Vec::with_capacity(projects.len());
    let mut domain_calendars: Vec<sam_domain::schedule::Calendar> = Vec::new();
    let mut inputs = Vec::new();
    let mut known = Vec::new();
    known.extend(group_finish);
    for (project, snapshot) in projects.iter().enumerate() {
        let p = &snapshot.project;
        if p.id.trim().is_empty() || project_index.insert(p.id.as_str(), project).is_some() {
            return Err("Project IDs must be nonempty and unique".into());
        }
        validate_wbs(snapshot)?;
        let planned_start = date(&p.planned_start)?;
        let data_date = date(&p.data_date)?;
        let deadline = opt(&p.must_finish_by)?;
        known.extend([planned_start, data_date]);
        known.extend(deadline);
        let default_calendar = domain_calendars.len();
        for c in snapshot.calendars() {
            if c.id.trim().is_empty() || cal_index.insert((project, c.id.as_str()), domain_calendars.len()).is_some() {
                return Err("Calendar IDs must be nonempty and unique".into());
            }
            // A calendar based on a Global calendar inherits what it does not set.
            domain_calendars.push(snapshot.resolved(c)?);
        }
        let start = inputs.len();
        inputs.extend(snapshot.activities.iter().map(|activity| (project, activity)));
        windows.push(ProjectWindow {
            data_date,
            start: data_date::schedule_start(data_date, planned_start),
            deadline,
            default_calendar,
            activities: start..inputs.len(),
        });
    }
    let mut acts = Vec::with_capacity(inputs.len());
    let mut index = BTreeMap::new();
    let mut work = 0i64;
    for (i, &(project, a)) in inputs.iter().enumerate() {
        let context = |e: String| format!("{}: {e}", a.id);
        validate_activity(a).map_err(context)?;
        if a.id.trim().is_empty() || index.insert((project, a.id.as_str()), i).is_some() {
            return Err("Activity IDs must be nonempty and unique".into());
        }
        let k = kind(&a.activity_type)?;
        let mut constraints = a.constraints.iter().map(constraint).collect::<Result<Vec<_>>>().map_err(context)?;
        // A WBS Summary takes its dates from its WBS node's activities, and the standard behaviour lets no constraint
        // be assigned to one (the 22.12 release help, "WBS summary activity"). One
        // read from a file is kept on the activity and written back, and Schedule ignores it, as
        // the summary's links in development cases -01 to -03 (commands/tests/compat_receipts_contract.rs).
        if k == Kind::WbsSummary {
            constraints.clear();
        }
        let st = status(&a.status)?;
        // An In Progress ALAP keeps its remaining for Task Dependent only; Resource Dependent stays with calcRD2.
        let alap_not_started = expected_finish::alap_not_started(st, &constraints) && (st == Status::NotStarted || k == Kind::Task);
        let remaining = match st {
            Status::Completed => 0,
            // Minutes: durations hold parts of an hour (N20: 41.5 h).
            _ => i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes()),
        };
        let directory = directories.get(project).copied().unwrap_or_default();
        // (the data date, or its Resume Date when later) is placed by its assignments, the Expected Finish unused (the 25.12 release
        // corpus: 25 of 25 such activities with remaining units keep working, none ends at its start; a reference case a reference case,
        // Expected Finish 2 Feb, resumed 17 Feb: 44 units at 1 an hour on the crew to 25 Feb 12:00, SAM 0 h). One without a
        // driving assignment keeps the Task rule (remaining 0, ZZ-CPP-SSN* A1110).
        let use_expected_finish = s.use_expected_finish && !(k == Kind::ResourceDependent && st == Status::InProgress
            && resource_dependent::has_driving_units(a)
            && opt(&a.expected_finish)?.is_some_and(|x| x <= opt(&a.resume_date).ok().flatten().map_or(windows[project].data_date, |r| r.max(windows[project].data_date))));
        let rd = resource_dependent::rows(a, project, k, st, &cal_index, directory, &domain_calendars, use_expected_finish).map_err(context)?;
        let window = k == Kind::ResourceDependent && resource_dependent::window_mode(a, st, use_expected_finish);
        let k = if window { Kind::Task } else { k };
        work = work.checked_add(rd.iter().filter_map(|row| row.work).max().unwrap_or(remaining))
.ok_or(HORIZON_ERROR)?;
        let act = Act {
            id: &a.id,
            project,
            kind: k,
            status: st,
            cal: *cal_index.get(&(project, a.calendar.as_str())).ok_or_else(|| context("unknown calendar".into()))?,
            remaining,
            original: i64::from(a.duration_hours.minutes()),
            actual_start: opt(&a.actual_start)?,
            actual_finish: opt(&a.actual_finish)?,
            constraints,
            expected_finish: a.expected_finish.is_some(),
            expect_used: s.use_expected_finish && a.expected_finish.is_some() && st != Status::Completed,
            expect: if use_expected_finish { expected_finish::expect(s, a, st, alap_not_started, window)? } else { None },
            milestone_floor: if s.use_expected_finish && st == Status::NotStarted && matches!(k, Kind::StartMilestone | Kind::FinishMilestone) { opt(&a.expected_finish)? } else { None },
            resume: if st == Status::InProgress { opt(&a.resume_date)? } else { None },
            // A Resume Date at or before the data date has restarted the work; only one still to come leaves it suspended.
            suspend_at: opt(&a.suspend_date)?.filter(|_| st == Status::InProgress),
            done_suspend: match (opt(&a.suspend_date)?, opt(&a.resume_date)?) {
                (Some(s), Some(r)) if st == Status::Completed => Some((s, r)),
                _ => None,
            },
            suspended: opt(&a.suspend_date)?.filter(|_| st == Status::InProgress)
.filter(|_| opt(&a.resume_date).ok().flatten().is_none_or(|r| r > windows[project].data_date)),
            // External dates stand in for relationships to other projects; the standard behaviour uses them only when those relationships are
            // honoured (Q16; not used: P15). Calc r8: by the options the schedule runs with, which for projects opened
            //: a project of its own SD_None beside a
            // first project SD_Both has its external early starts and late finishes honoured, 27 of 27 (a reference case a reference case:
            // early start Wed 20 May 07:00 from 02:30, late finish 22 May 17:00; a reference case a reference case), and one of its own SD_Both
            // beside a first SD_None has them ignored where they bind.
            external_start: opt(&a.external_early_start)?.filter(|_| !s.ignore_external_relationships),
            external_finish: opt(&a.external_late_finish)?.filter(|_| !s.ignore_external_relationships),
            rd,
            forced_complete: a.auto_compute_actuals && st == Status::Completed && a.activity_type == "wbs_summary",
        };
        external::check_dates(&act, retained)?;
        known.extend(act.actual_start);
        known.extend(act.actual_finish);
        known.extend(act.resume);
        known.extend(act.expect);
        known.extend(act.milestone_floor);
        known.extend(act.external_start);
        known.extend(act.external_finish);
        known.extend(act.constraints.iter().filter_map(|(_, d)| *d));
        acts.push(act);
    }
    let (summary_members, original_loe_starts) = loe_wbs::membership(projects, &inputs, &windows, &acts)?;
    let mut edges = Vec::new();
    let mut summary_successor = BTreeSet::new();
    let mut add_edge = |pred_key: (usize, &str), succ_key: (usize, &str), kind: &str, lag: SignedHours| -> Result<()> {
        let pred = *index.get(&pred_key).ok_or("Unknown relationship predecessor")?;
        let succ = *index.get(&succ_key).ok_or("Unknown relationship successor")?;
        if pred == succ {
            return Err("Self-link relationship".into());
        }
        let link = Link::parse(kind)?;
        let lag = i64::from(lag.minutes());
        // Project default calendar on a link between two projects (B33): the successor project's
        // default calendar, as below for every link. SAM's rule; the standard choice when the two projects'
        // default calendars differ is not captured.
        work += lag.abs();
        // A WBS Summary's links bind neither pass, in either direction: its
        // dates come from its WBS, and both ends' free float ignores the link
        // (seen: q2 S -> C, q10 S -> F, q11 G -> S).
        if acts[pred].kind == Kind::WbsSummary || acts[succ].kind == Kind::WbsSummary {
            // It still keeps an ordinary predecessor from being open-ended (a reference case:
            // late finish at the must-finish-by, not its early finish).
            if acts[succ].kind == Kind::WbsSummary && acts[pred].kind != Kind::WbsSummary {
                summary_successor.insert(pred);
            }
            return Ok(());
        }
        let lag_calendar = match lag_calendar {
            LagCalendar::Predecessor => Some(acts[pred].cal),
            LagCalendar::Successor => Some(acts[succ].cal),
            LagCalendar::ProjectDefault => Some(windows[succ_key.0].default_calendar),
            LagCalendar::TwentyFourHour => None,
        };
        edges.push(Edge { pred, succ, link, lag, lag_calendar });
        Ok(())
    };
    // Retained internal XER rows can constrain different events between the same activities.
    for (project, snapshot) in projects.iter().enumerate() {
        for r in &snapshot.relationships {
            add_edge((project, &r.predecessor), (project, &r.successor), &r.relationship_type, r.lag_hours)?;
        }
    }
    let mut seen_external = BTreeSet::new();
    // Calc r8: a relationship between two projects scheduled together is scheduled whatever "Ignore relationships to and from
    // other projects" says; that option concerns projects that are not open (closed peers, below). The 25.12 release fuzz fz-s1705563
    // (three projects, all sched_outer_depend_type SD_None): FZ-S17055631 A1040 (In Progress, Actual Dates mode) restarts Fri 12
    // Nov 2027 09:15, its FS 16 predecessor FZ-S1705563 A1600's early finish Wed plus 16 h on its own calendar, to
    // the minute; SAM ignored the link and restarted it at its data date Mon 11 Oct, with the project's WBS Summary, finish
    // milestones and the first project's late dates following (300 values in that file; 980 in the six fuzz files of this
    for link in interproject_relationships {
        let (pred, succ) = external::endpoints(link, &project_index)?;
        if !seen_external.insert((pred, succ)) {
            return Err("Self-link or duplicate relationship".into());
        }
        add_edge(pred, succ, &link.relationship_type, link.lag_hours)?;
    }
    let closed = external::closed_links(closed_links, &project_index, &index, &acts, s, retained, &mut known)?;
    let first = known.iter().min().ok_or("A schedule requires at least one project")?.date();
    let last = known.iter().max().ok_or("A schedule requires at least one project")?.date();
    let weekly_work = domain_calendars
.iter()
.map(|c| {
            calendar::pattern(c).map(|(week, _)| week.iter().flatten().map(|(a, b)| b - a).sum::<i64>())
        })
.collect::<Result<Vec<_>>>()?;
    let slowest_week = weekly_work.iter().copied()
.filter(|w| *w > 0)
.min()
.unwrap_or(10_080);
    let ahead = ((work / slowest_week).min(MAX_CALENDAR_DAYS) + 2) * 14 + 3_660;
    let origin = first - chrono::Duration::days(3_660);
    let known_days = (last - origin).num_days() + 1;
    if known_days > MAX_CALENDAR_DAYS {
        return Err(HORIZON_ERROR.into());
    }
    let possible_summaries = loe_wbs::possible_summaries(&acts, &summary_members, &original_loe_starts);
    let planned_days = loe_wbs::planned_days(&acts, &possible_summaries, &summary_members, &weekly_work);
    // The estimate counts work on parallel branches. Cap the allocation and
    // let the calendar refuse any date or work position outside that range.
    let calendar_days = (known_days - 1 + ahead + planned_days).min(MAX_CALENDAR_DAYS) as usize;
    let cals = domain_calendars
.iter()
.map(|c| CompatCalendar::new(c, origin, calendar_days))
.collect::<Result<Vec<_>>>()?;
    let day24 = CompatCalendar::twenty_four_hour(origin, calendar_days);

    // A WBS Summary's progress is derived from the activities in its WBS at every Schedule, whatever was entered on it
    // unfinished, rolled up from its members, while a Level of Effort kept it). An entered Completed over unfinished
    // members is therefore taken back to what its members show; Completed by Apply Actuals (Auto Compute Actuals,
    // `forced_complete`) and Completed over finished members are left to the derivation as before.
    for (&i, members) in &summary_members {
        if acts[i].status == Status::Completed && !acts[i].forced_complete && members.iter().any(|j| acts[*j].status != Status::Completed) {
            let started = members.iter().any(|j| acts[*j].status != Status::NotStarted);
            acts[i].status = if started { Status::InProgress } else { Status::NotStarted };
            acts[i].actual_start = members.iter().filter_map(|j| acts[*j].actual_start).min();
            acts[i].actual_finish = None;
            acts[i].remaining = acts[i].original;
        }
    }
    let n = acts.len();
    // The standard behaviour can complete an LOE during this schedule. An LOE already completed
    // in the input has no remaining early dates, even when its actual finish
    // equals the data date (P06 A1120 and P10 LOE1 on reimport).
    let completed_on_input: Vec<bool> = acts.iter().map(|a| a.status == Status::Completed).collect();
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    let mut succs: Vec<Vec<usize>> = vec![vec![]; n];
    for (e, edge) in edges.iter().enumerate() {
        preds[edge.succ].push(e);
        succs[edge.pred].push(e);
    }
    // E5: Fixed Units assignments read from a file take their data-date work lengths once the calendars exist.
    resource_dependent::data_date_lengths(&mut acts, &windows, &cals)?;
    // An In Progress activity's assignment lags have partly elapsed since its actual start (nightlev).
    resource_dependent::started_lags(&mut acts, &windows, &cals)?;
    resource_dependent::started_zero_windows(&mut acts, &windows, &cals)?;
    // Retained Logic proper (not both progress flags) and Actual Dates: the modes with an LOE finished by its FF successors.
    let ff_finish = (options.retained && !options.override_started_links) || options.actual_dates;
    loe_wbs::progress_transitions(&mut acts, &windows, &preds, &succs, &edges, &cals, &day24, ff_finish)?;
    for &(i, start) in forced_loe_starts {
        acts[i].status = Status::InProgress;
        acts[i].actual_start = Some(start);
        acts[i].actual_finish = None;
    }
    let (planned_summaries, summary_started) =
        loe_wbs::finish_transitions(&acts, &summary_members, &original_loe_starts, possible_summaries)?;
    let mut degree: Vec<_> = preds.iter().map(Vec::len).collect();
    let mut ready: BTreeSet<usize> = (0..n).filter(|i| degree[*i] == 0).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = ready.pop_first() {
        order.push(i);
        for &e in &succs[i] {
            let s = edges[e].succ;
            degree[s] -= 1;
            if degree[s] == 0 {
                ready.insert(s);
            }
        }
    }
    if order.len() != n {
        let ids = relationship_loop(&preds, |e| edges[e].pred, &degree);
        return Err(loop_message(&ids.iter().map(|&i| inputs[i].1.id.as_str()).collect::<Vec<_>>()));
    }
    Ok(Model {
        projects,
        s,
        options,
        inputs,
        windows,
        acts,
        cals,
        day24,
        edges,
        preds,
        succs,
        order,
        summary_members,
        planned_summaries,
        summary_started,
        completed_on_input,
        closed,
        summary_successor,
    })
}

/// Validate WBS references even when the network has no summary activities.
fn validate_wbs(snapshot: &ProjectSnapshot) -> Result<()> {
    let mut parents = BTreeMap::new();
    for row in &snapshot.wbs {
        if row.id.trim().is_empty() || parents.insert(row.id.as_str(), row.parent.as_deref()).is_some() {
            return Err("WBS IDs must be nonempty and unique".into());
        }
    }
    let mut checked = BTreeSet::new();
    for &id in parents.keys() {
        let mut path = BTreeSet::new();
        let mut node = Some(id);
        while let Some(current) = node {
            if checked.contains(current) {
                break;
            }
            if !path.insert(current) {
                return Err("WBS cycle".into());
            }
            node = *parents.get(current).ok_or("Unknown WBS parent")?;
        }
        checked.extend(path);
    }
    for activity in &snapshot.activities {
        if !parents.contains_key(activity.wbs.as_str()) {
            return Err(format!("{}: unknown WBS", activity.id));
        }
    }
    Ok(())
}

/// One loop among the activities a schedule could not put in order, as their indexes in relationship order (each one a
/// predecessor of the next, the last a predecessor of the first). An activity still waiting has a predecessor that is
/// still waiting too, so walking back through them must come round to one already passed: that stretch is a loop.
fn relationship_loop(preds: &[Vec<usize>], pred_of: impl Fn(usize) -> usize, waiting: &[usize]) -> Vec<usize> {
    let Some(mut at) = (0..waiting.len()).find(|&i| waiting[i] > 0) else { return Vec::new() };
    let mut seen = BTreeMap::new();
    let mut back = Vec::new();
    loop {
        if let Some(&first) = seen.get(&at) {
            // `back` runs from successor to predecessor; the loop reads the other way round.
            return back[first..].iter().rev().copied().collect();
        }
        seen.insert(at, back.len());
        back.push(at);
        match preds[at].iter().map(|&e| pred_of(e)).find(|&p| waiting[p] > 0) {
            Some(p) => at = p,
            None => return Vec::new(),
        }
    }
}

/// The scheduling error for a loop of relationships, naming its activities so the planner can find and break it.
pub(crate) fn loop_message(ids: &[&str]) -> String {
    const SHOWN: usize = 12;
    if ids.is_empty() {
        return "Activity relationship cycle: the relationships loop back on themselves. Remove or reverse one, then schedule again.".into();
    }
    let mut path: Vec<&str> = ids.iter().take(SHOWN).copied().collect();
    let more = ids.len().saturating_sub(SHOWN);
    if more == 0 {
        path.push(ids[0]);
    }
    let tail = if more > 0 { format!(" and {more} more, back to {}", ids[0]) } else { String::new() };
    format!(
        "Activity relationship cycle: the relationships loop back on themselves: {}{tail}. Remove or reverse one of these relationships, then schedule again.",
        path.join(" \u{2192} ")
)
}

#[cfg(test)]
mod loop_tests {
    use super::*;

    #[test]
    fn a_loop_is_named_in_relationship_order() {
        // 0 -> 1 -> 2 -> 0, and 3 after 2 (waiting because of the loop, not on it).
        let edges = [(0, 1), (1, 2), (2, 0), (2, 3)];
        let mut preds = vec![vec![]; 4];
        for (e, &(_, s)) in edges.iter().enumerate() {
            preds[s].push(e);
        }
        let waiting = [1, 1, 1, 1];
        let found = relationship_loop(&preds, |e| edges[e].0, &waiting);
        assert_eq!(found.len(), 3, "{found:?}");
        for k in 0..3 {
            let (a, b) = (found[k], found[(k + 1) % 3]);
            assert!(edges.contains(&(a, b)), "{a} -> {b} is a relationship of the loop {found:?}");
        }
        assert!(!found.contains(&3), "the activity after the loop is not on it");
        let ids = ["A100", "B200", "C300"];
        let message = loop_message(&found.iter().map(|&i| ids[i]).collect::<Vec<_>>());
        assert!(message.starts_with("Activity relationship cycle: the relationships loop back on themselves: "), "{message}");
        assert!(message.contains("A100") && message.contains("B200") && message.contains("C300"), "{message}");
    }

    #[test]
    fn a_long_loop_is_shortened() {
        let ids: Vec<String> = (0..20).map(|i| format!("A{i}")).collect();
        let message = loop_message(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(message.contains("and 8 more, back to A0"), "{message}");
    }
}
