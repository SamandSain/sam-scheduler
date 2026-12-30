use super::{
    ActivityCountPopulation, Cell, FIELDS, Metric, Report, Subject, Values,
    amounts::{self, Kind},
    calculation,
    cost_unit_fields::{self, History},
    date_duration_fields::{self as dd04, Retained, date_time as valid_date},
    earned_value::{Basis, BasisRow, Performance},
    finance_detail_fields as dd10, project_detail_fields as dd09,
    report_service_detail_fields as dd12, resource_assignment_fields as dd05,
    risk_issue_fields as dd07, row, time_estimates::TimeEstimates, working_delta,
};
use crate::{Session, baseline_controls, cost_network::CostLine, schedule_indicators::Fraction};
use sam_domain::{
    ActivityResult,
    assignments::ResourceAssignment,
    baselines::BaselineSlot,
    dated_costs::ExactMoney,
    finance::{EtcPolicy, Record as FinanceRecord, Scope},
    percent_complete,
    resource_details::{MaterialResult, Record},
    schedule::{Activity, Calendar, Hours},
    workspace::{CalculatedSchedule, LocalResource, ProjectDocument},
};
use std::collections::{BTreeMap, BTreeSet};

struct IndexedAssignment {
    kind: Kind,
    material: Option<MaterialResult>,
    assignment: Option<ResourceAssignment>,
}

#[derive(Default)]
struct Assignments {
    rows: BTreeMap<String, IndexedAssignment>,
    roles: BTreeMap<String, (String, String)>,
    /// Hours of the file that no row stands for: a role nobody is assigned to, or an assignment SAM cannot type.
    beside: Vec<(Kind, ResourceAssignment)>,
    unavailable: bool,
}

impl Assignments {
    fn insert(&mut self, id: String, entry: IndexedAssignment) {
        if self.rows.insert(id, entry).is_some() {
            self.unavailable = true;
        }
    }
}

struct Side<'a> {
    doc: &'a ProjectDocument,
    activities: BTreeMap<&'a str, &'a Activity>,
    results: BTreeMap<&'a str, Option<&'a ActivityResult>>,
    calendars: BTreeMap<&'a str, Calendar>,
    wbs: BTreeMap<&'a str, BTreeSet<&'a str>>,
    assignments: BTreeMap<&'a str, Assignments>,
    costs: Option<BTreeMap<&'a str, Vec<(Kind, &'a CostLine)>>>,
    resources: BTreeMap<String, LocalResource>,
    materials_available: bool,
    history: Option<History>,
}

type PlanDates = BTreeMap<String, (Option<String>, Option<String>)>;

impl<'a> Side<'a> {
    fn new(
        doc: &'a ProjectDocument,
        calc: Option<&'a CalculatedSchedule>,
        charges: Option<&'a crate::cost_network::Report>,
        visible: Option<&BTreeSet<String>>,
) -> Self {
        let activities: BTreeMap<_, _> = doc
.input
.activities
.iter()
.filter(|a| visible.is_none_or(|ids| ids.contains(&a.id)))
.map(|a| (a.id.as_str(), a))
.collect();
        let mut results = BTreeMap::new();
        for entry in calc.into_iter().flat_map(|c| &c.activities).filter(|r| {
            r.key.project == doc.input.project.id
                && activities.contains_key(r.key.activity.as_str())
        }) {
            results
.entry(entry.key.activity.as_str())
.and_modify(|r| *r = None)
.or_insert(Some(entry));
        }
        let calendars = doc
.input
.calendars()
.filter_map(|c| {
                doc.input
.resolved(c)
.ok()
.map(|resolved| (c.id.as_str(), resolved))
            })
.collect();
        let parents: BTreeMap<_, _> = doc
.input
.wbs
.iter()
.map(|w| (w.id.as_str(), w.parent.as_deref()))
.collect();
        let mut wbs = parents
.keys()
.map(|id| (*id, BTreeSet::new()))
.collect::<BTreeMap<_, _>>();
        for activity in activities.values() {
            let mut at = Some(activity.wbs.as_str());
            while let Some(id) = at {
                let Some(members) = wbs.get_mut(id) else {
                    break;
                };
                if !members.insert(activity.id.as_str()) {
                    break;
                }
                at = parents[id];
            }
        }
        // An imported project's resources and assignments are the ones its file holds until SAM types them
        // (resource_copy::file_view), as every other resource view reads them.
        let view = crate::resource_copy::file_view(doc);
        let resources: BTreeMap<String, LocalResource> = view
.as_ref()
.map_or(doc.resource_directory.as_slice(), |v| v.directory.as_slice())
.iter()
.map(|r| (r.id.clone(), r.clone()))
.collect();
        let mut assignments = BTreeMap::new();
        for (&id, activity) in &activities {
            let mut projected = Assignments::default();
            let records = view.as_ref().and_then(|v| v.assignments.get(id)).unwrap_or(&activity.resources);
            for record in records {
                let assignment = ResourceAssignment::read(record).ok().and_then(|row| {
                    let kind =
                        Kind::resource(resources.get(row.resource_id.as_str())?.resource_type);
                    (kind != Kind::Material).then_some((row, kind))
                });
                match assignment {
                    Some((row, kind)) => projected.insert(
                        row.resource_id.clone(),
                        IndexedAssignment {
                            kind,
                            material: None,
                            assignment: Some(row),
                        },
),
                    None => projected.unavailable = true,
                }
            }
            // A retained source whose assignments SAM cannot show from the file stays unavailable, not zero.
            projected.unavailable |= doc.source_xer.is_some() && view.is_none() && !crate::resource_copy::typed_in_place(doc);
            assignments.insert(id, projected);
        }
        let rest = if view.is_none() { crate::resource_copy::file_rest(doc) } else { None };
        if let Some(hours) = view.as_ref().map(|v| &v.hours).or_else(|| rest.as_ref().map(|r| &r.hours)) {
            for ((activity, key), (labor, [planned, worked, left])) in hours {
                let Some(projected) = assignments.get_mut(activity.as_str()).filter(|p| !p.rows.contains_key(key)) else { continue };
                let row = serde_json::json!({"kind": "sam_resource_assignment_v1", "resource_id": key, "planned_units_hours": planned, "remaining_units_hours": left, "actual_units_hours": worked});
                if let Ok(row) = ResourceAssignment::read(&row) { projected.beside.push((if *labor { Kind::Labor } else { Kind::Nonlabor }, row)); }
            }
        }
        let material_report = sam_domain::resource_details::report(doc);
        let materials_available = material_report.is_ok();
        if let Ok(details) = material_report {
            for item in details.materials {
                if let Some(projected) = assignments.get_mut(item.activity_id.as_str()) {
                    projected.insert(
                        item.resource_id.clone(),
                        IndexedAssignment {
                            kind: Kind::Material,
                            assignment: None,
                            material: Some(item),
                        },
);
                }
            }
        }
        match sam_domain::resource_details::read(doc) {
            Ok(details) => {
                for record in details {
                    if let Record::RoleDemand {
                        activity_id,
                        role_id,
                        planned_hours,
                        remaining_hours,
..
                    } = record
                        && let Some(projected) = assignments.get_mut(activity_id.as_str())
                    {
                        if projected
.roles
.insert(role_id, (planned_hours, remaining_hours))
.is_some()
                        {
                            projected.unavailable = true;
                        }
                    }
                }
            }
            Err(_) => {
                for projected in assignments.values_mut() {
                    projected.unavailable = true;
                }
            }
        }
        let costs = charges.and_then(|charges| {
            let mut costs: BTreeMap<&str, Vec<_>> = BTreeMap::new();
            for charge in &charges.lines {
                if !activities.contains_key(charge.activity_id.as_str()) {
                    continue;
                }
                let kind = if charge.source.starts_with("material:") {
                    Kind::Material
                } else if let Some(resource) = charged_resource(charge) {
                    resources.get(resource).map_or(Kind::Labor, |r| Kind::resource(r.resource_type))
                } else if charge.source.starts_with("expense:") {
                    Kind::Expense
                } else {
                    // A role nobody is assigned to yet: people's work. It used to leave every cost of the project blank.
                    Kind::Labor
                };
                costs
.entry(&charge.activity_id)
.or_default()
.push((kind, charge));
            }
            Some(costs)
        });
        Self {
            doc,
            activities,
            results,
            calendars,
            wbs,
            assignments,
            costs,
            resources,
            materials_available,
            history: None,
        }
    }

    fn date(&self, id: &str, key: &str) -> Option<&str> {
        let values = &self.results.get(id).copied().flatten()?.values;
        valid_date(values.get(key)?.as_str())
    }

    fn dates(&self, id: &str) -> (Option<&str>, Option<&str>) {
        let a = self.activities[id];
        let start = if a.status == "not_started" {
            self.date(id, "early_start_date")
        } else {
            a.actual_start.as_deref().and_then(valid_date)
        };
        let finish = if a.status == "completed" {
            a.actual_finish.as_deref().and_then(valid_date)
        } else {
            self.date(id, "early_end_date")
        };
        (start, finish)
    }

    fn dd04_dates<'b>(
        &'b self,
        id: &str,
        source: Option<&'b Retained>,
) -> (Option<&'b str>, Option<&'b str>) {
        let Some(activity) = self.activities.get(id) else {
            return (None, None);
        };
        let (start, finish) = self.dates(id);
        let original = source
.filter(|r| r.matches_inputs)
.and_then(|r| r.activities.get(id));
        let start = start.or_else(|| {
            (activity.status == "not_started")
.then(|| original?.get("early_start_date"))
.flatten()
        });
        let finish = finish.or_else(|| {
            original?.get(match activity.status.as_str() {
                "not_started" => "early_end_date",
                "in_progress" => "reend_date",
                _ => return None,
            })
        });
        (start.and_then(valid_date), finish.and_then(valid_date))
    }

    fn add_dd04_activity(
        &self,
        values: &mut Values,
        id: &str,
        retained: Option<&Retained>,
        use_retained_schedule: bool,
) {
        let activity = self.activities[id];
        let current = self
.date(id, "early_end_date")
.zip(self.date(id, "late_end_date"));
        let remaining_and_late = if use_retained_schedule {
            retained
.filter(|r| r.matches_inputs)
.and_then(|r| r.activities.get(id))
.and_then(|dates| dates.get("reend_date").zip(dates.get("late_end_date")))
        } else {
            current
        };
        dd04::add_activity(
            values,
            activity,
            self.calendars.get(activity.calendar.as_str()),
            &self.doc.input.project.data_date,
            retained,
            remaining_and_late,
);
    }

    fn count_population(&self, ids: &BTreeSet<&str>, scoped: bool) -> ActivityCountPopulation {
        ActivityCountPopulation::live(
            &self.doc.input.project.id,
            scoped,
            ids.iter().map(|id| self.activities[id]),
)
    }

    fn assignment_activity_finish(&self, id: &str, planned: Option<&str>) -> Option<Cell> {
        let activity = self.activities[id];
        let remaining = self.date(id, "early_end_date");
        date_cell(dd04::assignment_finish(activity, planned, remaining).and_then(valid_date))
    }

    fn remaining_finish(&self, ids: &BTreeSet<&str>) -> Option<&str> {
        let mut dates = ids
.iter()
.filter(|id| self.activities[**id].status != "completed")
.map(|id| self.date(id, "early_end_date"));
        let first = dates.next()??;
        dates.try_fold(first, |latest, date| Some(latest.max(date?)))
    }

    fn amounts(&self, out: &mut Values, ids: &BTreeSet<&str>) {
        let units_available = ids.iter().all(|id| !self.assignments[id].unavailable);
        if units_available {
            let units = ids
.iter()
.flat_map(|id| self.assignments[id].rows.values())
.filter_map(|a| Some((a.kind, a.assignment.as_ref()?)))
.chain(ids.iter().flat_map(|id| &self.assignments[id].beside).map(|(kind, row)| (*kind, row)))
.collect::<Vec<_>>();
            amounts::add_units(out, &units);
            cost_unit_fields::add_unit_percents(out);
        }
        let mut cost_kinds = BTreeSet::new();
        if let Some(costs) = &self.costs {
            let lines = ids
.iter()
.flat_map(|id| costs.get(id).into_iter().flatten().copied())
.collect::<Vec<_>>();
            cost_kinds.extend(lines.iter().map(|(kind, _)| *kind));
            amounts::add_costs(out, &lines, amounts::all_kinds());
        }
        let entries = ids.iter().flat_map(|id| self.assignments[id].rows.values());
        let material = entries
.clone()
.filter_map(|a| a.material.as_ref())
.collect::<Vec<_>>();
        let has_hourly = (self.materials_available && units_available)
.then(|| entries.clone().any(|a| a.assignment.is_some()));
        if let Some(has_hourly) = has_hourly {
            let hours = out
.exact(Metric::LaborUnits)
.zip(out.exact(Metric::NonlaborUnits))
.and_then(|(labor, nonlabor)| sam_domain::costs::sum(labor, nonlabor).ok());
            let at_completion = |item: &MaterialResult| {
                sam_domain::costs::sum(&item.actual_base_quantity, &item.remaining_base_quantity)
.ok()
            };
            out.put(
                Metric::TotalUnits,
                cost_unit_fields::quantity(hours, has_hourly, &material, at_completion),
);
        }
        self.add_period(out, ids, None, has_hourly, &material, &cost_kinds);
    }

    fn add_period(
        &self,
        out: &mut Values,
        ids: &BTreeSet<&str>,
        assignment: Option<(&str, Kind)>,
        has_hourly: Option<bool>,
        material: &[&MaterialResult],
        cost_kinds: &BTreeSet<Kind>,
) {
        if let Some(history) = &self.history {
            history.add(
                out,
                ids,
                assignment,
                |activity, resource| {
                    let entry = self.assignments.get(activity)?.rows.get(resource)?;
                    let assignment = entry.assignment.as_ref()?;
                    Some((
                        entry.kind,
                        assignment.actual_units_hours.as_deref(),
                        assignment.actual_cost.as_ref(),
))
                },
                has_hourly,
                material,
                cost_kinds,
);
        }
    }

    fn activity(&self, id: &str) -> Option<Values> {
        use Metric::*;
        let a = self.activities.get(id)?;
        let mut out = Values::default();
        let (start, finish) = self.dates(id);
        let completion_span = start.zip(finish).and_then(|(start, finish)| {
            sam_engine::compat::actual_duration_minutes(
                self.calendars.get(a.calendar.as_str())?,
                start,
                finish,
)
.ok()
        });
        out.put(AtCompletionDuration, completion_span.map(Cell::Integer));
        let planned_start = (a.status == "not_started").then_some(start).flatten();
        let actual_start = a.actual_start.as_deref().and_then(valid_date);
        let actual_finish = a.actual_finish.as_deref().and_then(valid_date);
        for (metric, date) in [
            (Start, start),
            (PlannedStart, planned_start),
            (Finish, finish),
            (ActualStart, actual_start),
            (ActualFinish, actual_finish),
            (EarlyStart, self.date(id, "early_start_date")),
            (EarlyFinish, self.date(id, "early_end_date")),
            (LateStart, self.date(id, "late_start_date")),
            (LateFinish, self.date(id, "late_end_date")),
        ] {
            out.put(metric, date_cell(date));
        }
        for (metric, key) in [
            (FreeFloat, "free_float_hr_cnt"),
            (TotalFloat, "total_float_hr_cnt"),
        ] {
            let value = self
.results
.get(id)
.copied()
.flatten()
.and_then(|r| r.values.get(key))
.filter(|s| sam_domain::costs::decimal(s.trim_start_matches('-')).is_ok());
            out.put(metric, value.cloned().map(Cell::Exact));
        }
        let measured = |end| {
            sam_engine::compat::actual_duration_minutes(
                self.calendars.get(a.calendar.as_str())?,
                actual_start?,
                end?,
)
.ok()
        };
        let actual = match a.status.as_str() {
            "not_started" => Some(0),
            "completed" => measured(actual_finish),
            // An in-progress span is bounded by recorded Data Date, when no resume is pending.
            "in_progress" if a.resume_date.is_none() => {
                measured(valid_date(&self.doc.input.project.data_date))
            }
            _ => None,
        };
        let stored_remaining = self
.results
.get(id)
.copied()
.flatten()
.and_then(|r| r.values.get("remain_drtn_hr_cnt"))
.and_then(|value| sam_domain::work_time::parse_minutes(value).ok())
.filter(|minutes| *minutes >= 0);
        let input_remaining = match a.status.as_str() {
            "completed" => Some(Hours::from_minutes(0)),
            "not_started" => a.remaining_duration_hours.or(Some(a.duration_hours)),
            _ => a.remaining_duration_hours,
        }
.map(|hours| i64::from(hours.minutes()));
        let remaining = stored_remaining.or(input_remaining);
        out.put(
            PlannedDuration,
            Some(Cell::Integer(i64::from(a.duration_hours.minutes()))),
);
        out.put(ActualDuration, actual.map(Cell::Integer));
        out.put(RemainingDuration, remaining.map(Cell::Integer));
        out.put(
            Duration,
            actual
.zip(remaining)
.and_then(|(a, r)| a.checked_add(r))
.map(Cell::Integer),
);
        out.put(Status, Some(Cell::Text(a.status.clone())));
        out.put(
            PercentType,
            Some(Cell::Text(a.percent_complete_type.clone())),
);
        self.amounts(&mut out, &BTreeSet::from([id]));
        if let Some(costs) = &self.costs {
            let lines = costs
.get(id)
.into_iter()
.flatten()
.map(|(_, line)| *line)
.collect::<Vec<_>>();
            cost_unit_fields::add_activity_accounts(&mut out, &lines);
        }
        let mut duration = (*a).clone();
        duration.percent_complete_type = "duration".into();
        let duration_percent = percent_complete::activity_percent(&duration).ok().flatten();
        let percent = match a.percent_complete_type.as_str() {
            "units" => out.exact(UnitsPercent).map(str::to_owned),
            "duration" => duration_percent.clone(),
            _ => percent_complete::activity_percent(a).ok().flatten(),
        };
        out.put(DurationPercent, duration_percent.map(Cell::Exact));
        out.put(ActivityPercent, percent.map(Cell::Exact));
        Some(out)
    }

    fn rollup(&self, ids: &BTreeSet<&str>, as_of: &str) -> Values {
        use Metric::*;
        let mut out = Values::default();
        for (metric, status) in [
            (Completed, "completed"),
            (InProgress, "in_progress"),
            (NotStarted, "not_started"),
        ] {
            out.put(
                metric,
                Some(Cell::Integer(
                    ids.iter()
.filter(|id| self.activities[*id].status == status)
.count() as i64,
)),
);
        }
        let expected = valid_date(as_of).and_then(|as_of| {
            ids.iter().try_fold([0, 0, 0], |mut counts, id| {
                let (start, finish) = self.dates(id);
                let bucket = if finish? <= as_of {
                    0
                } else if start? < as_of {
                    1
                } else {
                    2
                };
                counts[bucket] += 1;
                Some(counts)
            })
        });
        if let Some(counts) = expected {
            for (metric, count) in [ExpectedCompleted, ExpectedInProgress, ExpectedNotStarted]
.into_iter()
.zip(counts)
            {
                out.put(metric, Some(Cell::Integer(count)));
            }
        }
        let mut dates = ids.iter().map(|id| self.dates(id));
        let envelope = dates.next().and_then(|(start, finish)| {
            dates.try_fold((start?, finish?), |(lo, hi), (start, finish)| {
                Some((lo.min(start?), hi.max(finish?)))
            })
        });
        if let Some((start, finish)) = envelope {
            out.put(Start, date_cell(Some(start)));
            out.put(Finish, date_cell(Some(finish)));
            let all_unstarted = ids
.iter()
.all(|id| self.activities[id].status == "not_started");
            let duration = self
.calendars
.get(self.doc.input.calendar.id.as_str())
.and_then(|calendar| {
                    sam_engine::compat::actual_duration_minutes(calendar, start, finish).ok()
                });
            out.put(Duration, duration.map(Cell::Integer));
            if all_unstarted {
                out.put(PlannedDuration, duration.map(Cell::Integer));
                out.put(PlannedStart, date_cell(Some(start)));
            }
        }
        self.amounts(&mut out, ids);
        out
    }

    fn current_plan(&self, ids: &BTreeSet<&str>, retained: &PlanDates, out: &mut Values) -> Option<i64> {
        use Metric::*;
        if ids.is_empty() {
            return None;
        }
        let dates = |id: &&str| {
            let activity = self.activities[*id];
            let source_code = self.doc.activity_source_codes.get(*id).map_or(*id, String::as_str);
            let original = retained.get(source_code);
            let scheduled = |key| (activity.status == "not_started").then(|| self.date(id, key)).flatten();
            let start = original.and_then(|d| d.0.as_deref()).or_else(|| {
                self.doc.source_xer.is_none().then(|| scheduled("early_start_date")).flatten()
            });
            let finish = self.doc.activity_planned_finishes.get(*id).map(String::as_str)
.and_then(valid_date).or_else(|| original.and_then(|d| d.1.as_deref()))
.or_else(|| self.doc.source_xer.is_none().then(|| scheduled("early_end_date")).flatten());
            (start, finish)
        };
        let mut start = None;
        let mut finish = None;
        let mut complete_start = true;
        let mut complete_finish = true;
        for (s, f) in ids.iter().map(dates) {
            if let Some(s) = s { start = Some(start.map_or(s, |old: &str| old.min(s))); }
            else { complete_start = false; }
            if let Some(f) = f { finish = Some(finish.map_or(f, |old: &str| old.max(f))); }
            else { complete_finish = false; }
        }
        let start = start.filter(|_| complete_start);
        let finish = finish.filter(|_| complete_finish);
        out.put(PlannedStart, date_cell(start));
        out.put(PlannedFinish, date_cell(finish));
        let span = start.zip(finish).and_then(|(start, finish)| {
            let calendar = self.calendars.get(self.doc.input.calendar.id.as_str())?;
            sam_engine::compat::actual_duration_minutes(calendar, start, finish).ok()
        });
        out.put(PlannedDuration, span.map(Cell::Integer));
        let (mut planned, mut remaining) = (0, 0);
        for id in ids {
            let a = self.activities[*id];
            planned += i64::from(a.duration_hours.minutes());
            remaining += i64::from(match a.status.as_str() {
                "completed" => Hours::from_minutes(0),
                "not_started" => a.remaining_duration_hours.unwrap_or(a.duration_hours),
                _ => match a.remaining_duration_hours {
                    Some(hours) => hours,
                    None => return span,
                },
            }.minutes());
        }
        out.put(DurationPercent, crate::summaries::duration_percent(planned, remaining).map(Cell::Exact));
        span
    }

    fn assignment(&self, activity: &str, id: &str) -> Option<(Kind, Values)> {
        let entries = self.assignments.get(activity)?;
        let entry = entries.rows.get(id)?;
        let mut out = Values::default();
        if !entries.unavailable {
            if let Some(assignment) = &entry.assignment {
                amounts::add_units(&mut out, &[(entry.kind, assignment)]);
                cost_unit_fields::add_assignment(
                    &mut out,
                    assignment,
                    &self.resources[id],
                    self.costs.is_some(),
);
            }
            if let Some(material) = &entry.material {
                out.put(
                    Metric::MaterialUnit,
                    Some(Cell::Text(material.base_unit.clone())),
);
                for (metric, quantity) in [
                    (
                        Metric::MaterialPlannedQuantity,
                        &material.planned_base_quantity,
),
                    (
                        Metric::MaterialActualQuantity,
                        &material.actual_base_quantity,
),
                    (
                        Metric::MaterialRemainingQuantity,
                        &material.remaining_base_quantity,
),
                ] {
                    out.put(metric, Some(Cell::Exact(quantity.clone())));
                }
                let percent = (!material.units_percent_complete.is_empty())
.then(|| Cell::Exact(material.units_percent_complete.clone()));
                out.put(Metric::AssignmentUnitsPercent, percent);
            }
        }
        if let Some(costs) = &self.costs {
            let lines = costs
.get(activity)
.into_iter()
.flatten()
.copied()
.filter(|(_, line)| charged_resource(line) == Some(id))
.collect::<Vec<_>>();
            amounts::add_costs(&mut out, &lines, &[entry.kind]);
        }
        let quantity = match entry.kind {
            Kind::Labor => out
.exact(Metric::LaborUnits)
.map(|v| (v.to_owned(), "h".to_owned())),
            Kind::Nonlabor => out
.exact(Metric::NonlaborUnits)
.map(|v| (v.to_owned(), "h".to_owned())),
            Kind::Material => out
.exact(Metric::MaterialActualQuantity)
.zip(out.exact(Metric::MaterialRemainingQuantity))
.zip(entry.material.as_ref())
.and_then(|((a, r), material)| {
                    Some((
                        sam_domain::costs::sum(a, r).ok()?,
                        material.base_unit.clone(),
))
                }),
            Kind::Expense => None,
        };
        out.put(
            Metric::AtCompletionAssignmentUnits,
            quantity.map(|(amount, unit)| Cell::Quantity { amount, unit }),
);
        let material = entry.material.iter().collect::<Vec<_>>();
        self.add_period(
            &mut out,
            &BTreeSet::from([activity]),
            Some((id, entry.kind)),
            (!entries.unavailable).then_some(entry.assignment.is_some()),
            &material,
            &BTreeSet::from([entry.kind]),
);
        Some((entry.kind, out))
    }

    fn role_demand(&self, activity: &str, role: &str) -> Option<Values> {
        let entries = self.assignments.get(activity)?;
        let (planned, remaining) = entries.roles.get(role)?;
        let mut values = Values::default();
        if !entries.unavailable {
            values.put(Metric::RolePlannedHours, Some(Cell::Exact(planned.clone())));
            values.put(
                Metric::RoleRemainingHours,
                Some(Cell::Exact(remaining.clone())),
);
            for metric in [
                Metric::RequestedUnits,
                Metric::TotalRequestedUnits,
                Metric::UnstaffedUnits,
            ] {
                values.put(metric, Some(Cell::Exact(planned.clone())));
            }
            values.put(
                Metric::UnstaffedRemainingUnits,
                Some(Cell::Exact(remaining.clone())),
);
        }
        Some(values)
    }
}

fn time_estimates(s: &Session, baseline_id: Option<&str>, old: Option<&Side<'_>>) -> TimeEstimates {
    TimeEstimates::new(s, baseline_id, old.into_iter().flat_map(|side| {
        side.activities.keys().filter_map(move |id| {
            let entries = &side.assignments[id];
            if entries.unavailable {
                return None;
            }
            let units = entries.rows.values().filter(|r| r.kind == Kind::Labor)
.try_fold("0".to_owned(), |total, r| {
                    sam_domain::costs::sum(&total, &r.assignment.as_ref()?.planned_units_hours).ok()
                })?;
            Some(((*id).into(), units))
        })
    }))
}

/// Persisted summary projections use the same current metrics, without re-running the full field catalogue.
pub(crate) fn summary_values(s: &Session, calc: &CalculatedSchedule) -> BTreeMap<String, serde_json::Value> {
    let live = Side::new(s.document(), Some(calc), None, None);
    let baseline_id = s.state().baseline_assignments.get(&BaselineSlot::Project);
    let frozen = baseline_id.and_then(|id| s.baseline(id).ok());
    let old = frozen.as_ref().map(|b| Side::new(&b.document, None, None, None));
    let labor = time_estimates(s, baseline_id.map(String::as_str), old.as_ref());
    let retained = sam_exchange::project_import::retained_planned_dates(live.doc).unwrap_or_default();
    let scope = |ids| {
        let mut out = Values::default();
        let minutes = live.current_plan(ids, &retained, &mut out);
        out.put(Metric::EstimateTimeToComplete, labor.estimate_time(ids, minutes));
        serde_json::json!({
            "version": 1,
            "estimate_time_to_complete_hours": out.exact(Metric::EstimateTimeToComplete),
            "planned_start": out.get(Metric::PlannedStart).and_then(date_text),
            "planned_finish": out.get(Metric::PlannedFinish).and_then(date_text),
            "planned_duration_minutes": out.get(Metric::PlannedDuration).and_then(integer),
            "duration_percent_complete": out.exact(Metric::DurationPercent),
        })
    };
    let mut rows: BTreeMap<_, _> = live.wbs.iter().map(|(id, ids)| (id.to_string(), scope(ids))).collect();
    // Project ID and WBS IDs may collide. An empty key is reserved for the project row.
    rows.insert(String::new(), scope(&live.activities.keys().copied().collect()));
    rows
}

/// The standard Schedule % Complete of each activity, as
/// a share of 0..=1: where the data date falls between the activity's planned start and finish in the project
/// Start milestone A1000 planned at the data date prints 100%, the zero-duration LOE A1100 100%).
///
/// measures against the project baseline, and a project with none assigned is its own baseline, so its planned
/// dates count: The standard scheduler keeps a not-started activity's planned dates on its current dates, a started one keeps
/// the planned dates its file stores (TASK target_start_date / target_end_date) or SAM stamped (planned finish), else
/// its actual start and current finish. In a baseline it goes from its start to its finish there, actual where
/// the work had started or was done (performance_basis's rule).
pub(crate) fn schedule_percents(s: &Session) -> BTreeMap<String, f64> {
    let current = s.document();
    let Some(cutoff) = valid_date(&current.input.project.data_date) else { return BTreeMap::new() };
    let calc = s.state().calculation.as_ref().filter(|c| calculation(current, c));
    let live = Side::new(current, calc, None, None);
    let share = |cal: &Calendar, start: &str, finish: &str| -> Option<f64> {
        if cutoff < start {
            return Some(0.);
        }
        if cutoff >= finish || start >= finish {
            return Some(1.);
        }
        let minutes = |a, b| sam_engine::compat::actual_duration_minutes(cal, a, b).ok();
        let (done, span) = (minutes(start, cutoff)?, minutes(start, finish)?);
        if span <= 0 {
            return Some(1.);
        }
        Some((done as f64 / span as f64).clamp(0., 1.))
    };
    if let Some(id) = s.state().baseline_assignments.get(&BaselineSlot::Project) {
        let Ok(snapshot) = s.baseline(id) else { return BTreeMap::new() };
        let frozen_calc = snapshot.calculation.as_ref().filter(|c| calculation(&snapshot.document, c));
        let frozen = Side::new(&snapshot.document, frozen_calc, None, None);
        return live
.activities
.keys()
.filter_map(|&id| {
                let activity = frozen.activities.get(id)?;
                let (start, finish) = frozen.dates(id);
                let cal = frozen.calendars.get(activity.calendar.as_str())?;
                Some((id.to_owned(), share(cal, start?, finish?)?))
            })
.collect();
    }
    let retained = sam_exchange::project_import::retained_planned_dates(current).unwrap_or_default();
    live.activities
.iter()
.filter_map(|(&id, activity)| {
            let (start, finish) = planned_span(&live, &retained, id, calc.is_some());
            let cal = live.calendars.get(activity.calendar.as_str())?;
            Some((id.to_owned(), share(cal, start?, finish?)?))
        })
.collect()
}

/// When an activity was planned to run: its dates by the calculation while it has not started; after that the planned dates its file
/// stores or SAM stamped, else its actual start and present finish.
fn planned_span<'b>(live: &'b Side<'_>, retained: &'b BTreeMap<String, (Option<String>, Option<String>)>, id: &str, calculated: bool) -> (Option<&'b str>, Option<&'b str>) {
    let current = live.doc;
    let Some(activity) = live.activities.get(id) else { return (None, None) };
    if activity.status == "not_started" && calculated {
        return (live.date(id, "early_start_date"), live.date(id, "early_end_date"));
    }
    let stored = retained.get(current.activity_source_codes.get(id).map_or(id, String::as_str));
    let stored_start = stored.and_then(|d| d.0.as_deref()).and_then(valid_date);
    let stored_finish = current.activity_planned_finishes.get(id).map(String::as_str).and_then(valid_date)
.or_else(|| stored.and_then(|d| d.1.as_deref()).and_then(valid_date));
    let (now_start, now_finish) = live.dates(id);
    (stored_start.or(now_start), stored_finish.or(now_finish))
}

/// How the budget of each started or finished activity lies in time: the share of its planned working time in each day, week (from
/// Monday) or month, by the date that period begins on. The usage spreadsheet has the hours still to come only.
pub(crate) fn planned_shares(s: &Session, scale: sam_domain::usage_grid::Timescale) -> BTreeMap<String, Vec<(String, f64)>> {
    use chrono::{Datelike, Days, Months, NaiveDate};
    use sam_domain::usage_grid::Timescale;
    let current = s.document();
    let calc = s.state().calculation.as_ref().filter(|c| calculation(current, c));
    let live = Side::new(current, calc, None, None);
    let retained = sam_exchange::project_import::retained_planned_dates(current).unwrap_or_default();
    let day = |text: &str| NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok();
    let first = |date: NaiveDate| match scale {
        Timescale::Day => Some(date),
        Timescale::Month => date.with_day(1),
        _ => date.checked_sub_days(Days::new(u64::from(date.weekday().num_days_from_monday()))),
    };
    let next = |date: NaiveDate| match scale {
        Timescale::Day => date.checked_add_days(Days::new(1)),
        Timescale::Month => date.checked_add_months(Months::new(1)),
        _ => date.checked_add_days(Days::new(7)),
    };
    live.activities
.iter()
.filter(|(_, activity)| activity.status != "not_started")
.filter_map(|(&id, activity)| {
            let (start, finish) = planned_span(&live, &retained, id, calc.is_some());
            let (start, finish) = (start?, finish?);
            let cal = live.calendars.get(activity.calendar.as_str())?;
            let minutes = |a: &str, b: &str| if a >= b { 0. } else { sam_engine::compat::actual_duration_minutes(cal, a, b).unwrap_or(0) as f64 };
            let (whole, mut at) = (minutes(start, finish), first(day(start)?)?);
            if whole <= 0. { return Some((id.to_owned(), vec![(at.to_string(), 1.)])); }
            let mut shares = Vec::new();
            while at <= day(finish)? {
                let end = next(at)?;
                let (from, to) = (format!("{at} 00:00"), format!("{end} 00:00"));
                let part = minutes(start.max(from.as_str()), finish.min(to.as_str()));
                if part > 0. { shares.push((at.to_string(), part / whole)); }
                at = end;
            }
            Some((id.to_owned(), shares))
        })
.collect()
}

pub(crate) fn activity_estimates(s: &Session) -> BTreeMap<String, BTreeMap<sam_domain::layouts::ActivityColumn, String>> {
    use sam_domain::layouts::ActivityColumn;
    let Some(id) = s.state().baseline_assignments.get(&BaselineSlot::Project)
.filter(|id| s.state().performance_inputs.as_ref().is_some_and(|p| &p.request.baseline_id == *id))
    else { return BTreeMap::new() };
    let Ok(baseline) = s.baseline(id) else { return BTreeMap::new() };
    let old = Side::new(&baseline.document, None, None, None);
    let live = Side::new(s.document(), None, None, None);
    let labor = time_estimates(s, Some(id), Some(&old));
    live.activities.iter().filter_map(|(&id, activity)| {
        let ids = BTreeSet::from([id]);
        let mut values = Values::default();
        live.amounts(&mut values, &ids);
        labor.add(&ids, &mut values);
        values.put(Metric::EstimateTimeToComplete,
            labor.estimate_time(&ids, Some(i64::from(activity.duration_hours.minutes()))));
        let estimates: BTreeMap<_, _> = [
            (ActivityColumn::EstimateTimeToComplete, Metric::EstimateTimeToComplete),
            (ActivityColumn::EtcLaborUnits, Metric::EtcLaborUnits),
        ].into_iter().filter_map(|(column, metric)| Some((column, values.exact(metric)?.to_owned()))).collect();
        (!estimates.is_empty()).then(|| (id.to_owned(), estimates))
    }).collect()
}

fn date_text(cell: &Cell) -> Option<&str> {
    if let Cell::DateTime(value) = cell { Some(value) } else { None }
}

fn integer(cell: &Cell) -> Option<i64> {
    if let Cell::Integer(value) = cell { Some(*value) } else { None }
}

fn charged_resource(line: &CostLine) -> Option<&str> {
    line.source
.strip_prefix("resource:")
.or_else(|| line.source.strip_prefix("material:"))?
.strip_prefix(&line.activity_id)?
.strip_prefix(':')
}

fn date_cell(value: Option<&str>) -> Option<Cell> {
    value.map(|value| Cell::DateTime(value.into()))
}

fn current_variance(
    finance: &Option<crate::finance_network::FinanceReport>,
    scope: Scope,
) -> Option<Cell> {
    let finance = finance.as_ref()?;
    let row = finance.budgets.iter().find(|b| b.scope == scope)?;
    let budget = row.current.as_ref()?;
    // Project Total Spending Plan includes the project's WBS entries. A WBS value uses just the
    // spending entered against that WBS. Current Variance itself is never summed up the hierarchy.
    let spending = if scope == Scope::Project {
        &finance.spending
    } else {
        &row.direct_spending
    };
    if spending.item_count == 0 {
        return Some(Cell::Money(ExactMoney {
            currency: budget.currency.clone(),
            amount: budget.amount.clone(),
        }));
    }
    let spend = spending.total.as_ref()?;
    amounts::money_difference(
        &ExactMoney {
            currency: budget.currency.clone(),
            amount: budget.amount.clone(),
        },
        &ExactMoney {
            currency: spend.currency.clone(),
            amount: spend.amount.clone(),
        },
)
.map(Cell::Money)
}

fn independent_etc(
    scope: Scope,
    finance: Option<&crate::finance_network::FinanceReport>,
    out: &mut Values,
) {
    if let Some((labor, cost)) = finance
.into_iter()
.flat_map(|f| &f.records)
.find_map(|row| match row {
            FinanceRecord::IndependentEtc {
                scope: owner,
                labor_hours,
                cost,
            } if *owner == scope => Some((labor_hours, cost)),
            _ => None,
        })
    {
        out.put(
            Metric::IndependentEtcLaborUnits,
            labor.clone().map(Cell::Exact),
);
        out.put(
            Metric::IndependentEtcCost,
            cost.as_ref().map(|cost| {
                Cell::Money(ExactMoney {
                    currency: cost.currency.clone(),
                    amount: cost.amount.clone(),
                })
            }),
);
    }
}

/// How a WBS element counts work as earned, for the activities nobody typed a performance percent for.
struct Earning<'a> {
    techniques: BTreeMap<&'a str, &'a sam_domain::finance::Technique>,
    /// The weighted percent of each element that goes by its milestones.
    milestones: BTreeMap<&'a str, String>,
}

impl Earning<'_> {
    /// The performance percent complete of an activity: its own percent complete, or what its WBS element's technique says.
    fn percent(&self, current: &Side<'_>, id: &str) -> Option<String> {
        use sam_domain::finance::Technique;
        let activity = *current.activities.get(id)?;
        let own = || match activity.percent_complete_type.as_str() {
            "units" => {
                let mut values = Values::default();
                current.amounts(&mut values, &BTreeSet::from([id]));
                values.exact(Metric::UnitsPercent).map(str::to_owned)
            }
            _ => percent_complete::activity_percent(activity).ok().flatten(),
        };
        let started = |percent: &str| match activity.status.as_str() {
            "not_started" => Some("0".to_owned()),
            "completed" => Some("100".to_owned()),
            "in_progress" => Some(percent.to_owned()),
            _ => None,
        };
        match self.techniques.get(activity.wbs.as_str()) {
            None | Some(Technique::Manual) => own(),
            Some(Technique::ResourceCurves) => sam_domain::earned_value::curve_percent(activity).ok().flatten().or_else(own),
            Some(Technique::ZeroHundred) => started("0"),
            Some(Technique::FiftyFifty) => started("50"),
            Some(Technique::CustomStart { percent }) => started(percent),
            Some(Technique::WbsMilestones) => self.milestones.get(activity.wbs.as_str()).cloned(),
        }
    }
}

fn performance_basis(
    frozen: &Side<'_>,
    current: &Side<'_>,
    earned: Option<&sam_domain::earned_value::EarnedValueReport>,
    usual: Option<&Earning<'_>>,
    dates_pinned: bool,
) -> Basis {
    let percentages: BTreeMap<_, _> = earned
.into_iter()
.flat_map(|r| &r.rows)
.filter(|r| r.presence == "matched")
.filter_map(|r| Some((r.activity_id.as_str(), r.performance_percent.as_deref()?)))
.collect();
    let cutoff = valid_date(&current.doc.input.project.data_date);
    current
.activities
.iter()
.filter_map(|(&id, live)| {
            let activity = frozen.activities.get(id)?;
            if live.wbs != activity.wbs {
                return None;
            }
            // The baseline's own start and finish: actual where the work had started or was done when it was taken (30 Dec 2026: only
            // work not started in the baseline had a planned value, so a baseline taken under way had none in its totals).
            let dates = (dates_pinned || activity.status == "completed")
.then(|| {
                    let (start, finish) = frozen.dates(id);
                    start.zip(finish).filter(|(start, finish)| start <= finish)
                })
.flatten();
            let schedule = dates.zip(cutoff).and_then(|((start, finish), cutoff)| {
                if cutoff < start {
                    return Fraction::new(0, 1).ok();
                }
                if cutoff > finish {
                    return Fraction::new(1, 1).ok();
                }
                let cal = frozen.calendars.get(activity.calendar.as_str())?;
                let between = |a, b| {
                    u128::try_from(sam_engine::compat::actual_duration_minutes(cal, a, b).ok()?).ok()
                };
                Fraction::new(between(start, cutoff)?, between(start, finish)?).ok()
            });
            let mut values = Values::default();
            frozen.amounts(&mut values, &BTreeSet::from([id]));
            let by_rule = usual.and_then(|usual| usual.percent(current, id));
            Some((
                id.into(),
                BasisRow::new(&values, schedule, percentages.get(id).copied().or(by_rule.as_deref()), dates),
))
        })
.collect()
}

fn performance_dates(
    project: &Basis,
    ids: &BTreeSet<&str>,
    calendar: Option<&Calendar>,
    current_finish: Option<&str>,
) -> (Option<i64>, Option<i64>) {
    let (Some(calendar), Some(first)) = (calendar, ids.first()) else {
        return (None, None);
    };
    let get = |id: &str| {
        project
.get(id)?
.dates
.as_ref()
.map(|(s, f)| (s.as_str(), f.as_str()))
    };
    let envelope = get(first).and_then(|first| {
        ids.iter().try_fold(first, |(lo, hi), id| {
            let (start, finish) = get(id)?;
            Some((lo.min(start), hi.max(finish)))
        })
    });
    let Some((start, finish)) = envelope else {
        return (None, None);
    };
    (
        sam_engine::compat::actual_duration_minutes(calendar, start, finish).ok(),
        current_finish.and_then(|date| working_delta(calendar, finish, date)),
)
}

pub(super) fn eps_row(id: &str, projects: &[&Report]) -> crate::Result<super::Row> {
    let mut seen = BTreeSet::new();
    let mut sources = Vec::new();
    let mut populations = Vec::new();
    for report in projects {
        if report.visible_activity_ids.is_some()
            || report.current_dirty
            || report.current_revision < 1
        {
            return Err("EPS needs complete saved project reports".into());
        }
        if !seen.insert(&report.project_id) {
            return Err(format!(
                "Duplicate project in EPS scope: {}",
                report.project_id
));
        }
        let project = report
.rows
.iter()
.find(|row| row.subject == Subject::Project)
.ok_or("Missing project row for EPS")?;
        sources.push(
            project
.current
.as_ref()
.ok_or("Missing project values for EPS")?,
);
        populations.push(
            project
.activity_count_population
.as_ref()
.ok_or("Missing activity population for EPS")?,
);
    }
    use Metric::*;
    let mut totals = Values::default();
    for metric in [
        BudgetAtCompletion,
        PlannedValueCost,
        LaborActualCost,
        LaborCost,
        NonlaborActualCost,
        NonlaborCost,
        ExpenseActualCost,
        MaterialActualCost,
        ActualTotalCost,
        ExpensePlannedCost,
        MaterialPlannedCost,
        NonlaborPlannedCost,
        PlannedTotalCost,
        ExpenseRemainingCost,
        LaborRemainingCost,
        MaterialRemainingCost,
        NonlaborRemainingCost,
        RemainingTotalCost,
    ] {
        let total = amounts::sum_money(sources.iter().map(|p| p.money(metric)), None);
        totals.put(metric, total.map(Cell::Money));
    }
    for metric in [
        PlannedValueLaborUnits,
        LaborActualUnits,
        NonlaborActualUnits,
        LaborRemainingUnits,
        NonlaborRemainingUnits,
        NonlaborPlannedUnits,
        LaborUnits,
        NonlaborUnits,
    ] {
        totals.put(
            metric,
            cost_unit_fields::sum_exact(sources.iter().map(|p| p.exact(metric))).map(Cell::Exact),
);
    }
    cost_unit_fields::add_unit_percents(&mut totals);
    let percent = totals
.exact(LaborActualUnits)
.zip(totals.exact(NonlaborActualUnits))
.zip(totals.exact(LaborUnits).zip(totals.exact(NonlaborUnits)))
.and_then(|((l_actual, n_actual), (l_total, n_total))| {
            let actual = sam_domain::costs::sum(l_actual, n_actual).ok()?;
            let total = sam_domain::costs::sum(l_total, n_total).ok()?;
            amounts::ratio(&actual, &total, 100)
        });
    totals.put(UnitsPercent, percent.map(Cell::Exact));
    cost_unit_fields::add_eps_finance(&mut totals, &sources);
    for (metric, numerator, denominator) in [
        (ScheduleCostPercent, PlannedValueCost, BudgetAtCompletion),
        (LaborCostPercent, LaborActualCost, LaborCost),
        (NonlaborCostPercent, NonlaborActualCost, NonlaborCost),
    ] {
        let value = totals
.money(numerator)
.zip(totals.money(denominator))
.filter(|(n, d)| n.currency == d.currency)
.and_then(|(n, d)| amounts::ratio(&n.amount, &d.amount, 100));
        totals.put(metric, value.map(Cell::Exact));
    }
    let population = ActivityCountPopulation::eps(populations);
    population.add_counts(&mut totals);
    let mut row = row(Subject::Eps, id, None, None, Some(totals));
    row.activity_count_population = Some(population);
    row.resolve_fields(BaselineSlot::Project, None, false);
    Ok(row)
}

pub(super) fn report(
    s: &Session,
    slot: BaselineSlot,
    visible: Option<&BTreeSet<String>>,
) -> crate::Result<Report> {
    let baseline_id = s.state().baseline_assignments.get(&slot);
    let frozen = baseline_id.map(|id| s.baseline(id)).transpose()?;
    let current = s.document();
    let matcher = frozen.as_ref().map(|baseline| {
        crate::baseline_match::Matcher::new(current, &baseline.document, s.baseline_match_mode())
    });
    let new_calc = s
.state()
.calculation
.as_ref()
.filter(|calc| calculation(current, calc));
    let old_calc = frozen.as_ref().and_then(|b| b.calculation.as_ref());
    let cost_view = |doc: &ProjectDocument, calc: Option<&CalculatedSchedule>| {
        // An imported project's costs are read on the assignments its file holds (cost_network::report), so the
        // retained-source refusal of the cost hub is not applied to this read.
        let readable = crate::resource_copy::file_view(doc).is_some() || crate::resource_copy::typed_in_place(doc) || crate::costs::require_edit(doc).is_ok();
        if !readable { return crate::costs::require_edit(doc).and_then(|()| baseline_controls::cost_view(doc, calc)); }
        baseline_controls::cost_view(doc, calc)
    };
    let old_cost = frozen
.as_ref()
.map(|b| cost_view(&b.document, old_calc))
.transpose();
    let new_cost = cost_view(current, new_calc);
    let old = frozen.as_ref().map(|b| {
        Side::new(
            &b.document,
            old_calc,
            old_cost.as_ref().ok().and_then(Option::as_ref),
            visible,
)
    });
    let mut live = Side::new(current, new_calc, new_cost.as_ref().ok(), visible);
    live.history = History::new(current);
    let finance = crate::finance_network::finance_report(s).ok();
    let retained = Retained::read(current);
    let old_retained = frozen.as_ref().and_then(|b| Retained::read(&b.document));
    let step_counts = dd04::step_counts(current);
    let details = sam_domain::activity_details::editable(current).ok();
    let step_details = details
.as_deref()
.and_then(|details| dd09::Steps::read(current, details));
    let driving = dd09::DrivingPaths::new(current);
    let wbs_nodes = current
.input
.wbs
.iter()
.map(|node| (node.id.as_str(), node))
.collect();
    let mut step_rows = Vec::new();
    let activity_codes = dd05::activity_codes(current);
    let retained_schedule = retained
.as_ref()
.filter(|original| new_calc.is_none() && original.matches_inputs);
    let planned_finish = |id: &str| {
        current
.activity_planned_finishes
.get(id)
.or_else(|| s.state().activity_planned_finishes.get(id))
.and_then(|stamp| valid_date(stamp))
    };
    let mut notices = vec![
        "Duration and amount variances use baseline minus current. Date variances use current minus baseline in working minutes on matching calendar definitions.".into(),
        "A blank field means a missing, inapplicable, or unsupported operand. Calendar spans, slot display and provider behavior await comparison with a reference capture.".into(),
        "This-period fields use the project Data Date and earlier stored financial periods. Stored material periods and incompatible quantities are unavailable.".into(),
        "DD-04 retained source dates are historical. Current schedule dates use the active calculation or a matching source before Schedule. Suspension without both required bounds, resource-calendar duration and unsupported provider values can be unavailable.".into(),
        "DD-05 uses typed SAM assignments, definitions and remaining resource usage. Missing provider values remain blank.".into(),
        "DD-06 activity counts use actual dates in the admitted activity population. Summary publishing and freshness have their own reviewed view.".into(),
        dd07::X6_SCOPE.into(),
        "DD-09 link counts cover the current project's saved network. Milestone due dates and driving flags require qualified schedule inputs. Scope progress requires the cloud service.".into(),
        "DD-10 returns use qualified project present values. DD-12 bar types describe the active SAM layout. Admin, service and integration values require their owning views.".into(),
    ];
    if retained.is_none() && current.source_xer.is_some() {
        notices.push("The attached source could not supply qualified DD-04 date facts.".into());
    }
    if frozen.is_none() {
        notices.push("The selected slot has no frozen baseline.".into());
    }
    if let Err(e) = &old_cost {
        notices.push(format!("Baseline costs unavailable: {e}"));
    }
    if let Err(e) = &new_cost {
        notices.push(format!("Current costs unavailable: {e}"));
    }
    if old
.iter()
.chain(std::iter::once(&live))
.any(|side| side.assignments.values().any(|a| a.unavailable))
    {
        notices.push("Imported, malformed, unrecognized, or duplicate assignment records are retained. Affected hour totals are unavailable.".into());
    }
    let old_project_ids = old
.iter()
.flat_map(|side| side.activities.keys().copied())
.collect();
    let new_project_ids = live.activities.keys().copied().collect();
    let project_baseline_id = s.state().baseline_assignments.get(&BaselineSlot::Project);
    let project_frozen = if slot == BaselineSlot::Project {
        None
    } else {
        project_baseline_id.and_then(|id| s.baseline(id).ok())
    };
    let independent = project_frozen.as_ref().map(|b| Side::new(&b.document, None, None, visible));
    let project_side = if slot == BaselineSlot::Project { old.as_ref() } else { independent.as_ref() };
    let labor = time_estimates(s, project_baseline_id.map(String::as_str), project_side);
    let planned_dates = match sam_exchange::project_import::retained_planned_dates(current) {
        Ok(dates) => dates,
        Err(reason) => {
            notices.push(format!("Retained planned dates unavailable: {reason}"));
            BTreeMap::new()
        }
    };
    let as_of = &current.input.project.data_date;
    let project_baseline = s.state().baseline_assignments.get(&BaselineSlot::Project);
    let primary_baseline = s.state().baseline_assignments.get(&BaselineSlot::Primary);
    let saved = s.saved_earned_value();
    // Percentages somebody typed are used as they are, also while they are out of date; without any, the usual rule.
    let records = sam_domain::finance::read(current).unwrap_or_default();
    let usual = s.state().performance_inputs.is_none().then(|| {
        let techniques: BTreeMap<_, _> = records.iter().filter_map(|r| match r {
            FinanceRecord::WbsTechnique { wbs_id, technique, .. } => Some((wbs_id.as_str(), technique)),
            _ => None,
        }).collect();
        let milestones = techniques.iter().filter(|(_, t)| matches!(t, sam_domain::finance::Technique::WbsMilestones))
.filter_map(|(wbs, _)| Some((*wbs, crate::finance_network::milestone_percent(&records, wbs, s).ok()?))).collect();
        Earning { techniques, milestones }
    });
    let basis = |id: Option<&String>| -> crate::Result<Basis> {
        let Some(id) = id else {
            return Ok(Basis::new());
        };
        let earned = saved.as_ref().ok().filter(|r| r.baseline_id == *id);
        if let Some(side) = old.as_ref().filter(|_| baseline_id == Some(id)) {
            let pinned = old_calc.is_some_and(|c| calculation(side.doc, c));
            return Ok(performance_basis(side, &live, earned, usual.as_ref(), pinned));
        }
        let snapshot = s.baseline(id)?;
        let calc = snapshot
.calculation
.as_ref()
.filter(|c| calculation(&snapshot.document, c));
        let costs = cost_view(&snapshot.document, calc).ok();
        let side = Side::new(&snapshot.document, calc, costs.as_ref(), visible);
        Ok(performance_basis(&side, &live, earned, usual.as_ref(), calc.is_some()))
    };
    let project_basis = basis(project_baseline)?;
    let distinct_primary = (primary_baseline != project_baseline)
.then(|| basis(primary_baseline))
.transpose()?;
    let primary_basis = distinct_primary.as_ref().unwrap_or(&project_basis);
    let other_project_baseline = project_baseline
.filter(|id| Some(*id) != baseline_id)
.map(|id| s.baseline(id))
.transpose()?;
    let milestone_baseline_dates = other_project_baseline
.as_ref()
.or_else(|| frozen.as_ref().filter(|_| project_baseline == baseline_id))
.map(|baseline| {
            let calc = baseline
.calculation
.as_ref()
.filter(|calc| calculation(&baseline.document, calc));
            Side::new(&baseline.document, calc, None, visible)
        });
    let policies: BTreeMap<_, _> = finance
.as_ref()
.into_iter()
.flat_map(|f| &f.records)
.filter_map(|r| match r {
            FinanceRecord::WbsTechnique { wbs_id, etc, .. } => {
                Some((wbs_id.as_str(), etc.unwrap_or_default()))
            }
            _ => None,
        })
.collect();
    let mut live_activities: BTreeMap<_, _> = live
.activities
.keys()
.filter_map(|&id| {
            let mut values = live.activity(id)?;
            values.put(Metric::PlannedFinish, date_cell(planned_finish(id)));
            live.add_dd04_activity(&mut values, id, retained.as_ref(), new_calc.is_none());
            dd04::add_activity_record(
                &mut values,
                retained.as_ref().and_then(|r| r.activities.get(id)),
                step_counts.get(id).copied(),
);
            let activity = live.activities[id];
            if let Some(steps) = &step_details {
                steps.add_for_activity(&mut values, &mut step_rows, id, slot);
            }
            values.put(
                Metric::MilestoneDue,
                dd09::milestone_due(
                    activity,
                    |id, key| {
                        if project_baseline.is_some() {
                            let baseline = milestone_baseline_dates.as_ref()?;
                            let historical = baseline.activities.get(id)?;
                            if historical.activity_type != activity.activity_type {
                                return None;
                            }
                            let (start, finish) = baseline.dates(id);
                            if key == "early_start_date" {
                                start
                            } else {
                                finish
                            }
                        } else {
                            live.date(id, key)
                        }
                    },
                    project_baseline.is_some(),
),
);
            let flags = live.results.get(id).copied().flatten().and_then(|result| {
                result
.values
.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY)
            });
            values.put(
                Metric::OnDrivingPath,
                driving.cell(id, flags.map(String::as_str), visible.is_some()),
);
            if let Some(codes) = &activity_codes {
                values.put(
                    Metric::CodeAssignment,
                    Some(Cell::TextList(codes.get(id).cloned().unwrap_or_default())),
);
            }
            let assignments = &live.assignments[id];
            if !assignments.unavailable && live.materials_available {
                values.put(
                    Metric::ActivityResourceIds,
                    Some(Cell::TextList(assignments.rows.keys().cloned().collect())),
);
                if matches!(
                    activity.activity_type.as_str(),
                    "start_milestone" | "finish_milestone"
) {
                    let primary = sam_domain::primary_resource::primary_of(activity)
.ok()
.flatten();
                    values.put(Metric::ResponsibleResource, primary.map(Cell::Text));
                }
            }
            if activity.status != "completed" {
                for (metric, scheduled, retained_key) in [
                    (
                        Metric::ActivityRemainingLateStart,
                        "late_start_date",
                        "rem_late_start_date",
),
                    (
                        Metric::ActivityRemainingLateFinish,
                        "late_end_date",
                        "rem_late_end_date",
),
                ] {
                    let date = live
.date(id, scheduled)
.or_else(|| retained_schedule?.activities.get(id)?.get(retained_key));
                    values.put(metric, date_cell(date));
                }
            }
            Some((id, values))
        })
.collect();
    let baseline_durations: BTreeMap<_, _> = old
.as_ref()
.into_iter()
.flat_map(|side| {
            side.activities.keys().filter_map(|&id| {
                let mut values = side.activity(id)?;
                side.add_dd04_activity(&mut values, id, old_retained.as_ref(), old_calc.is_none());
                Some((id, values.integer(Metric::TotalActivityDuration)?))
            })
        })
.collect();
    let duration_pair = |id: &str, values: &Values| {
        (
            values.integer(Metric::MeasuredActualDuration),
            baseline_durations.get(id).copied(),
)
    };
    let performance = Performance::new(
        &project_basis,
        primary_basis,
        slot == BaselineSlot::Primary,
        live_activities.iter().map(|(&id, values)| {
            let policy = finance.as_ref().map(|_| {
                policies
.get(live.activities[id].wbs.as_str())
.copied()
.unwrap_or(EtcPolicy::Remaining)
            });
            (id, policy, values)
        }),
);
    let performance_for = |ids: &BTreeSet<&str>, activity, cal, out: &mut Values| {
        let current_finish = live.remaining_finish(ids);
        let (duration, finish_variance) =
            performance_dates(&project_basis, ids, cal, current_finish);
        performance.add(ids, activity, duration, finish_variance, out);
    };
    let project_calendar = live.calendars.get(current.input.calendar.id.as_str());
    notices.push("Earned and planned cost use the Project baseline. Activity labor uses Primary in the Primary slot view and Project in the other slot views. WBS and project labor use Project. Unsaved or differently pinned performance percentages are unavailable.".into());
    if project_baseline.is_none() {
        notices.push(
            "A Project baseline is required for baseline-based earned value and schedule percent."
.into(),
);
    }
    if let Err(reason) = &saved {
        notices.push(format!("Saved earned value unavailable: {reason}"));
    }
    if finance.is_none() {
        notices.push("Finance policies and independent estimates are unavailable.".into());
    }
    notices.push("Native EPS membership and display are unverified. The project report contains local project, WBS, activity, assignment and cost account rows.".into());
    let mut before = old
.as_ref()
.map(|side| side.rollup(&old_project_ids, as_of));
    if let (Some(before), Some(b)) = (&mut before, &frozen) {
        before.put(
            Metric::DataDate,
            date_cell(valid_date(&b.document.input.project.data_date)),
);
        before.put(Metric::BaselineName, Some(Cell::Text(b.name.clone())));
    }
    let mut after = live.rollup(&new_project_ids, as_of);
    dd09::add_project(&mut after, current, visible.is_some());
    let project_population = live.count_population(&new_project_ids, visible.is_some());
    project_population.add_counts(&mut after);
    after.put(
        Metric::DurationPercentOfPlanned,
        (old_project_ids == new_project_ids)
.then(|| {
                dd04::percent_of_plan(
                    live_activities
.iter()
.map(|(&id, values)| duration_pair(id, values)),
)
            })
.flatten(),
);
    if visible.is_none() {
        after.put(
            Metric::MaxOverallocationPercent,
            s.state()
.leveling_options
.as_ref()
.filter(|options| options.within_total_float)
.map(|options| Cell::Exact(options.overallocation_percent.clone())),
);
        dd04::add_project(
            &mut after,
            current,
            retained.as_ref(),
            s.state()
.leveling_options
.as_ref()
.and_then(|options| options.minimum_preserved_float_hours),
);
    }
    let project_date = |metric| match after.get(metric) {
        Some(Cell::DateTime(value)) => Some(value.as_str()),
        _ => None,
    };
    let risk_start = project_date(Metric::Start)
.or_else(|| retained_schedule.and_then(|r| r.project.get("plan_start_date")))
.or_else(|| valid_date(&current.input.project.planned_start));
    let risk_finish = project_date(Metric::Finish)
.or_else(|| retained_schedule.and_then(|r| r.project.get("scd_end_date")))
.or(current.input.project.must_finish_by.as_deref())
.or(risk_start);
    let mut date_rows = Vec::new();
    if visible.is_none() {
        dd04::add_issue_and_risk_rows(
            &mut date_rows,
            current,
            slot,
            (risk_start, risk_finish),
            |id| live.dd04_dates(id, retained_schedule),
            if new_calc.is_some() {
                "schedule_and_project_record"
            } else if retained_schedule.is_some() {
                "retained_schedule_and_project_record"
            } else {
                "stored_project_and_activity_records"
            },
);
    }
    after.put(
        Metric::DataDate,
        date_cell(valid_date(&current.input.project.data_date)),
);
    after.put(
        Metric::CurrentVariance,
        current_variance(&finance, Scope::Project),
);
    independent_etc(Scope::Project, finance.as_ref(), &mut after);
    performance_for(&new_project_ids, false, project_calendar, &mut after);
    cost_unit_fields::add_to_date(&mut after);
    let full_scope_finance = finance.as_ref().filter(|_| visible.is_none());
    let children = |parent: Option<&str>| {
        current
.input
.wbs
.iter()
.filter(|node| node.parent.as_deref() == parent)
.map(|node| Scope::Wbs {
                id: node.id.clone(),
            })
.collect::<Vec<_>>()
    };
    if let Some(finance) = full_scope_finance {
        cost_unit_fields::add_finance(&mut after, finance, &Scope::Project, &children(None));
        dd10::add_investment_returns(&mut after);
    }
    let planned = live.current_plan(&new_project_ids, &planned_dates, &mut after);
    after.put(Metric::EstimateTimeToComplete, labor.estimate_time(&new_project_ids, planned));
    let compatible_calculation = old_calc.zip(new_calc).is_none_or(|(a, b)| {
        a.engine_source_sha256 == b.engine_source_sha256 && a.profile == b.profile
    });
    let matching_calendar = |left: &str, right: &str| {
        live.calendars.get(right).filter(|calendar| {
            compatible_calculation
                && old.as_ref().and_then(|s| s.calendars.get(left)) == Some(*calendar)
        })
    };
    let default_calendar = old
.as_ref()
.and_then(|s| matching_calendar(&s.doc.input.calendar.id, &current.input.calendar.id));
    let mut project = row(
        Subject::Project,
        &current.input.project.id,
        None,
        before,
        Some(after),
);
    project.activity_count_population = Some(project_population);
    project.resolve_fields(slot, default_calendar, old_project_ids == new_project_ids);
    if let Some(source) = retained.as_ref().filter(|_| visible.is_none()) {
        project.retained_date_inputs = source.project.cells();
    }
    project.mark_dates(
        "stored_project_record",
        &[Metric::ProjectPlannedStart, Metric::ForecastStartDate],
);
    project.mark_dates("saved_leveling_settings", &[Metric::MinimumPreservedFloat]);
    project.mark_dates(
        "retained_source",
        &[
            Metric::AddedDate,
            Metric::LastApplyActualsDate,
            Metric::AnticipatedStart,
            Metric::AnticipatedFinish,
        ],
);
    project.mark_dates(
        "activity_and_selected_baseline_durations",
        &[Metric::DurationPercentOfPlanned],
);
    let mut rows = vec![project];
    let wbs_ids: BTreeSet<_> = old
.iter()
.flat_map(|s| s.wbs.keys())
.chain(live.wbs.keys())
.copied()
.collect();
    for id in wbs_ids {
        let a = old
.as_ref()
.and_then(|side| side.wbs.get(id).map(|ids| (side, ids)));
        let b = live.wbs.get(id);
        let population = b.map(|ids| live.count_population(ids, visible.is_some()));
        let before = a.map(|(side, ids)| side.rollup(ids, as_of));
        let after = b.map(|ids| {
            let mut after = live.rollup(ids, as_of);
            after.put(Metric::WbsPath, dd09::wbs_path(id, &wbs_nodes));
            if let Some(population) = &population {
                population.add_counts(&mut after);
            }
            if let Some(source) = retained.as_ref().filter(|_| visible.is_none()) {
                dd04::add_anticipated(&mut after, source, id);
            }
            after.put(
                Metric::CurrentVariance,
                current_variance(&finance, Scope::Wbs { id: id.into() }),
);
            independent_etc(Scope::Wbs { id: id.into() }, finance.as_ref(), &mut after);
            performance_for(ids, false, project_calendar, &mut after);
            cost_unit_fields::add_to_date(&mut after);
            if let Some(finance) = full_scope_finance {
                cost_unit_fields::add_finance(
                    &mut after,
                    finance,
                    &Scope::Wbs { id: id.into() },
                    &children(Some(id)),
);
            }
            let planned = live.current_plan(ids, &planned_dates, &mut after);
            after.put(Metric::EstimateTimeToComplete, labor.estimate_time(ids, planned));
            after
        });
        let mut row = row(Subject::Wbs, id, None, before, after);
        row.activity_count_population = population;
        row.resolve_fields(slot, default_calendar, a.map(|(_, ids)| ids) == b);
        if let Some(dates) = retained
.as_ref()
.filter(|_| visible.is_none())
.and_then(|r| r.wbs.get(id))
        {
            row.retained_date_inputs = dates.cells();
        }
        row.mark_dates(
            "retained_source",
            &[Metric::AnticipatedStart, Metric::AnticipatedFinish],
);
        rows.push(row);
    }
    for &id in old_project_ids.union(&new_project_ids) {
        let a = old.as_ref().and_then(|side| side.activities.get(id));
        let b = live.activities.get(id);
        let calendar = a
.zip(b)
.and_then(|(a, b)| matching_calendar(&a.calendar, &b.calendar));
        let before = old.as_ref().and_then(|side| side.activity(id));
        let population = b.map(|activity| {
            ActivityCountPopulation::live(&current.input.project.id, visible.is_some(), [*activity])
        });
        let after = live_activities.remove(id).map(|mut values| {
            values.put(
                Metric::BaselineMatch,
                matcher.as_ref().and_then(|matcher| matcher.get(id).label())
.map(|label| Cell::Text(label.into())),
);
            if let Some(population) = &population {
                population.add_counts(&mut values);
            }
            let pair = duration_pair(id, &values);
            values.put(
                Metric::DurationPercentOfPlanned,
                dd04::percent_of_plan([pair]),
);
            let cal = b.and_then(|activity| live.calendars.get(activity.calendar.as_str()));
            performance_for(&BTreeSet::from([id]), true, cal, &mut values);
            let ids = BTreeSet::from([id]);
            labor.add(&ids, &mut values);
            let planned = values.get(Metric::PlannedDuration).and_then(integer);
            values.put(Metric::EstimateTimeToComplete, labor.estimate_time(&ids, planned));
            values
        });
        let mut activity = row(Subject::Activity, id, None, before, after);
        activity.activity_count_population = population;
        activity.resolve_fields(slot, calendar, a.is_some() && b.is_some());
        if let Some(dates) = retained.as_ref().and_then(|r| r.activities.get(id)) {
            activity.retained_date_inputs = dates.cells();
        }
        activity.mark_dates(
            "retained_source",
            &[Metric::AddedDate, Metric::LastModifiedDate],
);
        activity.mark_dates(
            "stored_step_records",
            &[Metric::StepsNotStarted, Metric::StepsCompleted],
);
        activity.mark_dates(
            if new_calc.is_some() {
                "calculated_schedule"
            } else {
                "retained_source"
            },
            &[
                Metric::ActivityRemainingLateStart,
                Metric::ActivityRemainingLateFinish,
            ],
);
        activity.mark_dates(
            "activity_duration_inputs",
            &[
                Metric::CurrentDurationPercent,
                Metric::TotalActivityDuration,
            ],
);
        activity.mark_dates(
            "activity_and_selected_baseline_durations",
            &[Metric::DurationPercentOfPlanned],
);
        activity.mark_dates(
            if new_calc.is_some() {
                "calculated_schedule"
            } else {
                "retained_source"
            },
            &[Metric::RemainingFloat],
);
        rows.push(activity);
        let old_ids = old
.as_ref()
.and_then(|side| side.assignments.get(id))
.into_iter()
.flat_map(|a| a.rows.keys());
        let live_ids = live
.assignments
.get(id)
.into_iter()
.flat_map(|a| a.rows.keys());
        let ids: BTreeSet<_> = old_ids.chain(live_ids).collect();
        for resource in ids {
            let a = old.as_ref().and_then(|side| side.assignment(id, resource));
            let mut b = live.assignment(id, resource).map(|(kind, mut values)| {
                if let Some(entries) = live
.assignments
.get(id)
.filter(|entries| !entries.unavailable)
                {
                    let entry = &entries.rows[resource.as_str()];
                    let activity = live.activities[id];
                    if let Some(assignment) = &entry.assignment {
                        dd05::add_assignment(&mut values, activity, assignment);
                    } else if let Some(material) = &entry.material {
                        values.put(
                            Metric::AssignmentPercentComplete,
                            dd05::assignment_percent(
                                activity,
                                Some((
                                    &material.actual_base_quantity,
                                    &material.remaining_base_quantity,
)),
                                None,
),
);
                    }
                }
                values.put(
                    Metric::AssignmentActivityFinish,
                    live.assignment_activity_finish(id, planned_finish(id)),
);
                (kind, values)
            });
            if let Some((kind, values)) = &mut b
                && let Some(side) = project_side
                && let Some(activity) = live.activities.get(id).filter(|a| a.activity_type == "task_dependent")
                && let Some(entries) = side.assignments.get(id).filter(|entries| !entries.unavailable)
                && let Some(frozen) = entries.rows.get(resource).filter(|r| r.kind == *kind)
            {
                let priced = side.doc.resource_directory.iter().find(|r| &r.id == resource)
.and_then(|r| r.flat_price_per_hour.as_ref())
.and_then(|p| sam_domain::costs::decimal(&p.amount).ok())
.is_some_and(|(amount, _)| amount > 0);
                labor.assignment(id, i64::from(activity.duration_hours.minutes()),
                    frozen.assignment.as_ref().map(|assignment| assignment.planned_units_hours.as_str()), priced,
                    *kind == Kind::Labor, values);
            }
            let matches = a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| a.0 == b.0);
            let mut row = row(
                Subject::Assignment,
                resource,
                Some(id),
                a.map(|a| a.1),
                b.map(|b| b.1),
);
            row.assignment_kind = Some("resource");
            row.resolve_fields(slot, None, matches);
            row.mark_dates(
                if live
.activities
.get(id)
.is_some_and(|a| a.status == "completed")
                {
                    "stored_activity_progress"
                } else if live
.activities
.get(id)
.is_some_and(|a| a.status == "not_started")
                {
                    "stored_activity_plan"
                } else {
                    "calculated_schedule"
                },
                &[Metric::AssignmentActivityFinish],
);
            rows.push(row);
        }
        let old_roles = old
.as_ref()
.and_then(|side| side.assignments.get(id))
.into_iter()
.flat_map(|a| a.roles.keys());
        let live_roles = live
.assignments
.get(id)
.into_iter()
.flat_map(|a| a.roles.keys());
        let roles: BTreeSet<_> = old_roles.chain(live_roles).collect();
        for role in roles {
            let a = old.as_ref().and_then(|side| side.role_demand(id, role));
            let b = live.role_demand(id, role);
            let mut row = row(Subject::Assignment, role, Some(id), a, b);
            row.assignment_kind = Some("role_demand");
            row.resolve_fields(slot, None, false);
            rows.push(row);
        }
    }
    if let Some(source) = &retained {
        dd04::add_source_assignments(
            &mut rows,
            source,
            &live.activities,
            slot,
            new_calc.is_some(),
            |id| live.assignment_activity_finish(id, planned_finish(id)),
);
    }
    rows.extend(date_rows);
    rows.extend(step_rows);
    if visible.is_none() {
        if new_cost.is_ok()
            && let Some(finance) = full_scope_finance
        {
            dd10::budget_change_rows(&mut rows, &finance.records, slot);
        }
        if let Some(calendar) = project_calendar {
            dd10::calendar_rows(&mut rows, calendar, slot);
        }
        dd10::add_matrix_row(&mut rows, current, slot);
        dd10::user_field_rows(&mut rows, current, slot, new_cost.is_ok());
        dd12::add_bar_rows(&mut rows, &s.state().activity_layouts.current().gantt, slot);
        if let Some(details) = &details {
            dd12::add_document_rows(&mut rows, details, slot);
        }
    }
    cost_unit_fields::add_detail_rows(
        &mut rows,
        current,
        &new_project_ids,
        slot,
        new_cost.is_ok(),
        visible.is_none(),
        new_calc.is_some(),
);
    let mut expenses_by_account = BTreeMap::<&str, Vec<Option<&ExactMoney>>>::new();
    for line in new_cost.iter().flat_map(|cost| &cost.lines) {
        if line.source.starts_with("expense:")
            && live.activities.contains_key(line.activity_id.as_str())
            && let Some(account) = line.account_id.as_deref()
        {
            expenses_by_account
.entry(account)
.or_default()
.push(line.at_completion.as_ref());
        }
    }
    for account in sam_domain::cost_accounts::recognized_rows(current).unwrap_or_default() {
        let mut after = Values::default();
        let cost = expenses_by_account
.remove(account.id.as_str())
.and_then(|lines| amounts::sum_money(lines.into_iter(), None));
        after.put(Metric::ExpenseCost, cost.map(Cell::Money));
        let mut row = row(Subject::CostAccount, &account.id, None, None, Some(after));
        row.resolve_fields(slot, None, false);
        rows.push(row);
    }
    Ok(Report {
        schema: "sam_baseline_fields_v1",
        slot,
        baseline_id: baseline_id.cloned(),
        earned_value_project_baseline_id: project_baseline.cloned(),
        earned_value_primary_baseline_id: primary_baseline.cloned(),
        baseline_name: frozen.as_ref().map(|b| b.name.clone()),
        baseline_revision: frozen.as_ref().map(|b| b.source_revision),
        project_id: current.input.project.id.clone(),
        current_revision: s.revision(),
        current_dirty: s.dirty(),
        current_data_date: as_of.clone(),
        baseline_engine: old_calc.map(|c| c.engine_source_sha256.clone()),
        current_engine: new_calc.map(|c| c.engine_source_sha256.clone()),
        baseline_profile: old_calc.map(|c| c.profile.clone()),
        current_profile: new_calc.map(|c| c.profile.clone()),
        visible_activity_ids: visible.cloned(),
        catalogue: FIELDS,
        notices,
        rows,
    })
}
