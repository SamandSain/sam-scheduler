//! Thresholds (THRSPARM / PROJTHRS) of an imported project.
//! Each threshold row is typed as `XER-<thresh_id>` on the WBS element its row names, its parameter read from the
//! THRSPARM name (a duration parameter in hours: The standard behaviour stores its bounds in hours), its bounds as SAM's canonical text.
//! The XER export writes it under the file's own number and only the cells an edit changed (`source_family_rows`); a new
//! threshold adds its THRSPARM row when the file lacks the parameter. A row SAM cannot hold (an unknown parameter, no
//! WBS element of the project, bounds that are not a lower below an upper) stays as the file has it.
use super::{Family, Patch};
use sam_domain::project_issues::IssuePriority;
use sam_domain::thresholds::{Detail, Parameter, Status, Threshold, Window};
use sam_domain::workspace::ProjectDocument;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "thresholds", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.thresholds.is_empty()
}

/// The standard parameter name as SAM's parameter (the hours form of a duration parameter).
fn parameter_of(name: &str) -> Option<Parameter> {
    let name = name.trim().to_ascii_lowercase();
    // The index names come before the plain ones: "Cost Variance Index" must not read as "Cost Variance".
    [
        ("accounting variance", Parameter::AccountingVariance),
        ("cost % of planned", Parameter::CostPercentOfPlanned),
        ("cost performance index", Parameter::CostPerformanceIndex),
        ("cost variance index", Parameter::CostVarianceIndex),
        ("cost variance", Parameter::CostVariance),
        ("duration % of original", Parameter::DurationPercentOfOriginal),
        ("finish date variance", Parameter::FinishVarianceHours),
        ("free float", Parameter::FreeFloatHours),
        ("schedule performance index", Parameter::SchedulePerformanceIndex),
        ("schedule variance index", Parameter::ScheduleVarianceIndex),
        ("schedule variance", Parameter::ScheduleVariance),
        ("start date variance", Parameter::StartVarianceHours),
        ("total float", Parameter::TotalFloatHours),
        ("variance at completion", Parameter::VarianceAtCompletion),
    ]
.into_iter()
.find(|(prefix, _)| name.starts_with(prefix))
.map(|(_, parameter)| parameter)
}

/// A bound cell as SAM's canonical text for the parameter's unit; None when it is blank or not representable.
fn bound_text(parameter: Parameter, cell: &str) -> Option<String> {
    use sam_domain::thresholds::{Frac, Unit};
    let text = cell.trim();
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let canonical = format!(
        "{}{}{}{}",
        if negative && !(whole.is_empty() && fraction.is_empty()) { "-" } else { "" },
        if whole.is_empty() { "0" } else { whole },
        if fraction.is_empty() { "" } else { "." },
        fraction
);
    let unit = parameter.unit();
    if unit == Unit::Hours {
        let hours = Frac::parse_decimal(&canonical, 4)?;
        let minutes = hours.times(60)?;
        (minutes.d == 1).then(|| sam_domain::work_time::format_minutes(minutes.n as i64))
    } else {
        Frac::parse_decimal(&canonical, unit.places())?;
        Some(canonical)
    }
}

/// The project's WBS element of each file `wbs_id`: by the code its path gives (with or without the root's), or its short
/// name, read through the file's own codes (`wbs_source_codes`).
fn wbs_of(doc: &ProjectDocument, rows: &[sam_exchange::source_families::Row]) -> BTreeMap<String, String> {
    use sam_exchange::source_families::cell;
    let own: BTreeMap<&str, &str> = doc.input.wbs.iter().map(|w| (doc.wbs_source_code(&w.id), w.id.as_str())).collect();
    let by_id: BTreeMap<&str, &sam_exchange::source_families::Row> = rows.iter().map(|r| (cell(r, "wbs_id"), r)).collect();
    let mut out = BTreeMap::new();
    for row in rows {
        let mut path = Vec::new();
        let mut cursor = Some(row);
        while let Some(r) = cursor {
            path.push(cell(r, "wbs_short_name"));
            cursor = by_id.get(cell(r, "parent_wbs_id")).copied().filter(|p| cell(p, "wbs_id") != cell(r, "wbs_id") && path.len() < 64);
        }
        path.reverse();
        let with_root = path.join(".");
        let without_root = path.get(1..).map(|p| p.join(".")).unwrap_or_default();
        let found = [with_root.as_str(), without_root.as_str(), cell(row, "wbs_short_name")].into_iter().find_map(|code| own.get(code).copied());
        if let Some(id) = found {
            out.insert(cell(row, "wbs_id").to_owned(), id.to_owned());
        }
    }
    out
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    use sam_exchange::source_families::{cell, read};
    let source = doc.source_xer.as_ref()?;
    let file = read(source, doc.source_project_code(), &["PROJTHRS", "THRSPARM", "PROJWBS"]).ok()?;
    let parameters: BTreeMap<&str, Parameter> = file.rows("THRSPARM").iter()
.filter_map(|r| Some((cell(r, "thresh_parm_id"), parameter_of(cell(r, "thresh_parm_name"))?)))
.collect();
    let wbs = wbs_of(doc, file.rows("PROJWBS"));
    let mut records = Vec::new();
    for row in file.rows("PROJTHRS") {
        let number = cell(row, "thresh_id").trim();
        let (Some(&parameter), Some(wbs_id)) = (parameters.get(cell(row, "thresh_parm_id")), wbs.get(cell(row, "wbs_id"))) else { continue };
        if number.parse::<usize>().is_err() {
            continue;
        }
        let priority = cell(row, "priority_type").to_ascii_lowercase();
        let window = Window {
            from: Some(cell(row, "window_start").trim().to_owned()).filter(|t| !t.is_empty()),
            to: Some(cell(row, "window_end").trim().to_owned()).filter(|t| !t.is_empty()),
        };
        let threshold = Threshold {
            id: format!("XER-{number}"),
            parameter: parameter.name().to_owned(),
            lower: bound_text(parameter, cell(row, "lo_parm_value")),
            upper: bound_text(parameter, cell(row, "hi_parm_value")),
            detail: if cell(row, "thresh_type").to_ascii_lowercase().contains("wbs") { Detail::Wbs } else { Detail::Activity },
            wbs_id: wbs_id.clone(),
            status: if cell(row, "status_code").to_ascii_lowercase().contains("disable") { Status::Disabled } else { Status::Enabled },
            priority: if priority.contains("high") || priority.contains("top") {
                IssuePriority::High
            } else if priority.contains("low") {
                IssuePriority::Low
            } else {
                IssuePriority::Normal
            },
            owner_resource_id: None,
            window: ((window.from.is_some() || window.to.is_some()) && window.validate().is_ok()).then_some(window),
            tracking_layout: None,
            responsible_user: None,
        };
        if threshold.validate().is_ok() {
            if let Ok(value) = sam_domain::thresholds::write_record(&sam_domain::thresholds::Record::Threshold(threshold)) {
                records.push(value);
            }
        }
    }
    if records.is_empty() {
        return None;
    }
    Some(Arc::new(move |doc: &mut ProjectDocument| doc.thresholds = records.clone()))
}
