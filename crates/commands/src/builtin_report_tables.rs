//! What the built-in reports read that no XER holds (sam_exchange::compat_reports, `RunContext::tables`): SAM's own dates, float, baseline
//! and earned value of each activity (SAMACT, by Activity ID), and the loading of each assignment by day, week or month (SAMLOAD). They
//! come from the activity report, the field catalogue and the usage spreadsheet, the same figures the windows show.
use crate::{Result, Session, baseline_fields::{Cell, FIELDS, Metric as M, Row, Rule, Subject}};
use sam_domain::{baselines::BaselineSlot, layouts::{ActivityColumn as C, ActivityGrouping, ActivityLayout}, usage_grid::{Request, Timescale}};
use sam_exchange::compat_reports::{Derived, Needs};
use std::collections::BTreeMap;

/// The dates and floats, under their names in SAMACT.
const SHOWN: [(&str, C); 14] = [
    ("start", C::Start), ("finish", C::Finish), ("early_start", C::EarlyStart), ("early_finish", C::EarlyFinish), ("late_start", C::LateStart), ("late_finish", C::LateFinish),
    ("total_float", C::TotalFloatHours), ("free_float", C::FreeFloatHours), ("critical", C::Critical), ("done", C::DurationPercentComplete), ("should_be", C::SchedulePercentComplete),
    ("original", C::OriginalDurationHours), ("remaining", C::RemainingDurationHours), ("calendar", C::Calendar),
];

/// The amounts, units and percentages of the project as it stands.
const NOW: [(&str, M); 34] = [
    ("percent", M::ActivityPercent), ("bac", M::BudgetAtCompletion), ("pv", M::PlannedValueCost), ("ev", M::EarnedValueCost), ("ac", M::ActualTotalCost), ("etc", M::EstimateToComplete),
    ("eac", M::EstimateAtCompletionCost), ("bac_u", M::BudgetAtCompletionLaborUnits), ("pv_u", M::PlannedValueLaborUnits), ("ev_u", M::EarnedValueLaborUnits),
    ("labor_plan", M::LaborPlannedUnits), ("labor_act", M::LaborActualUnits), ("labor_rem", M::LaborRemainingUnits), ("labor_all", M::LaborUnits),
    ("other_plan", M::NonlaborPlannedUnits), ("other_act", M::NonlaborActualUnits), ("other_rem", M::NonlaborRemainingUnits), ("other_all", M::NonlaborUnits),
    ("cost_plan", M::PlannedTotalCost), ("cost_rem", M::RemainingTotalCost), ("cost_all", M::TotalCost),
    ("labor_cost_plan", M::LaborPlannedCost), ("labor_cost_act", M::LaborActualCost), ("labor_cost_rem", M::LaborRemainingCost), ("labor_cost_all", M::LaborCost),
    ("other_cost_plan", M::NonlaborPlannedCost), ("other_cost_act", M::NonlaborActualCost), ("other_cost_rem", M::NonlaborRemainingCost), ("other_cost_all", M::NonlaborCost),
    ("material_plan", M::MaterialPlannedCost), ("material_act", M::MaterialActualCost), ("expense_plan", M::ExpensePlannedCost), ("expense_act", M::ExpenseActualCost), ("expense_all", M::ExpenseCost),
];

/// The baseline of the project slot.
const BEFORE: [(&str, M); 5] = [("base_start", M::Start), ("base_finish", M::Finish), ("base_duration", M::Duration), ("base_labor", M::LaborUnits), ("base_cost", M::TotalCost)];
/// Later than the baseline, in working hours.
const LATER: [(&str, M); 2] = [("start_later", M::Start), ("finish_later", M::Finish)];

/// A number as plain decimals: "7/3" is an exact fraction, and working minutes are hours.
fn decimal(text: &str) -> Option<f64> {
    match text.split_once('/') {
        Some((n, d)) => Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok().filter(|d| *d != 0.)?),
        None => text.parse().ok(),
    }
}

fn plain(cell: Option<&Cell>) -> String {
    match cell {
        None => String::new(),
        Some(Cell::Money(m)) => decimal(&m.amount).map(|v| v.to_string()).unwrap_or_default(),
        Some(Cell::Exact(v)) => decimal(v).map(|v| v.to_string()).unwrap_or_default(),
        Some(Cell::Integer(minutes)) => (*minutes as f64 / 60.).to_string(),
        Some(Cell::Text(v) | Cell::DateTime(v) | Cell::Date(v)) => v.clone(),
        Some(_) => String::new(),
    }
}

/// The table's fields and rows by Activity ID.
fn activities(session: &Session) -> Result<Derived> {
    let layout = ActivityLayout { columns: std::iter::once(C::Id).chain(SHOWN.iter().map(|(_, c)| *c)).collect(), grouping: ActivityGrouping::None, ..ActivityLayout::default() }.migrated();
    // A project changed since its last Schedule has no dates until the next one; the rest of the report stands.
    let shown: BTreeMap<String, Vec<String>> = session.activity_report_for_layout(Some(&layout)).map(|report| {
        report.rows.into_iter().map(|row| (row.activity_id, row.cells.into_iter().skip(1).map(|c| c.value.map(|v| v.trim_end_matches('%').to_owned()).unwrap_or_default()).collect())).collect()
    }).unwrap_or_default();
    let figures = session.baseline_fields(BaselineSlot::Project, None)?;
    let of: BTreeMap<&str, &Row> = figures.rows.iter().filter(|r| r.subject == Subject::Activity).map(|r| (r.id.as_str(), r)).collect();
    let later = LATER.map(|(_, m)| FIELDS.iter().find(|f| matches!(f.rule, Rule::Variance { baseline, current } if baseline == m && current == m) && f.applies(Subject::Activity, BaselineSlot::Project)));
    let day = |text: Option<&String>, actual: bool| text.and_then(|t| chrono::NaiveDate::parse_from_str(t.get(..10)?, "%Y-%m-%d").ok()).map(|d| format!("{}{}", d.format("%d-%b-%y"), if actual { " A" } else { "" })).unwrap_or_default();
    let fields = ["task_code", "start_said", "finish_said", "is_later", "at"].into_iter().chain(SHOWN.iter().map(|(n, _)| *n)).chain(NOW.iter().map(|(n, _)| *n)).chain(BEFORE.iter().map(|(n, _)| *n)).chain(LATER.iter().map(|(n, _)| *n));
    let yes = |b: bool| if b { "Y" } else { "N" }.to_owned();
    let rows = session.document().input.activities.iter().map(|a| {
        let (dates, of) = (shown.get(&a.id), of.get(a.id.as_str()));
        let later_by = later.iter().map(|f| plain(of.zip(*f).and_then(|(r, f)| r.cell(f)))).collect::<Vec<_>>();
        // Later than the baseline: its finish, by any working time at all.
        let is_later = later_by[1].parse::<f64>().is_ok_and(|hours| hours > 0.);
        let mut row = vec![a.id.clone(), day(dates.map(|d| &d[0]), a.actual_start.is_some()), day(dates.map(|d| &d[1]), a.actual_finish.is_some()), yes(is_later), dates.map(|d| if d[0].is_empty() { d[1].clone() } else { d[0].clone() }).unwrap_or_default()];
        row.extend(dates.cloned().unwrap_or_else(|| vec![String::new(); SHOWN.len()]));
        row.extend(NOW.iter().map(|(_, m)| plain(of.and_then(|r| r.current.as_ref()?.get(*m)))));
        row.extend(BEFORE.iter().map(|(_, m)| plain(of.and_then(|r| r.baseline.as_ref()?.get(*m)))));
        row.extend(later_by);
        row
    }).collect();
    Ok(Derived { name: "SAMACT".into(), fields: fields.map(str::to_owned).collect(), rows })
}

/// One row for each assignment in each day, week or month it has hours in, with what they cost at the assignment's own price.
fn loading(session: &Session, scale: Timescale) -> Result<Derived> {
    let fields = ["task_code", "rsrc_short_name", "from", "planned", "remaining", "planned_cost", "remaining_cost"].map(str::to_owned).to_vec();
    // Nobody works on it by name: a report without a line, not a refusal.
    let shown = crate::resource_copy::view_document(session.document());
    if shown.input.activities.iter().all(|a| a.resources.is_empty()) { return Ok(Derived { name: "SAMLOAD".into(), fields, rows: Vec::new() }); }
    let grid = crate::usage_grid::report(session.document(), &Request::new(scale))?;
    let figures = session.baseline_fields(BaselineSlot::Project, None)?;
    // What an hour costs: the assignment's cost over its hours.
    let mut price: BTreeMap<(String, String), f64> = BTreeMap::new();
    for row in figures.rows.iter().filter(|r| r.subject == Subject::Assignment) {
        let (Some(activity), Some(now)) = (&row.activity_id, &row.current) else { continue };
        let of = |m: M| plain(now.get(m)).parse::<f64>().ok();
        for (cost, hours) in [(M::LaborPlannedCost, M::LaborPlannedUnits), (M::NonlaborPlannedCost, M::NonlaborPlannedUnits), (M::LaborCost, M::LaborUnits), (M::NonlaborCost, M::NonlaborUnits)] {
            if let (Some(cost), Some(hours)) = (of(cost), of(hours).filter(|h| *h > 0.)) {
                price.entry((activity.clone(), row.id.clone())).or_insert(cost / hours);
            }
        }
    }
    // Budgeted and remaining hours by activity, resource and the day a period begins on. The grid has the time from the Data Date on:
    // the budget of work that has started, or is done, goes over the time it was planned in.
    let begun = crate::baseline_fields::planned_shares(session, scale);
    let mut hours: BTreeMap<(String, String, String), (f64, f64)> = BTreeMap::new();
    for row in &grid.rows {
        let Some(activity) = &row.activity_id else { continue };
        for ((bucket, planned), remaining) in grid.buckets.iter().zip(&row.planned_units_hours).zip(&row.remaining_units_hours) {
            let cell = hours.entry((activity.clone(), row.resource_id.clone(), bucket.start.clone())).or_default();
            if !begun.contains_key(activity) { cell.0 += decimal(planned).unwrap_or(0.); }
            cell.1 += decimal(remaining).unwrap_or(0.);
        }
    }
    for activity in &shown.input.activities {
        let Some(shares) = begun.get(&activity.id) else { continue };
        for row in activity.resources.iter().filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok()) {
            if shown.resource_directory.iter().any(|r| r.id == row.resource_id && r.resource_type == sam_domain::workspace::ResourceType::Material) { continue; }
            let planned = decimal(&row.planned_units_hours).unwrap_or(0.);
            for (from, share) in shares { hours.entry((activity.id.clone(), row.resource_id.clone(), from.clone())).or_default().0 += planned * share; }
        }
    }
    let rows = hours.into_iter().filter(|(_, (planned, remaining))| *planned != 0. || *remaining != 0.).map(|((activity, resource, from), (planned, remaining))| {
        let price = price.get(&(activity.clone(), resource.clone())).copied().unwrap_or(0.);
        vec![activity, resource, from, planned.to_string(), remaining.to_string(), (planned * price).to_string(), (remaining * price).to_string()]
    }).collect();
    Ok(Derived { name: "SAMLOAD".into(), fields, rows })
}

/// What the resources wrote about their activities, and what was written to them (SAMFEED).
fn feedback(session: &Session) -> Result<Derived> {
    use sam_domain::activity_details::{FeedbackKind, Record, read};
    let rows = read(session.document())?.into_iter().enumerate().filter_map(|(n, record)| match record {
        Record::Feedback { activity_id, direction, resource_id, text, .. } => {
            let who = if direction == FeedbackKind::NoteToResource { format!("To {resource_id}") } else { resource_id };
            Some(vec![activity_id, format!("{n:06}"), who, text])
        }
        _ => None,
    }).collect();
    Ok(Derived { name: "SAMFEED".into(), fields: ["task_code", "order", "who", "text"].map(str::to_owned).to_vec(), rows })
}

/// The people of a company's server and their rights, for the reports of Administration and Security.
const PEOPLE: [&str; 3] = ["SAMUSER", "SAMRIGHT", "SAMSEAT"];

fn people(settings: &sam_domain::global_security::Settings) -> Vec<Derived> {
    use sam_domain::global_security::{GLOBAL_PRIVILEGES, NO_GLOBAL_PRIVILEGES};
    let table = |name: &str, fields: &[&str], rows: Vec<Vec<String>>| Derived { name: name.into(), fields: fields.iter().map(|f| (*f).to_owned()).collect(), rows };
    let everybody: std::collections::BTreeSet<&String> = settings.accounts.keys().chain(settings.user_obs.iter().map(|u| &u.account)).collect();
    vec![
        table("SAMUSER", &["user", "profile"], everybody.into_iter().map(|user| vec![user.clone(), settings.accounts.get(user).cloned().unwrap_or_else(|| NO_GLOBAL_PRIVILEGES.into())]).collect()),
        table("SAMRIGHT", &["profile", "order", "right"], settings.profiles.iter().flat_map(|(name, profile)| {
            GLOBAL_PRIVILEGES.iter().enumerate().filter(|(_, (id, _))| profile.superuser || profile.privileges.contains(*id)).map(|(n, (_, words))| vec![name.clone(), n.to_string(), (*words).to_owned()])
        }).collect()),
        table("SAMSEAT", &["user", "place", "profile"], settings.user_obs.iter().map(|u| vec![u.account.clone(), u.obs.clone(), u.profile.clone()]).collect()),
    ]
}

/// Whether a report lists the people of a company's server, which a project by itself does not know.
pub fn lists_people(id: &str) -> bool {
    sam_exchange::compat_reports::needs(id).is_ok_and(|needs| PEOPLE.iter().any(|t| needs.tables.contains(*t)))
}

/// The tables a report needs beside the project's own.
pub(crate) fn of(session: &Session, needs: &Needs, company: Option<&sam_domain::global_security::Settings>) -> Result<Vec<Derived>> {
    let mut out = Vec::new();
    if PEOPLE.iter().any(|t| needs.tables.contains(*t)) {
        out.extend(people(company.ok_or("This report lists the people of a company's server and their rights. Open a shared project first.")?));
    }
    if needs.tables.contains("SAMFEED") { out.push(feedback(session)?); }
    if needs.tables.contains("SAMACT") { out.push(activities(session)?); }
    if needs.tables.contains("SAMLOAD") {
        out.push(loading(session, match needs.loading.as_deref() { Some("day") => Timescale::Day, Some("month") => Timescale::Month, _ => Timescale::Week })?);
    }
    Ok(out)
}
