//! XER table builders for typed project inputs.
//!
//! This file holds the public interface, the shared helpers and the order in
//! which the checks run. Each table family lives in its own module beside it
//! and owns its columns and its refusals;
//! `registry.rs` lists the tables in the order the file writes them.
use chrono::NaiveDate;
use sam_domain::{
    schedule::{Activity, Wbs},
    sha256,
    workspace::{ActivityNumbering, ProjectDocument},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const PROFILE: &str = "sam-input-xer-22.12-progress-constraints-calendars-v5";

#[derive(Debug, Serialize)]
pub struct ExportReport {
    pub profile: &'static str,
    pub encoding: &'static str,
    pub sha256: String,
    pub bytes: usize,
    pub activities: usize,
    pub relationships: usize,
    pub root_wbs_id_in_sam: String,
    pub root_wbs_code_in_xer: String,
    pub calculated_dates_included: bool,
    pub target_version: String,
    pub warnings: Vec<String>,
}
#[derive(serde::Deserialize)]
struct StoredReport {
    profile: String,
    encoding: String,
    sha256: String,
    bytes: usize,
    activities: usize,
    relationships: usize,
    root_wbs_id_in_sam: String,
    root_wbs_code_in_xer: String,
    calculated_dates_included: bool,
    target_version: String,
    warnings: Vec<String>,
}

impl ExportReport {
    /// A report read back from the JSON it was stored as (the stored export base); its two fixed texts are kept for the
    /// life of the process.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let r: StoredReport = serde_json::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self {
            profile: Box::leak(r.profile.into_boxed_str()),
            encoding: Box::leak(r.encoding.into_boxed_str()),
            sha256: r.sha256,
            bytes: r.bytes,
            activities: r.activities,
            relationships: r.relationships,
            root_wbs_id_in_sam: r.root_wbs_id_in_sam,
            root_wbs_code_in_xer: r.root_wbs_code_in_xer,
            calculated_dates_included: r.calculated_dates_included,
            target_version: r.target_version,
            warnings: r.warnings,
        })
    }
}

pub struct Export {
    pub bytes: Vec<u8>,
    pub report: ExportReport,
}
pub(crate) type Record = Vec<(&'static str, String)>;
macro_rules! row {
    ($($key:literal => $value:expr),* $(,)?) => { vec![$(($key, ($value).to_string())),*] };
}
// Table families. `row!` above is visible to each of them.
pub(crate) mod accounts;
mod admin;
mod calendars;
mod codes;
pub(crate) mod constraints;
mod document_tables;
mod enterprise_codes;
mod expenses;
pub(crate) mod float_path_columns;
pub use float_path_columns::export_with_float_paths;
mod issue_tables;
mod memo_tables;
mod obs_table;
mod period_tables;
mod budget_tables;
mod milestones;
mod project;
mod registry;
mod relationships;
mod resources;
mod risk_tables;
mod steps;
mod task;
mod threshold_tables;
mod udf;
mod wbs;

pub(crate) fn table_order(name: &str) -> usize {
    registry::TABLES.iter().position(|&(table, _)| table == name).unwrap_or(usize::MAX - 1)
}

pub(crate) fn retained_wbs_codes(doc: &ProjectDocument) -> Result<Vec<String>, String> {
    Ok(wbs::ordered(doc)?.into_iter().map(|(_, wbs)| wbs.id.clone()).collect())
}

/// Build a comparable set of owned rows from a retained project's typed view.
/// Each family reports its own failure so unrelated rows can still be planned.
/// `details_fallback`: the retained file's WBS status and anticipated dates read afresh, which a document that never read
/// them projects instead of the standard new-element values, so its export keeps the file's cells.
pub(crate) fn retained_rows(
    doc: &ProjectDocument,
    date: &str,
    currency: &str,
    obs: Option<&sam_domain::obs::Directory>,
    details_fallback: Option<&BTreeMap<String, sam_domain::wbs_details::WbsDetails>>,
    techniques_fallback: Option<&BTreeMap<String, (sam_domain::finance::Technique, sam_domain::finance::EtcPolicy)>>,
    history_fallback: Option<&[sam_domain::top_down::SavedEstimate]>,
) -> Result<Vec<(&'static str, Result<Vec<Record>, String>)>, String> {
    project::check_dates(doc)?;
    let ordered_wbs = wbs::ordered(doc)?;
    let tasks = task::ordered(doc);
    let task_ids = task::ids(&tasks);
    let calendar_ids = calendars::ids(doc);
    let resources = crate::resource_export::build(doc, currency, &task_ids, &calendar_ids);
    let resource_error = resources.as_ref().err().cloned();
    let ctx = Ctx {
        doc,
        exported_on: date,
        currency,
        wbs_ids: wbs::ids(&ordered_wbs),
        ordered_wbs,
        tasks,
        task_ids,
        calendar_ids,
        resources: resources.unwrap_or_default(),
        numbering: project::numbering(doc)?,
        enterprise: &[],
        obs,
        obs_ids: obs_table::ids(doc, obs)?,
        // A retained file keeps its own PHASE records and phase_id (see `wbs::phase_ids`).
        phase_ids: BTreeMap::new(),
        wbs_details: sam_domain::wbs_details::effective(doc, details_fallback),
        // the file's own (`techniques_fallback`), so its export leaves those cells as the file has them.
        techniques: match techniques_fallback {
            Some(file) if !sam_domain::finance::has_techniques(doc) => file.clone(),
            _ => sam_domain::finance::techniques(doc)?,
        },
        estimate_history: {
            let own = sam_domain::top_down::read(doc)?.history;
            match history_fallback {
                Some(file) if own.is_empty() => file.to_vec(),
                _ => own,
            }
        },
    };
    Ok(registry::TABLES.iter().map(|&(name, build)| {
        let rows = match (&resource_error, name) {
            (Some(error), "CURRTYPE" | "UMEASURE" | "RSRC" | "ROLES" | "RSRCROLE" | "RSRCRATE"
                | "ROLERATE" | "SHIFT" | "SHIFTPER" | "RSRCCURVDATA" | "TASKRSRC") => Err(error.clone()),
            _ => build(&ctx),
        };
        (name, rows)
    }).collect())
}

/// The standard `#` is SAM's `$` in currency format text (see `admin::format_to_xer`).
pub(crate) fn format_from_xer_text(format: &str) -> String {
    admin::format_from_xer(format)
}

fn field(value: &str, max: usize, label: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max || value.chars().any(char::is_control)
    {
        return Err(format!(
            "{label}: requires 1..{max} characters without control characters"
));
    }
    Ok(())
}
/// The TASK columns of an export, as `task::task` writes them (the standard behaviour writes the TASK table, header only, for a project
/// without activities, and its importer refuses a file with no TASK table).
const TASK_COLUMNS: &[&str] = &[
    "task_id", "proj_id", "wbs_id", "clndr_id", "task_code", "task_name", "rsrc_id", "task_type", "duration_type", "status_code",
    "complete_pct_type", "target_drtn_hr_cnt", "remain_drtn_hr_cnt", "phys_complete_pct", "act_work_qty", "act_equip_qty",
    "target_work_qty", "remain_work_qty", "target_equip_qty", "remain_equip_qty", "est_wt", "auto_compute_act_flag", "rev_fdbk_flag",
    "lock_plan_flag", "priority_type", "cstr_type", "cstr_date", "cstr_type2", "cstr_date2", "act_start_date", "act_end_date",
    "expect_end_date", "suspend_date", "resume_date", "external_early_start_date", "external_late_end_date",
];
fn table(lines: &mut Vec<String>, name: &str, rows: Vec<Record>) {
    if rows.is_empty() && name == "TASK" {
        lines.push("%T	TASK".to_string());
        lines.push(format!("%F	{}", TASK_COLUMNS.join("	")));
        return;
    }
    if let Some(first) = rows.first() {
        lines.push(format!("%T\t{name}"));
        lines.push(format!(
            "%F\t{}",
            first.iter().map(|(k, _)| *k).collect::<Vec<_>>().join("\t")
));
        for row in rows {
            lines.push(format!(
                "%R\t{}",
                row.into_iter()
.map(|(_, v)| v)
.collect::<Vec<_>>()
.join("\t")
));
        }
    }
}

/// Everything a table builder may read: the checked document, the export
/// parameters, the shared ID orders and the resource tables.
struct Ctx<'a> {
    doc: &'a ProjectDocument,
    exported_on: &'a str,
    currency: &'a str,
    ordered_wbs: Vec<(usize, &'a Wbs)>,
    wbs_ids: BTreeMap<&'a str, usize>,
    tasks: Vec<&'a Activity>,
    task_ids: BTreeMap<&'a str, usize>,
    resources: crate::resource_export::ResourceTables,
    numbering: ActivityNumbering,
    calendar_ids: BTreeMap<&'a str, usize>,
    /// The enterprise code dictionary's types (project, resource and role) the code tables carry beside the project's own.
    enterprise: &'a [sam_domain::structure_codes::CodeType],
    /// The enterprise OBS (STRUCTURE-004), when the caller supplies it, and the numbers of the exported elements.
    obs: Option<&'a sam_domain::obs::Directory>,
    obs_ids: BTreeMap<String, usize>,
    /// UI-02: the PHASE number of each WBS category value (`wbs::phase_ids`); empty in a retained projection.
    phase_ids: BTreeMap<String, usize>,
    wbs_details: Option<&'a BTreeMap<String, sam_domain::wbs_details::WbsDetails>>,
    /// PROJWBS carries them when the project has any.
    techniques: BTreeMap<String, (sam_domain::finance::Technique, sam_domain::finance::EtcPolicy)>,
    estimate_history: Vec<sam_domain::top_down::SavedEstimate>,
}

/// Export a new project, never patch a source file. Date/currency are explicit.
/// Unsupported model data and characters fail before any file is written.
pub fn export(doc: &ProjectDocument, exported_on: &str, currency: &str) -> Result<Export, String> {
    export_inner(doc, exported_on, currency, None, &[], None, false, None)
}
/// The same export writing the OBS table and the responsible managers' obs_id.
pub fn export_with_obs(doc: &ProjectDocument, exported_on: &str, currency: &str, obs: &sam_domain::obs::Directory) -> Result<Export, String> {
    export_inner(doc, exported_on, currency, None, &[], Some(obs), false, None)
}
/// The same export with CURRTYPE and UMEASURE written from SAM's currency dictionary (ADMINISTRATION-015 part 3).
/// The export currency is the dictionary's base currency, so it may be any dictionary ID (1 to 6 characters).
pub fn export_with_dictionary(
    doc: &ProjectDocument, exported_on: &str, currency: &str, dictionary: &sam_domain::currencies::Dictionary,
) -> Result<Export, String> {
    export_inner(doc, exported_on, currency, Some(dictionary), &[], None, false, None)
}
/// The same export carrying SAM's enterprise project, resource and role code dictionary in the code tables
/// (PCATTYPE, PCATVAL, RCATTYPE, RCATVAL, ROLECATTYPE, ROLECATVAL) beside the project's own code types and values.
pub fn export_with_enterprise_codes(
    doc: &ProjectDocument, exported_on: &str, currency: &str, enterprise: &sam_domain::enterprise_codes::Saved,
) -> Result<Export, String> {
    enterprise.validate()?;
    export_inner(doc, exported_on, currency, None, &enterprise.types, None, false, None)
}

/// What a dictionary export writes: The standard File > Export > Resource Only and Role Only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dictionary {
    Resources,
    Roles,
}

/// The tables of a resource-only export, as the 25.12 release writes them (capture COMPAT-25.12-Resource-Only.xer).
pub const RESOURCE_ONLY_TABLES: &[&str] = &["CURRTYPE", "RSRC", "CALENDAR", "RSRCRATE"];
/// The tables of a role-only export, as the 25.12 release writes them (capture COMPAT-25.12-Role-Only.xer).
pub const ROLE_ONLY_TABLES: &[&str] = &["ROLES", "ROLERATE"];

/// The resource or role tables of `doc` as an XER with no project, task or assignment rows (the project's own
/// resource directory; the same writers and refusals as the project export).
pub fn export_dictionary(doc: &ProjectDocument, exported_on: &str, currency: &str, which: Dictionary) -> Result<Export, String> {
    let only = match which {
        Dictionary::Resources => RESOURCE_ONLY_TABLES,
        Dictionary::Roles => ROLE_ONLY_TABLES,
    };
    export_inner(doc, exported_on, currency, None, &[], None, false, Some(only))
}

pub(crate) fn checked_schedule_inputs(
    doc: &ProjectDocument, exported_on: &str, currency: &str, obs: Option<&sam_domain::obs::Directory>,
) -> Result<Export, String> {
    export_inner(doc, exported_on, currency, None, &[], obs, true, None)
}

/// The export date and currency a person types, checked the same way for every project (one made in SAM and one
/// imported from a file): an exact YYYY-MM-DD date and a three-letter uppercase currency code. The words are the ones
/// the SAM-made project's export has always given.
pub fn require_export_choices(exported_on: &str, currency: &str) -> Result<(), String> {
    let valid_date = NaiveDate::parse_from_str(exported_on, "%Y-%m-%d").is_ok_and(|date| date.format("%Y-%m-%d").to_string() == exported_on);
    if !valid_date {
        return Err(format!("Export date must be YYYY-MM-DD (for example 2027-03-01); {exported_on:?} is not a date."));
    }
    if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err(format!("Currency must be a three-letter uppercase code such as USD; {currency:?} is not."));
    }
    Ok(())
}

fn export_inner(
    doc: &ProjectDocument, exported_on: &str, currency: &str, dictionary: Option<&sam_domain::currencies::Dictionary>,
    enterprise: &[sam_domain::structure_codes::CodeType], obs: Option<&sam_domain::obs::Directory>,
    reviewed_schedule: bool, only: Option<&'static [&'static str]>,
) -> Result<Export, String> {
    if doc.source_xer.is_some() {
        return Err("This input exporter accepts SAM-native projects. For an imported project, use source name edits (.xer) for names or source names + Activity IDs (.xer) for bounded ID changes, SAM project (.schd) for all edits, or Export Original Source.".into());
    }
    let date = NaiveDate::parse_from_str(exported_on, "%Y-%m-%d")
.map_err(|_| "Export date must be YYYY-MM-DD")?;
    if date.format("%Y-%m-%d").to_string() != exported_on
        || (dictionary.is_none() && (currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase())))
        || (dictionary.is_some() && (currency.is_empty() || currency.chars().any(|c| c.is_whitespace() || c.is_control())))
    {
        return Err(
            "Supply an exact YYYY-MM-DD export date and a three-letter uppercase currency code"
.into(),
);
    }
    if doc.schema_version != 1 {
        return Err("Unsupported SAM document version".into());
    }
    project::require_profile(doc)?;
    if doc.resource_directory.iter().any(|r| r.mspdi_rates.is_some())
        || doc.input.calendars().any(|c| !c.mspdi_exceptions.is_empty())
    {
        return Err("XER cannot carry Microsoft Project rate sheets or recurring exception definitions. Save Microsoft Project XML or SAM JSON.".into());
    }
    // Shared engine validation checks structural and whole-hour lag bounds;
    // the writer-owned profile above independently refuses unsupported inputs.
    project::check_dates(doc)?;
    // Schedule the exact date inputs. Assignment serialization and references
    // are owned by the resource writer because this preflight writes input only.
    let mut validation_input = doc.input.clone();
    for a in &mut validation_input.activities {
        a.resources.clear();
    }
    let p = &doc.input;
    project::check_ids(doc)?;
    calendars::check(doc)?;
    let root_wbs_id = wbs::check_root(doc)?;
    let task_keys: BTreeSet<_> = p.activities.iter().map(|a| &a.id).collect();
    let wbs_keys: BTreeSet<_> = p.wbs.iter().map(|w| &w.id).collect();
    if task_keys != doc.activity_names.keys().collect()
        || wbs_keys != doc.wbs_names.keys().collect()
    {
        return Err(
            "Activity/WBS names must match the complete input set; no unknown data is discarded"
.into(),
);
    }
    // References the writer looks up by ID, checked before any table is built (the network check runs after
    for a in &p.activities {
        if !wbs_keys.contains(&a.wbs) {
            return Err(format!("Activity {}: WBS {:?} is not in the project", a.id, a.wbs));
        }
    }
    for w in &p.wbs {
        if let Some(parent) = &w.parent {
            if !wbs_keys.contains(parent) {
                return Err(format!("WBS {}: parent {parent:?} is not in the project", w.id));
            }
        }
    }
    // The same type twice between the same two activities is refused here: the engine keeps such links as separate constraints for
    // imported XER projects since X12, so it no longer refuses them for this writer.
    let mut pairs = BTreeSet::new();
    for r in &p.relationships {
        for end in [&r.predecessor, &r.successor] {
            if !task_keys.contains(end) {
                return Err(format!("Relationship {} to {}: activity {end:?} is not in the project", r.predecessor, r.successor));
            }
        }
        if !pairs.insert((&r.predecessor, &r.successor, &r.relationship_type)) {
            return Err(format!(
                "Activities {} and {} are joined by more than one relationship. XER export takes one relationship per pair of activities; remove the extra one first.",
                r.predecessor, r.successor
));
        }
    }
    task::check_names(doc)?;
    wbs::check_names(doc)?;
    let ordered_wbs = wbs::ordered(doc)?;
    let wbs_ids = wbs::ids(&ordered_wbs);
    let tasks = task::ordered(doc);
    let task_ids = task::ids(&tasks);
    let calendar_ids = calendars::ids(doc);
    // the first material's price in the base currency was refused instead, naming the material).
    if let Some(dictionary) = dictionary {
        if currency != dictionary.base {
            return Err(format!(
                "The export currency {currency} is not the dictionary's base currency {}. XER stores money in the base currency; export in {} or change the base first.",
                dictionary.base, dictionary.base
));
        }
    }
    let mut resources = crate::resource_export::build(doc, currency, &task_ids, &calendar_ids)?;
    if let Some(dictionary) = dictionary {
        admin::with_dictionary(&mut resources, currency, dictionary)?;
    }
    let numbering = project::numbering(doc)?;
    task::check_progress(doc)?;
    let ctx = Ctx {
        doc,
        exported_on,
        currency,
        ordered_wbs,
        wbs_ids,
        tasks,
        task_ids,
        resources,
        numbering,
        calendar_ids,
        enterprise,
        obs,
        obs_ids: obs_table::ids(doc, obs)?,
        phase_ids: wbs::phase_ids(doc),
        wbs_details: doc.wbs_details.as_ref(),
        techniques: sam_domain::finance::techniques(doc)?,
        estimate_history: sam_domain::top_down::read(doc)?.history,
    };
    // The database field is the standard word for a database without a name, as every 25.12 release and 22.12 export on disk
    // writes it.
    let mut lines = vec![format!(
        "ERMHDR\t22.12\t{exported_on}\tProject\tSam Scheduler\tSam Scheduler\tdbxDatabaseNoName\tProject Management\t{currency}"
)];
    if let Some(only) = only {
        // The 25.12 release headers a dictionary export with the kind it holds.
        let kind = if only.contains(&"RSRC") { "Resources" } else { "Roles" };
        lines[0] = format!("ERMHDR	25.12	{exported_on}	{kind}	Sam Scheduler	Sam Scheduler	dbxDatabaseNoName	Project Management	{currency}");
        // A resource or role dictionary export (File > Export > Resource Only / Role Only): the named tables, no project.
        let mut built: Vec<(&str, Vec<Record>)> = Vec::new();
        for (name, build) in registry::TABLES {
            if only.contains(name) {
                let rows = match *name {
                    "ROLES" => resources::all_roles(&ctx)?,
                    "ROLERATE" => resources::all_role_rates(&ctx)?,
                    _ => build(&ctx)?,
                };
                built.push((name, rows));
            }
        }
        // The 25.12 release writes only the calendars the exported resources use, after the resources.
        let used: BTreeSet<String> = built.iter().filter(|(n, _)| *n == "RSRC").flat_map(|(_, rows)| rows.iter())
.filter_map(|r| r.iter().find(|(k, _)| *k == "clndr_id").map(|(_, v)| v.clone())).collect();
        for (name, rows) in &mut built {
            if *name == "CALENDAR" {
                rows.retain(|r| r.iter().any(|(k, v)| *k == "clndr_id" && used.contains(v)));
            }
        }
        built.sort_by_key(|(n, _)| only.iter().position(|o| o == n).unwrap_or(usize::MAX));
        for (name, rows) in built {
            table(&mut lines, name, rows);
        }
        lines.push("%E".into());
        let text = lines.join("
") + "
";
        let (bytes, _) = crate::TextEncoding::windows_1252_as_compat(&text);
        let report = ExportReport {
            profile: PROFILE, encoding: "windows1252", sha256: sha256(&bytes), bytes: bytes.len(), activities: 0, relationships: 0,
            root_wbs_id_in_sam: String::new(), root_wbs_code_in_xer: String::new(), calculated_dates_included: false,
            target_version: "22.12".into(),
            warnings: vec![format!("Tables written: {}. No project rows are in this file.", only.join(", ")), "Table set, header and columns match the source captures. Calendars are limited to those the resources use.".into()],
        };
        return Ok(Export { bytes, report });
    }
    registry::write_tables(&ctx, &mut lines)?;
    document_tables::write(&ctx, &mut lines)?;
    // Field checks run first so an export refusal names the offending field. A reviewed calculated
    // export (X3) has already been scheduled through the reviewed route, so it is not recalculated here.
    if !reviewed_schedule {
        let validation_settings = float_path_columns::validation_settings(&doc.settings);
        sam_engine::calculate(&validation_input, &validation_settings)?;
    }
    lines.push("%E".into());
    let text = lines.join("\r\n") + "\r\n";
    let (bytes, written_as) = crate::TextEncoding::encode_written(&text);
    let utf8 = matches!(written_as, crate::TextEncoding::Utf8);
    let mut report=ExportReport {
        profile:PROFILE,encoding:if utf8 {"utf8"} else {"windows1252"},sha256:sha256(&bytes),bytes:bytes.len(),
        activities:ctx.tasks.len(),relationships:relationships::count(&ctx),root_wbs_id_in_sam:root_wbs_id,root_wbs_code_in_xer:p.project.id.clone(),
        calculated_dates_included:false,
        target_version:"22.12".into(),
        warnings:vec![
            "Input-only XER: calculate again after opening it; saved SAM dates and float are not exported.".into(),
            "XER represents the root WBS code/name as the Project ID/Name; the report identifies the root-code mapping.".into(),
            "Check target the original application/admin settings: automatic scheduling off, leveling off, assignment-cost recalculation off, this project as default, assigned-calendar conversions on. These are not transferred in this XER.".into(),
            "XER omits SAM history, input origins and calculation provenance. Keep the workspace for committed history and SAM project (.schd) for editable inputs. Undo remains in memory.".into()
        ],
    };
    // Accepted since X4 (26611dad); XER's SCHEDOPTIONS has no column for this option (the standard XER data map).
    if doc.settings.level_during_scheduling {
        report.warnings.push("This project levels resources during scheduling. XER cannot carry that option: turn on Level resources during scheduling in the Schedule Options of the program that opens the file before scheduling there.".into());
    }
    if issue_tables::count(&ctx) > 0 {
        report.warnings.push("Project issues are written as PROJISSU rows with Identified By and Date Identified, without the SAM Issue ID, resolution date, history or tracking layout (SAM has none of those); XER gives them its own IDs.".into());
    }
    if threshold_tables::count(&ctx) > 0 {
        report.warnings.push("Thresholds are written as PROJTHRS rows (and the THRSPARM parameters they use); XER may not accept SAM's parameter IDs, status spellings, bound units or window text until captured (CAP-CTL-THRESH-XER).".into());
    }
    if period_tables::count(&ctx) > 0 {
        report.warnings.push(format!("Financial periods are written as FINTMPL and FINDATES rows ({} periods) and stored period performance as TRSRCFIN rows ({} rows); XER may not accept SAM's template and period IDs or the period end time until captured (CAP-FIN). The displayed period range in User Preferences is a screen setting and is never written.", period_tables::count(&ctx), period_tables::performance_rows(&ctx)));
    }
    if period_tables::wbs_quantity_rows(&ctx) > 0 {
        report.warnings.push(format!("WBS resource quantities are written as WBSRSRC and WBSRSRC_QTY rows ({} buckets); the WBSRSRC join, the date spelling and the two financial buckets are unverified against a captured export, and a bucket's source cells are not written (keep the SAM project to retain them).", period_tables::wbs_quantity_rows(&ctx)));
    }
    if utf8 {
        report.warnings.push("A name or ID in this project holds letters Windows-1252 cannot write, so the whole file is written as UTF-8 and labelled utf8 (no letter became ?). SAM reads it back to the same IDs and names; a program that reads only Windows-1252 will show those letters wrongly.".into());
    }
    if let Some(note) = risk_tables::note(&ctx) {
        report.warnings.push(note);
    }
    if threshold_tables::drops_data(&ctx) {
        report.warnings.push("The XER omits the threshold check and removal history, the exact generated-issue provenance, each threshold's responsible user and owner resource, and its Tracking layout; keep the workspace or SAM project (.schd) to retain them.".into());
    }
    if !doc.activity_planned_finishes.is_empty() {
        report.warnings.push("Planned finish dates used by Check Schedule are not included in this input-only XER; keep the SAM project or workspace to retain them.".into());
    }
    // N19: The 22.12 release's XER has no field for constraint descriptions and where the 26.10 release keeps them is not known.
    let described = doc.activity_details.iter()
.filter(|v| v["kind"] == sam_domain::activity_details::CONSTRAINT_DESCRIPTION_KIND).count();
    if described > 0 {
        report.warnings.push(format!("{described} constraint descriptions (the 26.10 release) and who changed them are not written: this XER has no field for them and source is not known yet. Keep the SAM project or workspace to retain them."));
    }
    let templates = doc.activity_details.iter().filter(|v| v["kind"] == "sam_step_template_v1").count();
    if templates > 0 {
        report.warnings.push(format!("{templates} step templates the project still holds itself are not written: Activity Step Templates are enterprise data, which XER does not carry. Keep the SAM project or workspace to retain them."));
    }
    let project_codes = sam_domain::structure_codes::Codes::read(doc)?;
    let fields = sam_domain::subject_udf::Fields::read(doc)?;
    if project_codes.types.iter().chain(ctx.enterprise).any(|code| code.default_value_id.is_some())
        || fields.definitions.iter().any(|field| field.default_value.is_some())
    {
        report.warnings.push("SAM code and user-field defaults are kept in the SAM project or dictionary. XER carries the supported definitions and assigned values without these defaults.".into());
    }
    Ok(Export { bytes, report })
}
