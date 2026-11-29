//! Read-only CPP export datasets. See the Professional 25 CPP data map, pp. 5–25.
mod assignments;
mod mapping;
#[cfg(test)]
mod tests;

use sam_domain::{
    ActivityResult,
    cpp::{Field, Template},
    schedule::{Activity, Calendar, DatedCalendarOverride},
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Write},
};

pub use mapping::{Candidate, auto_map, candidates};
type Row = Map<String, Value>;

pub struct Input<'a> {
    pub document: &'a ProjectDocument,
    pub calculation: &'a CalculatedSchedule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub datasets: BTreeMap<String, usize>,
    pub assignment_inputs: usize,
    pub assignment_groups: usize,
    pub combined_groups: usize,
    pub code_path_mappings: usize,
    pub notices: Vec<String>,
    pub sha256: String,
    pub bytes: usize,
}

pub struct Package {
    pub bytes: Vec<u8>,
    pub report: Report,
}

pub const DATASETS: [&str; 6] = [
    "DS04_schedule",
    "DS05_schedule_logic",
    "DS06_schedule_resources",
    "DS18_schedule_EU",
    "DS19_schedule_calendar_std",
    "DS20_schedule_calendar_exception",
];

fn number(value: &str) -> Result<Value, String> {
    let negative = value.starts_with('-');
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    let known = crate::resource_import::DecimalText::parse(unsigned)?;
    let (whole, fraction) = known
.as_str()
.split_once('.')
.unwrap_or((known.as_str(), ""));
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let sign = if negative && (!whole.is_empty() || !fraction.is_empty()) {
        "-"
    } else {
        ""
    };
    let whole = if whole.is_empty() { "0" } else { whole };
    let canonical = if fraction.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    };
    let parsed: serde_json::Number = serde_json::from_str(&canonical)
.map_err(|_| format!("CPP cannot represent number {value:?}"))?;
    if fraction.len() + whole.len() > 15 && !parsed.is_i64() && !parsed.is_u64() {
        return Err(format!("CPP cannot preserve precision for {value:?}"));
    }
    Ok(Value::Number(parsed))
}

fn day(value: &str) -> Result<&str, String> {
    let day = value
.get(..10)
.ok_or_else(|| format!("Invalid CPP source date {value:?}"))?;
    sam_domain::cpp::check_date(day)?;
    Ok(day)
}

fn optional_day(value: Option<&str>) -> Result<Value, String> {
    Ok(value
.filter(|v| !v.is_empty())
.map(day)
.transpose()?
.map_or(Value::Null, Value::from))
}

fn base(template: &Template, doc: &ProjectDocument, kind: &str, task: &str) -> Row {
    Row::from_iter([
        ("PARSID".into(), json!(template.parsid)),
        ("CPP_status_date".into(), json!(template.status_date)),
        ("schedule_type".into(), json!(kind)),
        ("task_ID".into(), json!(task)),
        ("subproject_ID".into(), json!(doc.input.project.id)),
    ])
}

fn result<'a>(row: &'a ActivityResult, key: &str) -> Option<&'a str> {
    row.values.get(key).map(String::as_str)
}

fn days(minutes: i64, minutes_per_day: i64) -> Result<Value, String> {
    if minutes_per_day <= 0 {
        return Err("CPP day conversion requires a positive calendar hours per day".into());
    }
    let value = minutes as f64 / minutes_per_day as f64;
    serde_json::Number::from_f64(value)
.map(Value::Number)
.ok_or("CPP day conversion overflow".into())
}

fn task(
    template: &Template,
    doc: &ProjectDocument,
    activity: &Activity,
    calculated: &ActivityResult,
    kind: &str,
    mapped: &mapping::Projection<'_>,
    calendars: (&Calendar, &Calendar),
    risk_ids: Option<&String>,
) -> Result<(Row, Row), String> {
    let (activity_calendar, effective_calendar) = calendars;
    let mut schedule = base(template, doc, kind, &activity.id);
    let mut uncertainty = schedule.clone();
    let milestone = matches!(
        activity.activity_type.as_str(),
        "start_milestone" | "finish_milestone"
);
    schedule.extend([
        ("$schema".into(), json!("urn:sam:cpp:ds04:1")),
        ("revision".into(), json!(template.export_revision)),
        ("type".into(), json!(if milestone { "M" } else { "A" })),
        ("calendar_name".into(), json!(effective_calendar.id)),
        ("PC_type".into(), json!(activity.percent_complete_type)),
        (
            "driving_path".into(),
            json!(result(calculated, "sam_longest_path_v1").filter(|v| matches!(*v, "Y" | "N"))),
),
    ]);
    for (key, source) in [
        ("ES_date", "early_start_date"),
        ("EF_date", "early_end_date"),
        ("LS_date", "late_start_date"),
        ("LF_date", "late_end_date"),
    ] {
        schedule.insert(key.into(), optional_day(result(calculated, source))?);
    }
    schedule.insert(
        "AS_date".into(),
        optional_day(activity.actual_start.as_deref())?,
);
    schedule.insert(
        "AF_date".into(),
        optional_day(activity.actual_finish.as_deref())?,
);
    let duration_scale = i64::from(activity_calendar.hours_per_day.minutes());
    schedule.insert(
        "duration_original_days".into(),
        days(i64::from(activity.duration_hours.minutes()), duration_scale)?,
);
    let remaining = match activity.status.as_str() {
        "completed" => 0,
        _ => activity
.remaining_duration_hours
.unwrap_or(activity.duration_hours)
.minutes(),
    };
    schedule.insert(
        "duration_remaining_days".into(),
        days(i64::from(remaining), duration_scale)?,
);
    let actual = match &activity.actual_start {
        Some(start) => sam_engine::compat::actual_duration_minutes(
            activity_calendar,
            start,
            activity
.actual_finish
.as_deref()
.unwrap_or(&doc.input.project.data_date),
)?,
        None => 0,
    };
    schedule.insert("duration_actual_days".into(), days(actual, duration_scale)?);
    for (column, source) in [
        ("float_free_days", "free_float_hr_cnt"),
        ("float_total_days", "total_float_hr_cnt"),
    ] {
        // An activity with no float (a Level of Effort or WBS Summary) has an empty cell: null in the dataset.
        let value = result(calculated, source)
.filter(|v| !v.is_empty())
.map(sam_domain::work_time::parse_minutes)
.transpose()?;
        schedule.insert(
            column.into(),
            value
.map(|v| days(v, duration_scale))
.transpose()?
.unwrap_or(Value::Null),
);
    }
    let physical = activity
.physical_percent_complete
.as_deref()
.unwrap_or("0")
.parse::<f64>()
.map_err(|_| "Invalid physical percent complete")?;
    schedule.insert("PC_physical".into(), json!((physical).round() / 100.0));
    let duration_fraction = match activity.status.as_str() {
        "completed" => 1.0,
        "not_started" => 0.0,
        _ if activity.duration_hours.minutes() == 0 => 0.0,
        _ => {
            (100.0 * f64::from(activity.duration_hours.minutes().saturating_sub(remaining))
                / f64::from(activity.duration_hours.minutes()))
.round()
                / 100.0
        }
    };
    schedule.insert("PC_duration".into(), json!(duration_fraction));
    let [constraint, when, _, _] = crate::project_export::constraints::columns(activity)?;
    if constraint == "CS_ALAP" {
        return Err(format!(
            "CPP has no documented constraint value for ALAP on {}",
            activity.id
));
    }
    schedule.insert(
        "constraint_type".into(),
        json!(if constraint.is_empty() {
            "NA"
        } else {
            &constraint
        }),
);
    schedule.insert("constraint_date".into(), optional_day(Some(&when))?);
    schedule.insert("risk_ID".into(), json!(risk_ids));
    for field in Field::ALL.iter().copied().filter(|f| *f != Field::Eoc) {
        let value = mapped
.value(activity, field)?
.filter(|v| !v.trim().is_empty());
        if matches!(field, Field::Description | Field::WbsId | Field::Cam) && value.is_none() {
            return Err(format!(
                "Activity {} has no value mapped to {}",
                activity.id,
                field.column()
));
        }
        if matches!(field, Field::RmtId | Field::HdvCiId)
            && value.as_ref().is_some_and(|s| s.chars().count() > 50)
        {
            return Err(format!(
                "Activity {} has more than 50 characters in {}",
                activity.id,
                field.column()
));
        }
        if field == Field::RmtId && risk_ids.is_some() && value.is_some() {
            return Err(format!(
                "Activity {} has both a risk list and a mapped Risk Mitigation Task",
                activity.id
));
        }
        let value = match field {
            Field::Cam
                if value.as_ref().is_some_and(|name| {
                    !(2..=3).contains(&name.split_whitespace().count())
                        || !name
.bytes()
.all(|c| c.is_ascii_alphanumeric() || b" '-_".contains(&c))
                }) =>
            {
                return Err(format!(
                    "Activity {} requires a CAM name in Last First [Initial] format",
                    activity.id
));
            }
            Field::Rpg => match value.as_deref().unwrap_or("N") {
                value @ ("Y" | "N") => json!(value),
                _ => return Err(format!("Activity {} requires Y or N for RPG", activity.id)),
            },
            Field::Subtype
                if value
.as_deref()
.is_some_and(|v| !matches!(v, "SVT" | "ZBA")) =>
            {
                return Err(format!(
                    "Activity {} requires SVT, ZBA or blank for subtype",
                    activity.id
));
            }
            Field::EuMinDays | Field::EuLikelyDays | Field::EuMaxDays => {
                let val = number(value.as_deref().unwrap_or("0"))?;
                if val.as_f64().is_some_and(|n| n < 0.0) {
                    return Err(format!("Activity {} has negative uncertainty", activity.id));
                }
                val
            }
            Field::EvtJPercent => {
                let val = value
.as_deref()
.map(number)
.transpose()?
.unwrap_or(Value::Null);
                if val.as_f64().is_some_and(|n| !(0.0..=1.0).contains(&n)) {
                    return Err(format!(
                        "Activity {} has an EVT apportioned percentage outside 0–1",
                        activity.id
));
                }
                val
            }
            Field::MilestoneLevel => value
.as_deref()
.map(number)
.transpose()?
.unwrap_or(Value::Null),
            Field::Evt if milestone && value.is_none() => json!("NA"),
            Field::Evt
                if value.as_deref().is_some_and(|v| {
                    !matches!(
                        v,
                        "A" | "B"
                            | "C"
                            | "D"
                            | "E"
                            | "F"
                            | "G"
                            | "H"
                            | "J"
                            | "K"
                            | "L"
                            | "M"
                            | "N"
                            | "O"
                            | "P"
                            | "NA"
)
                }) =>
            {
                return Err(format!(
                    "Activity {} has an unknown CPP EVT value",
                    activity.id
));
            }
            _ => json!(value),
        };
        let row = if field.dataset() == "DS18" {
            &mut uncertainty
        } else {
            &mut schedule
        };
        row.insert(field.column().into(), value);
    }
    Ok((schedule, uncertainty))
}

fn shifts(row: &mut Row, prefix: &str, intervals: &[[String; 2]]) -> Result<(), String> {
    if intervals.len() > 3 {
        return Err("CPP calendar datasets support at most three shifts per day".into());
    }
    for (i, letter) in ['A', 'B', 'C'].into_iter().enumerate() {
        row.insert(
            format!("{prefix}_shift_{letter}_start_time"),
            json!(intervals.get(i).map(|s| &s[0])),
);
        row.insert(
            format!("{prefix}_shift_{letter}_stop_time"),
            json!(intervals.get(i).map(|s| &s[1])),
);
    }
    Ok(())
}

fn calendar_rows(calendar: &Calendar) -> Result<(Row, Vec<Row>), String> {
    let mut row = Row::from_iter([
        ("calendar_name".into(), json!(calendar.id)),
        (
            "hours_per_day".into(),
            number(&sam_domain::work_time::format_minutes(i64::from(
                calendar.hours_per_day.minutes(),
)))?,
),
    ]);
    for (idx, label) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
.into_iter()
.enumerate()
    {
        let day = (idx + 1) as u32;
        let intervals = calendar
.weekday_intervals
.get(&day)
.map(Vec::as_slice)
.unwrap_or_else(|| {
                if calendar.working_weekdays.contains(&day) {
                    &calendar.work_intervals
                } else {
                    &[]
                }
            });
        shifts(&mut row, &format!("std_{day:02}_{label}"), intervals)?;
    }
    let exceptions = calendar
.exceptions
.iter()
.map(|value| {
            let exception = DatedCalendarOverride::read(value).map_err(|_| {
                format!(
                    "CPP cannot interpret an exception on calendar {}",
                    calendar.id
)
            })?;
            let mut row = Row::from_iter([
                ("calendar_name".into(), json!(calendar.id)),
                ("exception_date".into(), json!(day(&exception.date)?)),
                (
                    "exception_work_day".into(),
                    json!(if exception.work_intervals.is_empty() {
                        "Y"
                    } else {
                        "N"
                    }),
),
            ]);
            shifts(&mut row, "exception", &exception.work_intervals)?;
            Ok(row)
        })
.collect::<Result<_, String>>()?;
    Ok((row, exceptions))
}

pub fn export(
    forecast: Input<'_>,
    baseline: Option<Input<'_>>,
    template: &Template,
) -> Result<Package, String> {
    template.validate()?;
    let mut datasets: [Vec<Row>; 6] = std::array::from_fn(|_| Vec::new());
    let mut calendars = BTreeMap::new();
    let (mut assignments_count, mut combined_count) = (0, 0);
    for (kind, input) in std::iter::once(("FC", forecast)).chain(baseline.map(|b| ("BL", b))) {
        let doc = input.document;
        if doc.input.activities.is_empty() {
            return Err(format!(
                "CPP schedule {} has no activities",
                doc.input.project.id
));
        }
        if !doc.interproject_relationships.is_empty() {
            return Err("CPP external relationship placeholders require a qualified peer export; no file was written".into());
        }
        let mapped = mapping::Projection::new(doc, template)?;
        let mut risks: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if !doc.project_risks.is_empty() {
            for risk in sam_domain::risk::edit_document(doc)? {
                for activity in risk.activity_ids {
                    risks.entry(activity).or_default().push(risk.id.clone());
                }
            }
        }
        let risks = risks
.into_iter()
.map(|(id, mut values)| {
                values.sort();
                let codes = values.join(";");
                if codes.chars().count() > 50 {
                    return Err(format!(
                        "Activity {id} has a CPP risk list longer than 50 characters"
));
                }
                Ok((id, codes))
            })
.collect::<Result<BTreeMap<_, _>, String>>()?;
        let local_calendars = doc.input.resolved_calendars()?;
        for cal in &local_calendars {
            let (row, exceptions) = calendar_rows(cal)?;
            if let Some(previous) =
                calendars.insert(cal.id.clone(), (row.clone(), exceptions.clone()))
            {
                if previous != (row, exceptions) {
                    return Err(format!(
                        "CPP calendar name {} describes different baseline and forecast calendars",
                        cal.id
));
                }
            }
        }
        let date_rows: BTreeMap<_, _> = input
.calculation
.activities
.iter()
.filter(|row| row.key.project == doc.input.project.id)
.map(|row| (row.key.activity.as_str(), row))
.collect();
        let activity_calendars: BTreeMap<_, _> = doc
.input
.activities
.iter()
.map(|a| {
                let cal = local_calendars
.iter()
.find(|c| c.id == a.calendar)
.ok_or_else(|| format!("CPP activity {} lacks a calendar", a.id))?;
                Ok((a.id.as_str(), cal))
            })
.collect::<Result<_, String>>()?;
        let assignments = assignments::project(&input, template)?;
        assignments_count += assignments.len();
        let grouped = assignments::group(assignments)?;
        let mut by_activity: BTreeMap<&str, Vec<&assignments::Assignment>> = BTreeMap::new();
        for group in &grouped {
            let row = &group.assignment;
            if row.resource.is_some() {
                by_activity.entry(&row.task).or_default().push(row);
            }
        }
        for activity in &doc.input.activities {
            let calculated = date_rows
.get(activity.id.as_str())
.ok_or_else(|| format!("CPP has no stored calculation for {}", activity.id))?;
            let calendar = activity_calendars[activity.id.as_str()];
            let activity_assignments = by_activity
.get(activity.id.as_str())
.map(Vec::as_slice)
.unwrap_or(&[]);
            let effective = match activity_assignments {
                [first, rest @ ..]
                    if activity.activity_type == "resource_dependent"
                        && rest.iter().all(|row| row.calendar == first.calendar) =>
                {
                    local_calendars
.iter()
.find(|cal| cal.id == first.calendar)
.ok_or("Missing CPP resource calendar")?
                }
                _ => calendar,
            };
            let (mut row, uncertainty) = task(
                template,
                doc,
                activity,
                calculated,
                kind,
                &mapped,
                (calendar, effective),
                risks.get(&activity.id),
)?;
            row.insert("PC_units".into(), unit_percent(activity_assignments)?);
            datasets[0].push(row);
            datasets[3].push(uncertainty);
        }
        let mut lags = BTreeMap::<&str, f64>::new();
        let mut predecessor_scales = BTreeMap::<&str, BTreeSet<i64>>::new();
        for rel in &doc.input.relationships {
            let mut row = base(template, doc, kind, &rel.successor);
            let cal = activity_calendars
.get(rel.predecessor.as_str())
.ok_or("CPP relationship predecessor lacks a calendar")?;
            let scale = i64::from(cal.hours_per_day.minutes());
            let lag = days(i64::from(rel.lag_hours.minutes()), scale)?;
            let value = lag.as_f64().ok_or("CPP lag is not numeric")?;
            lags.entry(&rel.successor)
.and_modify(|max| *max = max.max(value))
.or_insert(value);
            predecessor_scales
.entry(&rel.successor)
.or_default()
.insert(scale);
            row.extend([
                ("predecessor_task_ID".into(), json!(rel.predecessor)),
                ("type".into(), json!(rel.relationship_type)),
                ("lag_days".into(), lag),
            ]);
            datasets[1].push(row);
        }
        let grouped_tasks: BTreeSet<_> = grouped
.iter()
.filter(|r| r.count > 1)
.map(|r| r.assignment.task.as_str())
.collect();
        for row in datasets[1]
.iter_mut()
.filter(|r| r["schedule_type"] == kind)
        {
            if let Some(id) = row["task_ID"]
.as_str()
.filter(|id| grouped_tasks.contains(id))
            {
                let lag = json!(lags[id]);
                row.insert("lag_planned_days".into(), lag.clone());
                row.insert("lag_remaining_days".into(), lag);
            }
        }
        for grouped in grouped {
            let assignment = grouped.assignment;
            let mut row = base(template, doc, kind, &assignment.task);
            let task = assignment.task.as_str();
            for (key, minutes) in ["lag_planned_days", "lag_remaining_days"]
.into_iter()
.zip(assignment.lags)
            {
                let lag = match (minutes, predecessor_scales.get(task)) {
                    (Some(minutes), Some(scales)) => {
                        let scale = if minutes < 0 {
                            scales.last()
                        } else {
                            scales.first()
                        }
.copied()
.ok_or("Missing CPP lag calendar")?;
                        days(minutes, scale)?
                    }
                    (Some(minutes), None) => days(
                        minutes,
                        i64::from(activity_calendars[task].hours_per_day.minutes()),
)?,
                    (None, _) => json!(lags.get(task).copied().unwrap_or(0.0)),
                };
                row.insert(key.into(), lag);
            }
            row.extend(assignment.encode()?);
            datasets[2].push(row);
            combined_count += usize::from(grouped.count > 1);
        }
    }
    for (cal, exceptions) in calendars.into_values() {
        datasets[4].push(cal);
        datasets[5].extend(exceptions);
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
.compression_method(zip::CompressionMethod::Deflated)
.last_modified_time(zip::DateTime::default());
    for (name, rows) in DATASETS.iter().zip(&datasets) {
        zip.start_file(format!("{name}.json"), options)
.map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut zip, rows).map_err(|e| e.to_string())?;
        zip.write_all(b"\n").map_err(|e| e.to_string())?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    let report = Report {
        datasets: DATASETS
.into_iter()
.zip(datasets.iter().map(Vec::len))
.map(|(name, len)| (name.into(), len))
.collect(),
        assignment_inputs: assignments_count,
        assignment_groups: datasets[2].len(),
        combined_groups: combined_count,
        code_path_mappings: template
.fields
.values()
.filter(|m| {
                matches!(
                    m,
                    sam_domain::cpp::Mapping::ActivityCode {
                        full_path: true,
..
                    }
)
            })
.count(),
        notices: vec![
            "CPP package schema and formatting await a native 25.12 comparison.".into(),
            "Blank saved dollar, unit and driving-path operands remain null.".into(),
        ],
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.len(),
    };
    Ok(Package { bytes, report })
}

fn unit_percent(rows: &[&assignments::Assignment]) -> Result<Value, String> {
    let (mut actual, mut remaining, mut known) = (0.0, 0.0, false);
    for row in rows.iter().filter(|row| row.resource_type != "material") {
        let (Some(done), Some(left)) = (&row.amounts[4], &row.amounts[5]) else {
            return Ok(Value::Null);
        };
        actual += number(done)?.as_f64().ok_or("Invalid CPP actual units")?;
        remaining += number(left)?
.as_f64()
.ok_or("Invalid CPP remaining units")?;
        known = true;
    }
    if !known {
        return Ok(Value::Null);
    }
    let total = actual + remaining;
    Ok(json!(if total > 0.0 {
        (100.0 * actual / total).round() / 100.0
    } else {
        0.0
    }))
}
