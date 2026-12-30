//! Plan typed edits over the immutable retained XER, then apply reviewed dates.
use crate::{
    TextEncoding, XerDocument, project_export, project_import,
    xer_calculated::{Calculated, Cells, get, set},
    xer_overlay::{Overlay, records},
};
use sam_domain::{
    schedule::Relationship,
    sha256,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;
type Tables = BTreeMap<&'static str, Vec<Cells>>;

/// The tables whose rows an imported project's typed records are compared with the file's own typing for (E-4): an
/// assignment, a notebook topic.
use crate::source_typed::{ADDED_ONLY_TABLES, FAMILY_TABLES, RECORD_TABLES, TYPED_TABLES};

/// The document as its retained file types it, supplied by the command layer (which owns the typing): the baseline the
/// assignment edits of an imported project are compared with.
/// Takes the document as imported and the document being exported: the typing holds only what the document can hold
///, so a family the document never typed is never compared as removed.
type BaselineTyper = fn(&ProjectDocument, &ProjectDocument) -> Option<ProjectDocument>;
static BASELINE_TYPER: std::sync::OnceLock<BaselineTyper> = std::sync::OnceLock::new();
pub fn set_baseline_typer(typer: BaselineTyper) {
    let _ = BASELINE_TYPER.set(typer);
}
type Identities = BTreeMap<String, BTreeMap<String, String>>;
type IdMap = BTreeMap<String, BTreeMap<String, String>>;

pub(crate) fn unstarted_task(a: &sam_domain::schedule::Activity) -> bool {
    a.activity_type == "task_dependent"
        && a.status == "not_started"
        && a.remaining_duration_hours.unwrap_or(a.duration_hours) == a.duration_hours
        && a.external_early_start.is_none()
        && a.external_late_finish.is_none()
}

pub(crate) fn has_unlocked_zero_work_plan(task: &crate::Table, row: &[String]) -> bool {
    let value = |field| task.field(field).ok().map(|col| row[col].as_str());
    matches!(value("lock_plan_flag"), None | Some("" | "N"))
        && ["rsrc_id", "act_start_date", "act_end_date"]
.into_iter()
.all(|field| matches!(value(field), None | Some("")))
        && [
            "target_work_qty",
            "remain_work_qty",
            "act_work_qty",
            "target_equip_qty",
            "remain_equip_qty",
            "act_equip_qty",
        ]
.into_iter()
.all(|field| match value(field) {
            None | Some("") => true,
            Some(qty) => {
                let digits = qty.strip_prefix('-').unwrap_or(qty);
                digits.contains('0') && matches!(digits.trim_matches('0'), "" | ".")
            }
        })
}

/// Existing callers that do not supply enterprise OBS.
pub fn export(
    doc: &ProjectDocument,
    calc: Option<&CalculatedSchedule>,
) -> Result<project_export::Export> {
    export_with_obs(doc, calc, None)
}

pub fn export_with_obs(
    doc: &ProjectDocument,
    calc: Option<&CalculatedSchedule>,
    obs: Option<&sam_domain::obs::Directory>,
) -> Result<project_export::Export> {
    // A project scheduled with others (a group, linked or not) exports alone as the standard behaviour exports any one project: the
    // calculation holds its own activities' dates (`xer_calculated` checks each is this project's) and the Scheduled
    // Finish the group set.
    export_members(&[(doc, calc)], obs)
}

/// A packet is planned once, keeping peer and baseline records in the source.
pub(crate) fn export_members(
    members: &[(&ProjectDocument, Option<&CalculatedSchedule>)],
    obs: Option<&sam_domain::obs::Directory>,
) -> Result<project_export::Export> {
    crate::trace_phase("export_members start");
    // schemacov3: a project from XML is exported as the XER form of its projection (the standard behaviour exports any project as XER).
    if members.len() == 1
        && let Some(source) = members[0].0.source_xer.as_ref()
    {
        crate::xml_import::xer_export_guard(source)?;
        if let Some(converted) = crate::xml_import::as_xer_origin(members[0].0, true)? {
            let mut export = export_members(&[(&converted, members[0].1)], obs)?;
            export.report.warnings.push("This project came from XML. The XER carries what the XML import read into XER columns; XML elements SAM keeps only in the original XML (named in the import notes) are not in an XER. Export the XML to carry those exactly.".into());
            return Ok(export);
        }
    }
    let (first, _) = members.first().ok_or("Select at least one project")?;
    let working = first.source_xer.as_ref().ok_or("Missing source schedule")?;
    let mut archive = first.original_source_xer.as_ref().unwrap_or(working);
    let mut encoding = verify(archive)?;
    // The reading is shared with the typing of the project's assignments.
    let mut packet = XerDocument::parse_as_compat_loads_shared(&archive.bytes, encoding)?;
    // A project imported alone from a file whose other projects are reference-only (the standard behaviour imports none of
    // them and turns their relationships into external dates) is written alone, as the standard behaviour exports it after that
    // the public external-link sample (MultiprojectWithExternal) and xer-parser/test, whose the standard behaviour exports hold the imported project only).
    let alone = members.len() == 1
        && first.original_source_xer.is_some()
        && first.interproject_relationships.is_empty()
        && project_import::exported_alone(&packet.0, working);
    if alone {
        archive = working;
        encoding = verify(working)?;
        packet = XerDocument::parse_as_compat_loads_shared(&working.bytes, encoding)?;
    }
    let packet = &packet.0;
    crate::trace_phase("packet parsed");
    let mut overlay = Overlay::new(packet);
    own_blank_project_ids(&mut overlay);
    let mut warnings = BTreeSet::new();
    let mut root_code = String::new();
    let mut count = (0, 0);
    let mut seen = BTreeSet::new();
    let mut deleted = BTreeMap::<String, BTreeSet<String>>::new();
    for &(doc, calc) in members {
        let working = doc.source_xer.as_ref().ok_or("Missing source schedule")?;
        let source = if alone { working } else { doc.original_source_xer.as_ref().unwrap_or(working) };
        if source.sha256 != archive.sha256 || source.encoding != archive.encoding {
            return Err("Group members must use the same retained XER packet".into());
        }
        if !seen.insert(&doc.input.project.id) {
            return Err("The export contains the same project twice".into());
        }
        let preview = project_import::preview_source_cached(
            &working.bytes,
            verify(working)?,
            &project_import::ImportContext::from_settings(&doc.settings),
)?;
        // An unedited working source is the packet itself (same bytes, checked by SHA-256): its
        // parse is reused instead of reading the file a second time.
        let parsed;
        let active = if working.sha256 == archive.sha256 && working.encoding == archive.encoding {
            packet
        } else {
            // The working file's own encoding: a copy given an ID outside Windows-1252 is held as UTF-8 (source_names::working_bytes),
            // and reading it as the archive's Windows-1252 turned the ID's bytes into other letters.
            parsed = XerDocument::parse_as_compat_loads(working.bytes.clone(), verify(working)?)?.0;
            &parsed
        };
        crate::trace_phase("member preview_source done");
        let options = MemberPlan {
            doc,
            original: &preview.document,
            identities: &preview.report.identity_maps,
            active,
            calc: calc.map(|c| Calculated::new(doc, c).map(|mut calculated| {
                calculated.import_data_date = preview.document.input.project.data_date.trim().to_owned();
                calculated.link_planned = edited_option(doc, &preview.document, |o| o.link_budget_at_completion)
.unwrap_or_else(|| project_flag(active, &doc.input.project.id, "rem_target_link_flag") != Some(false));
                calculated.link_actuals = project_flag(active, &doc.input.project.id, "act_pct_link_flag") != Some(false);
                calculated.allow_negative_actuals = edited_option(doc, &preview.document, |o| o.allow_negative_actuals)
.unwrap_or_else(|| project_flag(active, &doc.input.project.id, "allow_neg_act_flag") == Some(true));
                // Nightlev2: the crews' calendars from the file where the document holds no resource directory.
                calculated.crews_from_file(doc, active.table("RSRC").ok(), preview.report.identity_maps.get("CALENDAR"));
                // The calculation rules and layout of the release the file came from.
                // The release the project came from (an XER's stamp, an XML's release), else the newest the standard: a project made in SAM
                // is written with an ERMHDR 22.12 for the 22.12 release to import, which says nothing about the rules it was scheduled by
                //.
                calculated.profile = profile_of(packet, &doc.settings);
                // Not-started 8-place Units/Time: rewritten by a release that does so, unless the project resets Original Duration
                // and Units to Remaining.
                let resets_to_remaining = edited_option(doc, &preview.document, |o| o.reset_original_to_remaining)
.unwrap_or_else(|| project_flag(active, &doc.input.project.id, "reset_planned_flag") == Some(true));
                calculated.rewrites_eight_places = calculated.profile.rules.rewrites_eight_places && !resets_to_remaining;
                // Not under Actual Dates: a reference case (retained logic off, progress override off) keeps the working-time Planned Finish in its
                // receipts, while every Retained Logic or Progress Override receipt has the elapsed one
                //.
                calculated.first_loe_task_id = packet.table("TASK").ok().filter(|_| doc.settings.progress_mode != "actual_dates").and_then(|t| {
                    let (kind, id) = (t.field("task_type").ok()?, t.field("task_id").ok()?);
                    let first = t.rows.iter().find(|r| r[kind] == "TT_LOE")?;
                    // the first LOE of every cx25 / fuzzin / lev-all file completes at a Schedule, plus the 22.12 q5 / a reference case / a reference case
                    // development cases): elapsed hours only where the LOE's calendar is not the project's calendar and works 10 or more
                    // hours a day; with the project's own calendar
                    // or an 8 hour one (a reference case, a reference case,
                    // fz-s5810578 A1050 2 h) the finish is working time. 12 of 12 rows with a Planned Duration and a telling shape.
                    // 1440 h) is elapsed in the standard behaviour (target end 11-07 05:30, not the working 11-09); the same-calendar rows a reference case / fz-s9432389 / a reference case are 8-9 h.
                    let loe_cal = t.field("clndr_id").ok().map(|c| first[c].clone()).unwrap_or_default();
                    let day_hours = packet.table("CALENDAR").ok().and_then(|c| {
                        let (cal, hours) = (c.field("clndr_id").ok()?, c.field("day_hr_cnt").ok()?);
                        c.rows.iter().find(|r| r[cal] == loe_cal).and_then(|r| r[hours].trim().parse::<f64>().ok())
                    }).unwrap_or(0.0);
                    (day_hours >= 10.0).then(|| first[id].clone())
                });
                calculated.driven.extend(file_driven(active, &doc.input.project.id));
                calculated.duration_agrees.extend(file_duration_agrees(active, &doc.input.project.id));
                calculated
            })).transpose()?,
            step_percent: std::sync::OnceLock::new(),
        };
        let member_root = options.apply(&mut overlay, obs, &mut deleted, &mut warnings)?;
        if root_code.is_empty() {
            root_code = member_root;
        }
        count.0 += doc.input.activities.len();
        count.1 += doc.input.relationships.len();
    }
    crate::trace_phase("members applied");
    cascade(&mut overlay, &packet, &deleted, &mut warnings)?;
    rename_unselected_projects(&mut overlay, members);
    if packet.table("PROJECT")?.rows.len() > members.len() {
        warnings.insert(
            "Unselected projects and source baselines retain their original XER dates and float."
.into(),
);
    }
    let root_id = first
.input
.wbs
.iter()
.find(|w| w.parent.is_none())
.ok_or("Missing root WBS")?
.id
.clone();
    // A calculated export is what the standard behaviour writes after Schedule: every table in the standard columns for the
    // file's release and number text. An inputs
    // export and a plain round trip keep the source's own columns and cells.
    if members.iter().all(|(_, c)| c.is_some()) {
        crate::xer_calculated::activity_code_counts(&mut overlay);
        // The 25.12 release writes its database's default financial calendar, FINTMPL "1 Calendar Y", in every export after Schedule
        //; SAM writes the table only for financial periods it holds.
        if overlay.rows("FINTMPL").is_empty() {
            let mut template = Cells::new();
            for (field, value) in [("fintmpl_id", "1"), ("fintmpl_name", "Calendar"), ("default_flag", "Y")] {
                set(&mut template, field, value);
            }
            overlay.replace("FINTMPL", vec![template]);
        }
        let profile = profile_of(packet, &first.settings);
        crate::xer_layout::conform(&mut overlay, &profile, &mut warnings);
        crate::project_import::global_data::conform_currencies(&mut overlay);
    }
    crate::trace_phase("conformed");
    let (written, written_as) = overlay.finish_as(encoding)?;
    if matches!(written_as, TextEncoding::Utf8) && matches!(encoding, TextEncoding::Windows1252) {
        warnings.insert("A name or ID in this project holds letters Windows-1252 cannot write, so the whole file is written as UTF-8 and labelled utf8 (no letter became ?). SAM reads it back to the same IDs and names; a program that reads only Windows-1252 will show those letters wrongly.".into());
    }
    let encoding = written_as;
    let bytes = compat_file_form(written);
    crate::trace_phase("overlay finished");
    let report = project_export::ExportReport {
        profile: "retained-round-trip-v2",
        encoding: match encoding {
            TextEncoding::Utf8 => "utf8",
            TextEncoding::Windows1252 => "windows1252",
        },
        sha256: sha256(&bytes),
        bytes: bytes.len(),
        activities: count.0,
        relationships: count.1,
        root_wbs_id_in_sam: root_id,
        root_wbs_code_in_xer: root_code,
        calculated_dates_included: members.iter().all(|(_, c)| c.is_some()),
        target_version: packet.header[1].clone(),
        warnings: warnings.into_iter().collect(),
    };
    Ok(project_export::Export { bytes, report })
}

/// A file of one project whose rows leave proj_id blank or out (another tool's file) is read by the importer with each
/// such row as the project's, a blank PROJECT.proj_id as 1 (project_import loading.rs `as_compat_loads`, P01). The export
/// reads its packet the same way, so the project's own rows are found and patched: before, they were kept as another
/// project's, and the export refused ("Relationship A1010 to A1020: the predecessor activity A1010 was not written to
/// the XER", corpus a reference case, an 8.3-stamped public test file) or wrote the project's options a second time (a reference case,
/// SCHEDOPTIONS without proj_id: its re-import refused two rows). xerformat2,. The cells written are the ones
/// the importer read; the standard behaviour writes proj_id on every one of these rows.
fn own_blank_project_ids(overlay: &mut Overlay<'_>) {
    let mut projects = overlay.rows("PROJECT");
    if projects.len() != 1 {
        return;
    }
    let pid = match get(&projects[0], "proj_id") {
        "" => "1".to_owned(),
        id => id.to_owned(),
    };
    if get(&projects[0], "proj_id").is_empty() && overlay.table("PROJECT").is_some_and(|t| t.field("proj_id").is_ok()) {
        set(&mut projects[0], "proj_id", &pid);
        overlay.replace("PROJECT", projects);
    }
    for &(name, fields) in project_import::PROJECT_ID_COLUMNS {
        let Some(table) = overlay.table(name) else { continue };
        let columns: Vec<&str> = fields.split_whitespace().collect();
        let blank = |column: &str| table.field(column).map_or(true, |i| table.rows.iter().any(|row| row.get(i).is_none_or(String::is_empty)));
        if table.rows.is_empty() || !columns.iter().any(|c| blank(c)) {
            continue;
        }
        let mut rows = overlay.rows(name);
        for row in &mut rows {
            for column in &columns {
                if get(row, column).is_empty() {
                    set(row, column, &pid);
                }
            }
        }
        overlay.replace(name, rows);
    }
}

/// Other projects of the file whose Project ID changed in SAM since import are written with their current IDs, and
/// their WBS node with it where the node was coded with the Project ID, as the standard behaviour shows a new Project ID everywhere
///. The exported projects already carry theirs from their working copies.
fn rename_unselected_projects(overlay: &mut Overlay<'_>, members: &[(&ProjectDocument, Option<&CalculatedSchedule>)]) {
    let renamed: BTreeMap<&str, &str> = members.iter()
.flat_map(|(doc, _)| doc.source_project_ids.iter())
.map(|(file, sam)| (file.as_str(), sam.as_str()))
.collect();
    if renamed.is_empty() {
        return;
    }
    let mut projects = overlay.rows("PROJECT");
    let mut nodes = BTreeMap::new();
    for row in &mut projects {
        let code = get(row, "proj_short_name").to_owned();
        if let Some(now) = renamed.get(code.as_str()) {
            nodes.insert(get(row, "proj_id").to_owned(), (code, (*now).to_owned()));
            set(row, "proj_short_name", now);
        }
    }
    if nodes.is_empty() {
        return;
    }
    overlay.replace("PROJECT", projects);
    let mut wbs = overlay.rows("PROJWBS");
    for row in &mut wbs {
        if get(row, "proj_node_flag") == "Y"
            && let Some((old, now)) = nodes.get(get(row, "proj_id"))
            && get(row, "wbs_short_name") == old
        {
            set(row, "wbs_short_name", now);
        }
    }
    overlay.replace("PROJWBS", wbs);
}

fn verify(source: &sam_domain::workspace::XerSource) -> Result<TextEncoding> {
    crate::xml_import::refuse_xer_export(source)?;
    if source.bytes.len() > project_import::MAX_SOURCE_BYTES
        || sha256(&source.bytes) != source.sha256
    {
        return Err("Attached source schedule failed its size or checksum check".into());
    }
    TextEncoding::parse(&source.encoding)
}

/// A Y/N column of the retained source's PROJECT row for `project` (by proj_short_name); None when absent or blank.
/// The project's activities (task_code) with a driving assignment in the file (TASKRSRC rollup_dates_flag Y, the standard Drive Activity
/// Dates), for `Calculated::driven`: a completed activity's assignments live only in the retained file, not on the activity
/// Rows the load took out for naming a resource the file does not define drive too (`XerDocument::assignment_tables`).
fn file_driven(xer: &XerDocument, project: &str) -> Vec<String> {
    let (Ok(projects), Ok(tasks)) = (xer.table("PROJECT"), xer.table("TASK")) else { return Vec::new() };
    let (Ok(name), Ok(pid)) = (projects.field("proj_short_name"), projects.field("proj_id")) else { return Vec::new() };
    let Some(proj_id) = projects.rows.iter().find(|r| r[name] == project).map(|r| r[pid].clone()) else { return Vec::new() };
    let (Ok(tid), Ok(tproj), Ok(code)) = (tasks.field("task_id"), tasks.field("proj_id"), tasks.field("task_code")) else { return Vec::new() };
    let codes: BTreeMap<&str, &str> = tasks.rows.iter().filter(|r| r[tproj] == proj_id).map(|r| (r[tid].as_str(), r[code].as_str())).collect();
    let mut out = Vec::new();
    for rows in xer.assignment_tables() {
        let (Ok(rtask), Ok(flag)) = (rows.field("task_id"), rows.field("rollup_dates_flag")) else { continue };
        out.extend(rows.rows.iter().filter(|r| r[flag] == "Y").filter_map(|r| codes.get(r[rtask].as_str()).map(|c| (*c).to_owned())));
    }
    out
}

/// The project's activities (task_code) whose driving assignment in the file holds the activity's own Planned Duration (TASKRSRC
/// target_qty in hours equals TASK target_drtn_hr_cnt), for `Calculated::duration_agrees`: a completed activity's assignments live
/// only in the retained file, not on the activity, so the document cannot tell (MG29 A3030: 32 units for 32 h over a two-day
/// Planned span, whose duration a calculated export must keep).
fn file_duration_agrees(xer: &XerDocument, project: &str) -> Vec<String> {
    let (Ok(projects), Ok(tasks)) = (xer.table("PROJECT"), xer.table("TASK")) else { return Vec::new() };
    let (Ok(name), Ok(pid)) = (projects.field("proj_short_name"), projects.field("proj_id")) else { return Vec::new() };
    let Some(proj_id) = projects.rows.iter().find(|r| r[name] == project).map(|r| r[pid].clone()) else { return Vec::new() };
    let (Ok(tid), Ok(tproj), Ok(code), Ok(planned)) =
        (tasks.field("task_id"), tasks.field("proj_id"), tasks.field("task_code"), tasks.field("target_drtn_hr_cnt")) else { return Vec::new() };
    let minutes = |text: &str| text.trim().parse::<f64>().ok().filter(|h| h.is_finite() && *h > 0.0).map(|h| (h * 60.0).round() as i64);
    let by_task: BTreeMap<&str, (&str, Option<i64>)> = tasks.rows.iter().filter(|r| r[tproj] == proj_id)
.map(|r| (r[tid].as_str(), (r[code].as_str(), minutes(&r[planned])))).collect();
    let mut out = Vec::new();
    for rows in xer.assignment_tables() {
        let (Ok(rtask), Ok(flag), Ok(units)) = (rows.field("task_id"), rows.field("rollup_dates_flag"), rows.field("target_qty")) else { continue };
        out.extend(rows.rows.iter().filter(|r| r[flag] == "Y").filter_map(|r| {
            let (task_code, task_minutes) = by_task.get(r[rtask].as_str())?;
            (minutes(&r[units]) == *task_minutes && task_minutes.is_some()).then(|| (*task_code).to_owned())
        }));
    }
    out
}

fn project_flag(xer: &XerDocument, project: &str, column: &str) -> Option<bool> {
    let table = xer.table("PROJECT").ok()?;
    let (name, field) = (table.field("proj_short_name").ok()?, table.field(column).ok()?);
    let row = table.rows.iter().find(|row| row[name] == project)?;
    match row[field].as_str() {
        "Y" => Some(true),
        "N" => Some(false),
        _ => None,
    }
}

/// A project setting the user changed in Project Details after the file was read: the edited value, so the
/// calculation follows it; None when the record still holds what the file gave, and the file's own column decides.
fn edited_option(
    doc: &ProjectDocument,
    original: &ProjectDocument,
    get: impl Fn(&sam_domain::project_options::ProjectOptions) -> bool,
) -> Option<bool> {
    // responsible-manager maps, twice each time).
    let options = |doc: &ProjectDocument| match &doc.project_record {
        Some(record) => get(&record.options),
        None => get(&sam_domain::project_record::ProjectRecord::default().options),
    };
    let (now, was) = (options(doc), options(original));
    (now != was).then_some(now)
}

struct MemberPlan<'a> {
    doc: &'a ProjectDocument,
    original: &'a ProjectDocument,
    identities: &'a Identities,
    active: &'a XerDocument,
    calc: Option<Calculated<'a>>,
    /// `step_percent`, worked out on first use.
    step_percent: std::sync::OnceLock<bool>,
}

const CORE: &[(&str, &str, &str)] = &[
    ("PROJECT", "proj_id", "proj_short_name"),
    ("CALENDAR", "clndr_id", "clndr_name"),
    ("SCHEDOPTIONS", "proj_id", ""),
    ("PROJWBS", "wbs_id", ""),
    ("TASK", "task_id", "task_code"),
];

impl MemberPlan<'_> {
    fn project(&self) -> Result<&str> {
        self.identities
.get("PROJECT")
.and_then(|m| m.keys().next())
.map(String::as_str)
.ok_or_else(|| "Missing source project identity".into())
    }

    /// Assignment quantities, rates and costs derive from the duration. Where the source has assignment rows
    /// SAM does not model for an activity, rewriting its duration would leave them stale, so nothing is written.
    fn require_assignment_safe_durations(&self) -> Result<()> {
        let Ok(assignments) = self.active.table("TASKRSRC") else {
            return Ok(());
        };
        let column = assignments.field("task_id")?;
        let tasks = self.identities.get("TASK");
        let assigned: BTreeSet<&str> = assignments
.rows
.iter()
.filter_map(|row| tasks.and_then(|map| map.get(&row[column])).map(String::as_str))
.collect();
        // The first original activity of each ID, by map rather than a scan per activity.
        let mut originals = BTreeMap::new();
        if !assigned.is_empty() {
            for o in &self.original.input.activities {
                originals.entry(o.id.as_str()).or_insert(o);
            }
        }
        for a in &self.doc.input.activities {
            let source_code = self.doc.activity_source_codes.get(&a.id).unwrap_or(&a.id);
            if !a.resources.is_empty() || !assigned.contains(source_code.as_str()) {
                continue;
            }
            let Some(old) = originals.get(source_code.as_str()) else {
                continue;
            };
            // A calculated export writes the assignments' units from the activity's progress (`progress_to_row`).
            if self.calc.is_none() && (a.duration_hours != old.duration_hours || a.remaining_duration_hours != old.remaining_duration_hours) {
                return Err(format!(
                    "{}: this activity has resource assignments in the source file, which SAM keeps unchanged but cannot recalculate. Changing its duration would leave their quantities and costs inconsistent, so nothing was written. Export the original XER or save the SAM project.",
                    a.id
));
            }
        }
        Ok(())
    }

    fn projection(
        &self,
        doc: &ProjectDocument,
        obs: Option<&sam_domain::obs::Directory>,
        warnings: &mut BTreeSet<String>,
) -> Result<Tables> {
        let date = doc
.input
.project
.data_date
.get(..10)
            // A project with no Planned Start and no Data Date (the 25.12 release xf-no-project-dates) has none to project.
.or_else(|| doc.input.project.data_date.trim().is_empty().then_some(""))
.ok_or("Project Data Date has no date")?;
        let currency = self
.active
.header
.get(8)
.map(String::as_str)
.filter(|c| !c.is_empty())
.unwrap_or("USD");
        // projects the file's own values, read afresh, so its export leaves those cells as the file has them.
        let fallback = (doc.wbs_details.is_none() && !std::ptr::eq(doc, self.original))
.then(|| self.original.wbs_details.as_ref())
.flatten()
.map(|file| sam_domain::wbs_details::in_current_codes(doc, file));
        let techniques_fallback = (!sam_domain::finance::has_techniques(doc) && !std::ptr::eq(doc, self.original))
.then(|| sam_domain::finance::techniques(self.original).ok())
.flatten()
.map(|file| sam_domain::finance::techniques_in_current_codes(doc, &file));
        let history_fallback = (!std::ptr::eq(doc, self.original)
            && sam_domain::top_down::read(doc).is_ok_and(|store| store.history.is_empty()))
.then(|| sam_domain::top_down::read(self.original).ok())
.flatten()
.map(|file| {
                file.history
.into_iter()
.filter_map(|mut h| {
                        let current = doc.input.wbs.iter().find(|w| doc.wbs_source_code(&w.id) == h.input.scope_wbs)?;
                        h.input.scope_wbs.clone_from(&current.id);
                        Some(h)
                    })
.collect::<Vec<_>>()
            });
        Ok(project_export::retained_rows(doc, date, currency, obs, fallback.as_ref(), techniques_fallback.as_ref(), history_fallback.as_deref())?
.into_iter()
.filter(|(table, _)| !matches!(*table, "TASKFIN" | "TRSRCFIN"))
.filter_map(|(table, projected)| match projected {
                Ok(rows) => Some((table, records(rows))),
                Err(reason) => {
                    warnings.insert(format!("{table}: {reason}"));
                    None
                }
            })
.collect())
    }

    fn apply(
        &self,
        overlay: &mut Overlay<'_>,
        obs: Option<&sam_domain::obs::Directory>,
        deleted: &mut BTreeMap<String, BTreeSet<String>>,
        warnings: &mut BTreeSet<String>,
) -> Result<String> {
        let pid = self.project()?;
        self.require_assignment_safe_durations()?;
        crate::trace_phase("apply start");
        let mut before = self.projection(self.original, None, warnings)?;
        crate::trace_phase("projection original");
        let mut after = self.projection(self.doc, obs, warnings)?;
        crate::trace_phase("projection doc");
        // Without the activity rows every relationship would look orphaned; refuse with the
        // reason the activities could not be written instead.
        if !before.contains_key("TASK") || !after.contains_key("TASK") {
            let reason = warnings.iter().find(|w| w.starts_with("TASK: ")).map_or("unknown reason", String::as_str);
            return Err(format!("The activities cannot be written to XER: {reason}"));
        }
        // the resource tables cannot be projected the export is refused with the reason, never left without the edit.
        if self.doc.source_xer.is_some() && self.original.resource_directory.is_empty() && !self.doc.resource_directory.is_empty()
            && !after.contains_key("TASKRSRC")
        {
            let reason = warnings.iter().find(|w| w.starts_with("TASKRSRC: ")).map_or("unknown reason", String::as_str);
            return Err(format!("The resource assignments cannot be written to XER: {reason}"));
        }
        // The file as typed: an assignment of the file that the document now holds differently is
        // written as the cells that differ.
        let holds_typed = crate::source_typed::holds_typed;
        let baseline = (self.doc.source_xer.is_some() && !holds_typed(self.original) && holds_typed(self.doc))
.then(|| BASELINE_TYPER.get().and_then(|typer| typer(self.original, self.doc)))
.flatten();
        let mut typed_before = match &baseline {
            Some(typed) => Some(self.projection(typed, None, warnings)?),
            None => None,
        };
        // Preserve the source's numeric IDs even when SAM display codes change.
        let old_ids = self.ids(&before, overlay, false)?;
        let mut new_ids = self.ids(&after, overlay, true)?;
        auxiliary_ids(&after, overlay, &mut new_ids)?;
        for (tables, ids) in [(&mut before, &old_ids), (&mut after, &new_ids)] {
            remap(tables, ids);
        }
        let typed_baseline: Option<BTreeMap<&'static str, Vec<Cells>>> = match typed_before.take() {
            Some(mut tables) => {
                let mut ids = old_ids.clone();
                for (owner, map) in &new_ids {
                    ids.entry(owner.clone()).or_insert_with(|| map.clone());
                }
                // baseline projects them, not as the document does (a new account must not shift the baseline's links).
                let mut own = ids.clone();
                auxiliary_ids(&tables, overlay, &mut own)?;
                // periods and units their rows name, so a resource the document typed later (one an edit named) does not
                // shift the baseline's numbers and an unchanged resource or rate compares equal (`merge_records`).
                for owner in ["ACCOUNT", "COSTTYPE", "THRSPARM", "RSRC", "ROLES", "SHIFT", "SHIFTPER", "UMEASURE"] {
                    if let Some(map) = own.get(owner) {
                        ids.insert(owner.into(), map.clone());
                    }
                }
                remap(&mut tables, &ids);
                Some(TYPED_TABLES.iter().copied().chain(RECORD_TABLES.iter().copied()).chain(crate::source_family_rows::tables()).map(|name| (name, tables.remove(name).unwrap_or_default())).collect())
            }
            None => None,
        };
        let wbs_ids = self.wbs_codes(true)?.into_iter()
.zip(after.get("PROJWBS").into_iter().flatten().map(|row| get(row, "wbs_id").to_owned()))
.collect();
        let mut by_activity = BTreeMap::new();
        let mut root = None;
        // The written Project ID, for the project node of a calculated export.
        let mut project_code = None;
        let source_tasks = self.active.table("TASK").ok();
        let source_tasks_by_code: BTreeMap<_, _> = source_tasks
.into_iter()
.flat_map(|table| {
                let source_code = table.field("task_code").ok();
                table
.rows
.iter()
.filter_map(move |row| source_code.map(|ci| (row[ci].as_str(), (table, row))))
            })
.collect();
        for &(table, key, _) in CORE {
            let (Some(old), Some(new)) = (before.remove(table), after.remove(table)) else {
                continue;
            };
            let original = index(old, key)?;
            let mut current = index(new, key)?;
            let working_rows = self.active.table(table).ok().and_then(|t| {
                let id = t.field(key).ok()?;
                let rows: BTreeMap<_, _> =
                    t.rows.iter().map(|row| (row[id].as_str(), row)).collect();
                Some((t, rows))
            });
            let mut existing = overlay.rows(table);
            // The sibling order the document holds (the projection's positions), for `renumber_siblings`.
            let desired_order: Vec<(String, i64)> = if table == "PROJWBS" {
                current.iter().map(|(id, row)| (id.clone(), get(row, "seq_num").trim().parse::<i64>().unwrap_or(0))).collect()
            } else {
                Vec::new()
            };
            let mut output = Vec::with_capacity(existing.len().max(current.len()));
            for mut row in existing.drain(..) {
                if table != "CALENDAR" && get(&row, "proj_id") != pid {
                    output.push(row);
                    continue;
                }
                let id = get(&row, key).to_owned();
                let Some(old) = original.get(&id) else {
                    output.push(row);
                    continue;
                };
                let Some(new) = current.remove(&id) else {
                    if table != "CALENDAR" || get(&row, "proj_id") == pid {
                        deleted.entry(table.into()).or_default().insert(id);
                        continue;
                    }
                    // Other projects may still use a shared calendar.
                    output.push(row);
                    continue;
                };
                if let Some((working, rows)) = &working_rows
                    && let Some(working_row) = rows.get(id.as_str())
                {
                    for field in working_identity_fields(table) {
                        if let Ok(column) = working.field(field) {
                            set(&mut row, field, &working_row[column]);
                        }
                    }
                }
                let source_row = (table == "TASK").then(|| row.clone());
                let code = get(&new, "task_code").to_owned();
                patch_owned(table, &mut row, old, &new);
                if table == "TASK" && self.calc.is_some() {
                    calculated_model(&mut row, &new);
                }
                self.calculated_row(table, &mut row, source_row.as_ref(), &code);
                if table == "TASK" {
                    by_activity.insert(code, (id, row.clone()));
                }
                if table == "PROJECT" {
                    project_code = Some(get(&row, "proj_short_name").to_owned());
                }
                // SAM's projection marks the WBS without a parent; XER files from other tools may
                // lack proj_node_flag, which the importer accepts.
                if table == "PROJWBS" && (get(&new, "proj_node_flag") == "Y" || get(&row, "proj_node_flag") == "Y") {
                    // The project node is the project (the database: a project's WBS has the project as
                    // its top-level element), so the 22.12 release writes its code as the Project ID after
                    // input; the node name is kept. A plain round trip keeps
                    // the source code.
                    if self.calc.is_some()
                        && let Some(code) = project_code.as_deref().filter(|c| !c.is_empty())
                    {
                        set(&mut row, "wbs_short_name", code);
                    }
                    root = Some(get(&row, "wbs_short_name").to_owned());
                }
                // wbs_id 0, its child WBS 1 with parent_wbs_id 0): the export has the root 'Project' and WBS 1 with a blank parent,
                // every element below keeps its parent (142 PROJWBS keys differed by the root's path). SAM's own re-import reads
                // a blank parent as the project root.
                if table == "PROJWBS" && self.calc.is_some() && get(&row, "parent_wbs_id") == "0" {
                    set(&mut row, "parent_wbs_id", "");
                }
                // End pass r8: The standard behaviour writes the WBS anticipated dates to the minute.
                // Run12 costs7 generalises it: The standard behaviour writes no date with seconds in any table (a reference case PROJECT plan_start_date source
                // '2019-05-31 00:00:00', the standard behaviour '2019-05-31 00:00'), so every date column the export carries loses a ':00' seconds part.
                if self.calc.is_some() {
                    let columns: Vec<String> = row.keys().filter(|c| c.ends_with("_date")).cloned().collect();
                    for column in columns {
                        let value = get(&row, &column).to_owned();
                        if value.len() == 19
                            && value.ends_with(":00")
                            && value.as_bytes()[4] == b'-'
                            && value.as_bytes()[10] == b' '
                        {
                            set(&mut row, &column, &value[..16]);
                        }
                    }
                }
                output.push(row);
            }
            let mut sched_id = max_id(&output, "schedoptions_id");
            for (id, mut row) in current {
                // A row the importer synthesized for a tolerant source (a default calendar,
                // schedule options) was never in the file: write it only once it is edited
                //. Rows of the working source are still written.
                let in_working = working_rows.as_ref().is_some_and(|(_, rows)| rows.contains_key(id.as_str()));
                let synthesized = !in_working && original.get(&id) == Some(&row);
                // The standard behaviour gives a project without schedule options its own row after Schedule, so a calculated
                // export writes it with the standard defaults.
                // Only the project the export schedules gets one: an external project of the file stays
                // without (pub-external-link-sample, the 25.12 release exports the one project).
                if synthesized && !(table == "SCHEDOPTIONS" && self.calc.is_some() && get(&row, "proj_id") == pid) {
                    continue;
                }
                if synthesized && table == "SCHEDOPTIONS" {
                    crate::xer_calculated::new_schedule_options(&mut row);
                }
                // A RAW/copied activity may be in the working projection only. Its
                // source row is copied with the new identity when the packet lacks it.
                if table == "TASK" {
                    let code = get(&row, "task_code").to_owned();
                    let source_code = self.doc.activity_source_codes.get(&code).unwrap_or(&code);
                    if let Some((table, source)) = source_tasks_by_code.get(source_code.as_str()) {
                        let mut copied = crate::xer_calculated::cells(table, source);
                        copied.extend(row);
                        row = copied;
                    }
                    self.calculated_row(table, &mut row, None, &code);
                    by_activity.insert(code, (id, row.clone()));
                } else {
                    if table == "SCHEDOPTIONS" {
                        set(&mut row, "schedoptions_id", &next_id(&mut sched_id)?);
                    }
                    if table == "PROJWBS" {
                        new_wbs_defaults(&mut row, &output);
                    }
                    self.calculated_row(table, &mut row, None, "");
                }
                output.push(row);
            }
            // WBS Summary Planned dates come from its members' Planned dates, so they follow
            // the whole TASK table.
            if table == "TASK"
                && let Some(calc) = &self.calc
            {
                calc.summary_planned(&mut output, &overlay.rows("PROJWBS"), pid);
                calc.summary_remaining(&mut output, &overlay.rows("PROJWBS"), pid);
                let summaries: BTreeMap<_, _> = output
.iter()
.filter(|r| get(r, "proj_id") == pid && get(r, "task_type") == "TT_WBS")
.map(|r| (get(r, "task_id").to_owned(), r.clone()))
.collect();
                for (id, row) in by_activity.values_mut() {
                    if let Some(summary) = summaries.get(id.as_str()) {
                        *row = summary.clone();
                    }
                }
            }
            if table == "PROJWBS" {
                renumber_siblings(&mut output, &original, &desired_order, pid);
            }
            overlay.replace(table, output);
        }
        crate::trace_phase("core tables");
        self.wbs_phases(overlay, &wbs_ids, pid);
        self.relationships(overlay, &by_activity, deleted, warnings)?;
        crate::trace_phase("relationships");
        self.auxiliary(overlay, before, after, &new_ids, &by_activity, typed_baseline.as_ref(), warnings)?;
        crate::trace_phase("auxiliary");
        self.period_tables(overlay, pid)?;
        self.project_options(overlay, pid, warnings);
        if self.calc.is_some() {
            blank_overtime_units(overlay, pid);
            // Each activity's calendar by its exported task_id, for the elapsed part of a curved assignment's duration.
            let activity_of: BTreeMap<&str, &str> = by_activity.iter().map(|(code, (numeric, _))| (numeric.as_str(), code.as_str())).collect();
            let doc = self.doc;
            let calendar_of = |task_id: &str| -> Option<sam_domain::schedule::Calendar> {
                let id = activity_of.get(task_id)?;
                let a = doc.input.activities.iter().find(|a| a.id == *id)?;
                doc.input.calendars().find(|c| c.id == a.calendar).and_then(|c| doc.input.resolved(c).ok())
            };
            // An assignment's own remaining span only while no Update Progress or Apply Actuals has moved the project (the file's span is then current).
            let progressed = self.doc.assignment_pricing.as_ref().is_some_and(|p| p.apply_actuals_date.is_some());
            let own_spans = match (&self.calc, progressed) {
                (Some(calc), false) => calc.own_assignment_spans.borrow().clone(),
                _ => BTreeMap::new(),
            };
            // A curved assignment of a resource that does not compute its actuals keeps what Schedule gave it before Update Progress or
            // Apply Actuals (probe2 upp4): spread at the state the project was imported in.
            let no_compute: BTreeSet<String> = overlay.rows("RSRC").iter().filter(|r| get(r, "auto_compute_act_flag") == "N").map(|r| get(r, "rsrc_id").to_owned()).collect();
            let prior = |task_id: &str| -> Option<(String, f64)> {
                let id = activity_of.get(task_id)?;
                let source = doc.activity_source_codes.get(*id).map_or(*id, String::as_str);
                let old = self.original.input.activities.iter().find(|a| a.id == source)?;
                if old.status != "in_progress" {
                    return None;
                }
                let remaining = old.remaining_duration_hours?;
                Some((self.original.input.project.data_date.clone(), f64::from(remaining.minutes()) / 60.0))
            };
            let prior_state: Option<(&BTreeSet<String>, &dyn Fn(&str) -> Option<(String, f64)>)> = progressed.then_some((&no_compute, &prior as &dyn Fn(&str) -> Option<(String, f64)>));
            // Run8-lev2: Schedule runs at the Forecast Start where the file holds one and the option is on,
            // a Resource Dependent assignment's elapsed time is worked on its RESOURCE's calendar, and Level evaluates the curve again.
            let record = sam_domain::project_record::effective(self.doc);
            let data_date = match (&record.forecast_start, self.doc.settings.forecast_start_during_scheduling) {
                (Some(forecast), true) => forecast.clone(),
                _ => self.doc.input.project.data_date.clone(),
            };
            let resource_names: BTreeMap<String, String> = overlay.rows("RSRC").iter().map(|r| (get(r, "rsrc_id").to_owned(), get(r, "rsrc_short_name").to_owned())).collect();
            let crews = self.calc.as_ref().map(|c| c.resource_calendars.clone()).unwrap_or_default();
            let crew_of = |rsrc_id: &str| -> Option<sam_domain::schedule::Calendar> { crews.get(resource_names.get(rsrc_id)?).map(|c| (**c).clone()) };
            let leveled = self.calc.as_ref().is_some_and(|c| c.leveled);
            // The Remaining Durations Schedule gave Task Dependent Fixed Units activities (`scheduled_remaining_durations`) were spread
            // from the Remaining Duration the activity held before it: the units here follow that one, the duration is Schedule's.
            let scheduled: BTreeMap<String, f64> = activity_of.iter()
.filter_map(|(task_id, id)| Some((task_id.to_string(), *self.calc.as_ref()?.before_schedule_remaining.get(*id)?)))
.collect();
            curve_progress(overlay, pid, record.options.recalc_actuals_on_percent, &data_date, &calendar_of, &crew_of, leveled, &own_spans, record.add_actual_to_remaining, prior_state, crate::project_import::retained_unscheduled(self.doc), &scheduled)?;
            let unprinted = self.calc.as_ref().map(|c| c.unprinted.borrow().clone());
            roll_up_work(overlay, pid, unprinted.as_ref())?;
            crate::xer_calculated::actual_this_period(overlay, pid, warnings)?;
            self.clear_this_period(overlay, pid)?;
            // Run9 (misc9; the 25.12 release od-uo-lvsch): Schedule with Level resources during scheduling writes level_flag N as Level does,
            // whether or not the export carried the leveled calculation.
            if self.calc.as_ref().is_some_and(|c| c.leveled) || self.doc.settings.level_during_scheduling {
                mark_leveled_resources(overlay);
            }
        }
        crate::trace_phase("roll-up");
        let task_ids = by_activity.iter().map(|(id, (numeric, _))| (id.clone(), numeric.clone())).collect();
        let documents = crate::document_xer::WriteContext {
            project: pid, version: &self.active.header[1], encoding: verify(self.doc.source_xer.as_ref().ok_or("Missing source schedule")?)?,
            tasks: &task_ids, wbs: &wbs_ids,
        };
        crate::document_xer::overlay(overlay, &documents, self.original, self.doc)?;
        report_document_gaps(self.original, self.doc, warnings)?;
        if obs.is_none() && !sam_domain::obs::used_by(self.doc).is_empty() {
            warnings.insert("project_record.responsible_managers: enterprise OBS was unavailable for XER export.".into());
        }
        if !self.doc.interproject_relationships.is_empty() && self.calc.is_none() {
            warnings
.insert("TASKPRED cross-project rows retain their original date fields.".into());
        }
        root.ok_or_else(|| "The original XER has no matching project root".into())
    }

    /// The PROJECT columns of the Settings, Resources and Calculations tabs that the edit changed; a column the
    /// file's PROJECT table lacks is reported, and a changed notebook is not rewritten into the retained WBSMEMO.
    fn project_options(&self, overlay: &mut Overlay<'_>, pid: &str, warnings: &mut BTreeSet<String>) {
        // Run9 (misc9; the 25.12 release od-uo-lvsch, od-uo-rcsch): a Schedule run under the Schedule Options box's Level resources during
        // scheduling or Recalculate assignment costs after scheduling writes the project's max_multiple_longest_path 1 where the file
        // left it blank (od-sched and the other plain Schedules leave it blank; od-s-mlp keeps its own 3).
        // Run9 (misc9; the 25.12 release od-s-plan): The 25.12 release writes sched_setplantoforecast N after a Schedule whatever the file held (Y in
        let clears_plan_flag = self.calc.is_some() && profile_of(&self.active, &self.doc.settings).basis == sam_domain::compat_version::Basis::P25_12;
        let user_options = self.calc.is_some() && (self.doc.settings.level_during_scheduling || self.doc.settings.recalculate_assignment_costs);
        if clears_plan_flag || user_options {
            let mut options = overlay.rows("SCHEDOPTIONS");
            let mut changed = false;
            for row in &mut options {
                if get(row, "proj_id") != pid {
                    continue;
                }
                if user_options && row.contains_key("max_multiple_longest_path") && get(row, "max_multiple_longest_path").trim().is_empty() {
                    set(row, "max_multiple_longest_path", "1");
                    changed = true;
                }
                if clears_plan_flag && get(row, "sched_setplantoforecast") == "Y" {
                    set(row, "sched_setplantoforecast", "N");
                    changed = true;
                }
            }
            if changed {
                overlay.replace("SCHEDOPTIONS", options);
            }
        }
        let old = sam_domain::project_record::effective(self.original).options;
        let new = sam_domain::project_record::effective(self.doc).options;
        if old.notebook != new.notebook {
            warnings.insert("project_record.options.notebook: the retained source's WBSMEMO rows are preserved; edited project notebook topics are not written".into());
        }
        if old.wbs_notebook != new.wbs_notebook {
            warnings.insert("project_record.options.wbs_notebook: the retained source's WBSMEMO rows are preserved; edited WBS notebook topics are not written".into());
        }
        let changes = crate::project_options_xer::changed(&old, &new);
        if changes.is_empty() {
            return;
        }
        let mut project = overlay.rows("PROJECT");
        for row in &mut project {
            if get(row, "proj_id") != pid {
                continue;
            }
            for (column, value) in &changes {
                if row.contains_key(*column) {
                    set(row, column, value);
                } else {
                    warnings.insert(format!("PROJECT.{column}: the source file has no such column; the changed project setting is not written"));
                }
            }
        }
        overlay.replace("PROJECT", project);
    }

    /// TASKFIN and TRSRCFIN for the stored period performance, joined to the
    /// source's own TASK, RSRC and TASKRSRC rows in the overlay, and the PROJECT row's period columns.
    fn period_tables(&self, overlay: &mut Overlay<'_>, pid: &str) -> Result<()> {
        use sam_domain::finance::{self, Record};
        if self.doc.finance.is_empty() {
            return Ok(());
        }
        let records = finance::read(self.doc)?;
        let findates = overlay.rows("FINDATES");
        let fin_id = |period_id: &str| -> Option<(String, String)> {
            let (name, start, template) = records.iter().find_map(|r| match r {
                Record::Period { id, name, start, calendar_id, .. } if id == period_id => Some((name.as_str(), start.as_str(), calendar_id.as_str())),
                _ => None,
            })?;
            let _ = template;
            findates
.iter()
.find(|r| get(r, "fin_dates_name") == name && get(r, "start_date").starts_with(start))
.map(|r| (get(r, "fin_dates_id").to_owned(), get(r, "fintmpl_id").to_owned()))
        };
        let tasks: BTreeMap<String, String> = overlay
.rows("TASK")
.into_iter()
.filter(|r| get(r, "proj_id") == pid)
.map(|r| (get(&r, "task_code").to_owned(), get(&r, "task_id").to_owned()))
.collect();
        let short: BTreeMap<String, String> = overlay.rows("RSRC").into_iter().map(|r| (get(&r, "rsrc_id").to_owned(), get(&r, "rsrc_short_name").to_owned())).collect();
        let assignments: BTreeMap<(String, String), String> = overlay
.rows("TASKRSRC")
.into_iter()
.filter(|r| get(r, "proj_id") == pid)
.map(|r| ((get(&r, "task_id").to_owned(), short.get(get(&r, "rsrc_id")).cloned().unwrap_or_default()), get(&r, "taskrsrc_id").to_owned()))
.collect();
        let (mut task_fin, mut resource_fin) = (overlay.rows("TASKFIN"), overlay.rows("TRSRCFIN"));
        let mut last: Option<(String, String, String)> = None; // (period end, fin_dates_id, fintmpl_id)
        for record in &records {
            let Record::PeriodPerformance { period_id, rows, activities, .. } = record else { continue };
            let end = records.iter().find_map(|r| match r { Record::Period { id, end, .. } if id == period_id => Some(end.clone()), _ => None }).unwrap_or_default();
            if rows.is_empty() && activities.is_empty() {
                // Nothing was stored: The standard behaviour exports no period rows, but the project is marked with the calendar it stored for.
                let template = records.iter().find_map(|r| match r {
                    Record::Period { id, calendar_id, .. } if id == period_id => Some(calendar_id.as_str()),
                    _ => None,
                }).and_then(|c| records.iter().find_map(|r| match r { Record::Calendar { id, name, .. } if id == c => Some(name.as_str()), _ => None }))
.and_then(|name| overlay.rows("FINTMPL").into_iter().find(|t| get(t, "fintmpl_name") == name))
.map(|t| get(&t, "fintmpl_id").to_owned());
                if let Some(template) = template.filter(|_| last.as_ref().is_none_or(|l| l.0 < end)) {
                    last = Some((end, String::new(), template));
                }
                continue;
            }
            let Some((fid, template)) = fin_id(period_id) else { continue };
            if last.as_ref().is_none_or(|l| l.0 < end) {
                last = Some((end, fid.clone(), template));
            }
            task_fin.retain(|r| !(get(r, "fin_dates_id") == fid && get(r, "proj_id") == pid));
            resource_fin.retain(|r| !(get(r, "fin_dates_id") == fid && get(r, "proj_id") == pid));
            for a in activities {
                let task = tasks.get(&a.activity_id).ok_or_else(|| format!("Stored performance of period {period_id}: activity {} is not exported", a.activity_id))?;
                let mut row = Cells::new();
                for (k, v) in [("fin_dates_id", fid.as_str()), ("task_id", task.as_str()), ("proj_id", pid)] {
                    set(&mut row, k, v);
                }
                for (k, v) in sam_domain::finance_periods::ActivityRow::FIELDS.iter().zip(a.values()) {
                    set(&mut row, k, v);
                }
                task_fin.push(row);
            }
            for r in rows {
                let task = tasks.get(&r.activity_id).ok_or_else(|| format!("Stored performance of period {period_id}: activity {} is not exported", r.activity_id))?;
                let assignment = assignments
.get(&(task.clone(), r.resource_id.clone()))
.ok_or_else(|| format!("Stored performance of period {period_id}: activity {} has no exported assignment of resource {}", r.activity_id, r.resource_id))?;
                let mut row = Cells::new();
                for (k, v) in [("fin_dates_id", fid.as_str()), ("taskrsrc_id", assignment.as_str()), ("task_id", task.as_str()), ("proj_id", pid)] {
                    set(&mut row, k, v);
                }
                set(&mut row, "act_qty", r.actual_units_hours.as_deref().unwrap_or("0"));
                set(&mut row, "act_cost", r.actual_cost.as_ref().map_or("0", |m| m.amount.as_str()));
                resource_fin.push(row);
            }
        }
        if !task_fin.is_empty() {
            overlay.replace("TASKFIN", task_fin);
        }
        if !resource_fin.is_empty() {
            overlay.replace("TRSRCFIN", resource_fin);
        }
        // marks the project with the last stored period and its calendar.
        if let Some((_, fid, template)) = last {
            let mut project = overlay.rows("PROJECT");
            for row in &mut project {
                if get(row, "proj_id") == pid {
                    set(row, "fintmpl_id", &template);
                    set(row, "last_fin_dates_id", &fid);
                    set(row, "new_fin_dates_id", &fid);
                    set(row, "close_period_flag", "Y");
                }
            }
            overlay.replace("PROJECT", project);
        }
        Ok(())
    }

    /// Storing a period clears Actual This Period (the 25.12 release behaviour: act_this_per_* is 0 on every activity and assignment
    /// after a store, while the standard behaviour writes the whole actual before it). It holds while no progress followed the store, that
    /// is, while the Data Date is the one the latest store ran at. Runs after `actual_this_period`.
    fn clear_this_period(&self, overlay: &mut Overlay<'_>, pid: &str) -> Result<()> {
        use sam_domain::finance::{self, Record};
        if self.doc.finance.is_empty() {
            return Ok(());
        }
        let records = finance::read(self.doc)?;
        let data_date = &self.doc.input.project.data_date;
        if records.iter().any(|r| matches!(r, Record::PeriodPerformance { data_date: d, .. } if d == data_date)) {
            for (table, columns) in [
                ("TASK", &[("act_this_per_work_qty", "0"), ("act_this_per_equip_qty", "0")][..]),
                ("TASKRSRC", &[("act_this_per_qty", "0"), ("act_this_per_cost", "0.0000")][..]),
            ] {
                let mut rows = overlay.rows(table);
                for row in rows.iter_mut().filter(|r| get(r, "proj_id") == pid) {
                    for (column, value) in columns {
                        set(row, column, value);
                    }
                }
                overlay.replace(table, rows);
            }
        }
        Ok(())
    }

    fn calculated_row(
        &self,
        table: &str,
        row: &mut Cells,
        source: Option<&Cells>,
        activity_id: &str,
) {
        match table {
            "PROJECT" => {
                if let Some(calc) = &self.calc {
                    calc.project(row);
                }
                // Apply Actuals stamps the project with the time it ran (PROJECT.apply_actuals_date).
                if let Some(stamp) = self.doc.assignment_pricing.as_ref().and_then(|p| p.apply_actuals_date.as_deref()) {
                    set(row, "apply_actuals_date", stamp);
                }
            }
            "TASK" => {
                // A1 engine: a calculated export that uses float paths on either side rewrites
                // them. An activity off every path gets blanks; a column the file lacks is added
                // blank later with the rest of the standard layout (`xer_layout::conform`).
                if self.writes_float_paths() {
                    for field in ["float_path", "float_path_order"] {
                        if row.contains_key(field) {
                            set(row, field, "");
                        }
                    }
                }
                let planned = self
.doc
.activity_planned_finishes
.get(activity_id)
.filter(|date| {
                        let source_code = self
.doc
.activity_source_codes
.get(activity_id)
.map(String::as_str)
.unwrap_or(activity_id);
                        self.original.activity_planned_finishes.get(source_code) != Some(date)
                    });
                if let Some(calc) = &self.calc {
                    calc.task(activity_id, row, source, planned.map(String::as_str));
                    crate::xer_calculated::physical_percent(row, source, self.step_percent());
                    crate::xer_calculated::blank_quantities(row, source, calc.link_planned, calc.link_actuals);
                } else if let Some(date) = planned {
                    set(row, "target_end_date", date);
                }
            }
            "PROJWBS" if self.calc.is_some() => crate::xer_calculated::wbs_weight(row),
            "SCHEDOPTIONS" if self.calc.is_some() => crate::xer_calculated::schedule_options(row),
            _ => {}
        }
    }

    /// Whether the project's percent complete follows its activity steps (PROJECT step_complete_flag Y).
    fn step_percent(&self) -> bool {
        *self.step_percent.get_or_init(|| self.step_percent_now())
    }

    fn step_percent_now(&self) -> bool {
        if let Some(edited) = edited_option(self.doc, self.original, |o| o.percent_from_steps) {
            return edited;
        }
        let Ok(pid) = self.project() else { return false };
        let Ok(table) = self.active.table("PROJECT") else { return false };
        let (Ok(id), Ok(flag)) = (table.field("proj_id"), table.field("step_complete_flag")) else { return false };
        table.rows.iter().any(|row| row[id] == pid && row[flag] == "Y")
    }

    fn ids(&self, tables: &Tables, overlay: &Overlay<'_>, current: bool) -> Result<IdMap> {
        let mut output = IdMap::new();
        let pid = self.project()?;
        for &(table, key, code_col) in CORE {
            if table == "SCHEDOPTIONS" {
                continue;
            }
            // of all its cells, twice per export, cost 330 MB and 1.5 s at 50,000 activities).
            let packet = overlay.table(table);
            let (key_cell, project_cell) = (column(packet, key), column(packet, "proj_id"));
            let rows = packet.map_or(&[][..], |t| t.rows.as_slice());
            let mut high = rows.iter().filter_map(|row| key_cell(row).parse::<u32>().ok()).max().unwrap_or(0);
            let reverse: BTreeMap<_, _> = self
.identities
.get(table)
.into_iter()
.flatten()
.map(|(source, code)| (code.as_str(), source.as_str()))
.collect();
            let packet_ids: BTreeSet<_> = rows
.iter()
.filter(|row| table != "TASK" || project_cell(row) == pid)
.map(|row| key_cell(row))
.collect();
            let mut mapped = BTreeMap::new();
            let wbs_codes = if table == "PROJWBS" {
                self.wbs_codes(current)?
            } else {
                Vec::new()
            };
            for (i, row) in tables.get(table).into_iter().flatten().enumerate() {
                let code = match table {
                    "PROJWBS" => wbs_codes[i].clone(),
                    _ => get(row, code_col).into(),
                };
                // A renamed Activity ID or WBS Code keeps its source row (its numeric ID), so the row is patched with
                // the new code rather than removed and added.
                let original_code = match (current, table) {
                    (true, "TASK") => self.doc.activity_source_codes.get(&code).unwrap_or(&code),
                    (true, "PROJWBS") => self.doc.wbs_source_codes.get(&code).unwrap_or(&code),
                    _ => &code,
                };
                // A new element given the file code of an element renamed since is a new row, not that element's.
                let freed = current && table == "PROJWBS" && !self.doc.wbs_source_codes.contains_key(&code)
                    && self.doc.wbs_source_codes.values().any(|original| original == &code);
                // A copy made before 0.5.5 names its elements by their path from the old Project ID, the file by the new.
                let path = (current && table == "PROJWBS").then(|| sam_domain::wbs::own_part(original_code, self.doc.source_project_code())).flatten()
.map(|rest| format!("{}.{rest}", self.doc.input.project.id));
                let matched = reverse
.get(original_code.as_str())
.or_else(|| reverse.get(path?.as_str()))
.filter(|id| !freed && packet_ids.contains(**id));
                let id = match (table, matched) {
                    ("PROJECT", _) => pid.into(),
                    (_, Some(id)) => (*id).into(),
                    _ => next_id(&mut high)?,
                };
                mapped.insert(get(row, key).into(), id);
            }
            output.insert(table.into(), mapped);
        }
        Ok(output)
    }

    /// WBS category values: an element whose category differs from what the file's PHASE table names
    /// for its phase_id gets the PHASE row of the new value (one is added after the file's own when the file has none for
    /// that name: phase_id and seq_num one past the highest) or a blank phase_id for a cleared value. An element the
    /// document holds as the file has it keeps its row untouched.
    fn wbs_phases(&self, overlay: &mut Overlay<'_>, wbs_ids: &BTreeMap<String, String>, pid: &str) {
        let mut phases = overlay.rows("PHASE");
        let name_of: BTreeMap<String, String> = phases.iter().map(|r| (get(r, "phase_id").to_owned(), get(r, "phase_name").to_owned())).collect();
        let mut rows = overlay.rows("PROJWBS");
        let mut touched = false;
        for (sam, id) in wbs_ids {
            let Some(row) = rows.iter_mut().find(|r| get(r, "proj_id") == pid && get(r, "wbs_id") == id) else { continue };
            let current = name_of.get(get(row, "phase_id")).cloned();
            let wanted = self.doc.wbs_categories.get(sam).cloned();
            // A reference the file's PHASE table cannot name stays as it is until the category is edited.
            if current == wanted || (current.is_none() && !get(row, "phase_id").is_empty() && wanted.is_none()) {
                continue;
            }
            let phase = match &wanted {
                None => String::new(),
                Some(name) => match phases.iter().find(|r| get(r, "phase_name") == name) {
                    Some(found) => get(found, "phase_id").to_owned(),
                    None => {
                        let next = phases.iter().filter_map(|r| get(r, "phase_id").trim().parse::<i64>().ok()).max().unwrap_or(0) + 1;
                        let seq = phases.iter().filter_map(|r| get(r, "seq_num").trim().parse::<i64>().ok()).max().unwrap_or(0) + 10;
                        let mut added = Cells::default();
                        for (k, v) in [("phase_id", next.to_string()), ("seq_num", seq.to_string()), ("phase_name", name.clone())] {
                            set(&mut added, k, &v);
                        }
                        phases.push(added);
                        next.to_string()
                    }
                },
            };
            set(row, "phase_id", &phase);
            touched = true;
        }
        if touched {
            overlay.replace("PHASE", phases);
            overlay.replace("PROJWBS", rows);
        }
    }

    fn wbs_codes(&self, current: bool) -> Result<Vec<String>> {
        project_export::retained_wbs_codes(if current { self.doc } else { self.original })
    }

    fn writes_float_paths(&self) -> bool {
        self.calc.is_some()
            && (self.doc.settings.multiple_float_paths || self.original.settings.multiple_float_paths)
    }

    /// TASKPRED `float_path` (A1 engine): the path number when the link joins two neighbours
    /// on one calculated path, from the exported TASK rows; otherwise blank where the column exists.
    fn relationship_float_paths(&self, rows: &mut [Cells], tasks: &ActivityRows) -> Result<()> {
        if !self.writes_float_paths() {
            return Ok(());
        }
        let pid = self.project()?;
        let paths = if self.doc.settings.multiple_float_paths {
            tasks
.iter()
.map(|(code, (id, row))| Ok((id.as_str(), path_pair(row, code)?)))
.collect::<Result<BTreeMap<_, _>>>()?
        } else {
            BTreeMap::new()
        };
        for row in rows {
            let pred_project = get(row, "pred_proj_id");
            if get(row, "proj_id") != pid || (!pred_project.is_empty() && pred_project != pid) {
                continue;
            }
            let path = project_export::float_path_columns::relationship_path(
                paths.get(get(row, "pred_task_id")).copied().flatten(),
                paths.get(get(row, "task_id")).copied().flatten(),
);
            match path {
                Some(path) => set(row, "float_path", &path.to_string()),
                None if row.contains_key("float_path") => set(row, "float_path", ""),
                None => {}
            }
        }
        Ok(())
    }
}

/// The calculated (path, order) of one exported TASK row; both or neither must be present.
fn path_pair(row: &Cells, activity: &str) -> Result<Option<(u32, u32)>> {
    let value = |field| Some(get(row, field)).filter(|value| !value.is_empty());
    let parse = |value: &str| {
        value
.parse::<u32>()
.ok()
.filter(|count| *count > 0)
.ok_or_else(|| format!("{activity} has an invalid calculated float path"))
    };
    match (value("float_path"), value("float_path_order")) {
        (None, None) => Ok(None),
        (Some(path), Some(order)) => Ok(Some((parse(path)?, parse(order)?))),
        _ => Err(format!("{activity} has an incomplete calculated float path")),
    }
}

fn working_identity_fields(table: &str) -> &[&str] {
    match table {
        "PROJECT" => &["proj_short_name"],
        "PROJWBS" => &["wbs_short_name", "wbs_name"],
        "TASK" => &["task_code", "task_name"],
        _ => &[],
    }
}

/// The TASK fields a calculated export writes from SAM's own reading of the activity even where
/// that reading differed from the source cells at import, as the standard behaviour writes its own after Schedule
/// read as Not Started by SAM and by the 25.12 release, is exported TK_NotStart without an actual start in
/// 24 of 24 development exports, so its remaining and Planned dates follow the schedule). A plain
/// round trip keeps the cells.
const CALCULATED_MODEL_FIELDS: &[&str] = &["status_code", "act_start_date", "act_end_date"];

/// An assignment whose Actual Overtime Units cell is blank holds 0 once the standard behaviour has read it (the 25.12 release: 4 of 4 development
/// rows written blank, pub-compat-mcp-typ-rd-lag-ss and -min R1 / R2, exported 0; 60,163 rows with a value keep it). The
/// overtime cost, factor and price stay as the file has them (cost_per_qty and ot_factor blank are kept blank there).
/// Only the calculated export: a plain round trip keeps the cell. Calc8.
fn blank_overtime_units(overlay: &mut Overlay<'_>, pid: &str) {
    let mut rows = overlay.rows("TASKRSRC");
    let mut changed = false;
    for row in rows.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        if row.contains_key("act_ot_qty") && get(row, "act_ot_qty").trim().is_empty() {
            set(row, "act_ot_qty", "0");
            changed = true;
        }
        // Run12 costs7 (the 25.12 release fuzz true inputs fz-s1748349 A1170, fz-s2169792 A1670, fz-s2836024 A1020; 73 corpus rows with overtime hours):
        // a file that holds the overtime cost rounded to cents (511.88) is recomputed by to the unrounded product of the overtime units,
        // the overtime factor and the price (3.25 x 1.5 x 105 = 511.8750); every row whose cost is already that product keeps it. Only a
        // difference within half a cent (a rounding) is replaced, so a cost that was priced differently stays as the file has it.
        let number = |field: &str| get(row, field).trim().parse::<f64>().ok();
        if let (Some(held), Some(units), Some(factor), Some(price)) = (number("act_ot_cost"), number("act_ot_qty"), number("ot_factor"), number("cost_per_qty"))
            && units > 0.0
            && factor > 0.0
            && price > 0.0
        {
            let exact = units * factor * price;
            let held_text = get(row, "act_ot_cost").trim();
            let cents = held_text.split_once('.').is_none_or(|(_, d)| d.trim_end_matches('0').len() <= 2);
            if cents && (held - exact).abs() > 1e-6 && (held - exact).abs() <= 0.005 + 1e-9 {
                set(row, "act_ot_cost", &format!("{exact:.4}"));
                changed = true;
            }
        }
    }
    if changed {
        overlay.replace("TASKRSRC", rows);
    }
}

/// A resource curve sets an In Progress activity's assignment units at Schedule when the project recalculates actual
/// units from duration % (PROJECT act_pct_link_flag, the standard default Y): actual units are the budget times the curve's share
/// of the elapsed part of the duration, elapsed = the working time from the actual start to the Data Date (less a suspension,
/// `worked_minutes`) over that plus the Remaining Duration (the 25.12 release a reference case: Front Loaded, 6.5% in each of the first ten twentieths, 3.5% after;
/// A1020 12 units, 16 of 24 h done: actual 9.2, remaining 2.8, 0.35 per hour; A1050 28 units, 48 of 56 h: 25.2 and 2.8; the
/// compat-sched.xer of updprog-compat/cases rsn-dt and rsq-hi-dt): the elapsed part is not the Duration % Complete (rsn: started 26-Apr,
/// 40 of 80 h left at the Data Date 28-Apr: 16 of 56 h elapsed, Front Loaded 37.14%, 29.71 of 80 units actual where 50% would
/// give 52; Bell Shaped 10.86%, 8.69; rsq A1050 48 of 88 h, 27.27 of 40), and the remaining side follows the duration type:
/// Fixed Duration and Units keeps its units at completion (remaining = the actual and remaining units it held less the new
/// actual) at a new Units/Time (remaining over the Remaining Duration: rsn 50.29 at 1.25714285714286); Fixed Duration and Units/Time keeps its Units/Time and Remaining Duration, so the
/// remaining units are their product (rsn A1050 40 at 1, rsq 20 at 0.5: at completion 69.71 and 47.27, not the budget); Fixed
/// Units and Fixed Units/Time keep their units at completion and the Units/Time (rsn A1080 50.29 at 1, A1030 71.31 at 1). The standard behaviour then also
/// lengthens those two's Remaining Duration to the remaining units over the Units/Time (50.28 h and 71.32 h, finish 6-May
/// 10:17 and 10-May 16:19), which this export cannot do after the calculation: their dates stay the calculation's (named in
/// NOTES as left). Without a curve the standard behaviour kept the file's actual units (1,292 of 1,292 development rows that differ from the
fn curve_progress(
    overlay: &mut Overlay<'_>, pid: &str, enabled: bool, data_date: &str,
    calendar_of: &dyn Fn(&str) -> Option<sam_domain::schedule::Calendar>, crew_of: &dyn Fn(&str) -> Option<sam_domain::schedule::Calendar>,
    leveled: bool, own_spans: &BTreeMap<String, (String, String)>, add_actual_to_remaining: bool,
    prior_state: Option<(&BTreeSet<String>, &dyn Fn(&str) -> Option<(String, f64)>)>, lengthen: bool,
    scheduled: &BTreeMap<String, f64>,
) -> Result<()> {
    if !enabled {
        return Ok(());
    }
    let curves = curve_usage(overlay);
    if curves.is_empty() {
        return Ok(());
    }
    let number = |v: &str| v.trim().parse::<f64>().ok();
    // Per In Progress activity of this project: its worked minutes, remaining hours and duration type.
    let mut progress: BTreeMap<String, Option<(String, f64, String)>> = BTreeMap::new();
    let active: BTreeMap<String, Cells> = overlay
.rows("TASK")
.into_iter()
.filter(|t| get(t, "proj_id") == pid && get(t, "status_code") == "TK_Active")
.map(|t| (get(&t, "task_id").to_owned(), t))
.collect();
    // The standard behaviour prints the quantities it computes from a curve as doubles at 15 significant digits (fz-s5511811 A1540: 117.073031026253).
    let text = crate::xer_calculated::compat_number;
    let file_rates: BTreeMap<String, f64> = overlay.base_table("TASKRSRC").map(|t| {
        let (Some(id), Some(rate)) = (t.field("taskrsrc_id").ok(), t.field("remain_qty_per_hr").ok()) else { return BTreeMap::new() };
        t.rows.iter().filter_map(|r| Some((r[id].trim().to_owned(), r[rate].trim().parse::<f64>().ok()?))).collect()
    }).unwrap_or_default();
    let mut rows = overlay.rows("TASKRSRC");
    let mut changed = false;
    let mut touched = BTreeSet::new();
    for row in rows.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        let Some(usage) = curves.get(get(row, "curv_id")) else { continue };
        let task_id = get(row, "task_id").to_owned();
        let Some(task) = active.get(&task_id) else { continue };
        // Spread at the import's state (its Data Date and Remaining Duration) for a resource that does not compute its actuals, after
        // Update Progress or Apply Actuals (the key carries the choice: one activity may hold both kinds of resource).
        let at_import = prior_state.filter(|(no_compute, _)| no_compute.contains(get(row, "rsrc_id")));
        let (data_date, entry_key) = match at_import {
            Some(_) => (None, format!("{task_id}#import")),
            None => (Some(data_date), task_id.clone()),
        };
        let entry = progress.entry(entry_key).or_insert_with(|| {
            let (date, remaining) = match (at_import, data_date) {
                (Some((_, prior)), _) => {
                    let (date, remaining) = prior(&task_id)?;
                    (date, remaining)
                }
                (None, date) => (date?.to_owned(), scheduled.get(&task_id).copied().or_else(|| number(get(task, "remain_drtn_hr_cnt")))?),
            };
            Some((date, remaining, get(task, "duration_type").to_owned()))
        });
        let Some((date, activity_remaining, duration_type)) = entry.clone() else { continue };
        // A Resource Dependent activity's assignment works its elapsed time on its own resource calendar from its actual start (a Task
        // Dependent one's on the activity's: fz-s3955271 A1110, Sat-Sun activity, Mon-Fri crew, 6.13 = 16 of 24 h on the activity
        // calendar): The 25.12 release lv-aca0, RES3 on a 6x9 calendar under a 2-shift activity: 45 h to the Data Date.
        let started = match get(row, "act_start_date") { "" => get(task, "act_start_date"), own => own };
        let crew = if get(task, "task_type") == "TT_Rsrc" { crew_of(get(row, "rsrc_id")) } else { None };
        let Some(done) = crew.or_else(|| calendar_of(&task_id))
.and_then(|c| worked_minutes(&c, started, get(task, "suspend_date"), get(task, "resume_date"), &date)) else { continue };
        // Level evaluates the curve a second time over the remaining duration the Schedule pass left: the remaining units over the FILE's
        // Units/Time (the calculation's rows may carry a rewritten one), in whole minutes (lv-aca0-lev 24.5288477712363).
        let again = file_rates.get(get(row, "taskrsrc_id")).copied().filter(|r| leveled && *r > 0.0 && matches!(duration_type.as_str(), "DT_FixedQty" | "DT_FixedRate"));
        // An assignment with its own remaining duration (its file row's remaining dates are not its activity's) is spread over that:
        // The 25.12 release fz-s5511811 A1290 RES1LABOR, Bell Shaped 24 units, 8 h of its own left beside the activity's 16 h, 64 h worked:
        // 23.68 actual = the curve at 64 of 72 h, 0.32 remaining at 0.04 an hour; A1540 RES3LABOR (Fixed Duration and Units/Time) 12 h
        // of its own. Only for the two fixed-duration types: a Fixed Units or Fixed Units/Time assignment's span is its units over its
        // Units/Time, which lengthened after spreading them (fz-s2491689 A3000: spread over the activity's 8 h, not its 5.6 h).
        let fixed_duration = matches!(duration_type.as_str(), "DT_FixedDUR2" | "DT_FixedDrtn" | "");
        let remaining_hours = own_spans.get(get(row, "taskrsrc_id")).filter(|_| fixed_duration)
.and_then(|(from, to)| crate::near::working_minutes_between(&calendar_of(&task_id)?, from.get(..16)?, to.get(..16)?).ok())
.filter(|m| *m > 0)
.map_or(activity_remaining, |m| m as f64 / 60.0);
        // its four rows were two from a project that does not recalculate actuals from percent (fz-s2169792 A1670, held anyway) and two
        // read from the standard export, whose remaining duration the standard behaviour had already lengthened. From the TRUE input spreads the curve: fz-s2491689
        // A1750 Back Loaded, 104 of 120 h = 82.67%: 198.4 of 240, remaining 41.6 and 20.8 h (`duration_from_units`); A2570 58.8, 181.2.)
        let fits = units_fit_duration(row, scheduled.get(&task_id).copied().or_else(|| number(get(task, "remain_drtn_hr_cnt"))));
        if curved_units(row, usage, done, remaining_hours, &duration_type, again, add_actual_to_remaining) {
            changed = true;
            if lengthen && fits && units_drive_duration(&duration_type) {
                touched.insert(task_id.clone());
            }
        }
    }
    if changed {
        let mut tasks = overlay.rows("TASK");
        let finish = |task_id: &str, start: &str, minutes: i64| sam_engine::compat::finish_after(&calendar_of(task_id)?, start, minutes).ok();
        duration_from_units(&mut tasks, &rows, &touched, &scheduled.keys().cloned().collect(), pid, &finish);
        overlay.replace("TASKRSRC", rows);
        if !touched.is_empty() {
            overlay.replace("TASK", tasks);
        }
    }
    Ok(())
}

/// An In Progress Task Dependent activity whose Fixed Units or Fixed Units/Time type lets a curve lengthen its Remaining Duration.
fn lengthens_by_curve(a: &sam_domain::schedule::Activity) -> bool {
    a.activity_type == "task_dependent" && a.status == "in_progress" && matches!(a.duration_type.as_str(), "fixed_units" | "fixed_units_per_time")
}

/// Run 8: the Remaining Duration the 25.12 release's Schedule gives an In Progress Task Dependent Fixed Units or Fixed Units/Time
/// activity whose resource curve spreads its units (rsp-hi-dt A1030 16 h to 12 h, rsn-dt 71.3167 h), by Activity ID. The command layer's
/// Schedule carries it into the activity (its result: the Activities table, the saved project and the export agree); the early dates and
/// float stay the calculation's, which ran before the Remaining Duration moved. It is the rule `duration_from_units` holds, run on the
/// retained file at the Data Date over the activity's own progress, so the export that follows reads the value and writes its remaining
/// finish. Empty for a project without a retained file, one already scheduled, or Level resources during scheduling.
pub fn scheduled_remaining_durations(document: &ProjectDocument) -> BTreeMap<String, sam_domain::schedule::Hours> {
    let mut found = BTreeMap::new();
    // After Update Progress or Apply Actuals the units are spread by their own rules (`curve_to_row`), not by this first Schedule's.
    let progressed = document.assignment_pricing.as_ref().is_some_and(|p| p.apply_actuals_date.is_some());
    if document.settings.level_during_scheduling
        || progressed
        || !document.input.activities.iter().any(lengthens_by_curve)
        || !crate::project_import::retained_unscheduled(document)
    {
        return found;
    }
    let Some(source) = &document.source_xer else { return found };
    let Ok((xer, pid)) = crate::retained_project(source, Some(&document.input.project.id)) else { return found };
    let mut overlay = Overlay::new(&xer);
    let by_code: BTreeMap<&str, &sam_domain::schedule::Activity> = document.input.activities.iter()
.map(|a| (document.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a))
.collect();
    // The activities' progress as the document holds it, over the file's rows.
    let mut tasks = overlay.rows("TASK");
    let mut task_activity: BTreeMap<String, &sam_domain::schedule::Activity> = BTreeMap::new();
    let mut held: BTreeMap<String, i64> = BTreeMap::new();
    for row in tasks.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        let Some(activity) = by_code.get(get(row, "task_code")).copied() else { continue };
        let task_id = get(row, "task_id").to_owned();
        if activity.status == "in_progress" {
            let minutes = i64::from(activity.remaining_duration_hours.unwrap_or(activity.duration_hours).minutes());
            set(row, "status_code", "TK_Active");
            set(row, "remain_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
            set(row, "act_start_date", activity.actual_start.as_deref().unwrap_or_default());
            set(row, "suspend_date", activity.suspend_date.as_deref().unwrap_or_default());
            set(row, "resume_date", activity.resume_date.as_deref().unwrap_or_default());
            held.insert(task_id.clone(), minutes);
        } else if get(row, "status_code") == "TK_Active" {
            set(row, "status_code", "TK_NotStart");
        }
        task_activity.insert(task_id, activity);
    }
    overlay.replace("TASK", tasks);
    let calendar_of = |task_id: &str| -> Option<sam_domain::schedule::Calendar> {
        let activity = task_activity.get(task_id)?;
        document.input.calendars().find(|c| c.id == activity.calendar).and_then(|c| document.input.resolved(c).ok())
    };
    let no_crew = |_: &str| -> Option<sam_domain::schedule::Calendar> { None };
    let record = sam_domain::project_record::effective(document);
    if curve_progress(
        &mut overlay, &pid, record.options.recalc_actuals_on_percent, &document.input.project.data_date,
        &calendar_of, &no_crew, false, &BTreeMap::new(), record.add_actual_to_remaining, None, true, &BTreeMap::new(),
).is_err() {
        return found;
    }
    for row in overlay.rows("TASK").iter().filter(|r| get(r, "proj_id") == pid) {
        let task_id = get(row, "task_id");
        let (Some(activity), Some(was)) = (task_activity.get(task_id), held.get(task_id)) else { continue };
        if !lengthens_by_curve(activity) {
            continue;
        }
        // The duration as the calculation prints it (15 digits), to the minute.
        let Ok(hours) = get(row, "remain_drtn_hr_cnt").trim().parse::<f64>() else { continue };
        let minutes = (hours * 60.0).round() as i64;
        if minutes > 0 && minutes != *was && let Ok(minutes) = u32::try_from(minutes) {
            found.insert(activity.id.clone(), sam_domain::schedule::Hours::from_minutes(minutes));
        }
    }
    found
}

/// The Remaining Duration (hours) each activity held before the Schedule that gave it `scheduled_remaining_durations`' value, from the
/// calculation's transition; what the activity's curve was spread over.
pub(crate) fn before_schedule_remaining(document: &ProjectDocument, calc: &CalculatedSchedule) -> BTreeMap<String, f64> {
    let Some(transition) = &calc.transition_v1 else { return BTreeMap::new() };
    let now: BTreeMap<&str, &sam_domain::schedule::Activity> = document.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    transition.before_activities.iter()
.filter_map(|(id, before)| {
            let current = now.get(id.as_str())?;
            (lengthens_by_curve(current) && current.remaining_duration_hours != before.remaining_duration_hours)
.then(|| (id.clone(), f64::from(before.remaining_duration_hours.unwrap_or(before.duration_hours).minutes()) / 60.0))
        })
.collect()
}

/// Updprog 3: The 25.12 release writes a Fixed Units / Fixed Units/Time activity's Remaining Duration as its remaining units over the
/// Units/Time it kept, after spreading the units (Schedule on a curved In Progress activity, rsn A1080 50.28 h and A1030 71.32 h; upp4
/// A1080) and after Update Progress spreads a no-curve assignment (upp3 A1020 22.85 h), rounded to the minute: 50.2857 / 1 is 3017
/// minutes, 71.3143 is 4279, 22.857 is 1371. Its calculation ran before that, so the early dates, float and the successors stay
/// (the standard export keeps early finish 4-May beside 50.28 h) and only the Remaining Duration and the remaining finish (`reend_date`:
/// restart plus that duration on the activity calendar, A1080 6-May 10:17, A1020 5-May 15:51) follow. The longest of the activity's
/// assignments sets it. `finish` gives the end of `minutes` of work from a start for a task id.
fn duration_from_units(tasks: &mut [Cells], assignments: &[Cells], touched: &BTreeSet<String>, carried: &BTreeSet<String>, pid: &str, finish: &dyn Fn(&str, &str, i64) -> Option<String>) {
    if touched.is_empty() {
        return;
    }
    let number = |v: &str| v.trim().parse::<f64>().ok();
    for task in tasks.iter_mut().filter(|t| get(t, "proj_id") == pid && touched.contains(get(t, "task_id"))) {
        let task_id = get(task, "task_id").to_owned();
        let longest = assignments.iter()
.filter(|r| get(r, "task_id") == task_id)
.filter_map(|r| {
                let (units, rate) = (number(get(r, "remain_qty"))?, number(get(r, "remain_qty_per_hr"))?);
                (units > 0.0 && rate > 0.0).then_some(units / rate)
            })
.fold(None, |best: Option<f64>, hours| Some(best.map_or(hours, |b| b.max(hours))));
        let Some(hours) = longest else { continue };
        let minutes = (hours * 60.0).round() as i64;
        let held = number(get(task, "remain_drtn_hr_cnt")).map(|h| (h * 60.0).round() as i64);
        // A task Schedule already gave this Remaining Duration (`scheduled_remaining_durations`) holds it; only its remaining finish follows.
        if minutes <= 0 || (held == Some(minutes) && !carried.contains(&task_id)) {
            continue;
        }
        set(task, "remain_drtn_hr_cnt", &crate::xer_calculated::compat_number(minutes as f64 / 60.0));
        let restart = get(task, "restart_date").to_owned();
        if !restart.is_empty() {
            if let Some(end) = finish(&task_id, &restart, minutes) {
                set(task, "reend_date", &end);
            }
        }
    }
}

/// Whether the assignment's remaining units over its Units/Time are the activity's Remaining Duration (to the minute) as the file holds them:
/// lengthens a duration only from such a state (rsn, upp3, upp4 hold 40 h as 40 units at 1 or 70 at 1.75; fz-s7073122 A1270 holds 2 h
/// beside 7 units at 1, and the standard behaviour kept its 2 h).
fn units_fit_duration(row: &Cells, duration_hours: Option<f64>) -> bool {
    let number = |v: &str| v.trim().parse::<f64>().ok();
    match (number(get(row, "remain_qty")), number(get(row, "remain_qty_per_hr")), duration_hours) {
        (Some(units), Some(rate), Some(hours)) if rate > 0.0 => (units / rate - hours).abs() < 1.0 / 120.0,
        _ => false,
    }
}

/// Fixed Units and Fixed Units/Time take their Remaining Duration from the units after a curve spreads them (`duration_from_units`).
fn units_drive_duration(duration_type: &str) -> bool {
    matches!(duration_type, "DT_FixedQty" | "DT_FixedRate" | "fixed_units" | "fixed_units_per_time")
}

/// The units a curve gives an In Progress assignment at Schedule: `done` minutes worked and `remaining_hours` left (see `curve_progress`).
/// Writes act_reg_qty, remain_qty and, for Fixed Duration and Units, remain_qty_per_hr; true when the row changed.
fn curved_units(row: &mut Cells, usage: &[f64], done: i64, remaining_hours: f64, duration_type: &str, again: Option<f64>, add_actual_to_remaining: bool) -> bool {
    let number = |v: &str| v.trim().parse::<f64>().ok();
    // The standard behaviour prints the quantities it computes from a curve as doubles at 15 significant digits (fz-s5511811 A1540: 117.073031026253).
    let text = crate::xer_calculated::compat_number;
    let done_minutes = done;
    let span = done as f64 / 60.0 + remaining_hours;
    if span <= 0.0 {
        return false;
    }
    let done = done as f64 / 60.0 / span;
    let Some(budget) = number(get(row, "target_qty")).filter(|b| *b > 0.0) else { return false };
    let Some(mut share) = curve_share(usage, done) else { return false };
    let overtime = number(get(row, "act_ot_qty")).unwrap_or(0.0);
    let held_rate = number(get(row, "remain_qty_per_hr"));
    // The units at completion the row holds (actual regular and overtime plus remaining) stay, except for Fixed Duration and
    // Units/Time (fz-s3955271 A1110, Fixed Duration and Units: 6.13 actual and 8 remaining of an 8-unit budget, the 25.12 release kept
    // the 8 remaining with the 6.13 actual it spread, where the budget would leave 1.87).
    // Summed exactly from the printed quantities, so 39.84 + 8.16 is 48 and the standard 8.16 remaining comes back (fz-s4060678 A1150).
    let qty = |field: &str| match get(row, field).trim() { "" => "0", v => v };
    let at_completion_text = sam_domain::costs::signed_sum(qty("act_reg_qty"), qty("act_ot_qty"))
.and_then(|sum| sam_domain::costs::signed_sum(&sum, qty("remain_qty")))
.ok();
    let at_completion = at_completion_text.as_deref().and_then(number)
.unwrap_or_else(|| number(qty("act_reg_qty")).unwrap_or(0.0) + overtime + number(qty("remain_qty")).unwrap_or(0.0));
    // r12 units9: with Add Actual to Remaining (PROJECT add_act_remain_flag Y) the remaining units stay what the file holds and the units
    // at completion grow with the spread actual (the 25.12 release fuzz, true inputs: fz-s3955271 000006 actual 12 -> 14.28 beside remaining 72 kept,
    // A1110 actual 0 -> 6.13 beside 8 kept, the only two curved In Progress rows of a project with the flag on and Link Percent Complete
    // and Actual Units on; the 17 rows with the flag off hold units at completion).
    let held_remaining = number(qty("remain_qty"));
    let remaining_after = |share: f64| match (duration_type, held_rate) {
        _ if add_actual_to_remaining && held_remaining.is_some() => held_remaining.unwrap_or_default(),
        ("DT_FixedDrtn", Some(rate)) => rate * remaining_hours,
        _ => (at_completion - budget * share).max(0.0),
    };
    if let Some(rate) = again {
        let worked = done_minutes as f64 / 60.0;
        let left = (remaining_after(share) / rate * 60.0).round() / 60.0;
        if let Some(second) = curve_share(usage, worked / (worked + left)) {
            share = second;
        }
    }
    let actual = budget * share - overtime;
    let remaining = remaining_after(share);
    let actual_text = text(actual);
    // The remaining units are the exact decimal difference of the units at completion and the printed actual (39.84 beside 8.16, not
    // 8.16000000000001); the double above stays for the Units/Time (fz-s4060678 A1150, fz-s2491689 A2570).
    let exact = match (duration_type, at_completion_text.as_deref()) {
        _ if add_actual_to_remaining => None,
        ("DT_FixedDrtn", _) | (_, None) => None,
        (_, Some(total)) => {
            let spent = sam_domain::costs::signed_sum(&actual_text, qty("act_ot_qty")).ok();
            match spent {
                Some(spent) if !total.starts_with('-') && !spent.starts_with('-') => sam_domain::costs::difference(total, &spent).ok().map(|d| if d.starts_with('-') { "0".to_owned() } else { d }),
                _ => None,
            }
        }
    };
    // A printed actual of 14 or more significant digits is the standard double cut short: the exact difference from it loses digits the standard behaviour keeps
    // (fz-s6894376 A1100 200 less 186.315789473684 is 13.684210526316, the 13.68 release42105263158; fz-s8443607 A1100 0.145738451528985,
    // A1660 71.2727272727273), so the remaining is the double's own print then.
    let long_actual = actual_text.trim_start_matches(['-', '0', '.']).chars().filter(char::is_ascii_digit).count() >= 14;
    let remaining_text = exact.filter(|_| !long_actual).unwrap_or_else(|| text(remaining));
    if get(row, "act_reg_qty") == actual_text && get(row, "remain_qty") == remaining_text {
        return false;
    }
    set(row, "act_reg_qty", &actual_text);
    set(row, "remain_qty", &remaining_text);
    if remaining_hours > 0.0 && matches!(duration_type, "DT_FixedDUR2" | "") {
        set(row, "remain_qty_per_hr", &crate::xer_calculated::compat_number(remaining / remaining_hours));
    }
    true
}

/// TASK work quantities after Schedule, from the exported assignment rows: Planned, Remaining and
/// Actual Units are the sums of the activity's TASKRSRC target_qty, remain_qty and act_reg_qty plus
/// nonlabor or material assignments, which add nothing to its labor units (the 25.12 release: every TASK work quantity of
/// the 475 and coverage development exports whose activity has assignments, 25,697 values, e.g.
/// pub-xernative-wk2 TP/110 75 against the file's 79), and the Nonlabor units (target_equip_qty, remain_equip_qty,
/// act_equip_qty) are the sums of its nonlabor (RT_Equip) assignments when it has one (wk2 TP/10 176 against 304).
/// An activity without assignments keeps its cells, and one without a nonlabor assignment its Nonlabor units
/// (pub-xer-checker-expressway BEW/IN/GEN/1080 kept 857.999999 beside material rows only). One without a labor or
/// activities with nonlabor assignments only and labor units in the file, pub-xer-parser-test A1075, A1160, A1245, A1330,
/// Where an assignment quantity came from the standard arithmetic (`Calculated::unprinted`), the standard behaviour adds the doubles behind the printed
/// quantities and prints the sum (nightcov: a reference case 134.5454545454545 + 456, the 25.12 release 590.545454545454 where the printed
/// parts give 590.545454545455); the other sums stay exact.
fn roll_up_work(overlay: &mut Overlay<'_>, pid: &str, unprinted: Option<&BTreeMap<(String, String), f64>>) -> Result<()> {
    let kinds: BTreeMap<String, String> = overlay
.rows("RSRC")
.iter()
.map(|r| (get(r, "rsrc_id").to_owned(), get(r, "rsrc_type").to_owned()))
.collect();
    let zero = || -> [String; 3] { ["0".into(), "0".into(), "0".into()] };
    // Per activity: labor totals when it has a labor or role-only assignment, and the nonlabor totals when it has a
    // nonlabor assignment.
    let mut sums = BTreeMap::<String, (Option<[String; 3]>, Option<[String; 3]>)>::new();
    // The same totals in double arithmetic, and whether a part of each came from an unprinted double (by activity, labor / nonlabor).
    let mut doubles = BTreeMap::<(String, bool), ([f64; 2], [bool; 2])>::new();
    for a in overlay.rows("TASKRSRC").iter().filter(|a| get(a, "proj_id") == pid) {
        let entry = sums.entry(get(a, "task_id").to_owned()).or_insert((None, None));
        let rsrc = get(a, "rsrc_id");
        let role_only = rsrc.is_empty() && !get(a, "role_id").is_empty();
        let kind = kinds.get(rsrc).map(String::as_str).filter(|k| !k.is_empty()).unwrap_or(get(a, "rsrc_type"));
        let labor = role_only || kind == "RT_Labor";
        let total = if labor {
            entry.0.get_or_insert_with(zero)
        } else if kind == "RT_Equip" {
            entry.1.get_or_insert_with(zero)
        } else {
            continue;
        };
        let qty = |field: &str| match get(a, field) { "" => "0", v => v };
        total[0] = sam_domain::costs::signed_sum(&total[0], qty("target_qty"))?;
        total[1] = sam_domain::costs::signed_sum(&total[1], qty("remain_qty"))?;
        let float = doubles.entry((get(a, "task_id").to_owned(), labor)).or_insert(([0.0; 2], [false; 2]));
        for (i, field) in ["target_qty", "remain_qty"].into_iter().enumerate() {
            // Only while the row still holds that double's print (a later step may have changed the quantity).
            let held = unprinted
.and_then(|m| m.get(&(get(a, "taskrsrc_id").to_owned(), field.to_owned())))
.filter(|v| crate::xer_calculated::compat_number(**v) == qty(field));
            float.0[i] += held.copied().unwrap_or_else(|| qty(field).parse::<f64>().unwrap_or(0.0));
            float.1[i] |= held.is_some();
        }
        let actual = sam_domain::costs::signed_sum(qty("act_reg_qty"), qty("act_ot_qty"))?;
        total[2] = sam_domain::costs::signed_sum(&total[2], &actual)?;
    }
    let mut tasks = overlay.rows("TASK");
    let mut changed = false;
    for row in tasks.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        let Some((labor, nonlabor)) = sums.get(get(row, "task_id")) else { continue };
        // A total with a part from an unprinted double is the double sum as expected.
        let printed = |totals: &[String; 3], is_labor: bool| -> [String; 3] {
            let mut out = totals.clone();
            if let Some((sum, used)) = doubles.get(&(get(row, "task_id").to_owned(), is_labor)) {
                for (i, (sum, used)) in sum.iter().zip(used).enumerate() {
                    if *used {
                        out[i] = crate::xer_calculated::compat_number(*sum);
                    }
                }
            }
            out
        };
        let labor = labor.as_ref().map(|t| printed(t, true));
        let nonlabor = nonlabor.as_ref().map(|t| printed(t, false));
        let mut columns: Vec<(&str, &String)> = Vec::new();
        if let Some(labor) = &labor {
            columns.extend(["target_work_qty", "remain_work_qty", "act_work_qty"].into_iter().zip(labor.iter()));
        }
        if let Some(nonlabor) = &nonlabor {
            columns.extend(["target_equip_qty", "remain_equip_qty", "act_equip_qty"].into_iter().zip(nonlabor.iter()));
        }
        for (field, value) in columns {
            // A blank total beside assignment rows summing to 0 is written 0 (r12 units9: fz-s4440901 A1190 / A1470 / A1570 / A2280 /
            // A3190 / A3260, Complete Tasks with zero labor assignments: The 25.12 release wrote target and actual work 0 on 6 of 6, no
            // counter-example in cx25 + fuzz true inputs; an activity without assignments keeps its blanks).
            let same = !get(row, field).is_empty() && sam_domain::costs::signed_equal(get(row, field), value).unwrap_or(false);
            // A file without the column gets the total too (xerformat3: xf-missing-currency, xf-same-resource-twice, the 25.12 release
            // wrote 16 on an activity with one 16-hour labor assignment; the column then joins the table).
            if !same {
                set(row, field, value);
                changed = true;
            }
        }
    }
    if changed {
        overlay.replace("TASK", tasks);
    }
    Ok(())
}

/// The columns the 25.12 release writes into a TASKRSRC row it creates with Edit > Assign > Resources (opdiff2 od-b-asgrsrc, the
/// level, the resource's overtime factor (1 when it has none), no price or cost until a Schedule or Recalculate prices
/// the row, the activity's planned dates as the row's target and remaining dates, the timesheet and period columns at
/// their zero values.
fn new_assignment_defaults(row: &mut Cells, resources: &[Cells], role_links: &[Cells], tasks: &BTreeMap<String, Cells>) {
    if get(row, "rsrc_id").is_empty() {
        // A role-only assignment (od-b-asgrole, the 25.12 release: ENG.ENG.SITE on A1070): priced from the role's rate, so its costs
        // stay as projected; only the activity's planned dates are added.
        if get(row, "skill_level").is_empty() {
            set(row, "skill_level", "3");
        }
        if let Some(task) = tasks.get(get(row, "task_id")) {
            let (start, end) = (get(task, "target_start_date").to_owned(), get(task, "target_end_date").to_owned());
            let restart = Some(get(task, "restart_date")).filter(|d| !d.is_empty()).map_or(start.clone(), str::to_owned);
            let reend = Some(get(task, "reend_date")).filter(|d| !d.is_empty()).map_or(end.clone(), str::to_owned);
            for (cell, value) in [("target_start_date", start), ("target_end_date", end), ("restart_date", restart), ("reend_date", reend)] {
                set(row, cell, &value);
            }
        }
        return;
    }
    let resource = resources.iter().find(|r| get(r, "rsrc_id") == get(row, "rsrc_id"));
    if get(row, "role_id").is_empty()
        && let Some(role) = resource.map(|r| get(r, "role_id").to_owned()).filter(|r| !r.is_empty())
    {
        if let Some(link) = role_links.iter().find(|l| get(l, "rsrc_id") == get(row, "rsrc_id") && get(l, "role_id") == role) {
            let skill = get(link, "skill_level").to_owned();
            set(row, "skill_level", &skill);
        }
        set(row, "role_id", &role);
    }
    if get(row, "ot_factor").is_empty() {
        let factor = resource.map(|r| get(r, "ot_factor").to_owned()).filter(|f| !f.is_empty()).unwrap_or_else(|| "1".into());
        set(row, "ot_factor", &factor);
    }
    set(row, "cost_per_qty", "");
    for cell in ["target_cost", "remain_cost", "act_reg_cost", "act_ot_cost", "act_this_per_cost"] {
        set(row, cell, "0.0000");
    }
    set(row, "act_this_per_qty", "0");
    set(row, "ts_pend_act_end_flag", "N");
    if let Some(task) = tasks.get(get(row, "task_id")) {
        let (start, end) = (get(task, "target_start_date").to_owned(), get(task, "target_end_date").to_owned());
        let restart = Some(get(task, "restart_date")).filter(|d| !d.is_empty()).map_or(start.clone(), str::to_owned);
        let reend = Some(get(task, "reend_date")).filter(|d| !d.is_empty()).map_or(end.clone(), str::to_owned);
        for (cell, value) in [("target_start_date", start), ("target_end_date", end), ("restart_date", restart), ("reend_date", reend)] {
            set(row, cell, &value);
        }
    }
}

/// A WBS element added after the import takes what the 25.12 release gives a new element (opdiff2 od-b-wbsadd, the export after
/// Edit > Add under Build stage one): the parent's responsible OBS, the next sequence number among its siblings (1 for
/// the first child), zero earned value user values and costs, and the percent-complete / remaining-hours techniques.
/// The standard WBS sequence numbers after a reorder, a re-parenting or an added element. `desired` is the document's
/// sibling position of every WBS row; `original` the file's own projection (its parent per row). Within each parent, the
/// elements that kept their parent take the file's own sequence numbers again, in the document's order (the numbers a
/// group held are permuted, so the numbering base of the file, e.g. 10, 20, 30, stays); an element that arrived (new, or
/// moved under this parent) follows after the highest, one number each (the standard number for an added element: the
/// sibling maximum plus one). A group whose numbers cannot be read is left as it is.
fn renumber_siblings(output: &mut [Cells], original: &BTreeMap<String, Cells>, desired: &[(String, i64)], pid: &str) {
    let position: BTreeMap<&str, i64> = desired.iter().map(|(id, pos)| (id.as_str(), *pos)).collect();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, row) in output.iter().enumerate() {
        if get(row, "proj_id") == pid && position.contains_key(get(row, "wbs_id")) {
            groups.entry(get(row, "parent_wbs_id").to_owned()).or_default().push(i);
        }
    }
    for members in groups.values() {
        let kept = |i: &usize| original.get(get(&output[*i], "wbs_id")).is_some_and(|old| {
            // The project's root WBS has no parent in the projection but keeps the file's external EPS link in the
            // overlay row: it stays where it was and keeps its own number (the 25.12 release keeps a root seq_num of 0, 10, 101).
            get(old, "parent_wbs_id").is_empty() || get(old, "parent_wbs_id") == get(&output[*i], "parent_wbs_id")
        });
        let mut unmoved: Vec<usize> = members.iter().copied().filter(|i| kept(i)).collect();
        let mut arrived: Vec<usize> = members.iter().copied().filter(|i| !kept(i)).collect();
        let values: Option<Vec<i64>> = unmoved.iter().map(|i| output[*i].get("seq_num").and_then(|v| v.trim().parse::<i64>().ok())).collect();
        let Some(mut values) = values else { continue };
        values.sort_unstable();
        unmoved.sort_by_key(|i| position[get(&output[*i], "wbs_id")]);
        for (i, value) in unmoved.iter().zip(&values) {
            set(&mut output[*i], "seq_num", &value.to_string());
        }
        arrived.sort_by_key(|i| position[get(&output[*i], "wbs_id")]);
        let mut next = values.last().copied().unwrap_or(0);
        for i in arrived {
            next += 1;
            set(&mut output[i], "seq_num", &next.to_string());
        }
    }
}

fn new_wbs_defaults(row: &mut Cells, written: &[Cells]) {
    let parent = get(row, "parent_wbs_id").to_owned();
    if get(row, "obs_id").is_empty()
        && let Some(parent_row) = written.iter().find(|r| get(r, "wbs_id") == parent)
    {
        let obs = get(parent_row, "obs_id").to_owned();
        set(row, "obs_id", &obs);
    }
    let next = written
.iter()
.filter(|r| get(r, "proj_id") == get(row, "proj_id") && get(r, "parent_wbs_id") == parent)
.filter_map(|r| get(r, "seq_num").trim().parse::<i64>().ok())
.max()
.map_or(1, |m| m + 1);
    set(row, "seq_num", &next.to_string());
    for (field, value) in [
        ("ev_user_pct", "0"), ("ev_etc_user_value", "0"), ("orig_cost", "0.0000"), ("indep_remain_total_cost", "0.0000"),
        ("ev_compute_type", "EC_Cmp_pct"), ("ev_etc_compute_type", "EE_Rem_hr"),
    ] {
        if get(row, field).is_empty() {
            set(row, field, value);
        }
    }
}

fn calculated_model(row: &mut Cells, new: &Cells) {
    for field in CALCULATED_MODEL_FIELDS {
        if let Some(value) = new.get(*field) {
            set(row, field, value);
        }
    }
}

/// R25-RESPROG: an imported assignment's actual dates follow its activity's progress when the status or an actual date
/// changed since the file (the same rule as `sam_commands::assignments::follow_activity_progress`; the reference program's own
/// exports: 99.7 % (started) and 99.8 % (finished) of the assignments carry the activity's dates). A started activity
/// gives an assignment without an actual start its own; a finished one gives both (a valid date of the assignment's own is
/// kept); one back at Not Started takes its assignments' dates away; one reopened takes away the finish it had given.
fn follow_row_dates(row: &mut Cells, now: &sam_domain::schedule::Activity, old: &sam_domain::schedule::Activity) {
    if now.status == old.status && now.actual_start == old.actual_start && now.actual_finish == old.actual_finish {
        return;
    }
    match now.status.as_str() {
        "not_started" => {
            if old.status != "not_started" {
                set(row, "act_start_date", "");
                set(row, "act_end_date", "");
            }
        }
        "in_progress" => {
            if old.status == "completed" && old.actual_finish.as_deref().is_some_and(|f| !f.is_empty() && get(row, "act_end_date") == f) {
                set(row, "act_end_date", "");
            }
            if get(row, "act_start_date").is_empty() {
                if let Some(start) = &now.actual_start {
                    set(row, "act_start_date", start);
                }
            }
        }
        "completed" => {
            if get(row, "act_start_date").is_empty() {
                if let Some(start) = &now.actual_start {
                    set(row, "act_start_date", start);
                }
            }
            let (own_start, own_end) = (get(row, "act_start_date").get(..16), get(row, "act_end_date").get(..16));
            let valid = matches!((own_start, own_end), (Some(s), Some(e)) if e >= s);
            if !valid {
                if let Some(finish) = &now.actual_finish {
                    set(row, "act_end_date", finish);
                }
            }
        }
        _ => {}
    }
}

/// Assignment costs after Schedule for an assignment priced from its resource (cost_per_qty_source_type
/// ST_Rsrc, rate_type COST_PER_QTY, cost linked to units) whose resource has one undated rate: Budgeted,
/// Remaining and Actual Regular Cost are its target_qty, remain_qty and act_reg_qty at that rate, also
/// assignments in the 25.12 release development exports; dd-zero-pv-02 A1010 80 h x 60 = 4800). Dated or
/// several rates, other rate types and overtime cost keep the cells: unverified.
/// An imported assignment follows its activity's progress after the import (Update Progress, Apply Actuals): the share of
/// the remaining units that the burned remaining duration covers moves from remaining to actual regular units, and a
/// Finished activity holds all its units as actual. The assignment's actual dates follow the activity's.
///
/// True when the activity's progress moved this In Progress row (units burned, or the remaining duration entered above or below
/// what the units gave): the caller then writes the Units/Time again, `remaining_after_progress`.
fn progress_to_row(row: &mut Cells, now: &sam_domain::schedule::Activity, old: &sam_domain::schedule::Activity) -> bool {
    let hours = |h: Option<sam_domain::schedule::Hours>| h.and_then(|h| h.whole());
    let (src_remaining, now_remaining) = (hours(old.remaining_duration_hours), hours(now.remaining_duration_hours));
    if now.status == "not_started" || (now.status == old.status && now_remaining == src_remaining) {
        return false;
    }
    let before = match (old.status.as_str(), src_remaining) {
        ("in_progress", Some(r)) => f64::from(r),
        _ => hours(Some(old.duration_hours)).map_or(0.0, f64::from),
    };
    let fraction = match (now.status.as_str(), now_remaining) {
        ("completed", _) => 1.0,
        (_, Some(r)) if before > 0.0 => (1.0 - f64::from(r) / before).clamp(0.0, 1.0),
        _ => return false,
    };
    let number = |v: &str| v.trim().parse::<f64>().unwrap_or(0.0);
    let text = |v: f64| {
        let t = format!("{:.6}", (v * 1e6).round() / 1e6);
        let t = t.trim_end_matches('0').trim_end_matches('.');
        if t.is_empty() { "0".to_owned() } else { t.to_owned() }
    };
    // A Level of Effort that Schedule completes keeps no remaining units, and they do not become actual: The 25.12 release fuzz exports
    //: fz-s5255498 A1970 4 remaining, 0 actual -> 0 and
    // 0; fz-s6703525 A1130 34 remaining, -20 actual -> 0 and 0 (moving the remaining into actual gives 14); fz-s5976273 A1170
    // 16 and 22 remaining, -16 and -12 actual -> 0 and 0. A negative actual (the projects do not allow negative actuals) is
    // written as 0. The assignment's actual dates are the LOE's (A1970 06-03 08:00 -> 04:00, the LOE's new start). No LOE of
    // the 475, coverage or corpus development exports completes with remaining units (loeasg2.py), so nothing else moves.
    if now.activity_type == "level_of_effort" && now.status == "completed" {
        set(row, "remain_qty", "0");
        if number(get(row, "act_reg_qty")) < 0.0 {
            set(row, "act_reg_qty", "0");
        }
        if let Some(start) = &now.actual_start {
            set(row, "act_start_date", start);
        }
        if let Some(finish) = &now.actual_finish {
            set(row, "act_end_date", finish);
        }
        return false;
    }
    let remaining = number(get(row, "remain_qty"));
    let burned = if now.status == "completed" { remaining } else { remaining * fraction };
    let actual = number(get(row, "act_reg_qty"));
    set(row, "act_reg_qty", &text(actual + burned));
    set(row, "remain_qty", &text(remaining - burned));
    if burned > 0.0 {
        if get(row, "act_start_date").is_empty() {
            if let Some(start) = &now.actual_start {
                set(row, "act_start_date", start);
            }
        }
        if now.status == "completed" {
            if let Some(finish) = &now.actual_finish {
                set(row, "act_end_date", finish);
            }
        }
    }
    now.status != "completed"
}

/// R25-REMRATE: the Remaining Units/Time of an In Progress Fixed Duration and Units row that `progress_to_row` just moved.
/// The calculation divides the units the assignment held at the import by the new Remaining Duration (47,192 planned over 72 h =
/// 655.44 an hour), so the file said 14,157.6 units remain at 655.44 an hour, which the reference program reads as 21.6 h and
/// imports as the activity's Remaining Duration (month files: BA-P2-10 72 -> 21.6 h, 13 activities). The same where the sheet entered a
/// Remaining Duration longer than the units' (BEW/EL/GEN/1000: 576 h beside units at 548 h, which the reference cut to 548). The reference's own files hold
/// remain_qty_per_hr = remain_qty / the activity's Remaining Duration on 9,461 of 9,838 In Progress Task Dependent Fixed Duration and
/// Units rows (the rest: assignments with a shorter span of their own); `curved_units` and Update Progress write the same for it.
/// None when there is nothing to divide (no remaining hours or units).
///
/// R26-UNITS: the same for the other three duration types, by the one table every edit uses (`sam_domain::duration_types`). A type that
/// holds the units (Fixed Units, Fixed Duration and Units) gets Units/Time = units over the Remaining Duration; a type that holds the
/// Units/Time (Fixed Units/Time, Fixed Duration and Units/Time) gets units = Units/Time x the Remaining Duration. The reference program
/// reads a row back as a Remaining Duration of units over Units/Time, so a row where the two disagree with the activity's would change
/// its duration (r25-remrate); the reference's own files agree on 201 of 207 Fixed Units, 165 of 179 Fixed Units/Time and 188 of 196
/// Fixed Duration and Units/Time In Progress rows (r26-units research). A row that already agrees keeps the file's own text.
/// Returns the columns to write with their text (a type that holds the Units/Time also writes the one the row held back, should the calculation have moved it).
fn remaining_after_progress(row: &Cells, held_rate: &str, remaining_hours: &str, duration_type: &str) -> Vec<(&'static str, String)> {
    let number = |v: &str| v.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let (Some(hours), Some(units)) = (number(remaining_hours).filter(|h| *h > 0.0), number(get(row, "remain_qty")).filter(|u| *u > 0.0)) else { return vec![] };
    let compat = crate::xer_calculated::compat_number;
    match duration_type {
        "fixed_duration_and_units" => vec![("remain_qty_per_hr", compat(units / hours))],
        "fixed_units" => {
            let rate = number(get(row, "remain_qty_per_hr")).filter(|r| *r > 0.0);
            if rate.is_none_or(|rate| (units / rate - hours).abs() >= 1.0 / 120.0) { vec![("remain_qty_per_hr", compat(units / hours))] } else { vec![] }
        }
        // The Units/Time the row held before the calculation stays (the type holds it); the units follow the duration.
        "fixed_units_per_time" | "fixed_duration" => {
            let Some(rate) = number(held_rate).filter(|r| *r > 0.0).or_else(|| number(get(row, "remain_qty_per_hr")).filter(|r| *r > 0.0)) else { return vec![] };
            let mut writes = Vec::new();
            if number(get(row, "remain_qty_per_hr")) != Some(rate) && !held_rate.trim().is_empty() {
                writes.push(("remain_qty_per_hr", held_rate.to_owned()));
            }
            if (units / rate - hours).abs() >= 1.0 / 120.0 {
                writes.push(("remain_qty", compat(rate * hours)));
            }
            writes
        }
        _ => vec![],
    }
}

/// The 21 percentages of each resource curve the file holds (RSRCCURVDATA pct_usage_0 to pct_usage_20), by curv_id.
fn curve_usage(overlay: &Overlay<'_>) -> BTreeMap<String, Vec<f64>> {
    overlay
.rows("RSRCCURVDATA")
.iter()
.map(|c| {
            let usage = (0..=20).map(|k| get(c, &format!("pct_usage_{k}")).trim().parse::<f64>().unwrap_or(0.0)).collect();
            (get(c, "curv_id").to_owned(), usage)
        })
.collect()
}

/// The working minutes an activity has worked from its actual start to `date` on its calendar, without a suspension: up to its Suspend
/// no Resume Date, Data Date 29-Apr 10:30 on a 9-hour day: 18 h worked, its Bell Shaped units 39.84 of 48 = the curve at 18 of 27 h).
fn worked_minutes(calendar: &sam_domain::schedule::Calendar, start: &str, suspend: &str, resume: &str, date: &str) -> Option<i64> {
    let span = |from: &str, to: &str| -> Option<i64> {
        let (from, to) = (from.get(..16)?, to.get(..16)?);
        if from >= to {
            return Some(0);
        }
        crate::near::working_minutes_between(calendar, from, to).ok().map(|m| m.max(0))
    };
    let suspended = suspend.get(..16).filter(|s| start.get(..16).is_some_and(|a| *s > a));
    match suspended {
        Some(suspend) => {
            let until = if suspend < date.get(..16)? { suspend } else { date };
            let again = if resume.get(..16).is_some() { span(resume, date)? } else { 0 };
            Some(span(start, until)? + again)
        }
        None => span(start, date),
    }
}

/// The share of a curve's units spent by `done` (0 to 1) of the duration: each twentieth carries its own percentage
/// (pct_usage_1 to pct_usage_20), spent evenly inside it. None for a curve without units.
fn curve_share(usage: &[f64], done: f64) -> Option<f64> {
    let total: f64 = usage.get(1..)?.iter().sum();
    if total <= 0.0 || usage.len() < 21 {
        return None;
    }
    let steps = done.clamp(0.0, 1.0) * 20.0;
    let whole = (steps.floor() as usize).min(20);
    let part = if whole < 20 { (steps - whole as f64) * usage[whole + 1] } else { 0.0 };
    Some((usage[1..=whole].iter().sum::<f64>() + part) / total)
}

/// What `curve_to_row` needs besides the row: the assignment's curve, its activity's calendar, the Data Date now and at the import.
struct CurveStep<'a> {
    usage: &'a [f64],
    /// No curve: the share is the elapsed share itself (upp3), spread only for an In Progress result, the Remaining Units/Time kept.
    linear: bool,
    calendar: Option<std::sync::Arc<sam_domain::schedule::Calendar>>,
    data_date: &'a str,
    previous_data_date: &'a str,
}

/// Update Progress (or Apply Actuals) on an assignment with a resource curve whose resource computes its actuals (RSRC
/// - an In Progress activity's actual units are its Planned Units (target_qty) times the curve's share of the elapsed part of
///   the duration, elapsed = the working time from the actual start to the Data Date over that plus the Remaining Duration;
///   the remaining units are the rest and the Remaining Units/Time the remaining units over the Remaining Duration, whatever the
///   duration type (rsn: 80 units Front Loaded, 40 of 80 h elapsed: 52 actual, 28 remaining at 0.7 an hour for Fixed Duration and
///   Units, Fixed Duration and Units/Time and Fixed Units; Bell Shaped Fixed Units/Time 40 and 40 at 1; rsq A1050 72 of 80 h: 37.2
///   and 2.8 at 0.35, the file held 20 and 20 at 0.5). The planned total stays: The standard behaviour wrote 40 units where its Schedule had 47.27.
/// - a Finished one holds its Planned Units as actual, and keeps the Remaining Units/Time of the last time spread it: for Fixed
///   Duration and Units, an In Progress one's at the Data Date of the import (rsp A1020: 12 units, 16 of 24 h at the import, 2.8 /
///   8 h = 0.35 kept), a Not Started one's as starts it at the new Data Date with its whole Remaining Duration still ahead
///   (rsn / rsq / rsp A1040: 8 units Back Loaded, 24 h from its Planned Start to the new Data Date, 8 h left: 67.5% spent, 2.6 / 8
///   = 0.325, the file held 1). The other duration types keep the file's Units/Time (rsp A1030 2, A1050 0.5, A1080 0.5).
/// priced the new units (rsn A1020 52 and 28 at 60: 3120 and 1680), which the pricing after this does. Without Update Progress
/// or Apply Actuals moving the activity (status, Remaining Duration or Data Date unchanged since the import) the row is left to
/// `progress_to_row` (None). Uncertain (one capture set): the Not Started rate rule and that only Fixed Duration and Units takes it.
/// Some(the Remaining Units/Time to write after the calculation's own, when the curve sets one) when it handled the row.
fn curve_to_row(row: &mut Cells, now: &sam_domain::schedule::Activity, old: &sam_domain::schedule::Activity, step: &CurveStep<'_>) -> Option<Option<String>> {
    let completed = now.status == "completed";
    if (!completed && now.status != "in_progress") || old.status == "completed" || now.activity_type == "level_of_effort" || (completed && step.linear) {
        return None;
    }
    let minutes = |h: Option<sam_domain::schedule::Hours>| h.map(|h| i64::from(h.minutes()));
    let moved = now.status != old.status || minutes(now.remaining_duration_hours) != minutes(old.remaining_duration_hours) || step.data_date != step.previous_data_date;
    let number = |v: &str| v.trim().parse::<f64>().ok();
    let budget = number(get(row, "target_qty")).filter(|b| *b > 0.0)?;
    if !moved || curve_share(step.usage, 0.0).is_none() {
        return None;
    }
    // The working time from `start` to `date` on the activity calendar, in minutes.
    let elapsed = |a: &sam_domain::schedule::Activity, date: &str| -> Option<i64> {
        let text = |v: &Option<String>| v.clone().unwrap_or_default();
        worked_minutes(step.calendar.as_ref()?, a.actual_start.as_deref()?, &text(&a.suspend_date), &text(&a.resume_date), date)
    };
    // Share spent and Remaining Units/Time of the curve when `done` minutes are worked and `left` remain.
    let spread = |done: i64, left: i64| -> Option<(f64, Option<f64>)> {
        if done + left <= 0 {
            return None;
        }
        let share = curve_share(step.usage, done as f64 / (done + left) as f64)?;
        let rate = (left > 0).then(|| budget * (1.0 - share) / (left as f64 / 60.0));
        Some((share, rate))
    };
    let (share, rate) = if completed {
        let fixed_duration_and_units = now.duration_type == "fixed_duration_and_units";
        let last = match old.status.as_str() {
            "in_progress" => spread(elapsed(old, step.previous_data_date).unwrap_or(0), minutes(old.remaining_duration_hours).unwrap_or(0)),
            _ => spread(elapsed(now, step.data_date).unwrap_or(0), minutes(Some(old.duration_hours)).unwrap_or(0)),
        };
        (1.0, last.and_then(|(_, rate)| rate).filter(|_| fixed_duration_and_units))
    } else {
        let left = minutes(now.remaining_duration_hours).unwrap_or(0);
        spread(elapsed(now, step.data_date)?, left)?
    };
    let text = crate::xer_calculated::compat_number;
    let overtime = number(get(row, "act_ot_qty")).unwrap_or(0.0);
    set(row, "act_reg_qty", &text(budget * share - overtime));
    set(row, "remain_qty", &text(budget - budget * share));
    let rate = rate.filter(|_| !step.linear).map(crate::xer_calculated::compat_number);
    if let Some(rate) = &rate {
        set(row, "remain_qty_per_hr", rate);
    }
    if get(row, "act_start_date").is_empty() {
        if let Some(start) = &now.actual_start {
            set(row, "act_start_date", start);
        }
    }
    if completed {
        if let Some(finish) = &now.actual_finish {
            set(row, "act_end_date", finish);
        }
    }
    Some(rate)
}

/// Budgeted, Actual Regular and Remaining cost of an assignment whose resource has dated rates (or several): the
/// units of the window (target dates, actual dates up to the remaining start, remaining dates) spread evenly over its
/// working time on the activity calendar, each part at the rate in effect from its start (a rate with no start date
/// is the first). A cell that cannot be worked out stays as it is.
///
/// Which dates take the prices depends on the last pricing event: an
/// assignment not touched by one is priced as the import priced it, its remaining (and a not-started activity's
/// planned) work on consecutive working days from the data date of the import, after its lag; Update Progress moves
/// the assignments of activities that start on or before the new data date to their scheduled dates, Apply Actuals
/// and Recalculate Assignment Costs move every assignment (`AssignmentPricing`). Actual work is always priced on its
/// actual dates; Recalculate also writes the price in force at the start into the assignment's price.
fn dated_rate_costs(
    assignments: &mut [Cells], rates: &[Cells], pid: &str, data_date: &str, import_data_date: &str,
    pricing: Option<sam_domain::workspace::AssignmentPricing>, recalculate_after_schedule: bool,
    import_units: &BTreeMap<String, ([f64; 5], [String; 4])>,
    calendar_of: &(dyn Fn(&str) -> Option<std::sync::Arc<sam_domain::schedule::Calendar>> + Sync),
) {
    let none = sam_domain::workspace::AssignmentPricing::default();
    let pricing = pricing.unwrap_or(none);
    let mut by_resource = BTreeMap::<(String, &str), Vec<(String, f64)>>::new();
    for rate in rates {
        for column in ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"] {
            let price: f64 = get(rate, column).trim().parse().unwrap_or(f64::NAN);
            by_resource.entry((get(rate, "rsrc_id").to_owned(), column)).or_default().push((get(rate, "start_date").to_owned(), price));
        }
    }
    for list in by_resource.values_mut() {
        list.sort_by(|a, b| a.0.cmp(&b.0));
    }
    // Recalculate Assignment Costs ran (the command: `rates_written`; the Schedule option): prices from the rates in force at the start.
    let recalculating = recalculate_after_schedule || pricing.rates_written;
    // Each assignment row is priced on its own, so the rows are priced side by side.
    let process = |row: &mut Cells| {
        if get(row, "proj_id") != pid {
            return;
        }
        // Opdiff r8: Recalculate Assignment Costs
        // (the command, the Schedule option, or the cost recalculation of Level) writes ot_factor 1 into an assignment whose cell was blank.
        if recalculating && row.contains_key("ot_factor") && get(row, "ot_factor").trim().is_empty() {
            set(row, "ot_factor", "1");
        }
        let Some(column) = price_column(get(row, "rate_type")) else { return };
        if get(row, "cost_per_qty_source_type") != "ST_Rsrc" || get(row, "cost_qty_link_flag") != "Y" {
            return;
        }
        let Some(list) = by_resource.get(&(get(row, "rsrc_id").to_owned(), column)) else { return };
        // changes no price, also after Apply Actuals or Recalculate Assignment Costs).
        let same_units = |values: &[String; 7]| {
            let units = |field: &str, held: &str| get(row, field).trim().parse::<f64>().ok() == held.trim().parse::<f64>().ok();
            units("target_qty", &values[4]) && units("remain_qty", &values[5]) && units("act_reg_qty", &values[6])
        };
        if let Some(values) = pricing.frozen.get(get(row, "taskrsrc_id")).filter(|v| !recalculate_after_schedule && same_units(v)) {
            for (cell, value) in ["target_cost", "remain_cost", "act_reg_cost", "cost_per_qty"].iter().zip(&values[..4]) {
                if row.contains_key(*cell) && !value.is_empty() {
                    set(row, cell, value);
                }
            }
            return;
        }
        if list.len() < 2 && list.first().is_none_or(|r| r.0.is_empty()) || list.iter().any(|r| r.1.is_nan()) {
            // Run9: one undated rate
            // is this early return, so the blank cost_per_qty that follows a recalculation (the command or the Schedule option) never
            // reached it. A rate with a blank date has none in force at the assignment's start (the standard behaviour stamps it with the import time).
            if recalculating && row.contains_key("cost_per_qty") && list.len() < 2 && !list.iter().any(|r| r.1.is_nan()) {
                set(row, "cost_per_qty", "");
            }
            return; // one undated rate: `resource_rate_costs`
        }
        let Some(calendar) = calendar_of(get(row, "task_id")) else { return };
        let minutes = |from: &str, to: &str| -> i64 {
            if from.len() < 16 || to.len() < 16 || from[..16] >= to[..16] { 0 } else {
                crate::near::working_minutes_between(&calendar, &from[..16], &to[..16]).unwrap_or(0).max(0)
            }
        };
        let priced = |units: f64, from: &str, to: &str| -> Option<f64> {
            let total = minutes(from, to);
            if total <= 0 {
                return None;
            }
            let mut cost = 0.0;
            for (i, (start, price)) in list.iter().enumerate() {
                let lo = if i == 0 || start.is_empty() { from.to_owned() } else if start.as_str() > from { start.clone() } else { from.to_owned() };
                let hi = match list.get(i + 1) { Some((next, _)) if next.as_str() < to => next.clone(), _ => to.to_owned() };
                cost += units * price * minutes(&lo, &hi) as f64 / total as f64;
            }
            Some(cost)
        };
        let number = |k: &str| get(row, k).trim().parse::<f64>().unwrap_or(0.0);
        let (mut target, mut remain, mut actual) = (number("target_qty"), number("remain_qty"), number("act_reg_qty"));
        // Run12 xcalc (fz-s7073122 A1020: a Completed assignment whose actual units were zeroed keeps the cost of the actual units it held,
        // `xer_calculated::assignment`).
        if actual == 0.0 && !get(row, "act_end_date").is_empty() && !get(row, "act_start_date").is_empty() && !get(row, "curv_id").is_empty()
            && let Some(held) = import_units.get(get(row, "taskrsrc_id")).map(|v| v.0[2]).filter(|h| *h != 0.0)
        {
            actual = held;
        }
        let restart = get(row, "restart_date").to_owned();
        // An assignment still in progress has worked up to the Data Date.
        let _ = &restart;
        let actual_end = if get(row, "act_end_date").is_empty() { data_date.to_owned() } else { get(row, "act_end_date").to_owned() };
        let key = |t: &str| t.get(..16).unwrap_or(t).to_owned();
        let work_start = if get(row, "act_start_date").is_empty() { get(row, "restart_date") } else { get(row, "act_start_date") };
        // "Recalculate assignment costs after scheduling" prices every assignment on its scheduled dates at each Schedule
        // (the 25.12 release, steps-level-recalc-costs: A1020 576 = 8 units at 72 on its scheduled 22-23 Mar, the import's data date 1 Mar
        // gives 480).
        let on_schedule = pricing.on_schedule || recalculate_after_schedule
            || (!import_data_date.is_empty() && key(data_date) > key(import_data_date) && !work_start.is_empty() && key(work_start) <= key(data_date));
        // The import's window: `length` working minutes from the data date, after `lag_hours` of lag.
        let from_data_date = |length: i64, lag_hours: &str| -> Option<(String, String)> {
            if import_data_date.len() < 16 || length <= 0 {
                return None;
            }
            let lag = (lag_hours.trim().parse::<f64>().unwrap_or(0.0) * 60.0).round() as i64;
            let begin = if lag > 0 { crate::near::assignment_span(&calendar, &import_data_date[..16], &import_data_date[..16], lag).ok()?.0 } else { import_data_date[..16].to_owned() };
            let end = crate::near::assignment_span(&calendar, &begin, &begin, length).ok()?.0;
            Some((begin, end))
        };
        // fz-s2633312 A1090, fz-s9256919 A1030, fz-s9758623 A1030, fz-s6519153 A1060, fz-s3955271 A1110): the import priced the
        // units the file held and Schedule does not price again, so an Expected Finish or a curve that moved the units afterwards
        // leaves the cost at the imported units (A1690: 80 imported units at 118.75 = 9500 beside a remaining 16; A1030 of s9256919:
        let unfinished = get(row, "act_end_date").is_empty();
        let imported = if on_schedule || !unfinished { None } else { import_units.get(get(row, "taskrsrc_id")) };
        let (target_from, target_to) = (get(row, "target_start_date").to_owned(), get(row, "target_end_date").to_owned());
        let (remain_from, remain_to) = (get(row, "restart_date").to_owned(), get(row, "reend_date").to_owned());
        // The windows the import priced are as long as the file's own dates made them (fz-s7720473 A1120: 160 h imported, 164 h scheduled,
        // 3337.1429 where the scheduled length gave 3355.8974).
        let (mut target_len, mut remain_len) = (minutes(&target_from, &target_to), minutes(&remain_from, &remain_to));
        // assignment's own scheduled span, not the activity's imported duration (A1930: 56 h scheduled beside 80 h imported; 8 of the 56 h
        // from the data date after its 24 h lag fall after the 44 rate that starts on 2027-04-09 = 1/7, 1622.8571; A1120: 112 h beside 160 h,
        if let Some(([t, r, a, _, _], [ts, te, rs, re])) = imported {
            if remain > 0.0 {
                // Run12 costs7 (fz-s4376650 ACT-0010 RES1LABOR, dated rates: target_qty 0 and target_cost 0.0000 beside remaining 570): a
                // target that Schedule left with no units is priced 0, not at the import's target units (the rule of costs4 for the undated
                // rows, `resource_rate_costs`).
                let t = if get(row, "target_qty").trim().parse::<f64>().is_ok_and(|v| v == 0.0) { &0.0 } else { t };
                (target, remain, actual) = (*t, *r, *a);
                if !ts.is_empty() && !te.is_empty() {
                    target_len = minutes(ts, te);
                }
                if !rs.is_empty() && !re.is_empty() {
                    remain_len = minutes(rs, re);
                }
            }
        }
        // Run12 xcalc (the 25.12 release probe c1-fixed-duration-dated-rate, 6 Not Started scenarios, fz-s4376650 ACT-0036 RES4: remain_cost 7275 = 40 units
        // over the 160 h import duration from the data date, SAM's scheduled 116 h gave 7189.66): the remaining window of a Not Started
        // Fixed Duration and Units/Time activity with no dates of its own is the import's Remaining Duration, not the scheduled span.
        if let Some(([_, _, _, _, hours], [_, _, rs, re])) = imported {
            if *hours > 0.0 && get(row, "act_start_date").is_empty() && (rs.is_empty() || re.is_empty()) {
                remain_len = (hours * 60.0).round() as i64;
            }
        }
        // Grid probe dr1 (the 25.12 release, Fixed Duration RD, dated rates 85 / 100 / 120, window qty / rate 160 / 197 / 240 h against a 160 h duration,
        // Active and Not Started): the target cost is the quantity at the average dated price over the DURATION window from the planned
        // beside 80 h, A1120 112 h beside 160 h). Only the imported Fixed Duration activities (`import_durations`), not after a pricing event.
        let duration_cap = import_units.get(get(row, "taskrsrc_id")).filter(|_| !on_schedule && unfinished).map(|v| (v.0[3] * 60.0).round() as i64).filter(|c| *c > 0);
        if let Some(cap) = duration_cap {
            target_len = target_len.min(cap);
        }
        let target_to_capped = match duration_cap {
            Some(cap) if target_from.len() >= 16 && minutes(&target_from, &target_to) > cap => {
                sam_engine::compat::finish_after(&calendar, &target_from[..16], cap).unwrap_or_else(|_| target_to.clone())
            }
            _ => target_to.clone(),
        };
        let (target_value, remain_value) = if on_schedule {
            (priced(target, &target_from, &target_to), if remain == 0.0 { Some(0.0) } else { priced(remain, &remain_from, &remain_to) })
        } else {
            let remain_value = if remain == 0.0 {
                Some(0.0)
            } else {
                from_data_date(remain_len, get(row, "relag_drtn_hr_cnt")).and_then(|(a, b)| priced(remain, &a, &b))
            };
            let target_value = if get(row, "act_start_date").is_empty() {
                from_data_date(target_len, get(row, "target_lag_drtn_hr_cnt")).and_then(|(a, b)| priced(target, &a, &b))
            } else {
                priced(target, &target_from, &target_to_capped)
            };
            (target_value, remain_value)
        };
        // No planned units cost nothing, a point window included (nightlev: The 25.12 release fz-s7720473 A1170 RES1 / RES5, a lag as long as
        // the activity leaving no units: target_cost 0.0000, where the unpriced point kept the file's 1200.0000).
        let target_value = if target == 0.0 { Some(0.0) } else { target_value };
        let jobs = [
            ("target_cost", target_value),
            ("remain_cost", remain_value),
            // Actual work that the Data Date puts before its own start has no working time to spread over: The 25.12 release
            // (pub-xernative-wk2, material assignments with a rate dated 2013 and actuals from 2014-02-23 under a 2013 Data
            // Date, 3 of 3 rows) priced the units at the rate in force at the actual start (64 at 250 = 16000, 41 at 2 = 82).
            ("act_reg_cost", if actual == 0.0 { Some(0.0) } else {
                priced(actual, get(row, "act_start_date"), &actual_end).or_else(|| {
                    let at = key(get(row, "act_start_date"));
                    list.iter().rev().find(|(start, _)| start.is_empty() || key(start) <= at).map(|(_, price)| actual * price)
                })
            }),
        ];
        // Run12 costs7 (fz-s7793574 A1190 RES2LABOR, dated rate inside the actual period: act_reg_cost 688.5 = 9 x 76.5, act_ot_cost 344.25 =
        // 3 overtime units x factor 1.5 x the same average price 76.5, where the file's 382.5 was 3 x 1.5 x 85): the overtime units are
        // priced on the actual dates like the regular ones, times the overtime factor. Only an assignment with actual overtime units, a factor and
        // a priced actual window; the other rows keep the file's cost.
        let mut jobs = jobs.to_vec();
        if let (Some(units), Some(factor)) = (
            Some(get(row, "act_ot_qty").trim().parse::<f64>().unwrap_or(0.0)).filter(|u| *u > 0.0),
            Some(get(row, "ot_factor").trim().parse::<f64>().unwrap_or(0.0)).filter(|f| *f > 0.0),
) {
            jobs.push(("act_ot_cost", priced(units * factor, get(row, "act_start_date"), &actual_end)));
        }
        for (cell, value) in jobs {
            if let (Some(v), true) = (value, row.contains_key(cell)) {
                set(row, cell, &cost_text(v));
            }
        }
        if pricing.rates_written && row.contains_key("cost_per_qty") {
            let at = if remain > 0.0 || get(row, "act_start_date").is_empty() { get(row, "restart_date") } else { get(row, "act_start_date") };
            let at = key(at);
            // After Recalculate Assignment Costs the 25.12 release leaves cost_per_qty blank where the only rate in force is one with a
            // blank effective date, which it stamps with the import time, so none is in force at the assignment's start (od-rc,
            let in_force = |start: &str| if recalculating { !start.is_empty() && key(start) <= at } else { start.is_empty() || key(start) <= at };
            if let Some((_, price)) = list.iter().rev().find(|(start, _)| in_force(start)) {
                set(row, "cost_per_qty", &format!("{price:.4}"));
            } else if recalculating {
                set(row, "cost_per_qty", "");
            }
        }
    };
    // The browser has one worker (the chunks below then run here, with no thread started).
    let workers = if cfg!(target_arch = "wasm32") { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8) };
    let chunk = assignments.len().div_ceil(workers).max(256);
    std::thread::scope(|scope| {
        let mut chunks = assignments.chunks_mut(chunk);
        let first = chunks.next();
        for part in chunks {
            let work = &process;
            scope.spawn(move || part.iter_mut().for_each(work));
        }
        if let Some(part) = first {
            part.iter_mut().for_each(&process);
        }
    });
}

/// The RSRCRATE price column an assignment's rate_type reads (COST_PER_QTY is Price / Unit, COST_PER_QTY2 to 5 are
/// Price / Unit 2 to 5; the 25.12 release a reference case: 90, 110, 130, 150 over the first rate's 80).
fn price_column(rate_type: &str) -> Option<&'static str> {
    match rate_type {
        "COST_PER_QTY" => Some("cost_per_qty"),
        "COST_PER_QTY2" => Some("cost_per_qty2"),
        "COST_PER_QTY3" => Some("cost_per_qty3"),
        "COST_PER_QTY4" => Some("cost_per_qty4"),
        "COST_PER_QTY5" => Some("cost_per_qty5"),
        _ => None,
    }
}

/// where the standard behaviour imports a file's resources merged by short name (the first, a parentless one, stands for all) and prices every
/// assignment at the surviving resource (A1020 3.25 h x 55 = 178.75 beside the file's 120; A1030 40 x 95 = 3800 beside 85;
/// A1060 COST_PER_QTY2 of a survivor with no Price / Unit 2 is 0). Each duplicate resource id is given its survivor's rate rows
/// and loses its own.
fn merged_resource_rates(rates: Vec<Cells>, resources: &[Cells]) -> Vec<Cells> {
    let mut order: Vec<&Cells> = resources.iter().filter(|r| !get(r, "rsrc_short_name").is_empty()).collect();
    order.sort_by_key(|r| usize::from(!get(r, "parent_rsrc_id").is_empty()));
    let mut kept = BTreeMap::<&str, &str>::new();
    let mut dropped = BTreeMap::<&str, &str>::new();
    for r in order {
        match kept.get(get(r, "rsrc_short_name")) {
            Some(survivor) if *survivor != get(r, "rsrc_id") => {
                dropped.insert(get(r, "rsrc_id"), *survivor);
            }
            Some(_) => {}
            None => {
                kept.insert(get(r, "rsrc_short_name"), get(r, "rsrc_id"));
            }
        }
    }
    if dropped.is_empty() {
        return rates;
    }
    let mut out: Vec<Cells> = rates.iter().filter(|r| !dropped.contains_key(get(r, "rsrc_id"))).cloned().collect();
    for (old, survivor) in dropped {
        for rate in rates.iter().filter(|r| get(r, "rsrc_id") == survivor) {
            let mut copy = rate.clone();
            set(&mut copy, "rsrc_id", old);
            out.push(copy);
        }
    }
    out
}

/// priced from its rows naming a shift period only: The standard behaviour ignores the others (the standard behaviour 25.x help, Define resource shifts:
/// "Shift hours are considered when calculating units and prices... Limits defined outside the boundaries of the
/// shift definition are ignored"). With rows but none naming a period, its assignments cost nothing: R12 development
/// captures hds-shift-target and -not-leveled (the 25.12 release), whose crew's only rate row (80/h) names no period, have
/// budgeted, remaining and actual costs 0 on every ST_Rsrc assignment while each keeps its 80 price; such a resource is
/// given one undated zero rate here. A shifted resource without any rate row is left as before (not captured).
/// Run8-lev: that rate is the project's Default Price / Unit (PROJECT def_cost_per_qty, "for activities without resource or
/// shiftcost.py) price 105 of 105 such assignments at it, every price type alike (fz-s8330389 RES1LABOR, COST_PER_QTY2, 80
/// units: 4440 = 80 x 55.5; fz-s4646823 40 x 35 = 1400; fz-s5511811 A1020 444 = 8 x 55.5), where SAM wrote 0.
fn pricing_rates(rates: Vec<Cells>, resources: &[Cells], default_price: &str) -> Vec<Cells> {
    let shifted: BTreeSet<&str> = resources.iter().filter(|r| !get(*r, "shift_id").trim().is_empty()).map(|r| get(r, "rsrc_id")).collect();
    if shifted.is_empty() {
        return rates;
    }
    let period = |r: &Cells| !get(r, "shift_period_id").trim().is_empty();
    let mut had_rows = BTreeSet::new();
    let mut priced = BTreeSet::new();
    for rate in &rates {
        if let Some(id) = shifted.get(get(rate, "rsrc_id")) {
            had_rows.insert(*id);
            if period(rate) {
                priced.insert(*id);
            }
        }
    }
    let mut out: Vec<Cells> = rates.into_iter().filter(|r| !shifted.contains(get(r, "rsrc_id")) || period(r)).collect();
    for id in had_rows.difference(&priced) {
        let mut zero = Cells::new();
        zero.insert("rsrc_id".into(), (*id).to_owned());
        zero.insert("start_date".into(), String::new());
        let price = if default_price.is_empty() { "0" } else { default_price };
        for column in ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"] {
            zero.insert(column.into(), price.into());
        }
        out.push(zero);
    }
    out
}

// Units and costs are signed: The standard behaviour writes negative actual units and costs, and prices a negative actual quantity to a negative cost
//. Unsigned arithmetic
// refused the whole calculated export of such a file (fz-s5976273, fz-s6703525: 942 values missing in lev-all).
/// The project's Default Price / Unit and the roles that have their own ROLERATE rows.
struct RoleDefault {
    price: String,
    rated: BTreeSet<String>,
}

fn resource_rate_costs(assignments: &mut [Cells], rates: &[Cells], pid: &str, link_budget: bool, import_units: &BTreeMap<String, ([f64; 5], [String; 4])>, role_default: &RoleDefault, repriced: &dyn Fn(&Cells) -> bool) -> Result<()> {
    let mut by_resource = BTreeMap::<&str, Vec<&Cells>>::new();
    for rate in rates {
        by_resource.entry(get(rate, "rsrc_id")).or_default().push(rate);
    }
    let mut products = BTreeMap::<String, BTreeMap<String, String>>::new();
    for row in assignments.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        // A cost not linked to the units (cost_qty_link_flag N) of an assignment with no actual work is wholly remaining: The 25.12 release wrote
        // the remaining cost equal to the budgeted cost on 3 of 3 such rows, and left the
        // remaining cost of the started assignment as the file holds it.
        if get(row, "cost_qty_link_flag") == "N" && get(row, "act_start_date").is_empty() && get(row, "act_reg_qty").trim().parse::<f64>().unwrap_or(0.0) == 0.0
            && row.contains_key("remain_cost") && row.contains_key("target_cost") && !get(row, "target_cost").is_empty()
        {
            if link_budget {
                let target = get(row, "target_cost").to_owned();
                set(row, "remain_cost", &target);
            } else if let Some([rate]) = by_resource.get(get(row, "rsrc_id")).map(Vec::as_slice) {
                // Link Budget and At Completion off (PROJECT rem_target_link_flag N): the remaining cost is the remaining units at the
                // equal the budget). The price is the resource's base price whatever the row's rate type (fz-s2555262 A2480 4 h x 120).
                let price = get(rate, "cost_per_qty");
                let units = match get(row, "remain_qty") { "" => "0", v => v };
                if !price.is_empty() {
                    if let Ok(value) = sam_domain::costs::signed_product(units, price) {
                        let value = four_places(&value);
                        // and 3.06 x 85 = 260.1): the file's units are shown to 2 places (3.0625 = 0.25 x 12.25 h); a file cost within half a
                        // unit-place of units x price is the unrounded product and stands.
                        let kept = get(row, "remain_cost").trim().parse::<f64>().ok().zip(value.parse::<f64>().ok().zip(price.trim().parse::<f64>().ok()))
.is_some_and(|(held, (priced, price))| (held - priced).abs() <= 0.005 * price.abs() + 1e-4);
                        if !kept {
                            set(row, "remain_cost", &value);
                        }
                    }
                }
            }
        }
        // 22 more rows with no default price cost 0): an assignment to a role alone is priced at the project's Default Price / Unit, units
        // as the import held them (fz-s3226553 A1020 8 x 35 = 280, fz-s5151161 T/9 60 x 55.5 = 3330, fz-s8807372 A1070 1960).
        if get(row, "rsrc_id").is_empty() && !get(row, "role_id").is_empty() && get(row, "cost_qty_link_flag") == "Y"
            && !role_default.price.is_empty() && !role_default.rated.contains(get(row, "role_id"))
            && let Ok(price) = role_default.price.parse::<f64>()
        {
            let held = import_units.get(get(row, "taskrsrc_id")).map(|(u, _)| *u);
            for (i, (cost, qty)) in [("target_cost", "target_qty"), ("remain_cost", "remain_qty"), ("act_reg_cost", "act_reg_qty")].into_iter().enumerate() {
                if !row.contains_key(cost) {
                    continue;
                }
                let units = held.map_or_else(|| get(row, qty).trim().parse::<f64>().unwrap_or(0.0), |u| u[i]);
                let value = cost_text(units * price);
                let current = match get(row, cost) { "" => "0", v => v };
                if !sam_domain::costs::signed_equal(current, &value)? {
                    set(row, cost, &value);
                }
            }
            continue;
        }
        let Some(column) = price_column(get(row, "rate_type")) else { continue };
        if get(row, "cost_per_qty_source_type") != "ST_Rsrc" || get(row, "cost_qty_link_flag") != "Y" {
            continue;
        }
        let Some([rate]) = by_resource.get(get(row, "rsrc_id")).map(Vec::as_slice) else { continue };
        let price = get(rate, column);
        if !get(rate, "start_date").is_empty() {
            continue;
        }
        // fz-s6519153 A1060 / A1230 / A1240 / A1260 after the same-name merge: RES1LABOR has no Price / Unit 2 or 3): prices the units at 0.
        if price.trim().is_empty() {
            for cost in ["target_cost", "remain_cost", "act_reg_cost"] {
                if row.contains_key(cost) && !sam_domain::costs::signed_equal(match get(row, cost) { "" => "0", v => v }, "0")? {
                    set(row, cost, "0.0000");
                }
            }
            continue;
        }
        // the calculation moved and still hold remaining units are priced at the units the import held, fz-s8807372 A1660 8 x 70 = 560
        // beside remaining 32, fz-s5728419 A2720 32 x 140 = 4480 beside 236, fz-s2633312 24000 = 160 x 150 beside 196): no pricing event
        // follows the import, so Schedule's changed units (Expected Finish, curves) are not priced. Rows left with no remaining units
        // cost 0 as before.
        let held_units = if get(row, "act_end_date").is_empty() && !repriced(row) && get(row, "remain_qty").trim().parse::<f64>().is_ok_and(|v| v > 0.0) {
            // held remaining cost): a target that Schedule left with no units is priced 0, not at the import's target units.
            import_units.get(get(row, "taskrsrc_id")).map(|(u, _)| {
                let mut u = *u;
                if get(row, "target_qty").trim().parse::<f64>().is_ok_and(|v| v == 0.0) {
                    u[0] = 0.0;
                }
                u
            })
        } else {
            None
        };
        for (n, (cost, qty)) in [("target_cost", "target_qty"), ("remain_cost", "remain_qty"), ("act_reg_cost", "act_reg_qty")].into_iter().enumerate() {
            let held_text = held_units.map(|u| u[n].to_string());
            let units = match held_text.as_deref().unwrap_or(get(row, qty)) { "" => "0", v => v };
            // zeroed the actual units of a Level of Effort it completed, and its cost stays at the units the import priced.
            if cost == "act_reg_cost" && row.contains_key(cost) && units.trim().parse::<f64>().is_ok_and(|u| u == 0.0) {
                if let Some(([_, _, imported, ..], _)) = import_units.get(get(row, "taskrsrc_id")).filter(|(u, _)| u[2] != 0.0) {
                    let value = cost_text(imported * price.trim().parse::<f64>().unwrap_or(0.0));
                    set(row, cost, &value);
                    continue;
                }
            }
            if row.contains_key(cost) {
                // The same units at the same price are priced once.
                let value = match products.get(units).and_then(|by_price| by_price.get(price)) {
                    Some(value) => value.clone(),
                    None => {
                        let value = sam_domain::costs::signed_product(units, price)?;
                        // The standard behaviour prints a cost to four places (upp4: 29.7142857142857 x 60 is 1782.8571).
                        let value = four_places(&value);
                        products.entry(units.to_owned()).or_default().insert(price.to_owned(), value.clone());
                        value
                    }
                };
                // A1130 -1100.0000 and fz-s5976273 A1170 -1560.0000 on a Level of Effort whose negative actual units Schedule
                // zeroed, the cost left as it was), where pricing the zero units wrote 0.
                if cost == "act_reg_cost" && units.trim().parse::<f64>().is_ok_and(|u| u == 0.0)
                    && get(row, cost).trim().parse::<f64>().is_ok_and(|c| c != 0.0)
                {
                    continue;
                }
                // A cell already holding that amount keeps its own text.
                let current = match get(row, cost) { "" => "0", v => v };
                if !sam_domain::costs::signed_equal(current, &value)? {
                    set(row, cost, &value);
                }
            }
        }
    }
    Ok(())
}

/// An exact decimal amount to the four places the standard behaviour prints a cost with, an exact half away from zero. Rounded on the digits, not through
/// f64: 153.846153 x 50 is 7692.30765, which the 25.12 release writes 7692.3077 and f64 rounded to 7692.3076 (accuracy 0.4.8: 10 of 10 exact
/// halves in the reference files go up). An amount of four places or fewer keeps its own text.
fn four_places(value: &str) -> String {
    let (sign, magnitude) = value.strip_prefix('-').map_or(("", value), |m| ("-", m));
    let Some((whole, fraction)) = magnitude.split_once('.').filter(|(_, f)| f.len() > 4 && f.bytes().all(|b| b.is_ascii_digit())) else {
        return value.to_owned();
    };
    let Ok(kept) = format!("{whole}{}", &fraction[..4]).parse::<u128>() else { return value.to_owned() };
    let units = kept + u128::from(fraction.as_bytes()[4] >= b'5');
    let sign = if units == 0 { "" } else { sign };
    format!("{sign}{}.{:04}", units / 10_000, units % 10_000)
}

/// A calculated amount to the same four places, a half away from zero: 153.846153 units at one dated rate of 50 is 7692.30765, which f64
/// holds a hair under the half. Within a millionth of the last place counts as the half.
fn cost_text(value: f64) -> String {
    let places = (value.abs() * 1e4 + 0.5 + 1e-6).floor() / 1e4;
    format!("{:.4}", if value < 0.0 && places != 0.0 { -places } else { places })
}

fn patch_owned(table: &str, row: &mut Cells, old: &Cells, new: &Cells) {
    // row were most of this function). The outcome is per field, so the order of the walk does not matter.
    let (mut before, mut after) = (old.iter().peekable(), new.iter().peekable());
    loop {
        let (field, was, now) = match (before.peek().copied(), after.peek().copied()) {
            (None, None) => break,
            (Some((key, value)), None) => {
                before.next();
                (key, value.as_str(), "")
            }
            (None, Some((key, value))) => {
                after.next();
                (key, "", value.as_str())
            }
            (Some((a, was)), Some((b, now))) => match a.cmp(b) {
                std::cmp::Ordering::Less => {
                    before.next();
                    (a, was.as_str(), "")
                }
                std::cmp::Ordering::Greater => {
                    after.next();
                    (b, "", now.as_str())
                }
                std::cmp::Ordering::Equal => {
                    before.next();
                    after.next();
                    (a, was.as_str(), now.as_str())
                }
            },
        };
        // SAM's WBS sequence numbers are derived from sibling order. A source without the column
        // (XER from another tool) keeps that order in its rows, so a reparent never adds it
        //.
        if table == "PROJWBS" && field == "seq_num" {
            continue;
        }
        if now != was {
            // Calendar change stamps are inferred only when a calendar is authored.
            if table != "CALENDAR" || field != "last_chng_date" {
                set(row, field, now);
            }
        }
    }
}

fn index(rows: Vec<Cells>, key: &str) -> Result<BTreeMap<String, Cells>> {
    let mut out = BTreeMap::new();
    for row in rows {
        let id = get(&row, key).to_owned();
        if id.is_empty() || out.insert(id.clone(), row).is_some() {
            return Err(format!("Missing or duplicate projected {key} {id:?}"));
        }
    }
    Ok(out)
}

/// One column of a parsed table, read exactly as `xer_calculated::cells` reads a row into a map: the
/// that needs a few columns reads them in place instead of copying every cell of every row).
fn column(table: Option<&crate::Table>, field: &str) -> impl Fn(&[String]) -> &str + use<> {
    let index = table.and_then(|t| t.fields.iter().rposition(|f| f == field));
    move |row| index.and_then(|i| row.get(i)).map_or("", String::as_str)
}

fn max_id(rows: &[Cells], key: &str) -> u32 {
    rows.iter()
.filter_map(|r| get(r, key).parse().ok())
.max()
.unwrap_or(0)
}

fn next_id(high: &mut u32) -> Result<String> {
    *high = high.checked_add(1).ok_or("XER numeric ID overflow")?;
    Ok(high.to_string())
}

fn namespace(table: &str, field: &str) -> Option<&'static str> {
    match field {
        "proj_id" | "pred_proj_id" => Some("PROJECT"),
        "wbs_id" | "parent_wbs_id" => Some("PROJWBS"),
        "task_id" | "pred_task_id" | "key_activity_for_multiple_longest_paths" => Some("TASK"),
        "clndr_id" | "base_clndr_id" => Some("CALENDAR"),
        "rsrc_id" | "parent_rsrc_id" => Some("RSRC"),
        "role_id" | "parent_role_id" => Some("ROLES"),
        "taskrsrc_id" => Some("TASKRSRC"),
        "acct_id" | "parent_acct_id" => Some("ACCOUNT"),
        "cost_type_id" => Some("COSTTYPE"),
        "obs_id" | "parent_obs_id" => Some("OBS"),
        "actv_code_type_id" => Some("ACTVTYPE"),
        "actv_code_id" | "parent_actv_code_id" => Some("ACTVCODE"),
        "udf_type_id" => Some("UDFTYPE"),
        "memo_type_id" => Some("MEMOTYPE"),
        "curv_id" => Some("RSRCCURVDATA"),
        "curr_id" => Some("CURRTYPE"),
        "unit_id" => Some("UMEASURE"),
        "shift_id" => Some("SHIFT"),
        "fintmpl_id" => Some("FINTMPL"),
        "fin_dates_id" => Some("FINDATES"),
        "thresh_parm_id" => Some("THRSPARM"),
        "thresh_id" => Some("PROJTHRS"),
        "task_pred_id" => Some("TASKPRED"),
        "proj_catg_type_id" => Some("PCATTYPE"),
        "proj_catg_id" | "parent_proj_catg_id" => Some("PCATVAL"),
        "rsrc_catg_type_id" => Some("RCATTYPE"),
        "rsrc_catg_id" | "parent_rsrc_catg_id" => Some("RCATVAL"),
        "role_catg_type_id" => Some("ROLECATTYPE"),
        "role_catg_id" | "parent_role_catg_id" => Some("ROLECATVAL"),
        "asgnmnt_catg_type_id" => Some("ASGNMNTCATTYPE"),
        "asgnmnt_catg_id" | "parent_asgnmnt_catg_id" => Some("ASGNMNTCATVAL"),
        "fk_id" if table == "UDFVALUE" => None,
        _ => AUX_IDS
.iter()
.find_map(|&(owner, id, _)| (table == owner && field == id).then_some(owner)),
    }
}

fn remap(tables: &mut Tables, ids: &IdMap) {
    for (table, rows) in tables {
        for row in rows {
            for (column, value) in row {
                if let Some(id) = namespace(table, column)
.and_then(|owner| ids.get(owner))
.and_then(|m| m.get(value))
                {
                    value.clone_from(id);
                }
            }
        }
    }
}

type ActivityRows = BTreeMap<String, (String, Cells)>;
type Endpoint = (String, String);

impl MemberPlan<'_> {
    fn relationships(
        &self,
        overlay: &mut Overlay<'_>,
        tasks: &ActivityRows,
        deleted: &mut IdMapSets,
        warnings: &mut BTreeSet<String>,
) -> Result<()> {
        let pid = self.project()?;
        let mut rows = overlay.rows("TASKPRED");
        let mut high = max_id(&rows, "task_pred_id");
        // Each source link's type and lag, read in place.
        let source_links = self.active.table("TASKPRED").ok();
        let (source_id, source_type, source_lag) = (
            column(source_links, "task_pred_id"),
            column(source_links, "pred_type"),
            column(source_links, "lag_hr_cnt"),
);
        let source_rows: BTreeMap<&str, &Vec<String>> = source_links
.into_iter()
.flat_map(|t| t.rows.iter().map(|r| (source_id(r), r)))
.collect();
        let mut precision = crate::precision::XerHours::default();
        let mut projected_kinds = BTreeMap::new();
        let mut candidates = BTreeMap::<Endpoint, Vec<(usize, String, String)>>::new();
        // XER files from other tools may omit proj_id (the importer accepts them); such a row
        // belongs to this project when both its activities do.
        let own_tasks: BTreeSet<&str> = tasks.values().map(|(id, _)| id.as_str()).collect();
        for (position, row) in rows.iter().enumerate() {
            let pred_project = get(row, "pred_proj_id");
            let project = match get(row, "proj_id") {
                "" if own_tasks.contains(get(row, "task_id")) && own_tasks.contains(get(row, "pred_task_id")) => pid,
                project => project,
            };
            if project != pid || (!pred_project.is_empty() && pred_project != pid) {
                continue;
            }
            let key = (get(row, "pred_task_id").into(), get(row, "task_id").into());
            let original = source_rows.get(get(row, "task_pred_id"));
            let kind = match original.map_or_else(|| get(row, "pred_type"), |source| source_type(source)) {
                k @ ("PR_FS" | "PR_SS" | "PR_FF" | "PR_SF") => k,
                // The retained importer projects this as PR_FS. Leave the
                // original spelling intact until an authored type replacement.
                _ => "PR_FS",
            };
            projected_kinds.insert(position, kind.to_owned());
            let lag = original.map_or_else(|| get(row, "lag_hr_cnt"), |source| source_lag(source));
            let lag = precision
.lag(lag, get(row, "task_pred_id"))
.map(|h| h.to_string())
.unwrap_or_else(|_| lag.into());
            candidates
.entry(key)
.or_default()
.push((position, kind.into(), lag));
        }
        let mut wanted = BTreeMap::<Endpoint, Vec<&Relationship>>::new();
        // first), so any other path that drops an activity must say which one.
        let missing = |rel: &Relationship, end: &str, id: &str| {
            format!(
                "Relationship {} to {}: the {end} activity {id} was not written to the XER",
                rel.predecessor, rel.successor
)
        };
        for rel in &self.doc.input.relationships {
            let pred = &tasks
.get(&rel.predecessor)
.ok_or_else(|| missing(rel, "predecessor", rel.predecessor.as_str()))?
.0;
            let succ = &tasks
.get(&rel.successor)
.ok_or_else(|| missing(rel, "successor", rel.successor.as_str()))?
.0;
            wanted
.entry((pred.clone(), succ.clone()))
.or_default()
.push(rel);
        }
        let mut drop_rows = BTreeSet::new();
        for (endpoints, old) in candidates {
            let incoming = wanted.remove(&endpoints).unwrap_or_default();
            let (matches, unmatched, removed) = match_links(&old, &incoming);
            for (ri, rel) in matches {
                let row = &mut rows[ri];
                let kind = xer_kind(rel);
                if kind != projected_kinds[&ri] {
                    set(row, "pred_type", &kind);
                }
                let lag = get(row, "lag_hr_cnt");
                let same = precision
.lag(lag, get(row, "task_pred_id"))
.is_ok_and(|lag| lag == rel.lag_hours);
                if !same {
                    set(row, "lag_hr_cnt", &rel.lag_hours.to_string());
                }
            }
            for ri in removed {
                deleted
.entry("TASKPRED".into())
.or_default()
.insert(get(&rows[ri], "task_pred_id").into());
                drop_rows.insert(ri);
            }
            if !unmatched.is_empty() {
                wanted.insert(endpoints, unmatched);
            }
        }
        // Preserve the source order and spelling of exact matches, including
        // repeated constraints with the same predecessor and successor.
        let mut output: Vec<_> = rows
.into_iter()
.enumerate()
.filter_map(|(i, row)| (!drop_rows.contains(&i)).then_some(row))
.collect();
        for ((pred, succ), incoming) in wanted {
            for rel in incoming {
                output.push(Cells::from([
                    ("task_pred_id".into(), next_id(&mut high)?),
                    ("task_id".into(), succ.clone()),
                    ("pred_task_id".into(), pred.clone()),
                    ("proj_id".into(), pid.into()),
                    ("pred_proj_id".into(), pid.into()),
                    ("pred_type".into(), xer_kind(rel)),
                    ("lag_hr_cnt".into(), rel.lag_hours.to_string()),
                ]));
            }
        }
        self.relationship_float_paths(&mut output, tasks)?;
        // The standard relationship dates after Schedule.
        if let Some(calc) = &self.calc {
            let codes = tasks
.iter()
.map(|(code, (id, row))| (id.clone(), (code.clone(), get(row, "task_type").to_owned())))
.collect();
            calc.relationships(&mut output, &codes, pid, warnings);
        }
        overlay.replace("TASKPRED", output);
        Ok(())
    }

    fn auxiliary(
        &self,
        overlay: &mut Overlay<'_>,
        before: Tables,
        after: Tables,
        ids: &IdMap,
        tasks: &ActivityRows,
        typed_baseline: Option<&BTreeMap<&'static str, Vec<Cells>>>,
        warnings: &mut BTreeSet<String>,
) -> Result<()> {
        let pid = self.project()?;
        let current = self.doc;
        let previous = self.original;
        // An assignment edit may leave the document with no assignment at all, so no TASKRSRC rows are projected: the
        // comparison with the file's typing (E-4) still has to run, and delete the rows that are gone.
        let mut after = after;
        if let Some(typed) = typed_baseline {
            for (&name, rows) in typed {
                if !rows.is_empty() && !after.contains_key(name) {
                    after.insert(name, Vec::new());
                }
            }
        }
        let risk_type_remap = match (after.get("RISKTYPE"), typed_baseline.and_then(|typed| typed.get("RISKTYPE")), crate::source_family_rows::spec("RISKTYPE")) {
            (Some(rows), Some(base), Some(spec)) if current.source_xer.is_some() && before.get("RISKTYPE").is_none_or(|r| r.is_empty()) => {
                crate::source_family_rows::merge(spec, &mut overlay.rows("RISKTYPE"), base, rows)
            }
            _ => BTreeMap::new(),
        };
        // may write; a resource or role it does not hold keeps the file's rate rows.
        let held_records: BTreeMap<&'static str, BTreeSet<String>> = [("RSRCRATE", "RSRC", "rsrc_id"), ("ROLERATE", "ROLES", "role_id")]
.into_iter()
.map(|(rates, owners, column)| (rates, after.get(owners).into_iter().flatten().map(|row| get(row, column).to_owned()).collect()))
.collect();
        // The date the writer gives a flat price (resource_export.rs: the earlier of Planned Start and Data Date), for the
        // file's typing (the original) and for the document.
        let stamp = |doc: &ProjectDocument| doc.input.project.planned_start.as_str().min(doc.input.project.data_date.as_str()).to_owned();
        let record_stamps = (stamp(previous), stamp(current));
        for (table, mut projected) in after {
            if table == "PRORISK" || table == "PROJRISK" {
                for row in &mut projected {
                    if let Some(new) = risk_type_remap.get(get(row, "risk_type_id")) {
                        set(row, "risk_type_id", new);
                    }
                }
            }
            let compared = typed_baseline.is_some_and(|typed| TYPED_TABLES.contains(&table) && typed.contains_key(table));
            if table == "TASKPRED" || (before.get(table) == Some(&projected) && !compared) {
                continue;
            }
            if matches!(table, "CURRTYPE" | "UMEASURE") && projected.is_empty() {
                continue;
            }
            let mut source = overlay.rows(table);
            if let Some(spec) = crate::source_family_rows::spec(table).filter(|_| current.source_xer.is_some() && before.get(table).is_none_or(|rows| rows.is_empty())) {
                if let Some(base) = typed_baseline.and_then(|typed| typed.get(table)) {
                    let _ = crate::source_family_rows::merge(spec, &mut source, base, &projected);
                    overlay.replace(table, source);
                }
                continue;
            }
            // own rows. Without a baseline (the document typed no resource) the file's rows stay exactly as they are.
            if RECORD_TABLES.contains(&table) && current.source_xer.is_some() && before.get(table).is_none_or(|rows| rows.is_empty()) {
                if let Some(base) = typed_baseline.and_then(|typed| typed.get(table)) {
                    merge_records(table, &mut source, base, &projected, held_records.get(table), (record_stamps.0.as_str(), record_stamps.1.as_str()))?;
                    overlay.replace(table, source);
                }
                continue;
            }
            let keys = row_key(table);
            if keys.is_empty() {
                if !projected.is_empty() {
                    warnings.insert(format!(
                        "{table}: identity for {} projected row(s) is unresolved",
                        projected.len()
));
                }
                continue;
            }
            if table == "UDFVALUE" {
                remap_udf_values(&mut projected, overlay, ids, &before, current);
            }
            // A typed assignment carries no role (the file's role link is not typed), so an assignment of the file is found
            // by its activity and resource only.
            let by_activity_and_resource = table == "TASKRSRC" && current.source_xer.is_some() && before.get("TASKRSRC").is_none_or(|rows| rows.is_empty());
            // A role-only assignment (no resource) is found by its role instead.
            let identity = |row: &Cells| -> Vec<String> {
                if !by_activity_and_resource {
                    row_identity(row, keys)
                } else if get(row, "rsrc_id").is_empty() {
                    row_identity(row, &["proj_id", "task_id", "rsrc_id", "role_id"])
                } else {
                    row_identity(row, &["proj_id", "task_id", "rsrc_id"])
                }
            };
            let mut occupied = BTreeMap::new();
            for (i, row) in source.iter().enumerate() {
                let key = identity(row);
                occupied
.entry(key)
.and_modify(|slot| *slot = None)
.or_insert(Some(i));
            }
            // import (commands resource_copy::adopt) projects them all, while the original projects none. A record
            // the file already has (found by its identity: a resource by its short name, an assignment by activity,
            // resource and role) stays exactly as the file has it; only a record the file lacks is written.
            let resource_rows = overlay.rows("RSRC");
            let role_links = overlay.rows("RSRCROLE");
            let task_rows: BTreeMap<String, Cells> = overlay.rows("TASK").into_iter().map(|r| (get(&r, "task_id").to_owned(), r)).collect();
            let mut first_assignments: Vec<(String, String)> = Vec::new();
            let typed_after_import = current.source_xer.is_some()
                && before.get(table).is_none_or(|rows| rows.is_empty())
                && FAMILY_TABLES.contains(&table);
            // (a Global Change of units, planned cost or resource) is written as the cells that differ, in the file's own
            // row; an assignment gone from the document goes from the file; a swapped resource keeps the row.
            let mut updated: BTreeSet<Vec<String>> = BTreeSet::new();
            // file's typing is named the same way before the two are compared.
            let baseline_typed: Option<Vec<Cells>> = typed_baseline.and_then(|typed| typed.get(table)).map(|rows| {
                let mut rows = rows.clone();
                if table == "UDFVALUE" {
                    remap_udf_values(&mut rows, overlay, ids, &before, current);
                }
                rows
            });
            if typed_after_import && TYPED_TABLES.contains(&table) && let Some(baseline_rows) = baseline_typed.as_ref() {
                let before_map: BTreeMap<Vec<String>, &Cells> = baseline_rows.iter().map(|r| (identity(r), r)).collect();
                let after_map: BTreeMap<Vec<String>, &Cells> = projected.iter().map(|r| (identity(r), r)).collect();
                let differing = |old: &Cells, new: &Cells| -> Cells {
                    new.iter()
.filter(|(column, value)| !matches!(column.as_str(), "taskrsrc_id" | "task_id" | "proj_id") && get(old, column) != value.as_str())
.map(|(column, value)| (column.clone(), value.clone()))
.collect()
                };
                let mut patches: Vec<(usize, Cells)> = Vec::new();
                for (key, new) in &after_map {
                    if let (Some(old), Some(Some(index))) = (before_map.get(key), occupied.get(key)) {
                        let cells = differing(old, new);
                        if !cells.is_empty() {
                            patches.push((*index, cells));
                        }
                    }
                }
                let removed: Vec<&Vec<String>> = before_map.keys().filter(|k| !after_map.contains_key(*k)).collect();
                let added: Vec<&Vec<String>> = after_map.keys().filter(|k| !before_map.contains_key(*k)).collect();
                let mut dropped: BTreeSet<usize> = BTreeSet::new();
                for key in &removed {
                    let Some(Some(index)) = occupied.get(*key) else { continue };
                    // Only a key that names a task can pair a removed row with an added one (a changed resource);
                    // a row with a single-column key is dropped and its replacement added.
                    let task = if table == "ASGNMNTACAT" { None } else { key.get(1) };
                    let partners: Vec<&&Vec<String>> = added.iter().filter(|a| task.is_some() && a.get(1) == task).collect();
                    let same_task_removed = removed.iter().filter(|r| r.get(1) == task).count();
                    if partners.len() == 1 && same_task_removed == 1 {
                        let partner: &Vec<String> = partners[0];
                        patches.push((*index, differing(before_map[*key], after_map[partner])));
                        updated.insert(partner.clone());
                    } else {
                        dropped.insert(*index);
                    }
                }
                for (index, cells) in patches {
                    for (column, value) in cells {
                        source[index].insert(column, value);
                    }
                }
                if !dropped.is_empty() {
                    let mut position = 0;
                    source.retain(|_| {
                        position += 1;
                        !dropped.contains(&(position - 1))
                    });
                }
            }
            // Only assignments are added after an import: a resource, role, rate or qualification the typing made up is
            // never written (the file's own rows are the file's).
            if typed_after_import && !TYPED_TABLES.contains(&table) && !ADDED_ONLY_TABLES.contains(&table) {
                continue;
            }
            for row in projected {
                let key = identity(&row);
                match occupied.get(&key) {
                    Some(Some(_)) if typed_after_import => {}
                    Some(Some(index)) => {
                        // Global definitions that were synthesized only to support
                        // an export already have authoritative retained values.
                        if !matches!(table, "CURRTYPE" | "UMEASURE" | "MEMOTYPE") {
                            source[*index].extend(row);
                        }
                    }
                    Some(None) => {
                        warnings.insert(format!("{table} {key:?}: ambiguous retained row"));
                    }
                    None if updated.contains(&key) => {}
                    None => {
                        let mut row = row;
                        if typed_after_import && table == "TASKRSRC" {
                            new_assignment_defaults(&mut row, &resource_rows, &role_links, &task_rows);
                            if !get(&row, "rsrc_id").is_empty() {
                                first_assignments.push((get(&row, "task_id").to_owned(), get(&row, "rsrc_id").to_owned()));
                            }
                        }
                        source.push(row);
                    }
                }
            }
            overlay.replace(table, source);
            // The standard behaviour makes the first resource assigned to an activity its primary resource (TASK.rsrc_id).
            if !first_assignments.is_empty() {
                let mut tasks_now = overlay.rows("TASK");
                for row in &mut tasks_now {
                    if get(row, "rsrc_id").is_empty()
                        && let Some((_, resource)) = first_assignments.iter().find(|(task, _)| task == get(row, "task_id"))
                    {
                        set(row, "rsrc_id", resource);
                    }
                }
                overlay.replace("TASK", tasks_now);
            }
        }

        if let Some(calc) = &self.calc {
            let resource_rows = overlay.rows("RSRC");
            let resources: BTreeMap<_, _> = resource_rows
.iter()
.map(|r| (get(r, "rsrc_id"), get(r, "rsrc_short_name")))
.collect();
            let reverse: BTreeMap<_, _> = tasks
.iter()
.map(|(id, (numeric, task))| (numeric.as_str(), (id, task)))
.collect();
            // for every assignment row was quadratic).
            let mut now_by_id = BTreeMap::<&str, &sam_domain::schedule::Activity>::new();
            for activity in &current.input.activities {
                now_by_id.entry(activity.id.as_str()).or_insert(activity);
            }
            let mut old_by_id = BTreeMap::<&str, &sam_domain::schedule::Activity>::new();
            for activity in &previous.input.activities {
                old_by_id.entry(activity.id.as_str()).or_insert(activity);
            }
            // Each activity's calendar, resolved once per calendar: for the curved assignments below and the dated prices.
            let resolved_calendars = std::sync::Mutex::new(BTreeMap::<String, Option<std::sync::Arc<sam_domain::schedule::Calendar>>>::new());
            let calendar_of = |task_id: &str| -> Option<std::sync::Arc<sam_domain::schedule::Calendar>> {
                let (activity, _) = reverse.get(task_id)?;
                let a = now_by_id.get(activity.as_str()).copied()?;
                let mut held = resolved_calendars.lock().ok()?;
                if let Some(found) = held.get(a.calendar.as_str()) {
                    return found.clone();
                }
                let resolved = current.input.calendars().find(|c| c.id == a.calendar).and_then(|c| current.input.resolved(c).ok()).map(std::sync::Arc::new);
                held.insert(a.calendar.clone(), resolved.clone());
                resolved
            };
            // Updprog: after Update Progress or Apply Actuals (both stamp the project), a curved assignment of a resource that
            // computes its actuals takes its units from the curve (`curve_to_row`).
            let progressed = current.assignment_pricing.as_ref().is_some_and(|p| p.apply_actuals_date.is_some());
            let curves = if progressed { curve_usage(overlay) } else { BTreeMap::new() };
            let computing: BTreeSet<&str> = resource_rows.iter().filter(|r| get(r, "auto_compute_act_flag") != "N").map(|r| get(r, "rsrc_id")).collect();
            let mut assignments = overlay.rows("TASKRSRC");
            // Tasks whose units moved with the Units/Time kept: their Remaining Duration follows (`duration_from_units`).
            let mut units_moved = BTreeSet::new();
            let lengthen = crate::project_import::retained_unscheduled(current);
            // The units each assignment held at the import, before the calculation moves them (`dated_rate_costs`).
            let import_durations: BTreeMap<String, (f64, f64)> = overlay.rows("TASK").iter().map(|t| {
                let hours = |k: &str| get(t, k).trim().parse::<f64>().unwrap_or(0.0);
                let fixed_duration = matches!(get(t, "duration_type"), "DT_FixedDUR" | "DT_FixedDUR2");
                // Run12 xcalc (the 25.12 release probe c1-fixed-duration-dated-rate, fz-s4376650 ACT-0036): a Not Started Fixed Duration and Units/Time
                // (DT_FixedDrtn) activity keeps its import duration as the window the units are priced over, whatever the file's rate; its
                // Remaining Duration is carried in the fifth slot (the Fixed Duration and Units kind keeps the scheduled window, fz-s7720473 A1120).
                let fixed_duration_units_time = get(t, "duration_type") == "DT_FixedDrtn" && get(t, "status_code") == "TK_NotStart";
                let target_hours = hours("target_drtn_hr_cnt");
                (get(t, "task_id").to_owned(), if fixed_duration_units_time { (0.0, hours("remain_drtn_hr_cnt")) } else if fixed_duration { (target_hours, 0.0) } else { (0.0, 0.0) })
            }).collect();
            let mut import_units = BTreeMap::<String, ([f64; 5], [String; 4])>::new();
            for row in &mut assignments {
                if get(row, "proj_id") != pid {
                    continue;
                }
                {
                    let units = |k: &str| get(row, k).trim().parse::<f64>().unwrap_or(0.0);
                    let dates = ["target_start_date", "target_end_date", "restart_date", "reend_date"].map(|k| get(row, k).to_owned());
                    // The activity's Original / Remaining Duration at the import: the window the import priced when the assignment has no dates.
                    let (target_hours, remain_hours) = import_durations.get(get(row, "task_id")).copied().unwrap_or((0.0, 0.0));
                    import_units.insert(get(row, "taskrsrc_id").to_owned(), ([units("target_qty"), units("remain_qty"), units("act_reg_qty"), target_hours, remain_hours], dates));
                }
                if let Some((activity, task)) = reverse.get(get(row, "task_id")) {
                    let source_code = current.activity_source_codes.get(activity.as_str()).map_or(activity.as_str(), String::as_str);
                    // The Remaining Units/Time a curve gives stands over the one the calculation writes for the row (rsn A1020 0.7, rsp A1060 2.4).
                    let mut curve_rate = None;
                    let mut moved = false;
                    if let (Some(now), Some(old)) = (
                        now_by_id.get(activity.as_str()).copied(),
                        old_by_id.get(source_code).copied(),
) {
                        // R25-RESPROG: the assignment's actual dates follow the activity's, whether or not units burned.
                        follow_row_dates(row, now, old);
                        // Updprog 2 (probe2 upp3, upp4): a linear assignment (no curve) of a resource that computes its actuals is spread by the
                        // elapsed share too (10 / 70 of 80 with 40 of 80 h done: 40 / 40, the Units/Time 1.75 kept); a curved assignment of a
                        // resource that does not compute its actuals keeps the units Schedule gave it (`Some(None)`: handled, nothing written).
                        let curve = curves.get(get(row, "curv_id"));
                        let is_computing = computing.contains(get(row, "rsrc_id"));
                        let linear_usage: Vec<f64> = std::iter::once(0.0).chain(std::iter::repeat_n(5.0, 20)).collect();
                        let usage = match curve {
                            Some(usage) => Some(usage).filter(|_| is_computing),
                            None => (progressed && is_computing).then_some(&linear_usage),
                        };
                        let keep_units = curve.is_some() && !is_computing;
                        let linear = curve.is_none();
                        let curved = usage.and_then(|usage| {
                            // r19: measured at the Data Date the progress event moved to, not a later plain Schedule's.
                            let progress_date = current.assignment_pricing.as_ref().and_then(|p| p.progress_data_date.as_deref()).unwrap_or(&current.input.project.data_date);
                            let step = CurveStep {
                                usage, linear, calendar: calendar_of(get(row, "task_id")),
                                data_date: progress_date, previous_data_date: &previous.input.project.data_date,
                            };
                            curve_to_row(row, now, old, &step)
                        });
                        match curved {
                            Some(rate) => {
                                curve_rate = rate;
                                // A no-curve assignment spread by the elapsed share keeps its Units/Time (upp3), so the duration follows.
                                if lengthen && linear && now.status == "in_progress" && matches!(now.duration_type.as_str(), "fixed_duration_and_units" | "fixed_units" | "fixed_units_per_time") {
                                    units_moved.insert(get(row, "task_id").to_owned());
                                }
                            }
                            None if keep_units => {
                                // What Schedule gave it at the import's state (the units stand through Update Progress).
                                if let (Some(usage), Some(minutes)) = (curve, old.remaining_duration_hours.filter(|_| old.status == "in_progress")) {
                                    let calendar = calendar_of(get(row, "task_id"));
                                    let done = calendar.and_then(|c| {
                                        let text = |v: &Option<String>| v.clone().unwrap_or_default();
                                        worked_minutes(&c, old.actual_start.as_deref()?, &text(&old.suspend_date), &text(&old.resume_date), &previous.input.project.data_date)
                                    });
                                    let duration_type = match old.duration_type.as_str() {
                                        "fixed_duration_and_units" => "DT_FixedDUR2",
                                        "fixed_duration" => "DT_FixedDrtn",
                                        "fixed_units" => "DT_FixedQty",
                                        _ => "DT_FixedRate",
                                    };
                                    if let Some(done) = done {
                                        let fits = units_fit_duration(row, Some(f64::from(minutes.minutes()) / 60.0));
                                        if curved_units(row, usage, done, f64::from(minutes.minutes()) / 60.0, duration_type, None, false) && lengthen && fits && units_drive_duration(duration_type) {
                                            units_moved.insert(get(row, "task_id").to_owned());
                                        }
                                        if duration_type == "DT_FixedDUR2" {
                                            curve_rate = Some(get(row, "remain_qty_per_hr").to_owned());
                                        }
                                    }
                                }
                            }
                            None => {
                                // R25-REMRATE: the Units/Time of a row the progress moved is written after the calculation's own, below.
                                moved = progress_to_row(row, now, old) && now.status == "in_progress";
                            }
                        }
                    }
                    let resource = resources
.get(get(row, "rsrc_id"))
.copied()
.unwrap_or_default();
                    // R26-UNITS: the Remaining Units/Time the row held before the calculation (a Units/Time type holds it).
                    let held_rate = get(row, "remain_qty_per_hr").to_owned();
                    calc.assignment(activity, resource, task, row, warnings)?;
                    if let Some(rate) = curve_rate {
                        set(row, "remain_qty_per_hr", &rate);
                    } else if moved && get(task, "task_type") == "TT_Task"
                        && let Some(duration_type) = now_by_id.get(activity.as_str()).map(|a| a.duration_type.as_str())
                    {
                        for (column, text) in remaining_after_progress(row, &held_rate, get(task, "remain_drtn_hr_cnt"), duration_type) {
                            set(row, column, &text);
                        }
                    }
                }
            }
            // An expense with Auto Compute Actuals follows its activity's progress after the import (the 25.12 release behaviour,
            //: an expense on an activity that Apply Actuals finished became all actual, the same expense without
            // the flag stayed as it was): Actual Cost is the budget x the activity's percent, Remaining Cost the rest.
            let mut expenses = overlay.rows("PROJCOST");
            let mut expenses_changed = false;
            for row in expenses.iter_mut().filter(|r| get(r, "proj_id") == pid && get(r, "auto_compute_act_flag") == "Y") {
                let Some((activity, _)) = reverse.get(get(row, "task_id")) else { continue };
                let source_code = current.activity_source_codes.get(activity.as_str()).map_or(activity.as_str(), String::as_str);
                let (Some(now), Some(old)) = (
                    now_by_id.get(activity.as_str()).copied(),
                    old_by_id.get(source_code).copied(),
) else { continue };
                let hours = |h: Option<sam_domain::schedule::Hours>| h.and_then(|h| h.whole());
                if now.status == "not_started" || (now.status == old.status && hours(now.remaining_duration_hours) == hours(old.remaining_duration_hours)) {
                    continue;
                }
                let original = hours(Some(now.duration_hours)).map_or(0.0, f64::from);
                let percent = match (now.status.as_str(), hours(now.remaining_duration_hours)) {
                    ("completed", _) => 1.0,
                    (_, Some(r)) if original > 0.0 => (1.0 - f64::from(r) / original).clamp(0.0, 1.0),
                    _ => continue,
                };
                let target: f64 = get(row, "target_cost").trim().parse().unwrap_or(0.0);
                let text = cost_text;
                set(row, "act_cost", &text(target * percent));
                set(row, "remain_cost", &text(target - target * percent));
                expenses_changed = true;
            }
            // Update Progress completed these activities: every expense of one is all actual, with the flag as it was (the 25.12 release row 61).
            if let Some(finished) = current.assignment_pricing.as_ref().map(|p| &p.finished_expenses).filter(|f| !f.is_empty()) {
                for row in expenses.iter_mut().filter(|r| get(r, "proj_id") == pid) {
                    let Some((activity, _)) = reverse.get(get(row, "task_id")) else { continue };
                    if !finished.contains(activity.as_str()) {
                        continue;
                    }
                    let number = |name: &str| get(row, name).trim().parse::<f64>().unwrap_or(0.0);
                    let total = number("act_cost") + number("remain_cost");
                    let text = cost_text;
                    set(row, "act_cost", &text(total));
                    set(row, "remain_cost", &text(0.0));
                    expenses_changed = true;
                }
            }
            if expenses_changed {
                overlay.replace("PROJCOST", expenses);
            }
            let default_price = overlay.rows("PROJECT").iter().find(|p| get(p, "proj_id") == pid)
.map(|p| get(p, "def_cost_per_qty").trim().to_owned()).unwrap_or_default();
            let rates = merged_resource_rates(pricing_rates(overlay.rows("RSRCRATE"), &resource_rows, &default_price), &resource_rows);
            let link_budget = overlay.rows("PROJECT").iter().find(|p| get(p, "proj_id") == pid).is_none_or(|p| get(p, "rem_target_link_flag") != "N");
            let role_default = RoleDefault {
                price: default_price.clone(),
                rated: overlay.rows("ROLERATE").iter().map(|r| get(r, "role_id").to_owned()).collect(),
            };
            let pricing_now = current.assignment_pricing.clone().unwrap_or_default();
            let (data_date_now, import_date_now) = (current.input.project.data_date.clone(), previous.input.project.data_date.clone());
            let recalculate_now = current.settings.recalculate_assignment_costs;
            // A pricing event after the import: the assignment's cost follows its scheduled units (the test `dated_rate_costs` calls on_schedule).
            let repriced = |row: &Cells| {
                let key = |t: &str| t.get(..16).unwrap_or(t).to_owned();
                let work_start = if get(row, "act_start_date").is_empty() { get(row, "restart_date") } else { get(row, "act_start_date") };
                pricing_now.on_schedule || recalculate_now || pricing_now.rates_written || pricing_now.apply_actuals_date.is_some()
                    || (!import_date_now.is_empty() && key(&data_date_now) > key(&import_date_now) && !work_start.is_empty() && key(work_start) <= key(&data_date_now))
            };
            resource_rate_costs(&mut assignments, &rates, pid, link_budget, &import_units, &role_default, &repriced)?;
            // Dated rates: each cost is the units spread evenly over the working time of
            // its window, priced at the rate in effect for each part.
            dated_rate_costs(&mut assignments, &rates, pid, &current.input.project.data_date, &previous.input.project.data_date, current.assignment_pricing.clone(), current.settings.recalculate_assignment_costs, &import_units, &calendar_of);
            // Run8-lev: Link off, a Resource Dependent activity's Planned Finish reaches its lagged assignments' planned points.
            let mut task_rows = overlay.rows("TASK");
            let finish = |task_id: &str, start: &str, minutes: i64| sam_engine::compat::finish_after(&*calendar_of(task_id)?, start, minutes).ok();
            duration_from_units(&mut task_rows, &assignments, &units_moved, &BTreeSet::new(), pid, &finish);
            calc.rd_planned_reach(&mut task_rows, &assignments, pid);
            overlay.replace("TASKRSRC", assignments);
            overlay.replace("TASK", task_rows);
        } else if current.assignment_pricing.as_ref().is_some_and(|p| p.rates_written) {
            recalculated_assignment_cells(overlay, pid);
        }
        if current.project_risks != previous.project_risks {
            warnings.insert(
                "project_risks: PRORISK and RISKTYPE require the native risk mapping".into(),
);
        }
        Ok(())
    }
}

type IdMapSets = BTreeMap<String, BTreeSet<String>>;

fn xer_kind(r: &Relationship) -> String {
    if matches!(r.relationship_type.as_str(), "FS" | "SS" | "FF" | "SF") {
        format!("PR_{}", r.relationship_type)
    } else {
        r.relationship_type.clone()
    }
}

fn match_links<'a>(
    old: &[(usize, String, String)],
    new: &[&'a Relationship],
) -> (
    Vec<(usize, &'a Relationship)>,
    Vec<&'a Relationship>,
    Vec<usize>,
) {
    use std::collections::VecDeque;
    let mut exact = BTreeMap::<_, VecDeque<_>>::new();
    for (row, kind, lag) in old {
        exact
.entry((kind.clone(), lag.clone()))
.or_default()
.push_back(*row);
    }
    let mut used = BTreeSet::new();
    let mut matched = Vec::new();
    let mut remaining = VecDeque::new();
    for &r in new {
        let k = xer_kind(r);
        let lag = r.lag_hours.to_string();
        if let Some(row) = exact.get_mut(&(k, lag)).and_then(VecDeque::pop_front) {
            used.insert(row);
            matched.push((row, r));
        } else {
            remaining.push_back(r);
        }
    }
    let mut removed = Vec::new();
    for (row, _, _) in old {
        if used.contains(row) {
            continue;
        }
        if let Some(r) = remaining.pop_front() {
            matched.push((*row, r));
        } else {
            removed.push(*row);
        }
    }
    (matched, remaining.into(), removed)
}

// Field names identify numeric namespaces. Semantic keys are used only where
// the existing writer and retained table share the same identity.
const AUX_IDS: &[(&str, &str, &[&str])] = &[
    ("CURRTYPE", "curr_id", &["curr_short_name"]),
    ("UMEASURE", "unit_id", &["unit_abbrev"]),
    ("OBS", "obs_id", &["parent_obs_id", "obs_name"]),
    ("ACCOUNT", "acct_id", &["acct_short_name"]),
    ("COSTTYPE", "cost_type_id", &["cost_type"]),
    ("PROJCOST", "cost_item_id", &["task_id", "cost_name"]),
    (
        "ACTVTYPE",
        "actv_code_type_id",
        &["proj_id", "actv_code_type", "actv_code_type_scope"],
),
    (
        "ACTVCODE",
        "actv_code_id",
        &["actv_code_type_id", "short_name"],
),
    ("PCATTYPE", "proj_catg_type_id", &["proj_catg_type"]),
    (
        "PCATVAL",
        "proj_catg_id",
        &["proj_catg_type_id", "proj_catg_short_name"],
),
    ("RCATTYPE", "rsrc_catg_type_id", &["rsrc_catg_type"]),
    (
        "RCATVAL",
        "rsrc_catg_id",
        &["rsrc_catg_type_id", "rsrc_catg_short_name"],
),
    ("ROLECATTYPE", "role_catg_type_id", &["role_catg_type"]),
    (
        "ROLECATVAL",
        "role_catg_id",
        &["role_catg_type_id", "role_catg_short_name"],
),
    (
        "ASGNMNTCATTYPE",
        "asgnmnt_catg_type_id",
        &["asgnmnt_catg_type"],
),
    (
        "ASGNMNTCATVAL",
        "asgnmnt_catg_id",
        &["asgnmnt_catg_type_id", "asgnmnt_catg_short_name"],
),
    ("UDFTYPE", "udf_type_id", &["table_name", "udf_type_label"]),
    ("MEMOTYPE", "memo_type_id", &["memo_type"]),
    ("SHIFT", "shift_id", &["shift_name"]),
    (
        "SHIFTPER",
        "shift_period_id",
        &["shift_id", "shift_start_hr_num"],
),
    ("ROLES", "role_id", &["role_short_name"]),
    ("RSRC", "rsrc_id", &["rsrc_short_name"]),
    ("RSRCRATE", "rsrc_rate_id", &["rsrc_id", "start_date"]),
    ("ROLERATE", "role_rate_id", &["role_id", "start_date"]),
    ("RSRCCURVDATA", "curv_id", &["curv_name"]),
    (
        "TASKRSRC",
        "taskrsrc_id",
        &["proj_id", "task_id", "rsrc_id", "role_id"],
),
    ("FINTMPL", "fintmpl_id", &["fintmpl_name"]),
    (
        "FINDATES",
        "fin_dates_id",
        &["fintmpl_id", "start_date", "end_date"],
),
    ("THRSPARM", "thresh_parm_id", &["thresh_parm_name"]),
    ("TASKPROC", "proc_id", &["proj_id", "task_id", "seq_num"]),
    (
        "TASKMEMO",
        "memo_id",
        &["proj_id", "task_id", "memo_type_id"],
),
    ("BUDGCHNG", "budg_chng_id", &[]),
    (
        "WBSBUDG",
        "wbs_budg_id",
        &["proj_id", "wbs_id", "start_date", "end_date"],
),
];

fn auxiliary_ids(projected: &Tables, overlay: &Overlay<'_>, ids: &mut IdMap) -> Result<()> {
    for &(table, id_column, keys) in AUX_IDS {
        let rows = overlay.rows(table);
        let mut next = max_id(&rows, id_column);
        let mut source = BTreeMap::new();
        if !keys.is_empty() {
            for row in &rows {
                let key = row_identity(row, keys);
                if !key.iter().all(String::is_empty) {
                    source
.entry(key)
.and_modify(|v| *v = None)
.or_insert(Some(get(row, id_column)));
                }
            }
        }
        let mut map = BTreeMap::new();
        for row in projected.get(table).into_iter().flatten() {
            let raw_id = get(row, id_column);
            if raw_id.is_empty() {
                continue;
            }
            let key: Vec<_> = keys
.iter()
.map(|field| {
                    let value = get(row, field);
                    let mapped = namespace(table, field)
.and_then(|n| if n == table { Some(&map) } else { ids.get(n) })
.and_then(|m| m.get(value));
                    mapped.map(String::as_str).unwrap_or(value).to_owned()
                })
.collect();
            // renamed one is still the file's row, found by its number and subject table, not by its label.
            let own = if table == "UDFTYPE" {
                rows.iter().find(|r| get(r, id_column) == raw_id && get(r, "table_name") == get(row, "table_name")).map(|r| get(r, id_column).to_owned())
            } else {
                None
            };
            let id = match own {
                Some(id) => id.into(),
                None => match source.remove(&key).flatten().filter(|id| !id.is_empty()) {
                    Some(id) => id.into(),
                    None => next_id(&mut next)?,
                },
            };
            map.insert(raw_id.into(), id);
        }
        ids.insert(table.into(), map);
    }
    Ok(())
}

/// The rules a file is calculated and written by: the release its own stamp names (`SAM_COMPAT_RELEASE` first), as before. A
/// project made in SAM has no release of its own and the writer stamps its XER 22.12 so that 22.12 release can import it:
/// that stamp says nothing about the rules, so such a project follows the project's release, else the newest the standard
fn profile_of(packet: &XerDocument, settings: &sam_domain::schedule::ScheduleSettings) -> sam_domain::compat_version::Profile {
    let made_by_sam = packet.header.get(4).is_some_and(|user| user == "Sam Scheduler");
    if made_by_sam && settings.compat_release.is_none() {
        sam_domain::compat_version::Profile::for_project(None)
    } else {
        sam_domain::compat_version::Profile::for_source_stamp(&packet.header[1])
    }
}

/// (`source_typed::RECORD_TABLES`). `source` is the file's rows, `base` the file's own typing projected and `projected`
/// the document's records projected, both numbered with the file's numbers.
/// - RSRC / ROLES: a record the file has is written as the cells that differ from its typing into the file's own row
///   (SAM's own sequence column is not compared); a record the file lacks is added; one the file holds but its typing did
///   not stays exactly as the file has it.
/// - RSRCRATE / ROLERATE: each resource's or role's rates are matched with its typed rates by effective date (a date
///   the writer takes from the project's start, `stamps`, counts as the same on both sides) and shift period; a matched
///   rate is written as the cells that differ into the file's own row (its date stays the file's), a new date is a new
///   row, a date gone drops the file's row. The typed rate at position i is the file's i-th row of that record in date
///   order. A resource or role the document does not hold keeps its rows. Rates SAM typed from another number of file
///   rows refuse the export: the change is never silently lost.
/// Nothing is dropped from RSRC or ROLES (removing a resource or role is refused where it is made).
fn merge_records(
    table: &str, source: &mut Vec<Cells>, base: &[Cells], projected: &[Cells], held: Option<&BTreeSet<String>>, stamps: (&str, &str),
) -> Result<()> {
    let (owner, id, positional): (&str, &str, &[&str]) = match table {
        "RSRC" => ("rsrc_id", "rsrc_id", &["rsrc_seq_num"]),
        "ROLES" => ("role_id", "role_id", &["seq_num"]),
        "RSRCRATE" => ("rsrc_id", "rsrc_rate_id", &[]),
        "ROLERATE" => ("role_id", "role_rate_id", &[]),
        _ => return Ok(()),
    };
    let differing = |old: &Cells, new: &Cells| -> Vec<(String, String)> {
        new.iter()
.filter(|(column, value)| {
                column.as_str() != id && column.as_str() != owner && !positional.contains(&column.as_str()) && get(old, column) != value.as_str()
            })
.map(|(column, value)| (column.clone(), value.clone()))
.collect()
    };
    if matches!(table, "RSRC" | "ROLES") {
        let typed: BTreeMap<&str, &Cells> = base.iter().map(|row| (get(row, id), row)).collect();
        for row in projected {
            let key = get(row, id);
            match typed.get(key) {
                Some(old) => {
                    let cells = differing(old, row);
                    if cells.is_empty() {
                        continue;
                    }
                    let at = source.iter().position(|r| get(r, id) == key)
.ok_or_else(|| format!("{table} {key}: the file's own row of this record is missing, so its change cannot be written."))?;
                    for (column, value) in cells {
                        source[at].insert(column, value);
                    }
                }
                None if source.iter().any(|r| get(r, id) == key) => {}
                None => source.push(row.clone()),
            }
        }
        return Ok(());
    }
    let group = |rows: &[Cells]| -> BTreeMap<String, Vec<Cells>> {
        let mut out: BTreeMap<String, Vec<Cells>> = BTreeMap::new();
        for row in rows {
            out.entry(get(row, owner).to_owned()).or_default().push(row.clone());
        }
        out
    };
    // A rate row is matched by its effective date (and shift period). The writer dates a flat price, a flat capacity and
    // a Material's base price from its project's start (`stamps`: the file's typing and the document may hold another
    // Data Date), so that date reads as the same "project start" on both sides; its file row keeps the file's own date.
    let rate_key = |row: &Cells, stamp: &str| -> (String, String) {
        let start = get(row, "start_date");
        (if start == stamp { "\u{0}project start".to_owned() } else { start.to_owned() }, get(row, "shift_period_id").to_owned())
    };
    let (typed, now) = (group(base), group(projected));
    let owners: BTreeSet<String> = typed.keys().chain(now.keys()).cloned().collect();
    let mut next = max_id(source, id).max(max_id(projected, id));
    let mut dropped: BTreeSet<usize> = BTreeSet::new();
    let empty: Vec<Cells> = Vec::new();
    for key in owners {
        let (old, new) = (typed.get(&key).unwrap_or(&empty), now.get(&key).unwrap_or(&empty));
        let holds = held.is_some_and(|h| h.contains(&key));
        if !holds && new.is_empty() {
            continue;
        }
        // Each document rate with the typed rate of the same date: (typed position, document position).
        let mut unmatched: Vec<usize> = (0..old.len()).collect();
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let mut added: Vec<usize> = Vec::new();
        for (j, row) in new.iter().enumerate() {
            let wanted = rate_key(row, stamps.1);
            match unmatched.iter().position(|&i| rate_key(&old[i], stamps.0) == wanted) {
                Some(at) => pairs.push((unmatched.remove(at), j)),
                None => added.push(j),
            }
        }
        let changed: Vec<(usize, Vec<(String, String)>)> = pairs.iter()
.map(|&(i, j)| (i, differing(&old[i], &new[j]).into_iter().filter(|(column, _)| column != "start_date").collect::<Vec<_>>()))
.filter(|(_, cells)| !cells.is_empty())
.collect();
        if changed.is_empty() && added.is_empty() && unmatched.is_empty() {
            continue;
        }
        // The file's own rows of this resource or role, in the order its typing read them (by effective date, a blank
        // date first; the file's order among equal dates): the typed rate at position i is the file's row rows[i].
        let mut rows: Vec<usize> = (0..source.len()).filter(|&i| get(&source[i], owner) == key.as_str()).collect();
        rows.sort_by(|&a, &b| {
            let (x, y) = (get(&source[a], "start_date"), get(&source[b], "start_date"));
            (!x.is_empty(), x).cmp(&(!y.is_empty(), y))
        });
        if rows.len() != old.len() {
            return Err(format!(
                "{table} {key}: SAM typed {} rate rows from the file's {} rows of this record, so its changed rates cannot be written into them.",
                old.len(), rows.len()
));
        }
        for (i, cells) in changed {
            for (column, value) in cells {
                source[rows[i]].insert(column, value);
            }
        }
        for j in added {
            let mut row = new[j].clone();
            set(&mut row, id, &next_id(&mut next)?);
            source.push(row);
        }
        dropped.extend(unmatched.iter().map(|&i| rows[i]));
    }
    if !dropped.is_empty() {
        let mut position = 0;
        source.retain(|_| {
            position += 1;
            !dropped.contains(&(position - 1))
        });
    }
    Ok(())
}

fn row_identity(row: &Cells, fields: &[&str]) -> Vec<String> {
    fields.iter().map(|field| get(row, field).into()).collect()
}

fn row_key(table: &str) -> &[&str] {
    if let Some((_, id, _)) = AUX_IDS.iter().find(|(name, _, _)| *name == table) {
        return std::slice::from_ref(id);
    }
    match table {
        "PROJTHRS" => &["thresh_id"],
        "PROJISSU" => &["issue_id"],
        "TASKACTV" => &["proj_id", "task_id", "actv_code_type_id"],
        "RSRCROLE" => &["rsrc_id", "role_id"],
        "UDFVALUE" => &["udf_type_id", "fk_id"],
        "TRSRCFIN" => &["taskrsrc_id", "fin_dates_id"],
        "TASKFIN" => &["task_id", "fin_dates_id"],
        "PROJPCAT" => &["proj_id", "proj_catg_type_id"],
        "RSRCRCAT" => &["rsrc_id", "rsrc_catg_type_id"],
        "ROLERCAT" => &["role_id", "role_catg_type_id"],
        "ASGNMNTACAT" => &["taskrsrc_id", "asgnmnt_catg_type_id"],
        _ => &[],
    }
}

fn remap_udf_values(
    rows: &mut [Cells],
    overlay: &Overlay<'_>,
    ids: &IdMap,
    _before: &Tables,
    _doc: &ProjectDocument,
) {
    let definitions = overlay.rows("UDFTYPE");
    let subjects: BTreeMap<_, _> = definitions
.iter()
.map(|row| (get(row, "udf_type_id"), get(row, "table_name")))
.collect();
    for row in rows {
        let subject = subjects.get(get(row, "udf_type_id"));
        if let Some(id) = subject
.and_then(|table| ids.get(*table))
.and_then(|map| map.get(get(row, "fk_id")))
        {
            set(row, "fk_id", id);
        }
    }
}

fn cascade(
    overlay: &mut Overlay<'_>,
    packet: &XerDocument,
    deleted: &IdMapSets,
    warnings: &mut BTreeSet<String>,
) -> Result<()> {
    if deleted.is_empty() {
        return Ok(());
    }
    for (owner, field) in [("TASK", "task_id"), ("PROJWBS", "wbs_id")] {
        if let Some(ids) = deleted.get(owner) {
            let mut seen = BTreeSet::new();
            let table = packet.table(owner)?;
            let column = table.field(field)?;
            for row in &table.rows {
                let value = &row[column];
                if ids.contains(value) && !seen.insert(value) {
                    return Err(format!(
                        "{owner}.{field} {value} repeats across packet ownership. Its dependent rows cannot be safely deleted."
));
                }
            }
        }
    }
    let udf_types = overlay.rows("UDFTYPE");
    let subjects: BTreeMap<_, _> = udf_types
.iter()
.map(|row| (get(row, "udf_type_id"), get(row, "table_name")))
.collect();
    let mut removed = deleted.clone();
    loop {
        let mut changed = false;
        for table in &packet.tables {
            let mut rows = overlay.rows(&table.name);
            let before = rows.len();
            for row in &mut rows {
                if table.name == "UDFVALUE" && get(row, "fk_id") != "" {
                    let owner = subjects.get(get(row, "udf_type_id"));
                    if owner.is_none()
                        && removed.values().any(|ids| ids.contains(get(row, "fk_id")))
                    {
                        return Err("UDFVALUE.fk_id may reference a deleted row, but its UDFTYPE subject is unknown".into());
                    }
                }
            }
            rows.retain(|row| {
                let linked = row.iter().any(|(column, value)| {
                    let owner = if table.name == "UDFVALUE" && column == "fk_id" {
                        subjects.get(get(row, "udf_type_id")).copied()
                    } else {
                        namespace(&table.name, column)
                    };
                    owner
.and_then(|owner| removed.get(owner))
.is_some_and(|ids| ids.contains(value))
                });
                if linked {
                    for (column, value) in row {
                        if !value.is_empty()
                            && !crate::xer_structure::is_vendor_column(&table.name, column)
                        {
                            warnings.insert(format!(
                                "{}.{}: an unowned value is removed with its deleted parent row",
                                table.name, column
));
                        }
                    }
                    for (entity, primary) in [
                        ("TASK", "task_id"),
                        ("TASKPRED", "task_pred_id"),
                        ("TASKRSRC", "taskrsrc_id"),
                    ] {
                        if table.name == entity {
                            removed
.entry(entity.into())
.or_default()
.insert(get(row, primary).into());
                        }
                    }
                }
                !linked
            });
            if rows.len() != before {
                if !crate::xer_structure::is_vendor_table(&table.name) {
                    return Err(format!(
                        "{} contains an unowned reference to a deleted identity",
                        table.name
));
                }
                overlay.replace(&table.name, rows);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // The 25.12 release after Dissolve: a user field none of whose values is left is no longer
    // exported (its UDFTYPE row goes), and each activity code value the deleted activities held is recounted
    // (ACTVCODE.total_assignments is the number of TASKACTV rows of the value).
    if let Ok(original) = packet.table("UDFVALUE") {
        let (type_at, _) = (original.field("udf_type_id")?, ());
        let had: BTreeSet<&str> = original.rows.iter().map(|r| r[type_at].as_str()).collect();
        let left: BTreeSet<String> = overlay.rows("UDFVALUE").iter().map(|r| get(r, "udf_type_id").to_owned()).collect();
        let types = overlay.rows("UDFTYPE");
        let kept: Vec<Cells> = types.iter().filter(|r| !had.contains(get(r, "udf_type_id")) || left.contains(get(r, "udf_type_id"))).cloned().collect();
        if kept.len() != types.len() {
            overlay.replace("UDFTYPE", kept);
        }
    }
    if let (Ok(original), Some(tasks)) = (packet.table("TASKACTV"), deleted.get("TASK")) {
        let (task_at, code_at) = (original.field("task_id")?, original.field("actv_code_id")?);
        let touched: BTreeSet<&str> = original.rows.iter().filter(|r| tasks.contains(&r[task_at])).map(|r| r[code_at].as_str()).collect();
        if !touched.is_empty() {
            let mut counts = BTreeMap::<String, usize>::new();
            for row in overlay.rows("TASKACTV") {
                *counts.entry(get(&row, "actv_code_id").to_owned()).or_default() += 1;
            }
            let mut codes = overlay.rows("ACTVCODE");
            for row in &mut codes {
                let id = get(row, "actv_code_id").to_owned();
                if touched.contains(id.as_str()) {
                    set(row, "total_assignments", &counts.get(&id).copied().unwrap_or(0).to_string());
                }
            }
            overlay.replace("ACTVCODE", codes);
        }
    }
    Ok(())
}

fn report_document_gaps(
    old: &ProjectDocument,
    new: &ProjectDocument,
    warnings: &mut BTreeSet<String>,
) -> Result<()> {
    for (field, changed) in [
        ("global_changes", old.global_changes != new.global_changes),
        (
            "resource_cost_accounts",
            old.resource_cost_accounts != new.resource_cost_accounts,
),
        ("project_risks", old.project_risks != new.project_risks),
        (
            "interproject_relationships",
            old.interproject_relationships != new.interproject_relationships,
),
    ] {
        if changed {
            warnings.insert(format!(
                "{field}: no complete retained XER mapping for this edit"
));
        }
    }
    let old_settings = serde_json::to_value(&old.settings).map_err(|e| e.to_string())?;
    let new_settings = serde_json::to_value(&new.settings).map_err(|e| e.to_string())?;
    let settings = [
        "automatic_scheduling",
        "level_during_scheduling",
        "recalculate_assignment_costs",
        "admin_use_assigned_calendar_conversions",
    ];
    for field in settings {
        if old_settings[field] != new_settings[field] {
            warnings.insert(format!(
                "settings.{field}: target the original application or administration setting"
));
        }
    }
    for entry in &new.activity_details {
        if matches!(entry["kind"].as_str(), Some("sam_work_product_v1" | "sam_work_product_link_v1")) { continue; }
        if entry["kind"] != "sam_weighted_step_v1" {
            warnings.insert(format!(
                "activity_details.{}: no retained XER mapping",
                entry["kind"].as_str().unwrap_or("unrecognized record")
));
        }
    }
    for entry in &new.finance {
        let kind = entry["kind"].as_str().unwrap_or("unrecognized record");
        if !matches!(
            kind,
            "sam_financial_calendar_v1"
                | "sam_financial_period_v1"
                | "sam_period_performance_v1"
                | "sam_budget_log_v1"
                | "sam_spending_plan_v1"
                | "sam_benefit_plan_v1"
                | "sam_wbs_ev_technique_v1"
) {
            warnings.insert(format!("finance.{kind}: no reviewed XER mapping."));
        }
    }
    let old = sam_domain::project_record::effective(old);
    let new = sam_domain::project_record::effective(new);
    if old.defaults.duration_hours != new.defaults.duration_hours {
        warnings.insert("project_record.defaults.duration_hours: no documented XER project activity duration default".into());
    }
    if old.imported_responsible_managers != new.imported_responsible_managers {
        warnings.insert("project_record.imported_responsible_managers: retained source references are preserved; assigned enterprise managers use PROJWBS/OBS".into());
    }
    Ok(())
}

/// The file as expected: CRLF line ends and the day of the export in the
/// ERMHDR line's date field, where the source-preserving writer kept the source's own line ends and export date.
fn compat_file_form(bytes: Vec<u8>) -> Vec<u8> {
    let mut text = Vec::with_capacity(bytes.len() + bytes.len() / 40);
    let mut previous = 0u8;
    for &b in &bytes {
        if b == b'\n' && previous != b'\r' {
            text.push(b'\r');
        }
        text.push(b);
        previous = b;
    }
    if text.starts_with(b"ERMHDR\t") {
        let end = text.iter().position(|&b| b == b'\r' || b == b'\n').unwrap_or(text.len());
        let fields: Vec<&[u8]> = text[..end].split(|&b| b == b'\t').collect();
        if fields.len() > 2 {
            let today = today();
            let mut line = Vec::new();
            for (i, f) in fields.iter().enumerate() {
                if i > 0 {
                    line.push(b'\t');
                }
                line.extend_from_slice(if i == 2 { today.as_bytes() } else { f });
            }
            line.extend_from_slice(&text[end..]);
            return line;
        }
    }
    text
}

/// Today's date on this computer's clock (local time, as the standard behaviour writes its header), YYYY-MM-DD.
pub(crate) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Run9 (misc9; the 25.12 release od-rc, od-rc-rate: Tools > Recalculate Assignment Costs with no Schedule, exported by the source-edits
/// route that has no calculation): The standard behaviour writes the overtime factor 1 into an assignment whose cell was blank and leaves cost_per_qty blank
/// date with the import time). The calculated route does the same in `dated_rate_costs`; this is the part that route cannot reach.
fn recalculated_assignment_cells(overlay: &mut Overlay<'_>, pid: &str) {
    let mut by_resource = BTreeMap::<(String, &str), Vec<(String, f64)>>::new();
    for rate in overlay.rows("RSRCRATE") {
        for column in ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"] {
            let price: f64 = get(&rate, column).trim().parse().unwrap_or(f64::NAN);
            by_resource.entry((get(&rate, "rsrc_id").to_owned(), column)).or_default().push((get(&rate, "start_date").to_owned(), price));
        }
    }
    let mut rows = overlay.rows("TASKRSRC");
    let mut changed = false;
    for row in rows.iter_mut().filter(|r| get(r, "proj_id") == pid) {
        if row.contains_key("ot_factor") && get(row, "ot_factor").trim().is_empty() {
            set(row, "ot_factor", "1");
            changed = true;
        }
        let Some(column) = price_column(get(row, "rate_type")) else { continue };
        if !row.contains_key("cost_per_qty") || get(row, "cost_per_qty_source_type") != "ST_Rsrc" || get(row, "cost_qty_link_flag") != "Y" {
            continue;
        }
        let Some(list) = by_resource.get(&(get(row, "rsrc_id").to_owned(), column)) else { continue };
        if list.iter().any(|r| r.1.is_nan()) {
            continue;
        }
        let started = !get(row, "act_start_date").is_empty();
        let remain: f64 = get(row, "remain_qty").trim().parse().unwrap_or(0.0);
        let at = if remain > 0.0 || !started { Some(get(row, "restart_date")).filter(|d| !d.is_empty()).unwrap_or_else(|| get(row, "target_start_date")) } else { get(row, "act_start_date") };
        let at = at.get(..16).unwrap_or(at).to_owned();
        let price = list.iter().rev().find(|(start, _)| !start.is_empty() && start.get(..16).unwrap_or(start) <= at.as_str()).map(|(_, price)| format!("{price:.4}")).unwrap_or_default();
        if get(row, "cost_per_qty") != price {
            set(row, "cost_per_qty", &price);
            changed = true;
        }
    }
    if changed {
        overlay.replace("TASKRSRC", rows);
    }
}

/// Opdiff r8: after
/// Level Resources the standard behaviour writes RSRC.level_flag N on every resource whose cell the file left blank (4 of 4 resources in each of 6
/// cases). A cell the file holds keeps its value (the leveling rules ignore it: level.rs).
fn mark_leveled_resources(overlay: &mut Overlay<'_>) {
    let mut rows = overlay.rows("RSRC");
    let mut changed = false;
    for row in &mut rows {
        // Run9: a file without the column (the capdb inputs: The standard behaviour wrote it only after Level) has no cell, which is blank too.
        if row.get("level_flag").is_none_or(|v| v.trim().is_empty()) {
            set(row, "level_flag", "N");
            changed = true;
        }
    }
    if changed {
        overlay.replace("RSRC", rows);
    }
}

#[cfg(test)]
mod four_places_tests {
    use super::{cost_text, four_places};

    #[test]
    fn exact_halves_round_away_from_zero_on_the_digits() {
        for (exact, printed) in [
            ("7692.30765", "7692.3077"), ("14644.06785", "14644.0679"), ("14128.20525", "14128.2053"), ("-7692.30765", "-7692.3077"),
            ("1782.857142857142", "1782.8571"), ("0.99995", "1.0000"), ("0.00004", "0.0000"), ("-0.00004", "0.0000"), ("12.5", "12.5"), ("40", "40"),
        ] {
            assert_eq!(four_places(exact), printed, "{exact}");
        }
        assert_eq!([153.846153 * 50.0, 292.881357 * 50.0, -7692.30765, 1782.857142857142, 0.00004, -0.00004, 40.0].map(cost_text),
            ["7692.3077", "14644.0679", "-7692.3077", "1782.8571", "0.0000", "0.0000", "40.0000"]);
    }
}
