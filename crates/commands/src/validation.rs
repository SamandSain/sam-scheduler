//! Document integrity is independent of the calculation profile.
use crate::{Result, name, project_identity, resource_identity};
use chrono::{Datelike, NaiveDateTime};
use sam_domain::workspace::ProjectDocument;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) fn date(value: &str) -> Result<()> {
    let parsed = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("Invalid date {value:?}; use YYYY-MM-DD HH:MM"))?;
    if !(1..=9999).contains(&parsed.year()) || parsed.format("%Y-%m-%d %H:%M").to_string() != value
    {
        return Err(format!("Invalid date {value:?}; use YYYY-MM-DD HH:MM"));
    }
    Ok(())
}
fn clock(value: &str) -> Result<u32> {
    let bytes = value.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes
.iter()
.enumerate()
.all(|(i, c)| i == 2 || c.is_ascii_digit())
    {
        return Err("Calendar times must use HH:MM".into());
    }
    let h = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
    let m = u32::from(bytes[3] - b'0') * 10 + u32::from(bytes[4] - b'0');
    if h > 24 || m > 59 || (h == 24 && m != 0) {
        return Err("Invalid calendar time".into());
    }
    Ok(h * 60 + m)
}

fn calendar_intervals(intervals: &[[String; 2]]) -> Result<()> {
    let mut end = 0;
    for interval in intervals {
        let start = clock(&interval[0])?;
        let finish = clock(&interval[1])?;
        if start < end || finish <= start {
            return Err("Calendar intervals must be ordered and must not overlap".into());
        }
        end = finish;
    }
    Ok(())
}

fn calendar_shape(cal: &sam_domain::schedule::Calendar) -> Result<()> {
    name(&cal.id)?;
    let days: BTreeSet<_> = cal.working_weekdays.iter().copied().collect();
    if days.len() != cal.working_weekdays.len() || days.iter().any(|d| !(1..=7).contains(d)) {
        return Err("Calendar weekdays must be distinct ISO weekdays 1–7".into());
    }
    for (day, intervals) in std::iter::once((&0, &cal.work_intervals)).chain(&cal.weekday_intervals) {
        // A based calendar may mark a weekday it does not work as an explicit day off.
        let day_off = intervals.is_empty() && cal.base_calendar_id.is_some();
        if *day != 0 && !cal.working_weekdays.contains(day) && !day_off {
            return Err("Weekday shifts must belong to a working weekday".into());
        }
        // Name the shifts at fault, as the calendar check native projects used before E3 did.
        calendar_intervals(intervals).map_err(|e| match day {
            0 => format!("Workweek shifts: {e}"),
            d => format!("Weekday {d} shifts: {e}"),
        })?;
    }
    if [cal.hours_per_day,cal.hours_per_week,cal.hours_per_month,cal.hours_per_year]
.contains(&sam_domain::schedule::Hours::ZERO) {
        return Err("Calendar conversion factors must be positive".into());
    }
    Ok(())
}

/// Validate an editor draft for the existing minute/rule family without
/// invoking calculation or passing it through the older whole-hour calendar.
pub(crate) fn validate_calendar_edit(cal: &sam_domain::schedule::Calendar) -> Result<()> {
    calendar_shape(cal)?;
    if cal.base_calendar_id.is_none() && !cal.working_weekdays.iter().any(|day| !cal.weekday_intervals.get(day).unwrap_or(&cal.work_intervals).is_empty()) {
        return Err("A calendar must retain working time in its week".into());
    }
    let mut dates = BTreeSet::new();
    for (index, value) in cal.exceptions.iter().enumerate() {
        let item = sam_domain::schedule::DatedCalendarOverride::read(value)
.map_err(|_| "Unrecognized calendar exception record")?;
        // Name the override by position and date, as the calendar check native projects used before E3 did
        //.
        let label = format!("Override {} ({:?})", index + 1, item.date);
        date(&format!("{} 00:00",item.date)).map_err(|e| format!("{label}: {e}"))?;
        calendar_intervals(&item.work_intervals).map_err(|e| format!("{label}: {e}"))?;
        if !dates.insert(item.date) { return Err(format!("{label}: duplicate calendar exception date")); }
    }
    Ok(())
}

/// Validate identities, shape, references and bounds, without computing dates or
/// rejecting intact inputs merely because this build cannot schedule them.
pub fn validate(doc: &ProjectDocument) -> Result<()> {
    sam_domain::resource_usage::validate_document(doc)?;
    sam_domain::shifts::validate_document(doc)?;
    sam_domain::expenses::validate(doc)?;
    sam_domain::activity_steps::validate_document(doc)?;
    sam_domain::activity_details::validate(doc)?;
    sam_domain::resource_details::validate(doc)?;
    sam_domain::resource_cost_accounts::validate(doc)?;
    sam_domain::finance::validate(doc)?;
    sam_domain::global_change::validate_document(doc)?;
    sam_domain::thresholds::validate_document(doc)?;
    sam_domain::activity_codes::validate_document(doc)?;
    sam_domain::structure_codes::validate_document(doc)?;
    sam_domain::subject_udf::validate_document(doc)?;
    sam_domain::activity_udf::validate_document(doc)?;
    sam_domain::activity_notebook::validate_document(doc)?;
    sam_domain::project_issues::validate_document(doc)?;
    sam_domain::risk::validate_document(doc)?;
    sam_domain::project_record::validate_document(doc)?;
    sam_domain::wbs_category::validate_categories(doc)?;
    sam_domain::wbs_details::validate(doc)?;
    sam_domain::calendars::validate_document(doc)?;
    if doc.schema_version != 1 {
        return Err("Unsupported SAM project format version".into());
    }
    let input = &doc.input;
    for resource in &doc.resource_directory {
        if let Some(sheet) = &resource.mspdi_rates {
            let (flat, dated) = sheet.sam_prices(resource.resource_type)?;
            if flat != resource.flat_price_per_hour || dated != resource.dated_prices {
                return Err(format!("Resource {}: update the Microsoft Project rate sheet and calculated price inputs together", resource.id));
            }
        }
    }
    sam_engine::validate_cost_inputs(input, &doc.resource_directory)?;
    // A Microsoft Project or SDEF import keeps SAM's typed projection, not a source, so its resources may carry
    // prices and capacity (X11: an MPX file's Standard Rate and Max Units; XML was already exempt here).
    // An adopted project (resource_copy::adopt) holds its file's prices and actual costs typed from the file itself.
    if doc.has_compat_source()
        && !crate::resource_copy::typed_in_place(doc)
        && (doc
.resource_directory
.iter()
.any(|r| r.flat_price_per_hour.is_some() || !r.dated_prices.is_empty())
            || input
.activities
.iter()
.flat_map(|a| &a.resources)
.any(|v| v.get("actual_cost").is_some()))
    {
        return Err("Local cost inputs cannot be combined with retained source schedule".into());
    }
    crate::assignments::validate(doc)?;
    sam_domain::workspace::validate_resource_parents(&doc.resource_directory)?;
    let mut resources = BTreeSet::new();
    for resource in &doc.resource_directory {
        // X11: resource notes are plain text, held to the notebook's limits.
        if let Some(notes) = &resource.notes {
            sam_domain::workspace::check_resource_notes(notes)?;
        }
        if let Some(capacity) = &resource.capacity_units_per_hour {
            sam_domain::resource_usage::validate_capacity(capacity)?;
            if resource.resource_type == sam_domain::workspace::ResourceType::Material
                || (doc.has_compat_source() && !crate::resource_copy::typed_in_place(doc))
            {
                return Err("Capacity requires local Labor/Nonlabor resources; clear capacity before changing to Material".into());
            }
        }
        resource_identity(&resource.id)?;
        name(&resource.name)?;
        if !resources.insert(&resource.id) {
            return Err("Duplicate Resource ID".into());
        }
        if let Some(calendar_id) = &resource.calendar_id {
            if resource.resource_type == sam_domain::workspace::ResourceType::Material {
                return Err(format!(
                    "Resource {}: Material cannot have a calendar; clear its calendar before changing type",
                    resource.id
));
            }
            if input.calendar_by_id(calendar_id).is_none() {
                return Err(format!(
                    "Resource {} references unknown Calendar ID {calendar_id:?}",
                    resource.id
));
            }
        }
    }
    if !doc.activity_source_codes.is_empty() {
        if doc.source_xer.is_none() {
            return Err("Activity source identities require an attached source schedule".into());
        }
        for (current, original) in &doc.activity_source_codes {
            project_identity(current)?;
            project_identity(original)?;
            if !doc.activity_names.contains_key(current) {
                return Err("Activity provenance contains an absent current Activity ID".into());
            }
        }
    }
    for (activity, guid) in &doc.activity_guids {
        if !doc.activity_names.contains_key(activity) || guid.is_empty() || guid.len() > 256
            || guid.chars().any(char::is_control)
        {
            return Err("Activity GUID provenance has an absent activity or an invalid source value".into());
        }
    }
    if let Some(source) = &doc.source_xer {
        if source.bytes.len() > sam_exchange::project_import::MAX_SOURCE_BYTES
            || sam_domain::sha256(&source.bytes) != source.sha256
        {
            return Err("Attached source schedule failed its size/checksum check".into());
        }
        sam_exchange::TextEncoding::parse(&source.encoding)?;
    }
    if !doc.wbs_source_codes.is_empty() {
        if doc.source_xer.is_none() {
            return Err("WBS source codes require an attached source schedule".into());
        }
        let mut originals = BTreeSet::new();
        for (current, original) in &doc.wbs_source_codes {
            project_identity(current)?;
            project_identity(original)?;
            if current == original || !input.wbs.iter().any(|w| &w.id == current) || !originals.insert(original) {
                return Err("WBS source codes name an absent, unchanged or repeated WBS element".into());
            }
        }
    }
    if !doc.source_project_ids.is_empty() {
        if doc.source_xer.is_none() {
            return Err("Project source IDs require an attached source schedule".into());
        }
        let mut current = BTreeSet::new();
        for (file_id, sam_id) in &doc.source_project_ids {
            project_identity(file_id)?;
            project_identity(sam_id)?;
            if file_id == sam_id || !current.insert(sam_id) {
                return Err("Project source IDs name an unchanged or repeated project".into());
            }
        }
    }
    if doc.original_source_xer.is_some() {
        let metadata = sam_exchange::project_import::packet_metadata_for_document(doc)?;
        if !metadata.matches(&doc.interproject_relationships) {
            return Err("Interproject relationships do not match the original XER packet".into());
        }
    } else if !doc.interproject_relationships.is_empty() {
        // X9: a project of a multi-project XML keeps its links to the other projects in its retained XML part;
        // they are checked against it as the XML export checks them, in the file's own
        // Project IDs.
        let xml = match &doc.source_xer {
            Some(source) => sam_exchange::xml_import::retained_xml(source)?,
            None => None,
        };
        let Some(xml) = xml else {
            return Err("Interproject relationships require the original XER packet".into());
        };
        let file_ids: BTreeMap<&str, &str> = doc.source_project_ids.iter().map(|(file, sam)| (sam.as_str(), file.as_str())).collect();
        let mut links = doc.interproject_relationships.clone();
        for link in &mut links {
            for endpoint in [&mut link.predecessor, &mut link.successor] {
                if let Some(file) = file_ids.get(endpoint.project.as_str()) {
                    endpoint.project = (*file).to_owned();
                }
            }
        }
        sam_exchange::xml_import::packet::check_links(&xml, &links)?;
    }
    let compat_rules = crate::uses_compat_rules(doc);
    // No count of WBS nodes, activities or relationships is a limit: the project data
    // byte limit below and the memory import checks (`sam_domain::capacity`) bound a project.
    if input.wbs.is_empty() {
        return Err("A project needs at least one WBS node".into());
    }
    project_identity(&input.project.id)?;
    name(&doc.name)?;
    name(&input.case_id)?;
    name(&input.origin)?;
    // A project imported from an XER with neither a Planned Start nor a Data Date keeps both blank: The 25.12 release schedules it
    // with every date blank (xf-no-project-dates), and the calculation does the same (sam_engine compat mod).
    // Only a project that holds its imported file is exempt (F37-1); a SAM-made project needs both dates.
    if !(doc.source_xer.is_some() && input.project.planned_start.trim().is_empty() && input.project.data_date.trim().is_empty()) {
        date(&input.project.planned_start)?;
        date(&input.project.data_date)?;
    }
    if let Some(d) = &input.project.must_finish_by {
        date(d)?;
    }
    let mut calendar_ids = BTreeSet::new();
    for cal in input.calendars() {
        name(&cal.id)?;
        if !calendar_ids.insert(cal.id.as_str()) {
            return Err("Duplicate Calendar ID".into());
        }
        calendar_shape(cal)?;
    }
    if input.wbs.iter().filter(|w| w.parent.is_none()).count() != 1 {
        return Err("A project must have exactly one root WBS".into());
    }
    let parents: BTreeMap<_, _> = input
.wbs
.iter()
.map(|w| (w.id.as_str(), w.parent.as_deref()))
.collect();
    let tasks: BTreeSet<_> = input.activities.iter().map(|a| a.id.as_str()).collect();
    if parents.len() != input.wbs.len() || tasks.len() != input.activities.len() {
        return Err("Duplicate WBS or activity ID".into());
    }
    for finish in doc.activity_planned_finishes.values() {
        date(finish)?;
    }
    if parents.keys().copied().collect::<BTreeSet<_>>()
        != doc.wbs_names.keys().map(String::as_str).collect()
        || tasks != doc.activity_names.keys().map(String::as_str).collect()
    {
        return Err(
            "Every activity/WBS must have one matching name; unknown names cannot be discarded"
.into(),
);
    }
    for (id, n) in doc.wbs_names.iter().chain(doc.activity_names.iter()) {
        let label: String = id.chars().take(64).collect();
        project_identity(id).map_err(|e| format!("WBS/activity {label:?}: {e}"))?;
        name(n).map_err(|e| format!("WBS/activity {label:?}: {e}"))?;
    }
    for w in &input.wbs {
        let mut cursor = Some(w.id.as_str());
        let mut depth = 0;
        while let Some(id) = cursor {
            depth += 1;
            if depth > 128 {
                return Err("WBS contains a cycle or exceeds 128 hierarchy levels".into());
            }
            cursor = *parents.get(id).ok_or("Unknown WBS parent")?;
        }
    }
    for a in &input.activities {
        if compat_rules {
            let shape = if doc.native_compat == Some(sam_domain::workspace::NativeCompat::Converted) {
                sam_engine::compat::validate_activity_dates(a)
            } else {
                sam_engine::compat::validate_activity_admission(a)
            };
            shape.map_err(|e| format!("Activity {}: {e}", a.id))?;
        } else if a.remaining_duration_hours.is_some() && doc.source_xer.is_none() {
            sam_engine::compat::validate_activity_dates(a).map_err(|e| format!("Activity {}: {e}", a.id))?;
        }
        if !parents.contains_key(a.wbs.as_str()) || !calendar_ids.contains(a.calendar.as_str()) {
            return Err(format!(
                "Activity {} references an unknown WBS or calendar",
                a.id
));
        }
        for value in [
            &a.activity_type,
            &a.status,
            &a.duration_type,
            &a.percent_complete_type,
        ] {
            name(value)?;
        }
        for value in [
            &a.actual_start,
            &a.actual_finish,
            &a.expected_finish,
            &a.suspend_date,
            &a.resume_date,
            &a.external_early_start,
            &a.external_late_finish,
        ]
.into_iter()
.flatten()
        {
            date(value)?;
        }
    }
    let mut degree: BTreeMap<_, usize> = tasks.iter().map(|id| (*id, 0)).collect();
    for relationship in &doc.interproject_relationships {
        for end in [&relationship.predecessor, &relationship.successor] {
            if end.project == input.project.id && !tasks.contains(end.activity.as_str()) {
                return Err(format!("Activity {} is used by an interproject relationship", end.activity));
            }
        }
    }
    let mut edges: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut keys = BTreeSet::new();
    let mut allows_parallel_links = false;
    for r in &input.relationships {
        name(&r.relationship_type)?;
        if !tasks.contains(r.predecessor.as_str())
            || !tasks.contains(r.successor.as_str())
            || r.predecessor == r.successor
        {
            return Err(
                "Relationship has an unknown endpoint or links an activity to itself".into(),
);
        }
        if !allows_parallel_links && !keys.insert((&r.predecessor, &r.successor)) {
            allows_parallel_links = compat_rules && doc.source_xer.as_ref()
.is_some_and(|source| sam_exchange::xml_import::refuse_xer_export(source).is_ok());
            if !allows_parallel_links {
                return Err("Duplicate relationship".into());
            }
        }
        *degree
.get_mut(r.successor.as_str())
.ok_or("Unknown successor")? += 1;
        edges.entry(&r.predecessor).or_default().push(&r.successor);
    }
    let mut ready: VecDeque<_> = degree
.iter()
.filter(|(_, d)| **d == 0)
.map(|(id, _)| *id)
.collect();
    let mut visited = 0;
    while let Some(id) = ready.pop_front() {
        visited += 1;
        if let Some(next) = edges.get(id) {
            for to in next {
                let d = degree.get_mut(to).ok_or("Unknown successor")?;
                *d -= 1;
                if *d == 0 {
                    ready.push_back(*to);
                }
            }
        }
    }
    // The standard behaviour imports a file whose relationships loop and reports the loop when it schedules (Schedule Log, Errors:
    // "Activities that have invalid relationship loops"), so a project read from a file keeps them and Schedule
    // refuses with the loop list (`schedule_log::relationship_loops`; real-cca-16146 holds seven). Editing in SAM still
    // refuses a loop it would create.
    if visited != tasks.len() && doc.source_xer.is_none() {
        return Err("Relationships contain a cycle".into());
    }
    let s = &doc.settings;
    if s.default_project != input.project.id {
        return Err("Default project must reference this project".into());
    }
    for value in [
        &s.origin,
        &s.progress_mode,
        &s.start_to_start_lag_from,
        &s.critical_method,
        &s.float_end_date,
        &s.total_float_method,
        &s.lag_calendar,
    ] {
        name(value)?;
    }
    use sam_domain::workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB};
    if crate::json(doc)?.len().saturating_sub(doc.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
        return Err(format!("Project data exceeds the {MAX_PROJECT_DATA_MIB} MiB document limit"));
    }
    if compat_rules && sam_domain::resource_distribution::present(&doc.input)
        && !(doc.native_compat == Some(sam_domain::workspace::NativeCompat::Converted)
            && sam_domain::resource_distribution::manual_present(&doc.input))
    {
        sam_engine::resource_distribution_report(doc)?;
    }
    Ok(())
}
