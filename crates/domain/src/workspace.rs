//! Editable project input and a separately identified calculated result.
use crate::{
    ActivityResult,
    schedule::{Activity, ProjectSnapshot, ScheduleSettings, SignedHours},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDocument {
    /// Native projects on the rules. Absent on historical documents and
    /// exchange projections, preserving their serialized revision identities.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "native_rules")]
    pub native_compat: Option<NativeCompat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub global_changes: Vec<serde_json::Value>,
    /// Thresholds, their check/removal history and generated-issue provenance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thresholds: Vec<serde_json::Value>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub finance: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_cost_accounts: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_details: Vec<serde_json::Value>,
    /// Planned finish dates, keyed by activity ID. These do not move on reschedule.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity_planned_finishes: BTreeMap<String, String>,
    /// PROJECT auto-numbering values as stored in the exchange source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_numbering: Option<ActivityNumbering>,
    /// Local activity Text fields. Unknown rows remain opaque.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_udf_definitions: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_udf_values: Vec<serde_json::Value>,
    /// Local exact activity/code/value references; future rows remain opaque.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_code_assignments: Vec<serde_json::Value>,
    /// Local project activity-code directory; unknown rows are retained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_code_directory: Vec<serde_json::Value>,
    /// Project, resource and role code types, assignments and the latest-change undo record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structure_codes: Vec<serde_json::Value>,
    /// Project, WBS and resource field definitions, values and the latest-change undo record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subject_udfs: Vec<serde_json::Value>,
    /// Project-local hierarchy; unknown rows remain recoverable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost_accounts: Vec<serde_json::Value>,
    /// Project-local categories; unknown rows survive native exchange and recovery.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expense_categories: Vec<serde_json::Value>,
    /// Sam-owned manual expenses; opaque future records remain recoverable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_expenses: Vec<serde_json::Value>,
    /// Ordered local steps; unknown rows are retained and block edits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_steps: Vec<serde_json::Value>,
    /// Local notebook records; unknown rows remain opaque.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_notes: Vec<serde_json::Value>,
    /// Versioned local weighted steps, templates and work-product metadata/links.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_details: Vec<serde_json::Value>,
    /// Local issue records; future records remain opaque and block edits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_issues: Vec<serde_json::Value>,
    /// Local risk register and scoring matrix (CONTROLS-008); other record kinds remain opaque and block edits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_risks: Vec<serde_json::Value>,
    /// Top-down estimation weights and saved estimates (CONTROLS-015); one `sam_top_down_v1` record, others remain opaque and block edits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_down: Vec<serde_json::Value>,
    /// Project status, leveling priority, fiscal year start and new-item defaults (STRUCTURE-016/017). Absent: The standard new-project values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_record: Option<crate::project_record::ProjectRecord>,
    /// Sam-owned, project-local directory; validates local allocation references, not imported resources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_directory: Vec<LocalResource>,
    pub schema_version: u32,
    pub name: String,
    pub input: ProjectSnapshot,
    /// Links between projects in the original XER packet, visible at both ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interproject_relationships: Vec<InterprojectRelationship>,
    pub settings: ScheduleSettings,
    pub activity_names: BTreeMap<String, String>,
    pub wbs_names: BTreeMap<String, String>,
    /// WBS category value of each WBS element, by WBS ID (UI-02 Select WBS Category Value; PROJWBS.phase_id
    /// through PHASE, XML WBS.WBSCategoryObjectId through WBSCategory). Values are Admin Categories WBS category
    /// names; an element without one is absent (`wbs_category`). Older files omit it; a SAM build older than UI-02
    /// refuses a project that has one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wbs_categories: BTreeMap<String, String>,
    /// Status and Anticipated Start / Finish of the WBS elements whose values differ from the standard new-element values, by
    /// AnticipatedStartDate, AnticipatedFinishDate). Absent: never read (see `crate::wbs_details`). A SAM build older
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_details: Option<BTreeMap<String, crate::wbs_details::WbsDetails>>,
    /// Current Activity ID -> original source code. Absent entries mean unchanged.
    /// Kept outside the immutable source; commands carry this through ID edits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity_source_codes: BTreeMap<String, String>,
    /// Current WBS code -> the code the retained file gives the element, for elements whose code changed since
    /// import. Absent entries mean unchanged; the file stays byte for byte.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wbs_source_codes: BTreeMap<String, String>,
    /// The families of an imported project's file that were typed into this document (`sam_commands::adopt`, by
    /// name): typed once, even when a family is empty now, so a family the user emptied is never typed from the file again
    ///. Absent until the first adoption.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adopted_families: Vec<String>,
    /// Projects the retained original file names by a Project ID that is no longer their SAM Project ID, because
    /// that project's ID changed since import: the file's Project ID -> the SAM Project ID. It covers
    /// this project (when its own ID changed) and the other projects of the same file. The file stays byte for byte;
    /// SAM reads its PROJECT records, links and read scope through this. Older files omit it; a SAM build older than
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_project_ids: BTreeMap<String, String>,
    /// Stable source activity GUIDs keyed by current Activity ID. Native
    /// activities and older imports may have no source GUID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity_guids: BTreeMap<String, String>,
    /// Source used to project the current imported activities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_xer: Option<XerSource>,
    /// The first imported source, retained if source activity records are copied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_source_xer: Option<XerSource>,
    /// The standard assignment pricing events since the import: which price date each assignment's work takes.
    /// project that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignment_pricing: Option<AssignmentPricing>,
}

/// h2-pricing-20261122): the import prices work that is not complete from the Data Date on consecutive working days;
/// Schedule changes no price; Update Progress re-prices the assignments of activities that start on or before the new
/// Data Date; Apply Actuals and Tools > Recalculate Assignment Costs re-price every assignment on its scheduled and
/// actual dates, and Recalculate also writes the price in force at the start date into the assignment's price.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentPricing {
    /// Every assignment is priced on its scheduled and actual dates (Apply Actuals or Recalculate Assignment Costs ran).
    #[serde(default)]
    pub on_schedule: bool,
    /// Recalculate Assignment Costs ran: each assignment's price is the one in force at its start date.
    #[serde(default)]
    pub rates_written: bool,
    /// The costs priced at the last pricing event, by the retained file's TASKRSRC ID: target cost, remaining cost, actual
    /// regular cost, the assignment's price, then the planned, remaining and actual regular units they were priced for (an assignment whose units
    /// moved since is priced again). Schedule changes no price, so a later plain Schedule keeps these.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frozen: BTreeMap<String, [String; 7]>,
    /// When Apply Actuals last ran (PROJECT.apply_actuals_date, a wall-clock stamp to the minute, written on the export; the 25.12 release row 61 and the
    /// recapture: blank before, the time of the Apply afterwards).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply_actuals_date: Option<String>,
    /// The Data Date Apply Actuals or Update Progress last moved the progress to (r19): the units those events spread (actual and remaining) are
    /// measured at it, so a later plain Schedule at another Data Date moves the dates but not the units already spent or priced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_data_date: Option<String>,
    /// Activities Update Progress finished on a retained file: The 25.12 release completes every expense of such an activity (actual cost = its
    /// cost at completion, nothing remaining), whatever the expense's own Auto Compute Actuals flag says (row 61, A1020 Expense 2 flag N), and
    /// the export writes that into the file's PROJCOST rows.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub finished_expenses: std::collections::BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeCompat {
    Created,
    Converted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterprojectEndpoint {
    pub project: String,
    pub activity: String,
    pub source_project_id: String,
    pub source_activity_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterprojectRelationship {
    pub source_id: String,
    pub predecessor: InterprojectEndpoint,
    pub successor: InterprojectEndpoint,
    pub relationship_type: String,
    pub lag_hours: SignedHours,
}

impl InterprojectRelationship {
    pub fn rekey_project(&mut self, previous: &str, destination: &str) {
        for endpoint in [&mut self.predecessor, &mut self.successor] {
            if endpoint.project == previous {
                endpoint.project = destination.into();
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityNumbering {
    pub prefix: String,
    pub base: String,
    pub step: String,
}
impl ActivityNumbering {
    /// The standard behaviour may retain integral values with a zero decimal fraction.
    pub fn validated_parts(&self) -> Result<(&str, u64, u64), String> {
        fn integral<'a>(value: &'a str, label: &str) -> Result<(&'a str, u64), String> {
            let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
            if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit())
                || !fraction.bytes().all(|b| b == b'0') {
                return Err(format!("{label} must be a non-negative whole number"));
            }
            Ok((whole, whole.parse().map_err(|_| format!("{label} is out of range"))?))
        }
        let (base, value) = integral(&self.base, "Activity ID Suffix")?;
        let (_, step) = integral(&self.step, "Increment")?;
        if step == 0 { return Err("Increment must be greater than zero".into()); }
        let id = format!("{}{}", self.prefix, base);
        if !compat_short_id(&id, MAX_COMPAT_ID_CHARS) {
            return Err("Activity ID prefix and suffix must form an ID of at most 40 characters without outer spaces or control characters".into());
        }
        Ok((base, value, step))
    }
}

/// RSRC.employee_code, rsrc_title_name, email_addr, office_phone). Each is plain text of at most 255 characters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResourceContact {
    pub employee_id: String,
    pub title: String,
    pub email: String,
    pub office_phone: String,
}
impl ResourceContact {
    pub fn is_empty(&self) -> bool {
        self.employee_id.is_empty() && self.title.is_empty() && self.email.is_empty() && self.office_phone.is_empty()
    }
    /// Plain text without control characters, each field at most 255 characters (the standard RSRC column widths).
    pub fn validate(&self) -> Result<(), String> {
        for (label, text) in [("Employee ID", &self.employee_id), ("Title", &self.title), ("Email Address", &self.email), ("Office Phone", &self.office_phone)] {
            if text.chars().count() > 255 || text.chars().any(char::is_control) {
                return Err(format!("{label} must be plain text of at most 255 characters"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalResource {
    /// The General tab's contact fields; omitted when all are empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<ResourceContact>,
    /// Explicit activity flag from the resource dictionary. Legacy and local records omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// Explicit dated h/h limits; mutually exclusive with flat capacity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dated_capacities: Vec<crate::resource_usage::DatedCapacity>,
    /// Explicit flat resource-hours per working hour; omission means unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_units_per_hour: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_price_per_hour: Option<crate::costs::Money>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dated_prices: Vec<crate::dated_costs::DatedPrice>,
    /// Microsoft Project's independent A to E sheets, with original units and non-hourly charges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mspdi_rates: Option<crate::mspdi::RateSheet>,
    /// The resource's overtime factor (RSRC.ot_factor); Recalculate Assignment Costs copies it to assignments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime_factor: Option<String>,
    /// The resource's shift and its rate rows per shift period (STRUCTURE-013); None is no shift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<crate::shifts::ResourceShift>,
    /// resource hierarchy (RSRC.parent_rsrc_id; XER-ROLES-2, B29): the resource this one sits under in the
    /// directory. A parent is a directory resource, never the resource itself or one of its descendants. Older
    /// files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub id: String,
    pub name: String,
    pub resource_type: ResourceType,
    /// Explicit project-local calendar; None is unassigned, never default inheritance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_id: Option<String>,
    /// The resource's notes as plain text with their line breaks (X11: Microsoft Project MPX record 51 and the
    /// resources route's set_resource_notes). Older files omit it; a SAM build older than X11 refuses a project
    /// that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Resource notes SAM keeps: at most 65,536 bytes of plain text, with no control characters other than line
/// breaks and tabs (the activity notebook's rule for a plain note).
pub fn check_resource_notes(text: &str) -> Result<(), String> {
    if text.len() > 65_536 || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err("Resource notes exceed 65536 bytes or contain unsupported control characters".into());
    }
    Ok(())
}

/// The standard rule for a short ID: limits an Activity ID, Project ID and WBS code to 40
/// characters and a Resource ID to 255 (Web Services Reference 26: `Id`, `ProjectId`, `WBSCode` maxLength(40),
/// Resource `Id` maxLength(255)) and restricts no character; the standard files hold "/" (real-expressway's "BEW/1000"),
/// parentheses, "&" and accented letters in these IDs. SAM keeps the standard limit in characters, refuses only what an XER
/// cannot hold (control characters such as tab and line breaks) and outer spaces, which the standard behaviour never writes.
pub const MAX_COMPAT_ID_CHARS: usize = 40;
pub const MAX_COMPAT_RESOURCE_ID_CHARS: usize = 255;
pub fn compat_short_id(id: &str, max_chars: usize) -> bool {
    !id.is_empty()
        && id.chars().count() <= max_chars
        && id.trim() == id
        && crate::safe_files::first_hidden(id).is_none()
        && lookalike_reason(id).is_none()
}
/// The script of a letter that has look-alikes in another script: Latin, Greek or Cyrillic (the main letter ranges of each,
/// with their extensions); None for any other character.
fn lookalike_script(c: char) -> Option<&'static str> {
    if !c.is_alphabetic() {
        return None;
    }
    match c {
        'A'..='Z' | 'a'..='z' | '\u{00AA}' | '\u{00BA}' | '\u{00C0}'..='\u{00D6}' | '\u{00D8}'..='\u{00F6}' | '\u{00F8}'..='\u{02AF}'
        | '\u{1D00}'..='\u{1DBF}' | '\u{1E00}'..='\u{1EFF}' | '\u{2C60}'..='\u{2C7F}' | '\u{A720}'..='\u{A7FF}' | '\u{FB00}'..='\u{FB06}' => Some("Latin"),
        '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => Some("Greek"),
        '\u{0400}'..='\u{052F}' | '\u{1C80}'..='\u{1C8F}' | '\u{2DE0}'..='\u{2DFF}' | '\u{A640}'..='\u{A69F}' => Some("Cyrillic"),
        _ => None,
    }
}
/// Why a NEW ID could be mistaken for another ID, in words that name the character (None when it cannot): it starts with a
/// combining mark (which has nothing to draw on), it holds a fullwidth or halfwidth form (a letter or digit drawn like the
/// ordinary one), or it mixes Latin letters with Cyrillic or Greek letters (whose letters look the same, so `MGACC` and
/// `MG<Cyrillic A>CC` read alike). Letters of any one script are fine. Saved IDs are not held to this (`saved_short_id`).
/// Cyrillic and Greek letters drawn like Latin ones (А for A, о for o, Ρ for P...): the letters that make an ID look like
/// another when mixed with Latin.
const LATIN_LOOKALIKES: &str = "АВЕКМНОРСТХаеорсухіјѕЅІЈԁԛԝҮүҺһԀԌԍԚԜΑΒΕΖΗΙΚΜΝΟΡΤΥΧοιρυνχκαӏЗ";
pub fn lookalike_reason(id: &str) -> Option<String> {
    if let Some(c) = id.chars().next().filter(|c| crate::safe_files::is_combining_mark(*c)) {
        return Some(format!("starts with the combining mark U+{:04X}, which has nothing to draw on and looks like nothing on its own", u32::from(c)));
    }
    if let Some(c) = id.chars().find(|c| matches!(*c, '\u{FF00}'..='\u{FFEF}')) {
        let kind = if matches!(c, '\u{FF61}'..='\u{FFDC}' | '\u{FFE8}'..='\u{FFEE}') { "halfwidth" } else { "fullwidth" };
        return Some(format!("holds the {kind} character {c:?} (U+{:04X}), which looks like an ordinary letter, digit or sign but is a different character", u32::from(c)));
    }
    let mut latin: Option<char> = None;
    let mut other: Option<(char, &'static str)> = None;
    for c in id.chars() {
        match lookalike_script(c) {
            Some("Latin") => latin = latin.or(Some(c)),
            // Only the Cyrillic and Greek letters that look like Latin letters make a look-alike (decided 19 Dec 2026):
            // Greek used as a symbol beside Latin (ΔCHG-01, Σ-total) stays allowed.
            Some(script) if LATIN_LOOKALIKES.contains(c) => other = other.or(Some((c, script))),
            _ => {}
        }
    }
    match (latin, other) {
        (Some(l), Some((o, script))) => Some(format!(
            "mixes the Latin letter {l:?} (U+{:04X}) with the {script} letter {o:?} (U+{:04X}); the two scripts have letters that look the same, so the ID could be mistaken for another",
            u32::from(l),
            u32::from(o)
)),
        _ => None,
    }
}
/// The rule for an ID already saved in a project (made by an earlier build, which let some hidden characters through):
/// the length, no outer spaces and no control character, so the project still opens, schedules and exports. A new ID
/// goes through `compat_short_id` / `check_compat_id`, which also refuse every hidden or look-alike character.
pub fn saved_short_id(id: &str, max_chars: usize) -> bool {
    !id.is_empty() && id.chars().count() <= max_chars && id.trim() == id && !id.chars().any(char::is_control)
}
fn short_id_error(id: &str, max_chars: usize, what: &str, new: bool) -> String {
    let rule = format!("{what} must be 1-{max_chars} characters without outer spaces, control characters or hidden or look-alike characters");
    if new {
        if let Some(problem) = new_id_character_problem(what, id) {
            return problem;
        }
    }
    rule
}
/// The sentence that says why a NEW ID is refused for a hidden, format or look-alike character, or None when its characters
/// are fine (`what` starts the sentence, "Resource IDs"). Length and outer spaces are not looked at here.
pub fn new_id_character_problem(what: &str, id: &str) -> Option<String> {
    let what = match what {
        "Resource IDs" => "Resource ID",
        "Project, WBS and Activity IDs" => "ID",
        other => other,
    };
    if let Some(c) = crate::safe_files::first_hidden(id) {
        return Some(format!("{what} {} holds the hidden character U+{:04X}, which looks like nothing or like a space and is not allowed in a new ID. Remove it and try again.", crate::safe_files::quoted(id), u32::from(c)));
    }
    lookalike_reason(id).map(|reason| format!("{what} {} {reason}, which is not allowed in a new ID. Use the plain letters or digits of one script and try again.", crate::safe_files::quoted(id)))
}
/// An Activity, Project or WBS ID as the standard behaviour allows it (`compat_short_id` with 40 characters): for a NEW ID.
pub fn check_compat_id(id: &str) -> Result<(), String> {
    if !compat_short_id(id, MAX_COMPAT_ID_CHARS) {
        return Err(short_id_error(id, MAX_COMPAT_ID_CHARS, "Project, WBS and Activity IDs", true));
    }
    Ok(())
}
/// A folder step is interpreted by an address parser before the server sees it.
pub fn has_folder_step(id: &str) -> bool {
    id.split(['/', '\\']).any(|part| matches!(part, "." | ".."))
}

/// A saved ID with a folder step cannot be addressed reliably. Keep the separators and
/// all other segments. Reserve names case-insensitively, including archived projects.
pub fn repaired_project_id(id: &str, taken: &std::collections::BTreeSet<String>) -> Option<String> {
    let mut base = String::new();
    for part in id.split_inclusive(['/', '\\']) {
        if matches!(part.trim_end_matches(['/', '\\']), "." | "..") {
            base.push('_');
        }
        base.push_str(part);
    }
    if base == id {
        return None;
    }
    for number in 1u64.. {
        let suffix = if number == 1 { String::new() } else { format!("-{number}") };
        // A legacy ID can already occupy the entire field. Leave room for the suffix.
        let mut stem: String = base.chars().take(MAX_COMPAT_ID_CHARS - suffix.len()).collect();
        stem.truncate(stem.trim_end().len());
        let candidate = format!("{stem}{suffix}");
        if !has_folder_step(&candidate) && !taken.contains(&candidate.to_lowercase()) {
            return Some(candidate);
        }
    }
    unreachable!()
}

#[test]
fn saved_project_ids_change_only_folder_steps_and_avoid_collisions() {
    let taken = ["a/_./_..", "a/_./_..-2"].map(str::to_owned).into();
    assert_eq!(repaired_project_id("A/./..", &taken).as_deref(), Some("A/_./_..-3"));
    assert_eq!(repaired_project_id(r"..\A\.", &taken).as_deref(), Some(r"_..\A\_."));
    assert_eq!(repaired_project_id("..", &taken).as_deref(), Some("_.."));
    assert_eq!(repaired_project_id("A.1/.../_..", &taken), None);
    let message = new_id_character_problem("Resource IDs", "A\u{200b}").unwrap();
    assert!(message.contains("U+200B") && message.starts_with("Resource ID "), "{message}");
}

/// A NEW Project ID: `check_compat_id`, and not a path-like name. An ID that is "." or "..", or holds a "/" or "\\" segment
/// of them ("MG/.."), is read as a folder step by every address SAM builds from a project ID, so the project could
/// not be opened, copied or removed afterwards. Saved IDs are not held to this.
pub fn check_new_project_id(id: &str) -> Result<(), String> {
    check_compat_id(id)?;
    if has_folder_step(id) {
        return Err(format!("Project ID {id:?} is a path-like name (\".\" or \"..\" between slashes), which SAM cannot open or remove afterwards. Use a name with letters or digits, for example one that does not start with a dot."));
    }
    Ok(())
}
/// A Resource ID as the standard behaviour allows it (`compat_short_id` with 255 characters): for a NEW ID.
pub fn check_compat_resource_id(id: &str) -> Result<(), String> {
    if !compat_short_id(id, MAX_COMPAT_RESOURCE_ID_CHARS) {
        return Err(short_id_error(id, MAX_COMPAT_RESOURCE_ID_CHARS, "Resource IDs", true));
    }
    Ok(())
}
/// An Activity, Project or WBS ID that is already saved (`saved_short_id`).
pub fn check_saved_compat_id(id: &str) -> Result<(), String> {
    if !saved_short_id(id, MAX_COMPAT_ID_CHARS) {
        return Err(short_id_error(id, MAX_COMPAT_ID_CHARS, "Project, WBS and Activity IDs", false));
    }
    Ok(())
}
/// A Resource ID that is already saved (`saved_short_id`).
pub fn check_saved_compat_resource_id(id: &str) -> Result<(), String> {
    if !saved_short_id(id, MAX_COMPAT_RESOURCE_ID_CHARS) {
        return Err(short_id_error(id, MAX_COMPAT_RESOURCE_ID_CHARS, "Resource IDs", false));
    }
    Ok(())
}
/// A plain-words note for a saved ID that holds a hidden character (made by an earlier build), or None. It names the
/// character and says how to rename; used wherever SAM shows such an ID.
pub fn hidden_saved_id_note(id: &str) -> Option<String> {
    crate::safe_files::first_hidden(id).map(|c| {
        format!(
            "The ID {} holds the hidden character U+{:04X} (saved by an earlier version). It still works. To remove it, rename the ID to one without hidden characters: a project is renamed by making a copy under a new ID (`project-copy preview`, then `project-copy commit`, then `project-copy delete-preview` and `delete-commit` for the old one); an activity, WBS or resource ID is renamed in its own window or with the rename change of the network Preview.",
            crate::safe_files::quoted(id),
            u32::from(c)
)
    })
}

/// The table that marks a retained source as SAM's typed projection of a Microsoft Project or SDEF file
/// (exchange `msp_xml::MSP_TABLE`), exactly as SAM writes its table header.
const EXCHANGE_PROJECTION_MARKER: &[u8] = b"%T\tSAMMSP\r\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceType {
    Labor,
    Nonlabor,
    Material,
}
impl ResourceType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Labor => "Labor",
            Self::Nonlabor => "Nonlabor",
            Self::Material => "Material",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct XerSource {
    pub encoding: String,
    pub sha256: String,
    #[serde(with = "source_bytes")]
    pub bytes: Vec<u8>,
}

/// Raw byte ceiling for imported and retained XER sources: the project data limit, 256 MiB. A workspace stores each
/// retained XER in one value whose schema holds it to the same figure (SQLite crates/storage/migrations/
/// 004-xer-source-limit.sql, PostgreSQL apps/server/migrations/073-xer-source-limit.sql; they replaced the 64 MiB of
/// 003-xer-sources.sql and 060-xer-sources.sql), so import refuses a larger file at Preview rather than at Commit.
/// re-imports its own export of a 100,000-activity project (65 MB), and so does SAM.
pub const MAX_XER_SOURCE_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_XER_SOURCE_MIB: usize = MAX_XER_SOURCE_BYTES >> 20;

/// 100,001-activity S8 case's calculated export is 65 MB, over the 64 MiB source ceiling).
pub const MAX_XER_EXPORT_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_XER_EXPORT_MIB: usize = MAX_XER_EXPORT_BYTES >> 20;

// 50,000 activities, 10,000 WBS elements and 100,000 relationships were SAM's own, the standard behaviour sets none).
// Import checks the memory the file needs instead (`crate::capacity`).

/// Editable data and saved results: 256 MiB is about 250,000 activities (the project payload has no
/// schema cap). With two XER allowances the stored JSON stays under SQLite's 1,000,000,000-byte value
/// limit.
pub const MAX_PROJECT_DATA_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_PROJECT_DATA_MIB: usize = MAX_PROJECT_DATA_BYTES >> 20;

/// A document can carry both a project extract and its original packet.
pub const MAX_XER_PAYLOAD_ALLOWANCE: usize = 2 * (MAX_XER_SOURCE_BYTES.div_ceil(3) * 4);
pub const MAX_PROJECT_JSON_BYTES: usize = MAX_PROJECT_DATA_BYTES + MAX_XER_PAYLOAD_ALLOWANCE;
const _: () = assert!(MAX_PROJECT_JSON_BYTES < 1_000_000_000, "a stored project must fit one SQLite value");

impl ProjectDocument {
    /// True when the document keeps a source (XER or XML) that SAM leaves unchanged. A Microsoft Project
    /// or SDEF import keeps only SAM's typed projection of the file (marked by the SAMMSP table; every XER export
    /// refuses it), so it has no notebook records for local notes to clash with (X11).
    pub fn has_compat_source(&self) -> bool {
        self.source_xer.as_ref().is_some_and(|source| {
            !source.bytes.windows(EXCHANGE_PROJECTION_MARKER.len()).any(|w| w == EXCHANGE_PROJECTION_MARKER)
        })
    }
    /// The SAM Project ID of the project the retained file names `file_id`.
    pub fn sam_project_id<'a>(&'a self, file_id: &'a str) -> &'a str {
        self.source_project_ids.get(file_id).map_or(file_id, String::as_str)
    }
    /// The Project ID the retained original file gives this project: its own ID unless it changed
    /// since import.
    pub fn source_project_code(&self) -> &str {
        let own = self.input.project.id.as_str();
        self.source_project_ids.iter().find(|(_, sam)| sam.as_str() == own).map_or(own, |(file, _)| file.as_str())
    }
    /// The code the retained file gives WBS element `wbs`.
    pub fn wbs_source_code<'a>(&'a self, wbs: &'a str) -> &'a str {
        self.wbs_source_codes.get(wbs).map_or(wbs, String::as_str)
    }
    /// Space occupied by the independently bounded XER byte fields.
    pub fn xer_payload_allowance(&self) -> usize {
        [&self.source_xer, &self.original_source_xer]
.into_iter()
.flatten()
.filter(|source| source.bytes.len() <= MAX_XER_SOURCE_BYTES)
.map(|source| source.bytes.len().div_ceil(3) * 4)
.sum()
    }
}

mod source_bytes {
    use super::{MAX_XER_SOURCE_BYTES as LIMIT, MAX_XER_SOURCE_MIB};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }
    fn size_error<E: Error>() -> E {
        E::custom(format!("Source schedule exceeds {MAX_XER_SOURCE_MIB} MiB"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        // Early development exports used arrays. Keep them recoverable while
        // all new serializations use compact, lossless standard base64.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Source {
            Encoded(String),
            Legacy(Vec<u8>),
        }
        let bytes = match Source::deserialize(deserializer)? {
            Source::Encoded(text) => {
                if text.len() > LIMIT.div_ceil(3) * 4 {
                    return Err(size_error());
                }
                STANDARD.decode(text).map_err(D::Error::custom)?
            }
            Source::Legacy(bytes) => bytes,
        };
        if bytes.len() > LIMIT {
            return Err(size_error());
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalculatedSchedule {
    pub input_sha256: String,
    pub settings_sha256: String,
    pub engine_source_sha256: String,
    pub profile: String,
    pub activities: Vec<ActivityResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_v1: Option<ScheduleTransition>,
    /// Forward-pass finish per project at the time the open group was scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_project_finishes_v1: Option<BTreeMap<String, String>>,
    /// The other open projects as they were when this calculation ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_schedule_v1: Option<LinkedScheduleContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_links_v1: Option<Vec<ClosedProjectLink>>,
    /// Set when this calculation is the first one under the rules after a reviewed conversion
    /// of a native project: what changed, and every value the rules calculate differently.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "rules_conversion_v1")]
    pub compat_conversion_v1: Option<CompatConversion>,
    /// The project's Scheduled Finish as the engine's forward pass found it: the latest early
    /// finish without Level of Effort activities and before As Late As Possible and WBS Summary
    /// placement (the 22.12 release receipts a reference case, q5-gfs, q7-alap-link-ss, q8-alapss). Absent on
    /// calculations saved before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_finish_v1: Option<String>,
    /// Run8-lev2: true on the calculation that Level Resources produced (the schedule the standard behaviour writes after Level), where evaluates
    /// a curved assignment's actual units a second time (`exchange::source_schedule::curve_progress`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leveled_v1: bool,
}

/// The reviewed conversion of a native project to the rules, as it was approved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatConversion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<i64>,
    /// Each Schedule Option the conversion changed, in the Options dialog's words.
    pub options: Vec<CompatConversionOption>,
    /// Every calculated value that differs between SAM's own rules and the rules.
    pub dates: Vec<CompatConversionDate>,
    /// Disposition of previously published results and any current calculation blocker.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disposition: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatConversionOption {
    pub option: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatConversionDate {
    pub activity: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosedProjectLink {
    pub relationship: InterprojectRelationship,
    /// None indicates that Schedule Options ignored this closed peer.
    pub events: Option<ClosedPeerEvents>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosedPeerEvents {
    pub early: String,
    pub late: String,
    /// An absent revision identifies a reference-only endpoint from the original XER.
    pub revision: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedScheduleContext {
    pub peers: Vec<LinkedSchedulePeer>,
    pub relationships: Vec<InterprojectRelationship>,
    /// New results project each member's local criticality and ending activity onto the group graph.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub member_options_v1: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedSchedulePeer {
    pub input: ProjectSnapshot,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_directory: Vec<LocalResource>,
}

impl CalculatedSchedule {
    pub fn group_finish(&self) -> Option<&str> {
        self.open_project_finishes_v1.as_ref()?.values().max().map(String::as_str)
    }

    /// The Scheduled Finish this calculation established: the group finish of an open group,
    /// otherwise the project's forward-pass finish. None on calculations saved before the
    /// finish was recorded; callers then fall back to the activity dates.
    pub fn scheduled_finish(&self) -> Option<&str> {
        self.group_finish().or(self.project_finish_v1.as_deref())
    }
}

/// Reconstructs the exact scheduling input from the committed state, including
/// activities whose status the scheduling operation itself changed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleTransition {
    pub before_input_sha256: String,
    pub before_activities: BTreeMap<String, Activity>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriorScheduleOptions {
    pub settings: crate::schedule::ScheduleSettings,
    pub calculation: CalculatedSchedule,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectState {
    /// Approval record for the change of rules, independent of later Schedule runs.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "rules_conversion_v2")]
    pub compat_conversion_v2: Option<CompatConversion>,
    /// First independently scheduled finish for local activities; report metadata.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity_planned_finishes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_schedule: Option<crate::check_schedule::Settings>,
    /// Explicit saved manual inputs. Stale pins retain inputs but forbid numeric reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance_inputs: Option<crate::earned_value::SavedPerformanceInputs>,
    #[serde(
        default,
        skip_serializing_if = "crate::layouts::ActivityLayouts::is_empty"
)]
    pub activity_layouts: crate::layouts::ActivityLayouts,
    /// Content-addressed snapshots. Edits and Schedule never alter their contents.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub baselines: BTreeMap<String, crate::baselines::Baseline>,
    /// An absent slot explicitly uses the current project, not a saved snapshot.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub baseline_assignments: BTreeMap<crate::baselines::BaselineSlot, String>,
    /// Accepted scenario, separate from original input and ordinary CPM results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_leveling: Option<crate::leveling::AcceptedLeveling>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leveling_options: Option<crate::leveling::SavedLevelingOptions>,
    /// Retained settings on a reviewed copy need explicit replacement before use.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_leveling_options_review: bool,
    /// Reviewed stored summary (CONTROLS-011), separate from the document and the saved
    /// calculation. Edits and Schedule never change it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<serde_json::Value>,
    /// Reviewed reflection (CONTROLS-005): a working copy beside the document with its
    /// identity ledger. Only the reflection workflow changes it, except that the source
    /// side of the ledger follows the source's own ID changes and deletions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reflections: Vec<serde_json::Value>,
    pub document: ProjectDocument,
    pub calculation: Option<CalculatedSchedule>,
    /// The dates, float and durations an imported file stores for its activities, read from the retained source for
    /// display until the project's first Schedule. Never saved and never a calculation of SAM's: only
    /// `display_calculation` returns it, so measures, reports, summaries and exports do not count it.
    #[serde(skip)]
    pub file_dates_v1: Option<std::sync::Arc<CalculatedSchedule>>,
    /// The last Schedule's results (or the imported file's dates) after an edit cleared them, shown on the screens until
    /// the next Schedule, as the reference keeps showing the last schedule's dates (r28 walk D2: every date and bar
    /// disappeared after any edit). Never saved and never a calculation of SAM's: only `display_calculation` and the
    /// Activities layout report return it, so measures, reports, summaries and exports do not count it. Set by
    /// `Session::replace_following`.
    #[serde(skip)]
    pub last_schedule_v1: Option<std::sync::Arc<CalculatedSchedule>>,
    /// Last calculated state while changed options await a new Schedule run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_options_schedule_v1: Option<Box<PriorScheduleOptions>>,
}

impl ProjectState {
    pub fn validate_leveling_options(&self) -> Result<(), String> {
        if self.requires_leveling_options_review && self.leveling_options.is_some() {
            return Err("Saved Level options cannot also require retained settings review.".into());
        }
        self.leveling_options.as_ref().map_or(Ok(()), |options| options.validate(&self.document.input.project.id))
    }

    /// What a screen shows for dates: SAM's own calculation when there is one, else the dates the imported file
    /// stores, else the last Schedule's results until the next Schedule (r28 walk D2). For display only.
    pub fn display_calculation(&self) -> Option<&CalculatedSchedule> {
        self.displayed_calculation().or(self.file_dates_v1.as_deref()).or(self.last_schedule_v1.as_deref())
    }

    pub fn displayed_calculation(&self) -> Option<&CalculatedSchedule> {
        self.calculation.as_ref().or_else(|| {
            self.prior_options_schedule_v1.as_ref().map(|prior| &prior.calculation)
        })
    }
}

/// The resource hierarchy of a directory (B29): every parent is a directory resource, and following parents never
/// returns to the start.
pub fn validate_resource_parents(directory: &[LocalResource]) -> Result<(), String> {
    let parents: std::collections::BTreeMap<&str, Option<&str>> =
        directory.iter().map(|r| (r.id.as_str(), r.parent_id.as_deref())).collect();
    for r in directory {
        let Some(parent) = r.parent_id.as_deref() else { continue };
        if !parents.contains_key(parent) {
            return Err(format!("Resource {}: parent resource {parent} is not in the directory", r.id));
        }
        let mut at = Some(parent);
        let mut steps = 0usize;
        while let Some(current) = at {
            if current == r.id {
                return Err(format!("Resource {}: its parent chain returns to itself; a resource cannot sit under itself or its own descendants", r.id));
            }
            steps += 1;
            if steps > directory.len() {
                break;
            }
            at = parents.get(current).copied().flatten();
        }
    }
    Ok(())
}
