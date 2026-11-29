//! Serial schedule generation with exact remaining demand and no input mutation.
use crate::WholeHours;
use crate::{
    calendar::{HORIZON_DAYS, WorkCalendar, date},
    resource_usage::Ratio,
};
use chrono::{NaiveDateTime, TimeDelta};
use sam_domain::{
    ActivityResult,
    assignments::{RESULT_FIELD, ResourceCalculation},
    leveling::{ActivityPriority, ClosedProjectDemand, ClosedProjectScope, LevelingActivity, LevelingCapacityCalendar, LevelingDelay, LevelingKind, LevelingRate, LevelingRequest, MAX_MINIMUM_PRESERVED_FLOAT_HOURS, SavedLevelingOptions},
    schedule::{ProjectSnapshot, ScheduleSettings},
    workspace::{LocalResource, ResourceType},
};
use std::collections::{BTreeMap, BTreeSet};

const ZERO: Ratio = Ratio(0, 1);

/// Remaining units for each working hour of an activity, from a saved curve or manual plan
/// (CURVES-LEVEL): activity ID -> resource ID -> one value per working hour of the activity, in order.
/// A planned assignment occupies its resource with that hour's value instead of one flat rate, and the
/// profile moves with the activity when Level delays it.
type Profiles = BTreeMap<String, BTreeMap<String, Vec<Ratio>>>;

fn rate_at(profiles: &Profiles, activity: &str, resource: &str, flat: Ratio, hour: usize) -> Ratio {
    profiles
.get(activity)
.and_then(|m| m.get(resource))
.and_then(|v| v.get(hour))
.copied()
.unwrap_or(flat)
}

fn peak_rate(profiles: &Profiles, activity: &str, resource: &str, flat: Ratio) -> Result<Ratio, String> {
    let Some(values) = profiles.get(activity).and_then(|m| m.get(resource)) else { return Ok(flat) };
    let mut peak = ZERO;
    for v in values {
        if v.excess(peak)? != ZERO {
            peak = *v;
        }
    }
    Ok(peak)
}

/// Per-hour remaining units of every saved plan, checked against the plan's pinned basis. Level
/// accepts a plan only on an unstarted assignment whose resource appears once in its activity.
fn plan_profiles(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
) -> Result<Profiles, String> {
    use sam_domain::{assignments::ResourceAssignment, resource_distribution::AssignmentDistribution};
    let mut out = Profiles::new();
    if !sam_domain::resource_distribution::present(p) {
        return Ok(out);
    }
    let basis = crate::resource_distribution::basis_of(p, s, directory)?;
    for a in &p.activities {
        let rows = a
.resources
.iter()
.filter(|v| ResourceAssignment::recognized(v))
.map(ResourceAssignment::read)
.collect::<Result<Vec<_>, String>>()?;
        for row in &rows {
            let Some(plan) = &row.distribution else { continue };
            plan.validate()?;
            // CURVES-3 (B17): a curve respreads over the current dates; a manual plan stays pinned.
            if !matches!(plan, AssignmentDistribution::Curve { .. }) && plan.basis() != basis {
                return Err("Distribution basis changed; explicitly clear plans before changing project, calendar, assignment, resource or settings inputs".into());
            }
            if a.status != "not_started" {
                return Err(format!("Activity {}: Level uses a curve or manual plan only on an unstarted activity", a.id));
            }
            if rows.iter().filter(|r| r.resource_id == row.resource_id).count() > 1 {
                return Err(format!("Activity {}, resource {}: a planned resource assigned more than once cannot be leveled", a.id, row.resource_id));
            }
            let hours = a.duration_hours.whole().filter(|h| *h > 0).ok_or("Level with a plan needs a positive whole-hour duration")? as usize;
            let remaining = Ratio::parse(&row.remaining_units_hours)?;
            let mut values = Vec::with_capacity(hours);
            match plan {
                AssignmentDistribution::Curve { weights, .. } => {
                    // The curve's point-0 lump falls on the first working day (the standard rule); Level's profile is
                    // placement-free, so that day is the activity calendar's Hours/Day.
                    let first_day = p.calendar_by_id(&a.calendar).and_then(|c| c.hours_per_day.whole()).map_or(hours, |h| (h as usize).min(hours));
                    for j in 0..hours {
                        values.push(remaining.multiply(crate::resource_distribution::fraction(weights, j, hours, first_day)?)?);
                    }
                }
                AssignmentDistribution::Manual { buckets, .. } => {
                    if buckets.len() != hours {
                        return Err(format!("Activity {}, resource {}: the manual buckets no longer cover every working hour", a.id, row.resource_id));
                    }
                    for b in buckets {
                        values.push(Ratio::parse(&b.remaining_units_hours)?);
                    }
                }
            }
            out.entry(a.id.clone()).or_default().insert(row.resource_id.clone(), values);
        }
    }
    Ok(out)
}
const HORIZON: &str =
    "No complete leveling proposal within Data Date + 3660 elapsed days; inputs unchanged";
fn text(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%d %H:%M").to_string()
}

pub struct LevelingOutcome {
    pub activities: Vec<LevelingActivity>,
    pub unable_to_level: Vec<String>,
    pub overallocated_within_float: Vec<String>,
}

pub struct OpenLevelingMember<'a> {
    pub input: &'a ProjectSnapshot,
    pub settings: &'a ScheduleSettings,
    pub directory: &'a [LocalResource],
    pub priorities: &'a [ActivityPriority],
    pub shared_resource_ids: &'a BTreeMap<String, String>,
}

pub fn preview_open_leveling(
    members: &[OpenLevelingMember<'_>],
    options: &SavedLevelingOptions,
) -> Result<BTreeMap<String, LevelingOutcome>, String> {
    if members.len() < 2 {
        return Err("Group Level requires at least two open projects.".into());
    }
    // CURVES-3 follow-up (d): each member's curve and manual plans are read as for one project (`plan_profiles`:
    // a curve respreads over the current dates, a manual plan must still match its basis) and placed under the
    // group's activity and resource identities below.
    let mut group_profiles = Profiles::new();
    let mut members: Vec<_> = members.iter().collect();
    members.sort_by_key(|member| &member.input.project.id);
    if members.windows(2).any(|pair| pair[0].input.project.id == pair[1].input.project.id) {
        return Err("Group Level project IDs must be distinct.".into());
    }

    // Compose the placement graph from independently calculated CPM inputs.
    // Qualify local graph/calendar IDs before running the shared resource ledger.
    let mut group = members[0].input.clone();
    // Each member supplies its own CPM release dates. The latest Data Date sizes
    // the placement horizon, without imposing a common release on earlier members.
    group.project.data_date.clone_from(members.iter().map(|m| &m.input.project.data_date)
.max().expect("at least two projects"));
    group.activities.clear();
    group.relationships.clear();
    let mut calendars = Vec::new();
    let mut baseline = Vec::new();
    let mut priorities = Vec::new();
    let mut directory: BTreeMap<String, LocalResource> = BTreeMap::new();
    let mut task_keys = BTreeMap::new();
    let mut output = BTreeMap::new();
    let mut local_resources = BTreeMap::new();
    for (index, member) in members.iter().enumerate() {
        let project = &member.input.project.id;
        let scoped = |id: &str| format!("{index:020}:{id}");
        // LEV-GROUP-PROGRESSED (B06): a group member may hold started and finished work, as a single project may.
        // Each member's ordinary calculation gives its fixed dates; `place` keeps them, books an in-progress
        // activity's remaining work on the shared resources first and levels the unstarted work around it.
        let baseline_rows = leveling_baseline(member.input, member.settings, member.directory, true)
.map_err(|error| format!("Project {project}: {error}"))?;
        let mut mapped = BTreeMap::new();
        let mut back = BTreeMap::new();
        for resource in member.directory {
            let id = &resource.id;
            let key = match member.shared_resource_ids.get(id) {
                Some(shared) if !shared.trim().is_empty() => format!("shared:{shared}"),
                Some(_) => return Err("Shared Resource IDs must be nonempty.".into()),
                None => format!("local:{}", scoped(id)),
            };
            if back.insert(key.clone(), id.clone()).is_some() {
                return Err(format!("Project {project}: each resource needs a distinct group identity."));
            }
            mapped.insert(id.as_str(), key.clone());
            if let Some(known) = directory.get(&key) {
                let capacity = |resource: &LocalResource| Limit::of(resource)
.map_err(|_| "A shared resource requires explicit capacity.");
                if known.resource_type != resource.resource_type
                    || (resource.resource_type != ResourceType::Material && capacity(known)? != capacity(resource)?)
                {
                    return Err(format!("Shared resource {key} differs in type or exact capacity across projects."));
                }
            } else {
                let mut copy = resource.clone();
                copy.id = key.clone();
                directory.insert(key, copy);
            }
        }
        if member.shared_resource_ids.keys().any(|id| !mapped.contains_key(id.as_str())) {
            return Err(format!("Project {project}: unknown local Resource ID in the shared mapping."));
        }
        for (activity, by_resource) in plan_profiles(member.input, member.settings, member.directory)
.map_err(|error| format!("Project {project}: {error}"))?
        {
            let entry = group_profiles.entry(scoped(&activity)).or_default();
            for (resource, hours) in by_resource {
                let key = mapped.get(resource.as_str())
.ok_or_else(|| format!("Project {project}: a plan names resource {resource}, which is not in its directory."))?;
                entry.insert(key.clone(), hours);
            }
        }
        local_resources.insert(project, back);
        output.insert(project.clone(), LevelingOutcome {
            activities: Vec::new(),
            unable_to_level: Vec::new(),
            overallocated_within_float: Vec::new(),
        });
        for calendar in member.input.calendars() {
            let mut copy = calendar.clone();
            copy.id = scoped(&calendar.id);
            calendars.push(copy);
        }
        for activity in &member.input.activities {
            let mut copy = activity.clone();
            copy.id = scoped(&activity.id);
            copy.calendar = scoped(&activity.calendar);
            task_keys.insert(copy.id.clone(), (project, &activity.id, member.settings.total_float_method.as_str()));
            group.activities.push(copy);
        }
        for relationship in &member.input.relationships {
            let mut copy = relationship.clone();
            copy.predecessor = scoped(&relationship.predecessor);
            copy.successor = scoped(&relationship.successor);
            group.relationships.push(copy);
        }
        for mut row in baseline_rows {
            row.key.activity = scoped(&row.key.activity);
            if let Some(value) = row.values.get_mut(RESULT_FIELD) {
                let mut rates: Vec<ResourceCalculation> = serde_json::from_str(value).map_err(|e| e.to_string())?;
                for rate in &mut rates {
                    rate.resource_id = mapped.get(rate.resource_id.as_str()).ok_or("Unknown member resource.")?.clone();
                }
                *value = serde_json::to_string(&rates).map_err(|e| e.to_string())?;
            }
            baseline.push(row);
        }
        priorities.extend(member.priorities.iter().map(|row| ActivityPriority {
            activity_id: scoped(&row.activity_id),
            priority: row.priority,
        }));
    }
    let mut calendars = calendars.into_iter();
    group.calendar = calendars.next().ok_or("Group Level calendar is missing.")?;
    group.additional_calendars = calendars.collect();
    let request = LevelingRequest {
        kind: LevelingKind::Serial,
        document_sha256: String::new(),
        priorities,
        selected_resource_ids: None,
        capacity_calendar: Some(LevelingCapacityCalendar::Activity),
        within_total_float: options.within_total_float,
        overallocation_percent: Some(options.overallocation_percent.clone()),
        closed_projects: None,
        minimum_preserved_float_hours: options.minimum_preserved_float_hours.filter(|hours| *hours > 0),
        preserve_scheduled_dates: options.preserve_scheduled_dates,
        recalculate_assignment_costs: false,
    };
    let mut result = place(&group, &baseline, &directory.into_values().collect::<Vec<_>>(), &request, &[],
        &group_profiles, |id| task_keys[id].2)?;
    reset_unpreserved(&request, &mut result);
    for mut row in result.activities {
        let (project, activity, _) = task_keys[&row.activity_id];
        row.activity_id.clone_from(activity);
        for rate in &mut row.remaining_rates {
            rate.resource_id = local_resources[project][&rate.resource_id].clone();
        }
        output.get_mut(project).expect("registered project").activities.push(row);
    }
    for id in result.unable_to_level {
        let (project, activity, _) = task_keys[&id];
        output.get_mut(project).expect("registered project").unable_to_level.push(activity.clone());
    }
    for id in result.overallocated_within_float {
        let (project, activity, _) = task_keys[&id];
        output.get_mut(project).expect("registered project").overallocated_within_float.push(activity.clone());
    }
    Ok(output)
}

/// A resource's availability for leveling: one flat h/h limit, or a dated table whose last entry at
/// or before an hour applies (RESOURCES-006). Before the first dated entry nothing is available:
/// SAM does not invent an earlier limit, so no work is placed there. Both forms are exact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Limit {
    flat: Option<Ratio>,
    dated: Vec<(NaiveDateTime, Ratio)>,
    /// A shifted resource (STRUCTURE-013): per effective date, the Max Units/Time of each shift period by its
    /// start hour. The limit at an hour is that of the period covering its hour of the day under the last
    /// effective date at or before it; before the first date nothing is available, as for a dated table.
    shifted: Vec<(NaiveDateTime, Vec<(u8, Ratio)>)>,
}
impl Limit {
    pub(crate) fn of(resource: &LocalResource) -> Result<Self, String> {
        if let Some(shift) = &resource.shift {
            let mut shifted: Vec<(NaiveDateTime, Vec<(u8, Ratio)>)> = Vec::new();
            for row in &shift.rates {
                let at = crate::calendar::effective_instant(&row.effective)?;
                let units = row.max_units_per_hour.as_deref()
.ok_or_else(|| format!("Resource {}: explicit capacity required for leveling", resource.id))?;
                let entry = (row.period_start, Ratio::parse(units)?);
                match shifted.last_mut() {
                    Some((last, periods)) if *last == at => periods.push(entry),
                    _ => shifted.push((at, vec![entry])),
                }
            }
            return Ok(Self { flat: None, dated: Vec::new(), shifted });
        }
        if !resource.dated_capacities.is_empty() {
            let dated = resource.dated_capacities.iter()
.map(|row| Ok((crate::calendar::effective_instant(&row.effective)?, Ratio::parse(&row.units_per_hour)?)))
.collect::<Result<Vec<_>, String>>()?;
            return Ok(Self { flat: None, dated, shifted: Vec::new() });
        }
        let flat = resource.capacity_units_per_hour.as_deref()
.ok_or_else(|| format!("Resource {}: explicit capacity required for leveling", resource.id))?;
        Ok(Self { flat: Some(Ratio::parse(flat)?), dated: Vec::new(), shifted: Vec::new() })
    }
    pub(crate) fn at(&self, hour: NaiveDateTime) -> Ratio {
        if let Some(flat) = self.flat {
            return flat;
        }
        if !self.shifted.is_empty() {
            use chrono::Timelike;
            let known = self.shifted.partition_point(|(effective, _)| *effective <= hour);
            let Some(i) = known.checked_sub(1) else { return ZERO };
            let periods = &self.shifted[i].1;
            let starts: Vec<u8> = periods.iter().map(|(start, _)| *start).collect();
            return sam_domain::shifts::period_covering(&starts, hour.hour())
.and_then(|start| periods.iter().find(|(s, _)| *s == start))
.map_or(ZERO, |(_, value)| *value);
        }
        let known = self.dated.partition_point(|(effective, _)| *effective <= hour);
        known.checked_sub(1).map_or(ZERO, |i| self.dated[i].1)
    }
    pub(crate) fn peak(&self) -> Result<Ratio, String> {
        let mut peak = self.flat.unwrap_or(ZERO);
        for (_, value) in &self.dated {
            if value.excess(peak)? != ZERO {
                peak = *value;
            }
        }
        for (_, periods) in &self.shifted {
            for (_, value) in periods {
                if value.excess(peak)? != ZERO {
                    peak = *value;
                }
            }
        }
        Ok(peak)
    }
    /// The highest limit in force over `[from, to)`: the entry in force at `from` and every dated entry that takes
    /// effect inside the window. compares an assignment with the limit of its own window, not with a later
    /// dated rate (fz-s1419620 A1200, 1.5/h against 1/h until a rate row of 1.5/h from 30 Mar 2027: "cannot be
    /// leveled", left at its date). A shifted limit keeps the all-time peak.
    pub(crate) fn peak_over(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<Ratio, String> {
        if !self.shifted.is_empty() {
            return self.peak();
        }
        let mut peak = self.at(from);
        if peak == ZERO && !self.dated.is_empty() {
            // Before the first dated entry nothing is available: the work waits for it, as before.
            return self.peak();
        }
        for (at, value) in &self.dated {
            if from < *at && *at < to && value.excess(peak)? != ZERO {
                peak = *value;
            }
        }
        Ok(peak)
    }
    pub(crate) fn scaled(&self, factor: Option<Ratio>) -> Result<Self, String> {
        let Some(factor) = factor else { return Ok(self.clone()) };
        Ok(Self {
            flat: self.flat.map(|v| v.multiply(factor)).transpose()?,
            dated: self.dated.iter().map(|(at, v)| Ok((*at, v.multiply(factor)?))).collect::<Result<_, String>>()?,
            shifted: self.shifted.iter()
.map(|(at, periods)| Ok((*at, periods.iter().map(|(s, v)| Ok((*s, v.multiply(factor)?))).collect::<Result<Vec<_>, String>>()?)))
.collect::<Result<_, String>>()?,
        })
    }
    /// The same limit with its earliest dated entry in force before its effective time too (a shifted table keeps its own). Level Resources
    /// on an imported project (compat/level.rs): The 25.12 release dates a file's blank earliest rate at the import time, before every
    /// date of the project, while SAM's import dates it at the project's start (`resource_copy`), so a backward leveling
    /// pass with late dates before that start met no capacity at all and walked back to the calculation horizon
    ///. SAM's own leveling keeps `of`.
    pub(crate) fn open_start(mut self) -> Self {
        if let Some(first) = self.dated.first_mut() {
            first.0 = NaiveDateTime::MIN;
        }
        self
    }
    /// Whether the limit follows a shift (its value changes with the hour of the day).
    pub(crate) fn is_shifted(&self) -> bool {
        !self.shifted.is_empty()
    }
    /// The first and the last effective time of a dated or shifted table (None for a flat limit). Before the first
    /// nothing is available; from the last on, the limit is the same every day (a shift's periods) or constant.
    pub(crate) fn effective_span(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        let times: Vec<NaiveDateTime> = self.dated.iter().map(|(at, _)| *at).chain(self.shifted.iter().map(|(at, _)| *at))
.filter(|at| *at != NaiveDateTime::MIN).collect();
        Some((*times.iter().min()?, *times.iter().max()?))
    }
    /// Times at which the limit can change: dated effective times, and for a shifted resource every hour (its
    /// periods change on the hour of the day). Level Resources on the rules splits demand there (compat/level.rs).
    pub(crate) fn changes(&self, from: NaiveDateTime, to: NaiveDateTime) -> Vec<NaiveDateTime> {
        let mut out: Vec<NaiveDateTime> = self.dated.iter().map(|(at, _)| *at)
.chain(self.shifted.iter().map(|(at, _)| *at))
.filter(|at| from < *at && *at < to).collect();
        if !self.shifted.is_empty() {
            use chrono::Timelike;
            let mut at = from.with_minute(0).unwrap_or(from) + TimeDelta::hours(1);
            while at < to {
                out.push(at);
                at += TimeDelta::hours(1);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CapacityAttempt {
    Standard,
    Increased,
    Unresolved,
}

pub fn preview_leveling(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    request: &LevelingRequest,
    closed_demand: &[ClosedProjectDemand],
) -> Result<LevelingOutcome, String> {
    let profiles = plan_profiles(p, s, directory)?;
    let baseline = leveling_baseline(p, s, directory, true)?;
    let mut outcome = place(p, &baseline, directory, request, closed_demand, &profiles, |_| s.total_float_method.as_str())?;
    reset_unpreserved(request, &mut outcome);
    Ok(outcome)
}

/// The standard "Preserve scheduled early and late dates" off (RLF3; B06 follow-up): every activity's late dates become its
/// leveled dates and its total and leveled float 0. With the option on (the standard default) the rows are unchanged.
fn reset_unpreserved(request: &LevelingRequest, outcome: &mut LevelingOutcome) {
    if request.preserve_scheduled_dates != Some(false) {
        return;
    }
    for row in &mut outcome.activities {
        row.late_start = Some(row.proposed_start.clone());
        row.late_finish = Some(row.proposed_finish.clone());
        row.total_float_hours = Some(0);
        row.leveled_total_float_hours = Some(0);
    }
}

fn leveling_baseline(
    p: &ProjectSnapshot,
    s: &ScheduleSettings,
    directory: &[LocalResource],
    allow_progress: bool,
) -> Result<Vec<ActivityResult>, String> {
    if p.activities.is_empty()
        || p.activities.iter().any(|a| {
            a.activity_type != "task_dependent"
                // Every duration type (B05): a Task Dependent activity's dates come from its own duration.
                || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
                || !progress_admitted(a, allow_progress)
                || !a.constraints.is_empty()
                || a.expected_finish.is_some()
        })
        || p.relationships
.iter()
.any(|r| r.relationship_type != "FS" || r.lag_hours.minutes() != 0)
    {
        if allow_progress {
            return Err("Leveling requires Task Dependent Fixed Duration & Units or Fixed Duration & Units/Time, zero-lag FS and no activity constraints or expected finish; a started activity needs its Actual Start and a remaining duration, a finished one both actual dates".into());
        }
        return Err("Leveling requires unstarted Task Dependent Fixed Duration & Units or Fixed Duration & Units/Time, original remaining durations, zero-lag FS and no activity constraints, actual dates or expected finish".into());
    }
    for activity in &p.activities {
        crate::validate_duration("task_dependent", activity.duration_hours)?;
        if activity.remaining_duration_hours.is_some_and(|duration| duration.whole().is_none()) {
            return Err(format!("Activity {}: leveling requires whole hours of remaining work.", activity.id));
        }
    }
    // Existing calculation validates graph, opaque inputs, rates, settings and dates. Saved plans are
    // read separately (`plan_profiles`); the flat calculation runs on the same inputs without them.
    if sam_domain::resource_distribution::present(p) {
        let flat = crate::resource_distribution::without_distribution(p)?;
        return crate::calculate_with_resources(&flat, s, directory);
    }
    crate::calculate_with_resources(p, s, directory)
}

/// Progress shapes the level pass admits. An unstarted activity has no actual dates and its
/// original remaining duration. With `allow_progress` (a single project, and since B06 an open-project group) an in-progress activity
/// has an Actual Start, no Actual Finish and a remaining duration no longer than the original, and a
/// completed one has both actual dates: started and finished work is never moved (LEV-2).
fn progress_admitted(a: &sam_domain::schedule::Activity, allow_progress: bool) -> bool {
    match a.status.as_str() {
        "not_started" => {
            a.actual_start.is_none()
                && a.actual_finish.is_none()
                && a.remaining_duration_hours.is_none_or(|v| v == a.duration_hours)
        }
        "in_progress" => {
            allow_progress
                && a.actual_start.is_some()
                && a.actual_finish.is_none()
                && a.remaining_duration_hours.is_none_or(|v| v <= a.duration_hours)
        }
        "completed" => allow_progress && a.actual_start.is_some() && a.actual_finish.is_some(),
        _ => false,
    }
}

fn place<'a>(
    p: &ProjectSnapshot,
    baseline: &[ActivityResult],
    directory: &[LocalResource],
    request: &LevelingRequest,
    closed_demand: &[ClosedProjectDemand],
    profiles: &Profiles,
    float_method: impl Fn(&str) -> &'a str,
) -> Result<LevelingOutcome, String> {
    let within_total_float = request.within_total_float;
    let selected_resource_ids = request.selected_resource_ids.as_deref();
    let capacity_calendar = request.capacity_calendar.unwrap_or(LevelingCapacityCalendar::Resource);
    let multiplier = if let Some(percent) = &request.overallocation_percent {
        let (value, scale) = sam_domain::costs::decimal(percent)
.map_err(|_| "Overallocation must be a nonnegative decimal percentage")?;
        if value > 0 && !within_total_float {
            return Err("Overallocation requires leveling within total float".into());
        }
        if value == 0 {
            None
        } else {
            let ratio = Ratio::new(value, 10u128.pow(scale))?.multiply(Ratio(1, 100))?;
            Some(Ratio(1, 1).add(ratio)?)
        }
    } else {
        None
    };
    let preserved = i64::from(request.minimum_preserved_float_hours.unwrap_or(0));
    if preserved > i64::from(MAX_MINIMUM_PRESERVED_FLOAT_HOURS) {
        return Err(format!("Minimum preserved float must be at most {MAX_MINIMUM_PRESERVED_FLOAT_HOURS} working hours"));
    }
    if preserved > 0 && !within_total_float {
        return Err("Minimum preserved float requires leveling within total float".into());
    }
    let activities: BTreeMap<_, _> = p.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut ranks = BTreeMap::new();
    for row in &request.priorities {
        if !activities.contains_key(row.activity_id.as_str())
            || ranks
.insert(row.activity_id.as_str(), row.priority)
.is_some()
        {
            return Err(
                "Leveling priorities require every Activity ID exactly once, with no unknown IDs"
.into(),
);
        }
    }
    if ranks.len() != activities.len() {
        return Err("Leveling priorities require every Activity ID exactly once".into());
    }
    let calendars = p
.calendars()
.map(|c| Ok((c.id.as_str(), WorkCalendar::new(c)?)))
.collect::<Result<BTreeMap<_, _>, String>>()?;
    let directory: BTreeMap<_, _> = directory.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut selection = BTreeSet::new();
    if let Some(ids) = selected_resource_ids {
        if let Some(id) = ids.iter().find(|id| directory.get(id.as_str()).is_some_and(|r| r.resource_type == ResourceType::Material)) {
            return Err(format!("Resource {id} is Material: material quantities have no capacity limit and are never leveled"));
        }
        if ids.is_empty() || ids.iter().any(|id| !directory.contains_key(id.as_str()) || !selection.insert(id.as_str())) {
            return Err("Select at least one known Resource ID, with no duplicates.".into());
        }
    }
    let baseline: BTreeMap<_, _> = baseline
.iter()
.map(|r| (r.key.activity.as_str(), r))
.collect();
    let mut allocations = BTreeMap::new();
    let mut capacities = BTreeMap::new();
    for (id, result) in &baseline {
        let rows: Vec<ResourceCalculation> = match result.values.get(RESULT_FIELD) {
            Some(v) => serde_json::from_str(v).map_err(|e| e.to_string())?,
            None => vec![],
        };
        let mut rates = Vec::new();
        let fixed = activities.get(*id).is_some_and(|a| a.status != "not_started");
        if activities.get(*id).is_some_and(|a| a.status == "completed") {
            allocations.insert(*id, rates);
            continue;
        }
        for row in rows {
            let rate = Ratio::parse(&row.remaining_units_per_hour)?;
            if selected_resource_ids.is_some() && !selection.contains(row.resource_id.as_str()) {
                rates.push((row.resource_id, rate));
                continue;
            }
            let resource = directory
.get(row.resource_id.as_str())
.ok_or("Unknown leveling resource")?;
            let capacity = Limit::of(resource).map_err(|_| {
                format!("Resource {}: explicit capacity required for leveling", row.resource_id)
            })?;
            let cal = match capacity_calendar {
                LevelingCapacityCalendar::Resource => {
                    let id = resource.calendar_id.as_deref().ok_or_else(|| {
                        format!("Resource {}: explicit capacity calendar required for leveling", row.resource_id)
                    })?;
                    Some(calendars.get(id).ok_or("Unknown capacity calendar")?)
                }
                LevelingCapacityCalendar::Activity => None,
            };
            let top = peak_rate(profiles, id, &row.resource_id, rate)?;
            if !within_total_float && !fixed && top.excess(capacity.peak()?)? != ZERO {
                return Err(format!(
                    "Activity {id}, resource {}: remaining rate exceeds {} capacity; whole-task leveling is infeasible",
                    row.resource_id,
                    if capacity.flat.is_some() { "flat" } else if !capacity.shifted.is_empty() { "the highest shift period" } else { "the highest dated" }
));
            }
            let increased = capacity.scaled(multiplier)?;
            capacities.insert(row.resource_id.clone(), (capacity, increased, cal));
            rates.push((row.resource_id, rate));
        }
        allocations.insert(*id, rates);
    }
    if selected_resource_ids.is_some() && selection.iter().any(|id| !capacities.contains_key(*id)) {
        return Err("Each selected resource must be assigned in this project.".into());
    }
    let data_date = date(&p.project.data_date)?;
    let horizon = data_date
.checked_add_signed(TimeDelta::days(HORIZON_DAYS))
.ok_or(HORIZON)?;
    let mut pending: BTreeSet<_> = activities
.iter()
.filter(|(_, a)| a.status == "not_started")
.map(|(id, _)| *id)
.collect();
    let mut placed: BTreeMap<&str, NaiveDateTime> = BTreeMap::new();
    let mut occupied = closed_occupancy(request.closed_projects.as_ref(), closed_demand, data_date, horizon)?;
    let mut output = Vec::new();
    let mut unable_to_level = Vec::new();
    let mut overallocated_within_float = Vec::new();
    // Started and finished work keeps the dates the ordinary calculation gave it. The remaining work
    // of an in-progress activity takes capacity first, so unstarted work levels around it, and every
    // fixed activity releases its unstarted successors from its own finish.
    for (&id, a) in activities.iter().filter(|(_, a)| a.status != "not_started") {
        let base = baseline[id];
        let cal = &calendars[a.calendar.as_str()];
        let value = |field: &str| -> Result<Option<NaiveDateTime>, String> {
            base.values.get(field).filter(|v| !v.is_empty()).map(|v| date(v)).transpose()
        };
        let (start, finish) = if a.status == "completed" {
            // Retained Logic can supply CPM dates for completed events. Capacity
            // placement keeps actuals and releases successors from Actual Finish.
            (date(a.actual_start.as_deref().ok_or("Missing Actual Start")?)?,
                date(a.actual_finish.as_deref().ok_or("Missing Actual Finish")?)?)
        } else {
            (value("early_start_date")?.ok_or_else(|| format!("Activity {id} has no calculated remaining start"))?,
                value("early_end_date")?.ok_or_else(|| format!("Activity {id} has no calculated remaining finish"))?)
        };
        let rates = &allocations[id];
        if a.status == "in_progress" {
            let remaining = i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).whole_int());
            if remaining > 0 && rates.iter().any(|(_, r)| *r != ZERO) {
                let mut at = cal.next_start(cal.subtract(finish, remaining)?)?;
                for _ in 0..remaining {
                    for (rid, rate) in rates {
                        if *rate == ZERO || !capacities.contains_key(rid) {
                            continue;
                        }
                        let cell = occupied.entry((rid.as_str(), at)).or_insert(ZERO);
                        *cell = cell.add(*rate)?;
                    }
                    at = cal.next_start(at.checked_add_signed(TimeDelta::hours(1)).ok_or(HORIZON)?)?;
                }
            }
        }
        let late_start = if a.status == "completed" { None } else { value("late_start_date")? };
        let late_finish = if a.status == "completed" { None } else { value("late_end_date")? };
        let float = match (late_start, late_finish) {
            (Some(ls), Some(lf)) => {
                let by_start = cal.hours_between(start, ls)?;
                let by_finish = cal.hours_between(finish, lf)?;
                Some(match float_method(id) {
                    "start_float" => by_start,
                    "finish_float" => by_finish,
                    _ => by_start.min(by_finish),
                })
            }
            _ => None,
        };
        output.push(LevelingActivity {
            activity_id: id.into(),
            priority: ranks[id],
            placement_order: output.len() + 1,
            baseline_start: text(start),
            baseline_finish: text(finish),
            proposed_start: text(start),
            proposed_finish: text(finish),
            delay_elapsed_hours: 0,
            delay: None,
            curve_spread_resource_ids: Vec::new(),
            remaining_rates: rates
.iter()
.map(|(rid, r)| LevelingRate {
                    resource_id: rid.clone(),
                    units_per_hour: r.text(),
                })
.collect(),
            late_start: late_start.map(text),
            late_finish: late_finish.map(text),
            total_float_hours: float,
            leveled_total_float_hours: float,
        });
        placed.insert(id, finish);
    }
    while !pending.is_empty() {
        let id = pending
.iter()
.copied()
.filter(|id| {
                p.relationships
.iter()
.filter(|r| r.successor == *id)
.all(|r| placed.contains_key(r.predecessor.as_str()))
            })
.min_by_key(|id| (ranks[id], *id))
.ok_or("Leveling graph has no ready activity")?;
        let a = activities[id];
        let base = baseline[id];
        let base_start = date(&base.values["early_start_date"])?;
        let cal = &calendars[a.calendar.as_str()];
        let rates = &allocations[id];
        let mut release = base_start;
        for r in p.relationships.iter().filter(|r| r.successor == id) {
            release = release.max(placed[r.predecessor.as_str()]);
        }
        let earliest = cal.next_start(release)?;
        let duration = a.duration_hours.whole_int();
        let late_start = date(&base.values["late_start_date"])?;
        let late_finish = date(&base.values["late_end_date"])?;
        let latest = if within_total_float {
            let finish = cal.subtract(late_finish, i64::from(duration))?;
            Some(match float_method(id) {
                "start_float" => late_start,
                "finish_float" => finish,
                _ => late_start.min(finish),
            })
        } else {
            None
        };
        if latest.is_some_and(|limit| earliest > limit) {
            return Err(format!("Activity {id} has no precedence-preserving placement within total float"));
        }
        // Reserving float moves the latest allowed start earlier by that many working hours of the
        // activity calendar. An activity whose float is already below the reserve cannot be delayed:
        // it keeps its earliest precedence-valid placement and is reported as unable to level if a
        // resource conflict remains there.
        let latest = match latest {
            Some(limit) if preserved > 0 => Some(cal.subtract(limit, preserved)?),
            other => other,
        };
        let mut candidate = earliest;
        let mut attempt = CapacityAttempt::Standard;
        // A conflict at t rules out every later candidate through t: a whole task
        // starting in those intervening activity slots must still occupy t.
        let (start, finish, slots) = 'search: loop {
            let start = candidate;
            let mut slots = Vec::new();
            for _ in 0..duration {
                let finish = candidate
.checked_add_signed(TimeDelta::hours(1))
.ok_or(HORIZON)?;
                if finish > horizon {
                    return Err(HORIZON.into());
                }
                for (rid, rate) in rates {
                    let rate = &rate_at(profiles, id, rid, *rate, slots.len());
                    if attempt == CapacityAttempt::Unresolved || *rate == ZERO {
                        continue;
                    }
                    let Some((capacity, increased, calendar)) = capacities.get(rid) else {
                        continue;
                    };
                    let limit = if attempt == CapacityAttempt::Increased {
                        increased
                    } else {
                        capacity
                    };
                    let available = if calendar.is_none_or(|calendar| calendar.working_at(candidate)) {
                        limit.at(candidate)
                    } else {
                        ZERO
                    };
                    let used = occupied
.get(&(rid.as_str(), candidate))
.copied()
.unwrap_or(ZERO);
                    if used.add(*rate)?.excess(available)? != ZERO {
                        if latest.is_some_and(|limit| finish > limit) {
                            // Retry the float window with the higher capacity once. If
                            // that fails, retain the earliest precedence-valid slots.
                            attempt = if attempt == CapacityAttempt::Standard && multiplier.is_some() {
                                overallocated_within_float.push(id.to_owned());
                                CapacityAttempt::Increased
                            } else {
                                CapacityAttempt::Unresolved
                            };
                            candidate = earliest;
                        } else if profiles.contains_key(id) {
                            // A curve or manual profile is not constant: a later start puts a
                            // smaller hour of it on the conflicting interval, so only the next
                            // working hour after this start is ruled out.
                            candidate = cal.next_start(start.checked_add_signed(TimeDelta::hours(1)).ok_or(HORIZON)?)?;
                        } else {
                            candidate = cal.next_start(finish)?;
                        }
                        continue 'search;
                    }
                }
                slots.push(candidate);
                if slots.len() == duration as usize {
                    break 'search (start, finish, slots);
                }
                candidate = cal.next_start(finish)?;
            }
            unreachable!("validated tasks have positive duration");
        };
        if attempt == CapacityAttempt::Unresolved {
            unable_to_level.push(id.to_owned());
        }
        for (rid, rate) in rates {
            if *rate == ZERO || !capacities.contains_key(rid) {
                continue;
            }
            for (hour, at) in slots.iter().enumerate() {
                let each = rate_at(profiles, id, rid, *rate, hour);
                if each == ZERO {
                    continue;
                }
                let cell = occupied.entry((rid.as_str(), *at)).or_insert(ZERO);
                *cell = cell.add(each)?;
            }
        }
        let float_hours = |from_start: NaiveDateTime, from_finish: NaiveDateTime| -> Result<i64, String> {
            let by_start = cal.hours_between(from_start, late_start)?;
            let by_finish = cal.hours_between(from_finish, late_finish)?;
            Ok(match float_method(id) {
                "start_float" => by_start,
                "finish_float" => by_finish,
                _ => by_start.min(by_finish),
            })
        };
        output.push(LevelingActivity {
            activity_id: id.into(),
            priority: ranks[id],
            placement_order: output.len() + 1,
            baseline_start: base.values["early_start_date"].clone(),
            baseline_finish: base.values["early_end_date"].clone(),
            proposed_start: text(start),
            proposed_finish: text(finish),
            delay_elapsed_hours: (start - base_start).num_hours(),
            delay: (start > base_start).then(|| LevelingDelay {
                predecessor_elapsed_hours: (earliest - base_start).num_hours(),
                resource_elapsed_hours: (start - earliest).num_hours(),
            }),
            curve_spread_resource_ids: profiles.get(id).map(|m| m.keys().cloned().collect()).unwrap_or_default(),
            remaining_rates: rates
.iter()
.map(|(rid, r)| LevelingRate {
                    resource_id: rid.clone(),
                    units_per_hour: r.text(),
                })
.collect(),
            late_start: Some(text(late_start)),
            late_finish: Some(text(late_finish)),
            total_float_hours: Some(float_hours(base_start, date(&base.values["early_end_date"])?)?),
            leveled_total_float_hours: Some(float_hours(start, finish)?),
        });
        placed.insert(id, finish);
        pending.remove(id);
    }
    output.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    unable_to_level.sort();
    overallocated_within_float.sort();
    Ok(LevelingOutcome {
        activities: output,
        unable_to_level,
        overallocated_within_float,
    })
}

fn closed_occupancy<'a>(
    scope: Option<&ClosedProjectScope>,
    demand: &'a [ClosedProjectDemand],
    data_date: NaiveDateTime,
    horizon: NaiveDateTime,
) -> Result<BTreeMap<(&'a str, NaiveDateTime), Ratio>, String> {
    let mut occupied = BTreeMap::new();
    let Some(scope) = scope else {
        if !demand.is_empty() {
            return Err("Closed demand requires an explicit closed-project scope.".into());
        }
        return Ok(occupied);
    };
    if !(1..=100).contains(&scope.priority_cutoff) || demand.is_empty() || demand.len() != scope.projects.len() {
        return Err("Closed-project leveling requires resolved workspace source demand.".into());
    }
    let mut visits = 0;
    for (source, peer) in scope.projects.iter().zip(demand) {
        if source.project_id != peer.project_id || !(1..=100).contains(&peer.priority) {
            return Err("Closed-project demand does not match the requested projects.".into());
        }
        if peer.priority > scope.priority_cutoff {
            if !peer.reservations.is_empty() {
                return Err("Closed demand exceeds the requested priority cutoff.".into());
            }
            continue;
        }
        let calendars = peer.calendars.iter()
.map(|calendar| Ok((calendar.id.as_str(), WorkCalendar::new(calendar)?)))
.collect::<Result<BTreeMap<_, _>, String>>()?;
        if calendars.len() != peer.calendars.len() {
            return Err("Closed-project calendars must have distinct IDs.".into());
        }
        let mut ids = BTreeSet::new();
        for row in &peer.reservations {
            if !ids.insert(&row.source_assignment_id) || row.source_assignment_id.is_empty()
                || !source.resource_ids.values().any(|id| id == &row.resource_id)
            {
                return Err("Closed demand must have distinct assignments for mapped resources.".into());
            }
            let cal = calendars.get(row.calendar_id.as_str()).ok_or("Closed-project calendar is missing.")?;
            let start = date(&row.start)?;
            let finish = date(&row.finish)?;
            let rate = Ratio::parse(&row.units_per_hour)?;
            let units = Ratio::parse(&row.remaining_units)?;
            if start >= finish || rate == ZERO || cal.next_start(start)? != start {
                return Err("Closed demand requires a positive remaining rate on a working calendar window.".into());
            }
            let hours = cal.hours_between(start, finish)?;
            if hours <= 0 || cal.add(start, hours)? != finish
                || rate.multiply(Ratio(hours as u128, 1))? != units
            {
                return Err("Closed allocation window, rate and remaining units disagree.".into());
            }
            visits += (finish - start).num_hours();
            if visits > 2_000_000 {
                return Err("Closed allocations exceed the existing 2000000 civil-hour visit bound.".into());
            }
            let mut at = start.max(data_date);
            while at < finish.min(horizon) {
                if cal.working_at(at) {
                    let cell = occupied.entry((row.resource_id.as_str(), at)).or_insert(ZERO);
                    *cell = cell.add(rate)?;
                }
                at += TimeDelta::hours(1);
            }
        }
    }
    Ok(occupied)
}
