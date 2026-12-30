//! Reviewed admission from an intact retained XER into a separate editable project.
use crate::{Result, Session, finance_network::{budget_admission, period_admission}, identity, json, name, project_identity, resource_identity, saved_resource_identity};
use sam_domain::{
    assignments::{AssignmentKind, ResourceAssignment},
    costs::{self, Money},
    sha256,
    resource_details::{Proficiency, Record, RoleRate},
    workspace::{LocalResource, ResourceType},
};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::ImportContext,
    resource_import::{self, Cell, DecimalText, ResourceAssignmentRecord, ResourceRateRecord, ResourceRecord},
    source_leveling::{self, SourceLevelingSelection},
};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
/// Without the local workspace (the browser build) Schedule's own typing still calls `build` with no store. This
/// stand-in keeps that one signature; it has no values, so `store` is always None there.
#[cfg(not(feature = "local-store"))]
enum Workspace {}
#[cfg(not(feature = "local-store"))]
impl Workspace {
    fn global_dictionaries(&self) -> std::result::Result<sam_domain::global_dictionaries::GlobalDictionaries, String> {
        match *self {}
    }
    fn revision_payload(&self, _id: &str, _revision: i64) -> std::result::Result<String, String> {
        match *self {}
    }
}
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The file's cost accounts and every acct_id link (xchgacct).
pub(crate) mod accounts;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    source_revision: i64,
    xer_sha256: String,
    source_project_id: String,
    destination_id: String,
    destination_name: String,
    resources: BTreeMap<String, ResourceMapping>,
    assignments: BTreeMap<String, AssignmentMapping>,
    /// Roles (EXCHANGE-003-ROLES): every ROLES row, keyed by its source role ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    roles: BTreeMap<String, RoleMapping>,
    /// Resource curves (EXCHANGE-002 curve admission): every RSRCCURVDATA row, keyed by its source `curv_id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    curves: BTreeMap<String, CurveMapping>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CurveMapping {
    /// The SAM curve ID the curve becomes.
    target_curve_id: String,
}

#[derive(Serialize)]
struct ReviewedCurve {
    source_curve_id: String,
    target_curve_id: String,
    name: String,
    /// The 21 density weights: each percent (four decimals) times 10 000, so they sum to 1 000 000.
    weights: Vec<u32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RoleMapping {
    target_role_id: String,
    /// Every ROLERATE row of the role, earliest effective time first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rate_ids: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResourceMapping {
    /// The earliest effective rate; any later rates are named in `later_rate_ids`.
    source_rate_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    later_rate_ids: Vec<String>,
    source_currency_id: String,
    target_resource_id: String,
    /// Material resources only: the UMEASURE row and the SAM unit ID it becomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_unit_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target_unit_id: Option<String>,
    /// SHIFTS-2, shifted resources only: the SAM shift ID the resource's shift becomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target_shift_id: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AssignmentMapping {
    source_task_id: String,
    source_resource_id: String,
    target_activity_id: String,
}

#[derive(Serialize)]
pub struct Plan {
    kind: &'static str,
    source_project: String,
    source_state_sha256: String,
    map: Mapping,
    resources: Vec<ReviewedResource>,
    assignments: Vec<ReviewedAssignment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    material_details: Vec<Record>,
    /// SHIFTS-2: the shifts (SHIFT and SHIFTPER) of the shifted resources, admitted as SAM shift records.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shift_details: Vec<Record>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    roles: Vec<ReviewedRole>,
    /// The role dictionary, role rates, resource-role links, primary roles and role assignments that become SAM records.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    role_details: Vec<Record>,
    /// resource curves admitted as SAM curve records.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    curves: Vec<ReviewedCurve>,
    /// Financial calendars, periods and stored period performance admitted from FINTMPL, FINDATES and TRSRCFIN.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    finance_records: Vec<serde_json::Value>,
    /// FIN-BUDGET-3: budget rows the copy left out, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    budget_notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    leveling_selection: Option<ReviewedSelection>,
    source_archived_tables: BTreeMap<String, usize>,
    source_archived_columns: BTreeMap<String, Vec<String>>,
    /// xchgacct: the file's ACCOUNT rows and the SAM cost accounts the copy keeps (Keep Existing or added to the
    /// workspace list), and what the review left out or renamed. Absent for a file without cost accounts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cost_accounts: Vec<accounts::ReviewedAccount>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cost_account_notes: Vec<String>,
    /// reviewfix F16-2: what the copy adjusted or left out of the role data (blank role-rate dates given an effective date,
    /// resource-role pairs outside the copy, qualifications created from a role assignment), so the review names each.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    role_notes: Vec<String>,
    /// The Cost Account IDs the workspace's enterprise list gains when the copy is applied.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    workspace_cost_accounts_added: Vec<String>,
    #[serde(skip)]
    workspace_cost_accounts: Vec<sam_domain::cost_accounts::CostAccount>,
    note: &'static str,
    /// Schedule of Task Dependent activities only: the assignments it left without typed results, and why.
    #[serde(skip)]
    skipped: Vec<String>,
}

#[derive(Serialize)]
struct ReviewedSelection {
    source: SourceLevelingSelection,
    selected_resource_ids: Vec<String>,
    capacity_calendar: sam_domain::leveling::LevelingCapacityCalendar,
}

#[derive(Serialize)]
struct ReviewedResource {
    source_resource_id: String,
    source_rate_id: String,
    source_currency_id: String,
    source_rate_effective: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    source_later_rates: Vec<ReviewedLaterRate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_unit: Option<ReviewedUnit>,
    #[serde(skip)]
    material_price: Option<Money>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_shift: Option<ReviewedShift>,
    target: LocalResource,
}

/// SHIFTS-2: a shifted resource's shift, its periods and the SAM shift it becomes.
#[derive(Serialize)]
struct ReviewedShift {
    source_shift_id: String,
    source_period_ids: Vec<String>,
    target_shift_id: String,
}

/// SHIFTS-2: one source shift (SHIFT and SHIFTPER): its name and its periods (SHIFTPER identity, start hour),
/// ascending by start hour.
struct SourceShift<'a> {
    name: &'a str,
    periods: Vec<(&'a str, u8)>,
}

fn shift_catalog(projection: &resource_import::ResourceProjection) -> Result<BTreeMap<&str, SourceShift<'_>>> {
    let mut shifts = BTreeMap::new();
    for row in &projection.shifts {
        let id = text(&row.shift_id, "SHIFT identity")?;
        let name = text(&row.shift_name, "SHIFT name")?;
        if shifts.insert(id, SourceShift { name, periods: Vec::new() }).is_some() {
            return Err(format!("SHIFT {id} appears twice."));
        }
    }
    for row in &projection.shift_periods {
        let period = text(&row.shift_period_id, "SHIFTPER identity")?;
        let shift = text(&row.shift_id, "SHIFTPER shift")?;
        let hour_text = decimal(&row.shift_start_hr_num, "SHIFTPER start hour")?;
        let (whole, fraction) = hour_text.split_once('.').unwrap_or((hour_text, ""));
        let hour = whole.parse::<u8>().ok()
.filter(|h| *h < 24 && fraction.bytes().all(|b| b == b'0'))
.ok_or_else(|| format!("Shift period {period}: start hour {hour_text} is not a whole hour from 0 to 23."))?;
        shifts.get_mut(shift)
.ok_or_else(|| format!("Shift period {period} names shift {shift}, which is not in SHIFT."))?
.periods.push((period, hour));
    }
    for shift in shifts.values_mut() {
        shift.periods.sort_by_key(|p| p.1);
    }
    Ok(shifts)
}

#[derive(Serialize)]
struct ReviewedRole {
    source_role_id: String,
    source_rate_ids: Vec<String>,
    target_role_id: String,
}

#[derive(Serialize)]
struct ReviewedLaterRate {
    source_rate_id: String,
    effective: String,
}

#[derive(Serialize)]
struct ReviewedUnit {
    source_unit_id: String,
    source_unit_abbrev: String,
    source_unit_name: String,
    target_unit_id: String,
}

#[derive(Serialize)]
struct ReviewedAssignment {
    source_assignment_id: String,
    source_task_id: String,
    target_activity_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<ResourceAssignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_material: Option<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_role: Option<Record>,
    /// Set when the resource has several dated rates: the source cost is not recomputed here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    source_costs_not_compared: bool,
    /// The source curve (TASKRSRC.curv_id) the assignment's hours follow; filled in by the review loop.
    #[serde(skip_serializing_if = "Option::is_none")]
    source_curve_id: Option<String>,
    /// Schedule only (`schedule_projection`): a Material row of a Task Dependent activity, its quantities, the standard
    /// Units/Time and its own durations, for its TASKRSRC results (`sam_engine::attach_extra_assignments`).
    #[serde(skip)]
    schedule_material: Option<ResourceAssignment>,
    /// Only shown (`build`'s `show`): Schedule types no such assignment.
    #[serde(skip)]
    beyond: bool,
}

#[derive(Serialize)]
pub struct Receipt {
    pub source_revision: i64,
    pub project_id: String,
    pub revision: i64,
    pub review_sha256: String,
}

#[cfg(feature = "local-store")]
pub fn prepare(store: &Workspace, project: &str, mapping: Mapping) -> Result<Plan> {
    let source = Session::open(store, project)?;
    build(Some(store), &source, mapping, false).map(|(plan, _)| plan)
}

/// What `schedule_projection` types for one Schedule: the schedule input with the hour assignments, the resource
/// directory, and each Task Dependent activity's Material rows (`extra`), whose TASKRSRC results Schedule adds
/// (`sam_engine::attach_extra_assignments`) without pricing them.
pub struct ScheduleProjection {
    pub input: sam_domain::schedule::ProjectSnapshot,
    pub directory: Vec<LocalResource>,
    pub extra: BTreeMap<String, Vec<ResourceAssignment>>,
    /// Assignments left without typed results (Task Dependent activities only), and why.
    pub skipped: Vec<String>,
}

/// Whether an imported project's retained XER holds assignments (TASKRSRC rows) its own Schedule types
/// (`schedule_projection`): a byte scan for the table and a first row, without reading the file.
pub fn retained_assignment_rows(doc: &sam_domain::workspace::ProjectDocument) -> bool {
    let Some(source) = doc.source_xer.as_ref() else { return false };
    let bytes = source.bytes.as_slice();
    let marker = b"%T\tTASKRSRC";
    let Some(at) = bytes.windows(marker.len()).position(|w| w == marker) else { return false };
    let rest = &bytes[at + marker.len()..];
    let end = rest.windows(3).position(|w| w == b"%T\t").unwrap_or(rest.len());
    rest[..end].windows(3).any(|w| w == b"\n%R")
}

/// The assignments, resources, curves and roles the reviewed copy would type from the retained XER, each kept as the
/// file names it (a resource by its short name, so the calculated XER export finds its TASKRSRC rows), for one
/// calculation: the projected schedule input and resource directory. Nothing is saved; the imported project keeps its
/// retained source unchanged. What the copy refuses is refused here in the same words. A project of only Task
/// Dependent activities is typed against its file as read and its assignments joined to its activities by ID, so a
/// project scheduled before (or edited since) still types them; the engine checks them against the current
/// activities.
pub fn schedule_projection(doc: &sam_domain::workspace::ProjectDocument) -> Result<ScheduleProjection> {
    // A project read from a Microsoft Project file holds its own typed resources and assignments (its retained file has no
    // TASKRSRC rows to type them from): they are the schedule's input, as an adopted project's are. Typing from the file gave a
    // Resource Dependent activity no assignment and no resource calendar.
    if sam_exchange::msp_xml::is_xml_origin(doc) {
        return Ok(ScheduleProjection { input: doc.input.clone(), directory: doc.resource_directory.clone(), extra: BTreeMap::new(), skipped: Vec::new() });
    }
    // The typing is kept for the projects worked on last: a Schedule Preview, its Commit and the
    // check of a saved calculation each ask again for the same project, and re-reading the retained XER each time
    // cost seconds on a large project. The key covers everything the typing reads, so a cached answer is the one a
    // fresh typing gives; the join to the current activities below runs every time.
    static TYPED: sam_domain::recent::Recent<std::sync::Arc<Result<Typed>>> = sam_domain::recent::Recent::new();
    let (project, key) = (doc.input.project.id.as_str(), typing_key(doc)?);
    let typed = TYPED.get(project, &key).unwrap_or_else(|| {
        let typed = std::sync::Arc::new(type_assignments(doc, None, false));
        TYPED.put(project, key, doc.source_xer.as_ref().map_or(0, |source| source.bytes.len()), typed.clone());
        typed
    });
    let typed: &Typed = match &*typed {
        Ok(typed) => typed,
        Err(error) => return Err(error.clone()),
    };
    let mut input = doc.input.clone();
    // An adopted project (`adopt`) holds its own typed assignments, edits included: they are the schedule's input.
    let own = adopted(doc);
    for activity in input.activities.iter_mut().filter(|_| !own) {
        if let Some(resources) = typed.resources.get(activity.id.as_str()) {
            activity.resources = resources.clone();
            if let Some(source) = typed.sources.get(activity.id.as_str()) {
                progress_to_assignments(activity, source);
            }
        }
    }
    let present: BTreeSet<&str> = input.activities.iter().map(|a| a.id.as_str()).collect();
    let mut extra: BTreeMap<String, Vec<ResourceAssignment>> = BTreeMap::new();
    for (activity, row) in &typed.materials {
        if present.contains(activity.as_str()) {
            extra.entry(activity.clone()).or_default().push(row.clone());
        }
    }
    Ok(ScheduleProjection { input, directory: if own { doc.resource_directory.clone() } else { typed.directory.clone() }, extra, skipped: typed.skipped.clone() })
}

/// An imported project whose file's resources and assignments are typed into the document: Schedule
/// and the export then read the document's own assignments instead of typing them from the file for each calculation.
/// Resource details alone do not make it so: they can only arrive through `adopt`, which types both.
pub fn adopted(doc: &sam_domain::workspace::ProjectDocument) -> bool {
    doc.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(doc) && (!doc.resource_directory.is_empty() || doc.input.activities.iter().any(|a| !a.resources.is_empty()))
}

/// `adopt` has run on this project: its typed resources, assignments or role records are in the document (E-3: a
/// project with role records only is still typed from its file for Schedule, so it is not `adopted`).
pub fn typed_in_place(doc: &sam_domain::workspace::ProjectDocument) -> bool {
    adopted(doc) || (doc.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(doc)
        && (!doc.resource_details.is_empty() || crate::adopt::any_held(doc)))
}

/// First resource edit of an imported project: the assignments, resources and roles its retained file holds are typed
/// into the document (the typing its own Schedule uses), each resource named by its short name, so the edit works on
/// them and the XER export writes only what the edit changed (the export leaves every file row it finds by identity
/// as the file has it). Returns whether anything was typed.
pub fn adopt(doc: &mut sam_domain::workspace::ProjectDocument, wanted: Option<&str>) -> Result<bool> {
    if doc.source_xer.is_none() || !doc.has_compat_source() || sam_exchange::msp_xml::is_xml_origin(doc) {
        return Ok(false);
    }
    // resource fields) keep the file's rows of the resources the document holds. The families are typed even when the
    // assignments cannot be.
    let typed = adopt_resources(doc, wanted);
    let families = adopt_families(doc);
    Ok(typed? || families)
}

/// The resources, roles and assignments of the file typed into the document (`adopt` without the other families).
pub fn adopt_resources(doc: &mut sam_domain::workspace::ProjectDocument, wanted: Option<&str>) -> Result<bool> {
    if doc.source_xer.is_none() || !doc.has_compat_source() || sam_exchange::msp_xml::is_xml_origin(doc) {
        return Ok(false);
    }
    let families = false;
    let held = adopted(doc) || !doc.resource_details.is_empty();
    if held && wanted.is_none_or(|w| doc.resource_directory.iter().any(|r| r.id == w)) {
        return Ok(families);
    }
    let typed = type_assignments(doc, wanted, false)?;
    if !held {
        for activity in &mut doc.input.activities {
            if let Some(resources) = typed.resources.get(activity.id.as_str()) {
                activity.resources = resources.clone();
            }
        }
        doc.resource_directory = typed.directory;
        doc.resource_details = typed.details;
        crate::adopt::attach_resource_records(doc, None);
    } else if let Some(resource) = wanted.and_then(|w| typed.directory.iter().find(|r| r.id == w)) {
        doc.resource_directory.push(resource.clone());
        crate::adopt::attach_resource_records(doc, wanted);
    }
    Ok(true)
}

/// The families the file holds (notes, steps, fields, codes...) typed into the document (`crate::adopt`). Returns
/// whether anything was typed.
pub fn adopt_families(doc: &mut sam_domain::workspace::ProjectDocument) -> bool {
    crate::adopt::adopt(doc)
}

/// One typing of a project's retained assignments before it is joined to the current activities: each typed
/// activity's assignments by ID (the last of an ID, as the join's map kept it), the resource directory, each Material
/// row with its activity in plan order, and the assignments left untyped.
struct Typed {
    resources: BTreeMap<String, Vec<serde_json::Value>>,
    directory: Vec<LocalResource>,
    materials: Vec<(String, ResourceAssignment)>,
    skipped: Vec<String>,
    /// The roles, their rates, qualifications and role demands the copy types (resource_details records).
    details: Vec<serde_json::Value>,
    /// The activities as imported, for the progress an edit made after the import (`progress_to_assignments`).
    sources: BTreeMap<String, sam_domain::schedule::Activity>,
    costs: FileCosts,
    hours: FileHours,
    beyond: BTreeSet<(String, String)>,
}

/// What the file says its assignments cost, by Activity ID and resource ID (`role:` and the role ID where no resource is named):
/// planned, spent so far (overtime included) and remaining. A resource twice on an activity is added up.
pub type FileCosts = BTreeMap<(String, String), [String; 3]>;

/// The hours of the file's assignments, by the same keys: whether they are labour, and planned, worked (overtime included) and left.
pub type FileHours = BTreeMap<(String, String), (bool, [String; 3])>;

/// Everything `type_assignments` reads from the document: the retained and original XER (bytes and recorded digest),
/// the settings they are read with, the project ID and the Data Date the copy is typed at; a project with a Resource
/// Dependent activity is typed from its whole document, so its key is the whole document.
fn typing_key(doc: &sam_domain::workspace::ProjectDocument) -> Result<String> {
    if doc.input.activities.iter().any(|a| a.activity_type == "resource_dependent") {
        return Ok(format!("document {}", sha256(&json(doc)?)));
    }
    // The retained file and the original are usually the same bytes: hashed once, not twice (r30-speed; a byte compare costs
    // a small part of a hash of a large file, and the key is the same).
    let retained_digest = doc.source_xer.as_ref().map(|s| sha256(&s.bytes));
    let source = |s: &Option<sam_domain::workspace::XerSource>, same_as_retained: bool| {
        s.as_ref().map(|s| {
            let digest = match (&retained_digest, same_as_retained) {
                (Some(digest), true) => digest.clone(),
                _ => sha256(&s.bytes),
            };
            (digest, s.sha256.clone(), s.encoding.clone())
        })
    };
    let original_is_retained = match (&doc.source_xer, &doc.original_source_xer) {
        (Some(a), Some(b)) => a.bytes == b.bytes,
        _ => false,
    };
    let read = (
        source(&doc.source_xer, true), source(&doc.original_source_xer, original_is_retained), &doc.settings,
        &doc.input.project.id, &doc.input.project.data_date,
);
    Ok(format!("task dependent {}", sha256(&json(&read)?)))
}

fn type_assignments(doc: &sam_domain::workspace::ProjectDocument, wanted: Option<&str>, every: bool) -> Result<Typed> {
    let archive = doc.source_xer.as_ref().ok_or("Open a project with a retained XER.")?;
    let encoding = TextEncoding::parse(&archive.encoding)?;
    // The Preview and the plain read of the same file are independent: read them side by side. The Preview
    // is the one the project's open and export share.
    let context = ImportContext::from_settings(&doc.settings);
    let globals = sam_exchange::project_import::current_global_data();
    // The browser cannot start a thread: the same two reads, one after the other, give the same results.
    #[cfg(target_arch = "wasm32")]
    let (preview, parsed) = {
        let preview = sam_exchange::project_import::preview_source_cached(&archive.bytes, encoding, &context);
        let parsed = {
            let _scope = globals.as_ref().map(sam_exchange::project_import::enter_global_data);
            XerDocument::parse_as_compat_loads_shared(&archive.bytes, encoding)
        };
        (preview, parsed)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (preview, parsed) = std::thread::scope(|scope| {
        let parse = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
            let _scope = globals.as_ref().map(sam_exchange::project_import::enter_global_data);
            XerDocument::parse_as_compat_loads_shared(&archive.bytes, encoding)
        });
        let preview = sam_exchange::project_import::preview_source_cached(&archive.bytes, encoding, &context);
        let parsed = match parse {
            Ok(handle) => handle.join().unwrap_or_else(|_| Err("Reading the retained XER failed".to_owned())),
            Err(e) => Err(e.to_string()),
        };
        (preview, parsed)
    });
    let preview = preview?;
    let report = &preview.report;
    let project = &doc.input.project.id;
    let source_project_id = report.identity_maps["PROJECT"].iter().find(|(_, id)| *id == project).map(|(source, _)| source.clone())
.ok_or("The retained XER's PROJECT row is not this project.")?;
    let tasks = &report.identity_maps["TASK"];
    let parsed = parsed?;
    let merged = sam_exchange::project_import::with_merged_globals(&parsed.0);
    let xer: &XerDocument = &merged;
    let projection = resource_import::project(xer);
    let cell = |c: &Cell<String>| match c { Cell::Value(v) => v.clone(), _ => String::new() };
    // The resources this project's assignments use: The standard behaviour keeps a resource without a rate or an assignment (real-hotel:
    // four Nonlabor resources, parents in its resource tree, with no RSRCRATE row), which this Schedule does not type;
    // a typed resource whose parent is not typed keeps no parent link (`build`).
    let used: BTreeSet<String> = projection.assignments.iter().map(|a| cell(&a.rsrc_id)).filter(|id| !id.is_empty()).collect();
    let resource_dependent = doc.input.activities.iter().any(|a| a.activity_type == "resource_dependent");
    let mut resources = BTreeMap::new();
    // Each resource's rate rows in file order, grouped once.
    let mut rates_of: BTreeMap<String, Vec<&ResourceRateRecord>> = BTreeMap::new();
    for rate in &projection.rates {
        rates_of.entry(cell(&rate.rsrc_id)).or_default().push(rate);
    }
    // rows without a shift period, which the standard behaviour ignores beside period rows, come last.
    let period_hours: BTreeMap<&str, u8> = shift_catalog(&projection)
.map(|catalog| catalog.values().flat_map(|s| s.periods.iter().copied()).collect())
.unwrap_or_default();
    for row in projection.resources.iter().filter(|r| every || used.contains(&cell(&r.rsrc_id)) || wanted.is_some_and(|w| cell(&r.rsrc_short_name) == w)) {
        let id = cell(&row.rsrc_id);
        let mut own: Vec<&ResourceRateRecord> = rates_of.get(&id).cloned().unwrap_or_default();
        own.sort_by_key(|r| {
            let hour = period_hours.get(cell(&r.shift_period_id).as_str()).copied();
            (hour.is_none(), match &r.start_date { Cell::Value(v) => v.clone(), _ => String::new() }, hour)
        });
        // A project of Task Dependent activities types a resource without a rate by ID and type (`minimal_resource`).
        let first = match own.first() {
            Some(first) => cell(&first.rsrc_rate_id),
            // scheduled pub-compat-mcp-typ-rd-lag-min and -ss, whose assignments carry their own Units/Time).
            None => String::new(),
        };
        let unit = (!blank(&row.unit_id)).then(|| cell(&row.unit_id));
        let target_unit = unit.as_ref().map(|u| xer.table("UMEASURE").ok().and_then(|t| {
            let (key, abbrev) = (t.field("unit_id").ok()?, t.field("unit_abbrev").ok()?);
            t.rows.iter().find(|r| &r[key] == u).map(|r| r[abbrev].clone())
        }).unwrap_or_else(|| u.clone()));
        resources.insert(id, ResourceMapping {
            source_rate_id: first,
            later_rate_ids: own.iter().skip(1).map(|r| cell(&r.rsrc_rate_id)).collect(),
            source_currency_id: cell(&row.curr_id),
            target_resource_id: cell(&row.rsrc_short_name),
            source_unit_id: unit,
            target_unit_id: target_unit,
            target_shift_id: (!blank(&row.shift_id)).then(|| format!("SHIFT-{}", cell(&row.shift_id))),
        });
    }
    let assignments = projection.assignments.iter().map(|a| {
        let task = cell(&a.task_id);
        Ok((cell(&a.taskrsrc_id), AssignmentMapping {
            target_activity_id: tasks.get(&task).cloned().ok_or_else(|| format!("Assignment {}: its activity {task} is not in this project.", cell(&a.taskrsrc_id)))?,
            source_task_id: task,
            source_resource_id: cell(&a.rsrc_id),
        }))
    }).collect::<Result<BTreeMap<_, _>>>()?;
    let column = |table: &sam_exchange::Table, row: &[String], name: &str| table.field(name).ok().map(|i| row[i].clone()).unwrap_or_default();
    let mut roles = BTreeMap::new();
    if let Ok(table) = xer.table("ROLES") {
        let rates = xer.table("ROLERATE").ok();
        for row in &table.rows {
            let role = column(table, row, "role_id");
            let rate_ids = rates.map(|t| t.rows.iter().filter(|r| column(t, r, "role_id") == role).map(|r| column(t, r, "role_rate_id")).collect()).unwrap_or_default();
            roles.insert(role, RoleMapping { target_role_id: column(table, row, "role_short_name"), rate_ids });
        }
    }
    let mut curves = BTreeMap::new();
    if let Ok(table) = xer.table("RSRCCURVDATA") {
        for row in &table.rows {
            let id = column(table, row, "curv_id");
            curves.insert(id.clone(), CurveMapping { target_curve_id: format!("CURVE-{id}") });
        }
    }
    let mut said: FileCosts = BTreeMap::new();
    let mut worked: FileHours = BTreeMap::new();
    for row in &projection.assignments {
        let (resource, role) = (cell(&row.rsrc_id), cell(&row.role_id));
        let key = match (resources.get(&resource), roles.get(&role)) {
            (Some(resource), _) => resource.target_resource_id.clone(),
            (None, Some(role)) if resource.is_empty() => format!("role:{}", role.target_role_id),
            _ => continue,
        };
        let Some(activity) = tasks.get(&cell(&row.task_id)) else { continue };
        let of = |cells: [&Cell<DecimalText>; 2]| cells.into_iter().filter(|c| !blank(c)).try_fold("0".to_owned(), |sum, c| costs::sum(&sum, decimal(c, "Cost")?));
        let kind = cell(&row.rsrc_type);
        if kind != "RT_Mat" && let (Ok(planned), Ok(done), Ok(left)) = (of([&row.target_qty, &Cell::Empty]), of([&row.act_reg_qty, &row.act_ot_qty]), of([&row.remain_qty, &Cell::Empty])) {
            let held = worked.entry((activity.clone(), key.clone())).or_insert_with(|| (kind != "RT_Equip", std::array::from_fn(|_| "0".to_owned())));
            for (sum, more) in held.1.iter_mut().zip([planned, done, left]) { *sum = costs::sum(sum, &more)?; }
        }
        // A file without these columns, or with an amount SAM does not hold, says nothing here.
        if blank(&row.target_cost) || blank(&row.remain_cost) { continue; }
        let (Ok(planned), Ok(spent), Ok(left)) = (of([&row.target_cost, &Cell::Empty]), of([&row.act_reg_cost, &row.act_ot_cost]), of([&row.remain_cost, &Cell::Empty])) else { continue };
        let held = said.entry((activity.clone(), key)).or_insert_with(|| std::array::from_fn(|_| "0".to_owned()));
        for (sum, more) in held.iter_mut().zip([planned, spent, left]) { *sum = costs::sum(sum, &more)?; }
    }
    let destination_id = if project.eq_ignore_ascii_case("SAM-RD-SCHEDULE") { "SAM-RD-SCHEDULE-2" } else { "SAM-RD-SCHEDULE" };
    let map = Mapping {
        source_revision: 0, xer_sha256: archive.sha256.clone(), source_project_id,
        destination_id: destination_id.into(), destination_name: "Resource Dependent Schedule".into(),
        resources, assignments, roles, curves,
    };
    // What was read for the mapping is released before the copy is built (which reads the file again), and the
    // a 50,000-activity Schedule). The values are the same.
    drop(rates_of);
    drop(projection);
    drop(merged);
    drop(parsed);
    // The Preview is shared with the project's open and export, so the copy takes its own document.
    let read = preview.document.clone();
    drop(preview);
    // An edited project is typed from the file as read; the join to the current activities follows their progress.
    let edited = json(&read)? != json(doc)?;
    let basis = if resource_dependent && !edited {
        drop(read);
        doc.clone()
    } else {
        let mut read = read;
        read.original_source_xer.clone_from(&doc.original_source_xer);
        read.interproject_relationships.clone_from(&doc.interproject_relationships);
        read.input.project.data_date.clone_from(&doc.input.project.data_date);
        read
    };
    let basis = Session::new(basis)?;
    // Shown whole first; where SAM's own document refuses that, as Schedule types it.
    let whole = every.then(|| build(None, &basis, map.clone(), true).ok()).flatten();
    let (plan, typed) = match whole.map_or_else(|| build(None, &basis, map, false), Ok) {
        Ok(built) => built,
        // To show the project, what its file says it costs stands also where its resources cannot be typed.
        Err(error) if every && !said.is_empty() => {
            return Ok(Typed { resources: BTreeMap::new(), directory: Vec::new(), materials: Vec::new(), skipped: vec![error], details: Vec::new(), sources: BTreeMap::new(), costs: said, hours: worked, beyond: BTreeSet::new() });
        }
        Err(error) => return Err(error),
    };
    let typed = typed.document();
    let beyond = plan.assignments.iter().filter(|a| a.beyond).filter_map(|a| Some((a.target_activity_id.clone(), a.target.as_ref()?.resource_id.clone()))).collect();
    Ok(Typed {
        beyond,
        resources: typed.input.activities.iter().map(|a| (a.id.clone(), a.resources.clone())).collect(),
        directory: typed.resource_directory.clone(),
        materials: plan.assignments.into_iter()
.filter_map(|assignment| assignment.schedule_material.map(|row| (assignment.target_activity_id, row)))
.collect(),
        skipped: plan.skipped,
        details: typed.resource_details.clone(),
        sources: typed.input.activities.iter().map(|a| (a.id.clone(), a.clone())).collect(),
        costs: said,
        hours: worked,
    })
}

#[cfg(feature = "local-store")]
pub fn apply(store: &mut Workspace, project: &str, reviewed: &[u8], expected_hash: &str) -> Result<Receipt> {
    if sha256(reviewed) != expected_hash {
        return Err("The reviewed resource-copy report checksum differs.".into());
    }
    let original: serde_json::Value = sam_domain::strict_json::parse(reviewed)?;
    let mapping = serde_json::from_value(original.get("map").ok_or("Missing resource-copy mapping.")?.clone())
.map_err(crate::error)?;
    let source = Session::open(store, project)?;
    let (plan, destination) = build(Some(store), &source, mapping, false)?;
    if serde_json::to_value(&plan).map_err(crate::error)? != original {
        return Err("The resource-copy report differs from the current source and mapping. Prepare again.".into());
    }
    // xchgacct: the file's new cost accounts join the workspace's enterprise list in the same transaction.
    let revisions = if plan.workspace_cost_accounts.is_empty() {
        store.save_project_group([
            (source.revision(), source.state(), false),
            (0, destination.state(), true),
        ])?
    } else {
        let mut lists = store.global_dictionaries()?;
        let expected = lists.revision;
        lists.cost_accounts.extend(plan.workspace_cost_accounts.iter().cloned());
        store.save_project_group_with_global_dictionaries([
            (source.revision(), source.state(), false),
            (0, destination.state(), true),
        ], expected, &lists)?
    };
    Ok(Receipt {
        source_revision: revisions[0],
        project_id: plan.map.destination_id,
        revision: revisions[1],
        review_sha256: expected_hash.into(),
    })
}

/// `store` is None for `schedule_projection`: nothing is saved, the revision is the open session's, and Schedule's own
/// data date is not an edit.
///
/// `show` types what a project is only shown by (`file_view`): an assignment on an activity of any type and any duration type, and a
/// resource twice on an activity as one with the units of both. No date is calculated from it.
fn build(store: Option<&Workspace>, source: &Session, map: Mapping, show: bool) -> Result<(Plan, Session)> {
    let doc = source.document();
    let project = &doc.input.project.id;
    // The Schedule of a project of Task Dependent activities only: its assignments move no date, so
    // what the copy checks for admitting prices, costs, roles, curves and finance does not stop their typed results. A
    // resource the copy would refuse is typed by ID, name and type (`minimal_resource`); an assignment the copy would
    // refuse for its pricing is typed without it; one whose dates SAM cannot place (a lag) gets no typed result.
    let lenient = store.is_none() && !doc.input.activities.iter().any(|a| a.activity_type == "resource_dependent");
    crate::new_project_identity(&map.destination_id)?;
    name(&map.destination_name)?;
    if project.eq_ignore_ascii_case(&map.destination_id) {
        return Err("Choose a different ID for the editable resource copy.".into());
    }
    if store.is_some() && source.revision() != map.source_revision {
        return Err("The archived project revision changed. Review the current project and prepare again.".into());
    }
    let archive = doc.source_xer.as_ref().ok_or("Open a project with a retained XER.")?;
    // A project read from a multi-project file (real-hotel: four projects) keeps its own working XER, the file's
    // rows of that project and the shared dictionaries, beside the whole file; the standard behaviour schedules each such project, so the
    // copy and the Schedule projection read the working XER. A project linked to another project is still refused.
    // Schedule's own typing (`store` None) also serves a member of a linked group (fuzzfix2): it only reads the
    // file's assignments; the links stay with the imported project.
    if (store.is_some() && !doc.interproject_relationships.is_empty())
        || archive.sha256 != map.xer_sha256 || sha256(&archive.bytes) != archive.sha256
    {
        return Err("Resource copy requires the exact intact XER of one project without links to other projects, and its reviewed checksum.".into());
    }
    let encoding = TextEncoding::parse(&archive.encoding)?;
    // The shared Preview of this file, cloned because the copy edits it.
    let mut preview = (*sam_exchange::project_import::preview_source_cached(&archive.bytes, encoding, &ImportContext::from_settings(&doc.settings))?).clone();
    // The data date the file was imported at: The standard behaviour derives a Not Started Resource Dependent assignment's Units/Time over its import
    // window from there (`rd_import_window`), and Schedule keeps that rate as the data date moves.
    let import_data_date = preview.document.input.project.data_date.clone();
    preview.document.original_source_xer.clone_from(&doc.original_source_xer);
    if store.is_none() {
        preview.document.interproject_relationships.clone_from(&doc.interproject_relationships);
        preview.document.input.project.data_date = doc.input.project.data_date.clone();
    }
    // Schedule's typing reads the retained file's assignments, which progress does not change; an edited project (Update Progress,
    // after progress with its Resource Dependent activities). The reviewed copy needs the file exactly.
    let same_activities = preview.document.input.activities.len() == doc.input.activities.len()
        && preview.document.input.activities.iter().zip(&doc.input.activities).all(|(a, b)| a.id == b.id && a.activity_type == b.activity_type);
    // The workspace's own Import assigns each imported project's Responsible Managers (OBS) from its policy: that is the
    // workspace's doing, not a saved edit, so the file's reading is compared with it in place (lpcmd).
    let read_record = preview.document.project_record.clone();
    {
        let current = doc.project_record.as_ref();
        let managers = (current.map(|r| r.responsible_managers.clone()).unwrap_or_default(), current.map(|r| r.imported_responsible_managers.clone()).unwrap_or_default());
        if !managers.0.is_empty() || !managers.1.is_empty() {
            let record = preview.document.project_record.get_or_insert_with(Default::default);
            record.responsible_managers = managers.0;
            record.imported_responsible_managers = managers.1;
        }
    }
    // The two serializations are independent: made side by side.
    #[cfg(target_arch = "wasm32")]
    let (read_json, current_json) = (json(&preview.document), json(doc));
    #[cfg(not(target_arch = "wasm32"))]
    let (read_json, current_json) = std::thread::scope(|scope| {
        let read = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || json(&preview.document));
        let current = json(doc);
        let read = match read {
            Ok(handle) => handle.join().unwrap_or_else(|_| Err("Serializing the read project failed".to_owned())),
            Err(_) => json(&preview.document),
        };
        (read, current)
    });
    preview.document.project_record = read_record;
    let edited = read_json? != current_json?;
    if edited && !(store.is_none() && same_activities) {
        return Err(if store.is_none() {
            "This imported project has edits since it was read, so its Resource Dependent assignments can no longer be typed from the retained source file for Schedule; copy it with the reviewed resource copy (workspace prepare-resource-copy, then apply-resource-copy) and schedule that project.".into()
        } else {
            "The archive contains saved project edits. Review a fresh import of the original XER.".into()
        });
    }
    let mut report = preview.report;
    if report.identity_maps["PROJECT"].get(&map.source_project_id) != Some(project) {
        return Err("The reviewed source project ID differs from the XER PROJECT identity.".into());
    }
    let parsed = XerDocument::parse_as_compat_loads_shared(&archive.bytes, encoding)?;
    let merged = sam_exchange::project_import::with_merged_globals(&parsed.0);
    let xer: &XerDocument = &merged;
    // Financial periods (FINDATES) and period actuals (TRSRCFIN) are admitted below as SAM finance records
    // (FIN-PERIOD-3); what SAM cannot hold is refused there in plain words.
    let period_rows = xer.table("TRSRCFIN").map_or(0, |table| table.rows.len());
    if period_rows > 0 {
        let known = format!("Unmodeled table TRSRCFIN contains {period_rows} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
    }
    let selection_rows = xer.table("RSRCLEVELLIST").map_or(0, |table| table.rows.len());
    let flag_is_selected = xer.table("SCHEDOPTIONS").is_ok_and(|table| {
        table.field("level_all_rsrc_flag").is_ok_and(|flag| table.rows.iter().any(|row| row[flag] == "N"))
    });
    // The imported project's own Schedule and Level (`store` None) read the selection from the retained file themselves
    //; it no longer stops the
    // assignments being typed. The reviewed copy still admits only the selection profile it can carry.
    if store.is_none() && selection_rows > 0 {
        let known = format!("Unmodeled table RSRCLEVELLIST contains {selection_rows} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
    }
    let leveling_selection = if store.is_some() && !lenient && (selection_rows > 0 || flag_is_selected) {
        let source = source_leveling::selection(&xer, &map.source_project_id)?;
        if source.within_total_float != "N" || source.include_other_projects != "N"
            || source.preserve_schedule_dates != "Y"
            || !costs::decimal(&source.overallocation_percent).is_ok_and(|(value, _)| value == 0)
            || source.priority_order != source_leveling::ACTIVITY_PRIORITY_ASCENDING
        {
            return Err("Retained selected-resource options require a separate leveling profile.".into());
        }
        let selected_resource_ids = source.resource_ids.iter().map(|id| {
            map.resources.get(id).map(|row| row.target_resource_id.clone())
.ok_or_else(|| format!("Selected resource {id} has no reviewed mapping."))
        }).collect::<Result<Vec<_>>>()?;
        let known = format!("Unmodeled table RSRCLEVELLIST contains {selection_rows} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
        Some(ReviewedSelection { source, selected_resource_ids,
            capacity_calendar: sam_domain::leveling::LevelingCapacityCalendar::Activity })
    } else {
        None
    };
    // The unit-of-measure dictionary is read below for Material resources; its rows stay archived
    // and are listed in the review's archived tables.
    let unit_rows_in_source = xer.table("UMEASURE").map_or(0, |table| table.rows.len());
    if unit_rows_in_source > 0 {
        let known = format!("Unmodeled table UMEASURE contains {unit_rows_in_source} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
    }
    let role_rate_rows = xer.table("ROLERATE").map_or(0, |table| table.rows.len());
    if role_rate_rows > 0 {
        let known = format!("Unmodeled table ROLERATE contains {role_rate_rows} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
    }
    let curve_rows = xer.table("RSRCCURVDATA").map_or(0, |table| table.rows.len());
    if curve_rows > 0 {
        let known = format!("Unmodeled table RSRCCURVDATA contains {curve_rows} records");
        report.calculation_blockers.retain(|blocker| blocker != &known);
    }
    if !report.calculation_blockers.is_empty() {
        return Err(format!("The retained XER has calculation blockers: {}.", report.calculation_blockers.join("; ")));
    }
    let mut projection = resource_import::project(&xer);
    if store.is_none() {
        // Schedule types the resources the review maps (those its assignments use, `schedule_projection`); the others
        // stay in the retained file.
        let mapped = |c: &Cell<String>| matches!(c, Cell::Value(id) if map.resources.contains_key(id));
        projection.resources.retain(|r| mapped(&r.rsrc_id));
        projection.rates.retain(|r| mapped(&r.rsrc_id));
    }
    // Other XER versions (B31): any XER version SAM admits, read by column name; a column the copy needs that the
    // file lacks is an error diagnostic below.
    sam_exchange::project_import::known_version(&projection.source_version)
.map_err(|e| format!("Reviewed resource copy: {e}"))?;
    // Schedule types only the resources its assignments use (above); a fault in a resource or rate row it leaves in the
    // calendar the file does not hold; the Task Dependent ones scheduled without their assignments typed, the one with a
    // Resource Dependent activity was refused). The reviewed copy still needs every row sound.
    let typed_rows: BTreeSet<(&str, usize)> = projection.resources.iter().map(|r| ("RSRC", r.row))
.chain(projection.rates.iter().map(|r| ("RSRCRATE", r.row))).collect();
    let untyped = |d: &resource_import::Diagnostic| store.is_none() && matches!(d.table.as_str(), "RSRC" | "RSRCRATE")
        && d.row.is_some_and(|row| !typed_rows.contains(&(d.table.as_str(), row)));
    if let Some(diagnostic) = projection.diagnostics.iter().find(|d| d.severity == resource_import::Severity::Error && !untyped(d)) {
        return Err(format!("{}: {}", diagnostic.table, diagnostic.message));
    }
    let expected_rates: usize = map.resources.values().filter(|row| !row.source_rate_id.is_empty())
.map(|row| 1 + row.later_rate_ids.len()).sum();
    // A file whose RSRC, RSRCRATE and TASKRSRC tables hold no rows has nothing to review: The 25.12 release imports and schedules it
    //, so the review is complete when it maps none.
    if projection.resources.len() != map.resources.len()
        || projection.rates.len() != expected_rates
        || projection.assignments.len() != map.assignments.len()
    {
        return Err("Review must cover every resource, every effective rate, and every assignment.".into());
    }
    let currencies = currency_codes(&xer)?;
    let units = unit_rows(&xer)?;
    // Schedule of Task Dependent activities: roles and curves price and spread work, and move no date.
    let mut role_review = if lenient {
        // ROLES / ROLERATE rows); the links, primary roles and demands that price assignments stay out of this typing, and a file
        // whose roles this review would refuse is typed without them, as before.
        let mut typed = review_roles(&xer, &map, &doc.input.project.data_date, &doc.input.project.planned_start)
.unwrap_or(RoleReview { reviewed: Vec::new(), records: Vec::new(), links: BTreeMap::new(), primary: Vec::new(), notes: Vec::new() });
        typed.records.retain(|record| matches!(record, Record::Role { .. } | Record::RoleRates { .. }));
        typed.links.clear();
        typed.primary.clear();
        typed.notes.clear();
        typed
    } else {
        review_roles(&xer, &map, &doc.input.project.data_date, &doc.input.project.planned_start)?
    };
    let curve_review = if lenient { BTreeMap::new() } else { review_curves(&xer, &map)? };
    // xchgacct: the reviewed copy keeps the file's cost accounts (Schedule's own projection needs none).
    let account_review = match store {
        Some(store) if !lenient => accounts::review(&xer, &store.global_dictionaries()?.cost_accounts)?,
        _ => accounts::AccountReview::default(),
    };
    let shift_sources = shift_catalog(&projection)?;
    let mut rates: BTreeMap<&str, Vec<&ResourceRateRecord>> = BTreeMap::new();
    for row in &projection.rates {
        rates.entry(text(&row.rsrc_id, "RSRCRATE resource ID")?).or_default().push(row);
    }
    let mut resources = Vec::with_capacity(map.resources.len());
    let mut targets = BTreeSet::new();
    let mut details = Vec::new();
    // Schedule of a project with Resource Dependent activities: a resource that no Resource Dependent activity uses moves
    // real the 19.12 release files whose one Resource Dependent activity uses a Labor resource, beside Material resources without a
    // unit of measure on Task Dependent activities, were refused for the Material resources).
    let cell_text = |c: &Cell<String>| match c { Cell::Value(v) => v.clone(), _ => String::new() };
    let resource_dependent_ids: BTreeSet<&str> = doc.input.activities.iter()
.filter(|a| a.activity_type == "resource_dependent").map(|a| a.id.as_str()).collect();
    let drives_dates: BTreeSet<String> = projection.assignments.iter()
.filter(|a| report.identity_maps["TASK"].get(&cell_text(&a.task_id)).is_some_and(|id| resource_dependent_ids.contains(id.as_str())))
.map(|a| cell_text(&a.rsrc_id)).collect();
    for row in &projection.resources {
        let id = text(&row.rsrc_id, "RSRC identity")?;
        let mapping = map.resources.get(id).ok_or_else(|| format!("Resource {id} has no reviewed mapping."))?;
        // A copy's new resource ID is a NEW ID (strict). The Schedule and the views of an imported file (`store` is None) type the
        // resource under the ID the retained file already gives it, so a project saved by an earlier build with a hidden character
        // in a resource ID keeps its assignments in the calculation.
        if store.is_none() { saved_resource_identity(&mapping.target_resource_id)?; } else { resource_identity(&mapping.target_resource_id)?; }
        if !targets.insert(mapping.target_resource_id.to_ascii_lowercase()) {
            return Err("Reviewed resources must have distinct destination IDs.".into());
        }
        let reviewed = rates.get(id).ok_or_else(|| format!("Resource {id} has no effective rate.")).and_then(|own| {
            review_resource(row, own, mapping, &report.identity_maps["CALENDAR"],
                &currencies, &units, &doc.input.project.data_date, &doc.input.project.planned_start, &shift_sources)
        });
        let reviewed = match reviewed {
            Ok(reviewed) => reviewed,
            // A resource without a rate row is typed by ID and type too.
            Err(_) if lenient || (store.is_none() && !rates.contains_key(id)) => (minimal_resource(row, mapping, &report.identity_maps["CALENDAR"])?, Vec::new()),
            Err(_) if store.is_none() && !drives_dates.contains(id) => (minimal_resource(row, mapping, &report.identity_maps["CALENDAR"])?, Vec::new()),
            Err(error) => return Err(error),
        };
        details.extend(reviewed.1);
        if !blank(&row.role_id) && !lenient {
            let role = text(&row.role_id, "RSRC primary role")?;
            let target_role = map.roles.get(role).map(|r| r.target_role_id.as_str());
            if !role_review.links.contains_key(&(id.to_owned(), role.to_owned())) || target_role.is_none() {
                return Err(format!("Resource {id}: its primary role {role} is not one of the resource's reviewed roles (RSRCROLE) in this copy."));
            }
            role_review.primary.push(Record::PrimaryRole {
                resource_id: mapping.target_resource_id.clone(),
                role_id: target_role.unwrap_or_default().into(),
            });
        }
        resources.push(reviewed.0);
    }
    // The resource hierarchy (B29): a parent must be a resource of this copy, and takes its reviewed destination ID.
    for (row, reviewed) in projection.resources.iter().zip(resources.iter_mut()) {
        if blank(&row.parent_rsrc_id) {
            continue;
        }
        let id = text(&row.rsrc_id, "RSRC identity")?;
        let parent = text(&row.parent_rsrc_id, "RSRC parent")?;
        if !projection.resources.iter().any(|r| text(&r.rsrc_id, "RSRC identity").is_ok_and(|v| v == parent)) {
            if store.is_none() {
                continue;
            }
            return Err(format!("Resource {id}: its parent resource {parent} is not in this copy; copy the parent with it."));
        }
        let mapping = map.resources.get(parent).ok_or_else(|| format!("Resource {id}: its parent resource {parent} has no reviewed mapping."))?;
        reviewed.target.parent_id = Some(mapping.target_resource_id.clone());
    }
    // SHIFTS-2: one SAM shift record per shift the reviewed resources carry; one shift becomes one SAM shift.
    let mut shift_targets: BTreeMap<String, String> = BTreeMap::new();
    let mut shift_details = Vec::new();
    for reviewed in &resources {
        let Some(shift) = &reviewed.source_shift else { continue };
        if let Some(target) = shift_targets.get(&shift.source_shift_id) {
            if *target != shift.target_shift_id {
                return Err(format!("Shift {}: every resource on it must name the same target_shift_id.", shift.source_shift_id));
            }
            continue;
        }
        if shift_targets.values().any(|t| t.eq_ignore_ascii_case(&shift.target_shift_id)) {
            return Err(format!("Two source shifts cannot become the same SAM shift {}.", shift.target_shift_id));
        }
        shift_targets.insert(shift.source_shift_id.clone(), shift.target_shift_id.clone());
        let source = &shift_sources[shift.source_shift_id.as_str()];
        shift_details.push(Record::Shift {
            id: shift.target_shift_id.clone(),
            name: source.name.into(),
            period_starts: source.periods.iter().map(|p| p.1).collect(),
        });
    }
    let by_resource: BTreeMap<_, _> = resources.iter().map(|r| (r.source_resource_id.as_str(), r)).collect();
    let activities: BTreeMap<_, _> = doc.input.activities.iter().map(|r| (r.id.as_str(), r)).collect();
    // Calculations tab, Link Budget and At Completion for not started activities (PROJECT rem_target_link_flag; the standard default on).
    // Rdfwd8: with Reset Original Duration and Units to Remaining on (reset_planned_flag Y) the standard behaviour keeps every Not Started Resource
    // Dependent assignment's file Units/Time too, as with the link off, and its units (no window rate, no zeroed window). The 25.12 release
    // fuzz inputs (evidence run10-rdfwd8 scanW.py, 327 not-started RD rows with a window, no dates of their own, link flag not N): the 27
    // rows of the 3 reset-Y projects keep the file rate (fz-s1491565 A1460 RES3 / RES1 / RES5 with windows 8 / 16 / -8 h: rates 1, 0.5,
    // 1.5 and units 16 / 8 / 24 kept, SAM took the 8 h window rate and zeroed RES5), the 300 rows of reset-N / absent projects 271 + 28 + 1 take it.
    let (link_on, reset_flag) = {
        let effective = sam_domain::project_record::effective(doc);
        (effective.options.link_budget_at_completion, effective.options.reset_original_to_remaining)
    };
    let link_budget = link_on && !reset_flag;
    let mut assignments = Vec::with_capacity(map.assignments.len());
    let mut skipped: Vec<String> = Vec::new();
    let mut used = BTreeSet::new();
    let mut demands = BTreeSet::new();
    for row in &projection.assignments {
        let id = text(&row.taskrsrc_id, "TASKRSRC identity")?;
        let mapping = map.assignments.get(id).ok_or_else(|| format!("Assignment {id} has no reviewed mapping."))?;
        let task = text(&row.task_id, "TASKRSRC task")?;
        if blank(&row.rsrc_id) && !blank(&row.role_id) {
            // EXCHANGE-003-ROLE-ONLY-ASSIGNMENT: hours demanded from a role before any resource is chosen.
            if text(&row.proj_id, "TASKRSRC project")? != map.source_project_id || task != mapping.source_task_id
                || !mapping.source_resource_id.is_empty()
                || report.identity_maps["TASK"].get(task) != Some(&mapping.target_activity_id)
            {
                return Err(format!("Assignment {id}: reviewed project or task identity differs from XER, or the review names a resource for an assignment by role."));
            }
            let role = text(&row.role_id, "TASKRSRC role")?;
            if !demands.insert((task, role)) {
                return Err(format!("Assignment {id}: multiple role-only rows for the same task and role."));
            }
            if lenient {
                continue;
            }
            let activity = activities.get(mapping.target_activity_id.as_str()).ok_or("Destination Activity ID is missing.")?;
            assignments.push(review_role_demand(id, row, &map, &role_review, activity)?);
            continue;
        }
        let resource_id = text(&row.rsrc_id, "TASKRSRC resource")?;
        if text(&row.proj_id, "TASKRSRC project")? != map.source_project_id || task != mapping.source_task_id
            || resource_id != mapping.source_resource_id
            || report.identity_maps["TASK"].get(task) != Some(&mapping.target_activity_id)
        {
            return Err(format!("Assignment {id}: reviewed project, task or resource identity differs from XER."));
        }
        if !used.insert((task, resource_id)) {
            let twice = show.then(|| {
                let target = map.resources.get(resource_id).map(|m| m.target_resource_id.as_str());
                assignments.iter_mut().find(|a: &&mut ReviewedAssignment| a.source_task_id == *task && a.target.as_ref().map(|t| t.resource_id.as_str()) == target)
            }).flatten();
            if let Some(first) = twice.and_then(|a| a.target.as_mut()) {
                let more = |cell: &Cell<DecimalText>| if blank(cell) { Ok("0".to_owned()) } else { decimal(cell, "Units").map(str::to_owned) };
                let (Ok(planned), Ok(remaining), Ok(regular)) = (more(&row.target_qty), more(&row.remain_qty), more(&row.act_reg_qty)) else { continue };
                first.planned_units_hours = costs::sum(&first.planned_units_hours, &planned)?;
                first.remaining_units_hours = costs::sum(&first.remaining_units_hours, &remaining)?;
                if let Some(actual) = &mut first.actual_units_hours { *actual = costs::sum(actual, &regular)?; }
                (first.fixed_units_per_hour, first.remaining_units_per_hour) = (None, None);
                continue;
            }
            return Err(format!("Assignment {id}: multiple rows for the same task and resource."));
        }
        let activity = activities.get(mapping.target_activity_id.as_str()).ok_or("Destination Activity ID is missing.")?;
        let resource = by_resource.get(resource_id).ok_or("Assignment resource is missing.")?;
        let role = if lenient {
            None
        } else if blank(&row.role_id) {
            if row.unknown_columns.get("skill_level").is_some_and(|v| !v.is_empty()) {
                return Err(format!("Assignment {id}: a proficiency without a role has no SAM destination."));
            }
            None
        } else {
            Some(role_link(id, row, resource_id, &map, &role_review)?)
        };
        let rd_window = rd_import_window(doc, &import_data_date, activity, resource.target.calendar_id.as_deref(), row);
        let base_kept = rd_base_kept(doc, activity, resource.target.calendar_id.as_deref());
        let mut reviewed = match review_assignment(id, row, resource, activity, role, store.is_none(), lenient, rd_window, link_budget, base_kept, show) {
            Ok(reviewed) => reviewed,
            Err(error) if lenient => {
                skipped.push(error);
                continue;
            }
            // Schedule: an assignment of a Task Dependent activity moves no date; one the copy would refuse is typed as in a
            // Task Dependent project, or skipped.
            Err(_) if store.is_none() && activity.activity_type != "resource_dependent" => {
                match review_assignment(id, row, resource, activity, None, true, true, None, link_budget, false, show) {
                    Ok(reviewed) => assignments.push(reviewed),
                    Err(error) => skipped.push(error),
                }
                continue;
            }
            Err(error) => return Err(error),
        };
        if lenient {
            assignments.push(reviewed);
            continue;
        }
        if let Some(curve) = row.unknown_columns.get("curv_id").filter(|v| !v.is_empty()) {
            if reviewed.target.is_none() || !curve_review.contains_key(curve.as_str()) {
                return Err(format!("Assignment {id}: curve {curve} is not an admitted curve, or the assignment is not hours of a Labor or Nonlabor resource."));
            }
            reviewed.source_curve_id = Some(curve.clone());
        }
        assignments.push(reviewed);
    }
    // Schedule types only what the project's assignments use; an unused resource stays in the retained file. The reviewed copy
    // types every resource its mapping names, assigned or not (nightgaps: The standard import brings every resource of the file; the
    // mapping already holds each one's reviewed target, rates and unit, so a resource-only row needs no separate directory import).
    let mut destination = doc.clone();
    destination.source_xer = None;
    destination.original_source_xer = None;
    destination.interproject_relationships.clear();
    if store.is_none() {
        // Schedule takes only the typed assignments and resources from this document. Its relationships stay with the
        // imported project, where the standard parallel links and relationship loops are kept (real-expressway, real-cca).
        destination.input.relationships.clear();
    }
    destination.input.project.id.clone_from(&map.destination_id);
    destination.settings.default_project.clone_from(&map.destination_id);
    destination.settings.origin = crate::compat_conversion::RESOURCE_COPY_ORIGIN.into();
    destination.name.clone_from(&map.destination_name);
    // The standard behaviour keeps the root WBS name as the Project Name; the copy renames both, as Project Details does, so the copy
    // exports to XER without a separate rename.
    if let Some(root) = destination.input.wbs.iter().find(|w| w.parent.is_none()) {
        destination.wbs_names.insert(root.id.clone(), map.destination_name.clone());
    }
    destination.resource_directory = resources.iter().map(|r| r.target.clone()).collect();
    // A file may give a crew a calendar its project owns (a course file, 24 Dec 2026). SAM keeps resources on shared calendars, so a
    // copy is refused, but a calculation of the file as it is must not lose its resources for that: Level Resources ran without
    // any and said nothing. Here, and nowhere else, such a calendar counts as a shared one.
    if store.is_none() {
        let worked: BTreeSet<String> = destination.resource_directory.iter().filter_map(|r| r.calendar_id.clone()).collect();
        for calendar in std::iter::once(&mut destination.input.calendar).chain(destination.input.additional_calendars.iter_mut()) {
            if calendar.calendar_type == Some(sam_domain::calendars::CalendarType::Project) && worked.contains(&calendar.id) {
                calendar.calendar_type = None;
            }
        }
    }
    let mut material_details = details;
    material_details.extend(assignments.iter().filter_map(|a| a.target_material.clone()));
    let mut role_details = role_review.records;
    for ((source_resource, source_role), proficiency) in &role_review.links {
        let resource = by_resource.get(source_resource.as_str())
.ok_or_else(|| format!("Role link names resource {source_resource}, which is not in the reviewed copy."))?;
        role_details.push(Record::Qualification {
            resource_id: resource.target.id.clone(),
            role_id: map.roles[source_role].target_role_id.clone(),
            proficiency: proficiency.clone(),
        });
    }
    role_details.extend(role_review.primary);
    role_details.extend(assignments.iter().filter_map(|a| a.target_role.clone()));
    // A role assignment whose resource has no RSRCROLE row for the role (refusefix F3: The standard behaviour accepts it) gets the qualification
    // the assignment itself states, so SAM's rule "the resource is qualified for the role" holds without refusing the file.
    let missing: Vec<Record> = role_details.iter().filter_map(|record| match record {
        Record::RoleAssignment { role_id, resource_id, minimum_proficiency, .. }
            if !role_details.iter().any(|r| matches!(r, Record::Qualification { resource_id: q, role_id: l, .. } if q == resource_id && l == role_id)) =>
            Some(Record::Qualification { resource_id: resource_id.clone(), role_id: role_id.clone(), proficiency: minimum_proficiency.clone() }),
        _ => None,
    }).collect();
    let mut generated: Vec<(String, String)> = Vec::new();
    for record in missing {
        let duplicate = role_details.iter().any(|r| matches!((r, &record), (
            Record::Qualification { resource_id: a, role_id: b, .. }, Record::Qualification { resource_id: c, role_id: d, .. }) if a == c && b == d));
        if !duplicate {
            if let Record::Qualification { resource_id, role_id, .. } = &record {
                generated.push((resource_id.clone(), role_id.clone()));
            }
            role_details.push(record);
        }
    }
    let mut role_notes = role_review.notes.clone();
    if let Some((resource_id, role_id)) = generated.first() {
        role_notes.push(format!(
            "RSRCROLE: {} role assignment(s) name a resource with no resource-role row for that role; the copy records the resource as qualified for the role at the assignment's own proficiency (a blank one as Skilled), for example {resource_id} for {role_id}. The file itself does not say the resource is qualified.",
            generated.len()
));
    }
    let curve_details: Vec<Record> = curve_review.values().map(|c| Record::Curve {
        id: c.target_curve_id.clone(), name: c.name.clone(), weights: c.weights.clone(),
    }).collect();
    destination.resource_details = curve_details.iter().chain(&shift_details).chain(&material_details).chain(&role_details)
.map(|record| serde_json::to_value(record).map_err(crate::error)).collect::<Result<_>>()?;
    let mut target_activities: BTreeMap<_, _> = destination.input.activities.iter_mut().map(|r| (r.id.clone(), r)).collect();
    for assignment in &assignments {
        if let Some(target) = &assignment.target {
            let activity = target_activities.get_mut(&assignment.target_activity_id).ok_or("Destination Activity ID is missing.")?;
            activity.resources.push(serde_json::to_value(target).map_err(crate::error)?);
        }
    }
    // An assignment that follows a curve is bound to the document it was admitted into (the basis hash of
    // the same schedule inputs, settings and resource directory every curve edit uses).
    if assignments.iter().any(|a| a.source_curve_id.is_some()) {
        let basis = sam_engine::resource_distribution_basis(&destination).map_err(|e| format!("Curve basis: {e}"))?;
        for assignment in &assignments {
            let (Some(curve), Some(target)) = (&assignment.source_curve_id, &assignment.target) else { continue };
            let curve = &curve_review[curve.as_str()];
            let activity = destination.input.activities.iter_mut().find(|a| a.id == assignment.target_activity_id).ok_or("Destination Activity ID is missing.")?;
            let slot = activity.resources.iter_mut().find(|v| v["resource_id"] == target.resource_id.as_str())
.ok_or("The curve's assignment is missing from the destination.")?;
            let mut row = ResourceAssignment::read(slot)?;
            row.distribution = Some(sam_domain::resource_distribution::AssignmentDistribution::Curve {
                basis_sha256: basis.clone(), curve_id: curve.target_curve_id.clone(),
                curve_name: curve.name.clone(), weights: curve.weights.clone(),
            });
            row.validate_units()?;
            *slot = serde_json::to_value(row).map_err(crate::error)?;
        }
    }
    sam_domain::resource_details::validate(&destination)
.map_err(|error| format!("The reviewed roles are not valid in SAM: {error}"))?;
    // xchgacct: the copy's cost accounts and every acct_id link the copy can hold.
    let mut cost_account_notes = account_review.notes.clone();
    if store.is_some() && !lenient {
        destination.cost_accounts = account_review.project_accounts().iter()
.map(|a| serde_json::to_value(a).map_err(crate::error)).collect::<Result<_>>()?;
        let source_accounts: BTreeMap<String, String> = projection.assignments.iter()
.filter_map(|r| match &r.taskrsrc_id {
                Cell::Value(id) => Some((id.clone(), r.unknown_columns.get("acct_id").cloned().unwrap_or_default())),
                _ => None,
            })
.collect();
        let mut links = Vec::new();
        for a in &assignments {
            let Some(acct) = source_accounts.get(&a.source_assignment_id) else { continue };
            let what = format!("Assignment {}", a.source_assignment_id);
            let Some(account_id) = accounts::link(&account_review, acct, &what, &mut cost_account_notes) else { continue };
            let resource = a.target.as_ref().map(|t| t.resource_id.clone()).or_else(|| match &a.target_material {
                Some(Record::MaterialAssignment { resource_id, .. }) => Some(resource_id.clone()),
                _ => None,
            });
            match resource {
                Some(resource_id) => links.push(serde_json::to_value(sam_domain::resource_cost_accounts::Link {
                    kind: sam_domain::resource_cost_accounts::Kind::Local,
                    activity_id: a.target_activity_id.clone(),
                    resource_id,
                    account_id,
                }).map_err(crate::error)?),
                None => cost_account_notes.push(format!(
                    "{what}: an assignment by role keeps no cost account in SAM (SAM holds cost accounts on resource assignments); its cost account {account_id} stays in the original project's XER."
)),
            }
        }
        destination.resource_cost_accounts = links;
        // PROJECT acct_id: the project's default cost account (the standard Defaults tab), the account a new expense takes.
        if let Ok(table) = xer.table("PROJECT") {
            let row = table.rows.iter().find(|r| column(table, r, "proj_id") == Some(map.source_project_id.as_str()));
            if let Some(acct) = row.and_then(|r| column(table, r, "acct_id")).filter(|v| !v.trim().is_empty()) {
                if let Some(id) = accounts::link(&account_review, acct, "The project's default cost account", &mut cost_account_notes) {
                    let mut record = destination.project_record.clone().unwrap_or_default();
                    record.defaults.cost_account_id = Some(id);
                    destination.project_record = Some(record);
                }
            }
        }
        // PROJCOST: the copy admits no expenses (they stay in the original project); their accounts are in the copy.
        if let Ok(table) = xer.table("PROJCOST") {
            let expenses = table.rows.iter().filter(|r| column(table, r, "proj_id") == Some(map.source_project_id.as_str())).count();
            if expenses > 0 {
                cost_account_notes.push(format!(
                    "PROJCOST: the project's {expenses} expense(s) stay in the original project and its XER (the reviewed copy admits no expenses); the cost accounts they name are in the copy."
));
            }
        }
        sam_domain::resource_cost_accounts::validate(&destination)
.map_err(|error| format!("The reviewed cost accounts are not valid in SAM: {error}"))?;
    }
    let mut finance_records = Vec::new();
    if !lenient && period_admission::present(&xer) {
        let mut admitted_assignments = BTreeMap::new();
        for assignment in &assignments {
            let Some(target) = &assignment.target else { continue };
            let currency = resources.iter().find(|r| r.target.id == target.resource_id)
.and_then(|r| currencies.get(r.source_currency_id.as_str()))
.ok_or("Financial periods: an admitted assignment's currency is not in CURRTYPE.")?;
            admitted_assignments.insert(assignment.source_assignment_id.clone(), period_admission::AdmittedAssignment {
                activity_id: assignment.target_activity_id.clone(), resource_id: target.resource_id.clone(),
                currency: (*currency).to_string(),
            });
        }
        let admitted = period_admission::admit(&xer, &map.source_project_id, &destination.input.project.data_date,
            &destination.finance, &admitted_assignments)?;
        destination.finance.extend(admitted.records.iter().cloned());
        sam_domain::finance::validate(&destination)
.map_err(|error| format!("The financial periods are not valid in SAM: {error}"))?;
        finance_records = admitted.records;
    }
    // FIN-BUDGET-3: budgets, the budget change log, funding and spending and benefit plans.
    let mut budget_notes = Vec::new();
    if !lenient && budget_admission::present(&xer) {
        let admitted = budget_admission::admit(&xer, &map.source_project_id, &destination, &currencies)?;
        destination.finance.extend(admitted.records.iter().cloned());
        sam_domain::finance::validate(&destination)
.map_err(|error| format!("The budgets are not valid in SAM: {error}"))?;
        finance_records.extend(admitted.records);
        budget_notes = admitted.notes;
    }
    let mut destination = Session::new(destination)?;
    match crate::leveling_group::retained_options(doc) {
        Ok(options) => destination.state.leveling_options = Some(options),
        Err(_) => destination.state.requires_leveling_options_review = true,
    }
    crate::require_local_assignment_calculation(destination.document())?;
    Ok((Plan {
        kind: "sam_reviewed_xer_resource_copy_v1",
        source_project: project.clone(),
        source_state_sha256: match store {
            Some(store) => sha256(store.revision_payload(project, map.source_revision)?.as_bytes()),
            None => String::new(),
        },
        map,
        resources,
        assignments,
        material_details,
        shift_details,
        roles: role_review.reviewed,
        role_details,
        curves: curve_review.into_values().collect(),
        finance_records,
        budget_notes,
        leveling_selection,
        source_archived_tables: report.archived_tables,
        source_archived_columns: report.archived_columns,
        workspace_cost_accounts_added: account_review.workspace_added.iter().map(|a| a.id.clone()).collect(),
        workspace_cost_accounts: account_review.workspace_added,
        cost_accounts: account_review.accounts,
        cost_account_notes,
        role_notes,
        note: "The new project has editable schedule inputs and the reviewed Labor rows. Other source data, source dates and history remain available from the original project and XER.",
        skipped,
    }, destination))
}

/// assignments 7100 and 7101 have blank price type, price source and date rollup; the standard export shows COST_PER_QTY,
/// ST_Rsrc and Y). A column that is missing altogether, or an invalid cell, still has no value.
fn text_or<'a>(cell: &'a Cell<String>, label: &str, default: &'static str) -> Result<&'a str> {
    match cell {
        Cell::Empty => Ok(default),
        Cell::Value(value) if value.trim().is_empty() => Ok(default),
        _ => text(cell, label),
    }
}

fn text<'a>(cell: &'a Cell<String>, label: &str) -> Result<&'a str> {
    match cell {
        Cell::Value(value) => Ok(value),
        _ => Err(format!("{label} must have an explicit source value.")),
    }
}

fn decimal<'a>(cell: &'a Cell<DecimalText>, label: &str) -> Result<&'a str> {
    match cell {
        Cell::Value(value) => {
            costs::decimal(value.as_str())?;
            Ok(value.as_str())
        }
        _ => Err(format!("{label} must have an explicit exact decimal.")),
    }
}

/// Exact decimal text with up to 38 fractional places (a Units/Time as expected), checked by the wide exact reader
/// `costs::difference` uses, and kept as given.
fn wide_decimal<'a>(cell: &'a Cell<DecimalText>, label: &str) -> Result<&'a str> {
    match cell {
        Cell::Value(value) => {
            costs::difference(value.as_str(), "0")?;
            Ok(value.as_str())
        }
        _ => Err(format!("{label} must have an explicit exact decimal.")),
    }
}

fn blank<T>(cell: &Cell<T>) -> bool {
    matches!(cell, Cell::Missing | Cell::Empty)
}

fn zero_or_blank(cell: &Cell<DecimalText>) -> bool {
    blank(cell) || decimal(cell, "Optional decimal").is_ok_and(sam_domain::assignments::zero_hours)
}

fn same_amount(left: &str, right: &str) -> Result<bool> {
    Ok(costs::decimal(left)? == costs::decimal(right)?)
}

/// the same cost. The standard behaviour accepts a file whose generator rounded the cost to two places (3.25 h x 1.5 x 105 = 511.875 stated as
/// 511.88) and recomputes the exact figure, so SAM compares money to the half cent and keeps its own computed value.
fn same_money(left: &str, right: &str) -> Result<bool> {
    let gap = costs::difference(left, right)?;
    let (n, scale) = costs::decimal(gap.trim_start_matches('-'))?;
    Ok(n.checked_mul(200).zip(10u128.checked_pow(scale)).is_some_and(|(n, one)| n <= one))
}

fn date(value: &str) -> Result<chrono::NaiveDateTime> {
    chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.ok().filter(|date| date.format("%Y-%m-%d %H:%M").to_string() == value)
.ok_or_else(|| format!("Unsupported source date {value:?}."))
}

fn currency_codes(xer: &XerDocument) -> Result<BTreeMap<&str, &str>> {
    // A file without a currency dictionary (SAM's own export of a project with no resources) has no currency to read:
    // adopting it types nothing priced, and a row that names a currency still fails at its lookup.
    let Ok(table) = xer.table("CURRTYPE") else { return Ok(BTreeMap::new()) };
    let id = table.field("curr_id")?;
    let code = table.field("curr_short_name")?;
    let mut currencies = BTreeMap::new();
    for row in &table.rows {
        if row[id].is_empty() || currencies.insert(row[id].as_str(), row[code].as_str()).is_some() {
            return Err("CURRTYPE has an empty or duplicate currency identity.".into());
        }
    }
    Ok(currencies)
}

struct SourceUnit<'a> {
    abbrev: &'a str,
    name: &'a str,
}

fn unit_rows(xer: &XerDocument) -> Result<BTreeMap<&str, SourceUnit<'_>>> {
    let mut units = BTreeMap::new();
    let Ok(table) = xer.table("UMEASURE") else { return Ok(units) };
    let (id, abbrev, name) = (table.field("unit_id")?, table.field("unit_abbrev")?, table.field("unit_name")?);
    for row in &table.rows {
        if row[id].is_empty()
            || units.insert(row[id].as_str(), SourceUnit { abbrev: &row[abbrev], name: &row[name] }).is_some()
        {
            return Err("UMEASURE has an empty or duplicate unit identity.".into());
        }
    }
    Ok(units)
}

/// An effective time in SAM's text form, exact to the minute: The standard behaviour writes the minute of the import for a rate that had no
/// date (fz-s3133896: "2026-11-24 03:48") and holds that minute, so it is kept (review F34-1; flooring it to the hour
/// priced the resource up to 59 minutes early and exported the floored time).
fn whole_hour(value: &str) -> Result<String> {
    Ok(date(value)?.format("%Y-%m-%d %H:%M").to_string())
}

fn review_resource(
    row: &ResourceRecord, own_rates: &[&ResourceRateRecord], mapping: &ResourceMapping,
    calendars: &BTreeMap<String, String>, currencies: &BTreeMap<&str, &str>,
    units: &BTreeMap<&str, SourceUnit<'_>>, data_date: &str, start: &str,
    shifts: &BTreeMap<&str, SourceShift<'_>>,
) -> Result<(ReviewedResource, Vec<Record>)> {
    let id = text(&row.rsrc_id, "RSRC identity")?;
    let kind = match text(&row.rsrc_type, "RSRC type")? {
        "RT_Labor" => ResourceType::Labor,
        "RT_Equip" => ResourceType::Nonlabor,
        "RT_Mat" => ResourceType::Material,
        other => return Err(format!("Resource {id}: resource type {other:?} is outside the Labor, Nonlabor and Material profile.")),
    };
    let material = kind == ResourceType::Material;
    if (material == blank(&row.unit_id))
        || row.unknown_columns.get("ot_flag").is_some_and(|v| !v.is_empty() && v != "N" && v != "Y")
        || row.unknown_columns.get("cost_qty_type").is_none_or(|v| v != "QT_Hour")
    {
        return Err(format!("Resource {id}: expected hourly base rates. A unit of measure belongs to Material only, and a Material resource must have one."));
    }
    // SHIFTS-2: a shifted resource's rates are one RSRCRATE row per shift period per effective date.
    let shift = if blank(&row.shift_id) {
        if own_rates.iter().any(|rate| !blank(&rate.shift_period_id)) {
            return Err(format!("Resource {id}: its rates name shift periods but the resource has no shift."));
        }
        if mapping.target_shift_id.is_some() {
            return Err(format!("Resource {id}: a target shift is mapped but the resource has no shift."));
        }
        None
    } else {
        let source = text(&row.shift_id, "RSRC shift")?;
        if material {
            return Err(format!("Resource {id}: a Material resource cannot carry a shift."));
        }
        let catalog = shifts.get(source).ok_or_else(|| format!("Resource {id}: its shift {source} is not in SHIFT."))?;
        if catalog.periods.is_empty() || catalog.periods.windows(2).any(|w| w[0].1 == w[1].1) {
            return Err(format!("Shift {source}: it needs at least one period, each with its own start hour."));
        }
        let target = mapping.target_shift_id.as_deref()
.ok_or_else(|| format!("Resource {id}: name the SAM shift ID for its shift {source} in target_shift_id."))?;
        identity(target)?;
        Some((source, catalog, target))
    };
    // ignores them for its limits (the standard behaviour 25.x help, Define resource shifts: "Limits defined outside the boundaries of the
    // shift definition are ignored"). R12 captures (the 25.12 release, development): hds-shift-shift-rates keeps its blank-period
    // 1/h row beside 1/h morning and 0.5/h afternoon rows and reports all four 0.94/h crew activities as ones it
    // cannot level; hds-shift-target's crew has only a blank-period 1/h row and levels nothing ("Activities that
    // cannot be leveled 0"), as for a resource without a limit. So the period rows are the shift's rates; a shifted
    // resource with none is typed without its shift and without Max Units/Time (its own rows still price it), which
    // leveling leaves unlimited. The rows set aside still count in the reviewed rate identities.
    let all_rate_ids: Vec<&str> = own_rates.iter().map(|rate| text(&rate.rsrc_rate_id, "RSRCRATE identity")).collect::<Result<_>>()?;
    let (shift, own_rates, unlimited): (_, Vec<&ResourceRateRecord>, bool) = match shift {
        Some(shifted) if own_rates.iter().any(|rate| !blank(&rate.shift_period_id)) =>
            (Some(shifted), own_rates.iter().copied().filter(|rate| !blank(&rate.shift_period_id)).collect(), false),
        Some(_) => (None, own_rates.to_vec(), true),
        None => (None, own_rates.to_vec(), false),
    };
    let mut ordered: Vec<&ResourceRateRecord> = own_rates.clone();
    // A rate without an effective date is the earliest (below).
    ordered.sort_by(|a, b| match (&a.start_date, &b.start_date) {
        (Cell::Value(a), Cell::Value(b)) => a.cmp(b),
        (Cell::Value(_), _) => std::cmp::Ordering::Greater,
        (_, Cell::Value(_)) => std::cmp::Ordering::Less,
        _ => std::cmp::Ordering::Equal,
    });
    // Shifted: by effective date, then by period start hour; `periods` holds each row's period start.
    let mut periods: Vec<u8> = Vec::new();
    if let Some((source, catalog, _)) = shift {
        let mut keyed = Vec::with_capacity(ordered.len());
        for rate in &ordered {
            let period = text(&rate.shift_period_id, "RSRCRATE shift period")?;
            let hour = catalog.periods.iter().find(|p| p.0 == period).map(|p| p.1)
.ok_or_else(|| format!("Resource {id}: rate shift period {period} is not a period of shift {source}."))?;
            keyed.push((hour, *rate));
        }
        // A row without an effective date is the earliest.
        keyed.sort_by(|a, b| {
            let when = |r: &ResourceRateRecord| match &r.start_date { Cell::Value(v) => Some(v.clone()), _ => None };
            when(a.1).cmp(&when(b.1)).then(a.0.cmp(&b.0))
        });
        periods = keyed.iter().map(|k| k.0).collect();
        ordered = keyed.into_iter().map(|k| k.1).collect();
    }
    let rate_ids: Vec<&str> = ordered.iter().map(|rate| text(&rate.rsrc_rate_id, "RSRCRATE identity")).collect::<Result<_>>()?;
    let mut named: Vec<&str> = std::iter::once(mapping.source_rate_id.as_str())
.chain(mapping.later_rate_ids.iter().map(String::as_str)).collect();
    named.sort_unstable();
    let mut actual = all_rate_ids;
    actual.sort_unstable();
    if named != actual || rate_ids[0] != mapping.source_rate_id {
        return Err(format!("Resource {id}: the reviewed rate identities differ from the XER; name the earliest rate in source_rate_id (for a shifted resource, the first period of the earliest date) and every other rate in later_rate_ids."));
    }
    let currency_id = text(&row.curr_id, "RSRC currency identity")?;
    if currency_id != mapping.source_currency_id {
        return Err(format!("Resource {id}: reviewed rate or currency identity differs from XER."));
    }
    let currency = *currencies.get(currency_id).ok_or("Resource currency identity is missing from CURRTYPE.")?;
    // A blank RSRCRATE.start_date is read on a resource's single, unshifted rate only, which SAM keeps as one undated
    // price (no price types 2 to 5, checked below). The 25.12 release fills a blank one with the import time and prices every
    // assignment at that rate (receipts x12-resource-dependent-02 and -04, speed-lab-20261121; both projects start
    // after the import, so a project already under way at import time is unverified). Several rates, a shift or other
    // price types still need explicit effective dates.
    // fuzzfix1 (6 reffuzz2 files): the one blank rate that also prices types 2 to 5 is read like the first blank of several
    // (dated from the project's start, `first_blank` below) instead of refused; SAM keeps price types 2 to 5 on dated rates
    // only. Check against the expected result CAPTURE-QUEUE rows 34 to 58 when they land.
    let undated = ordered.len() == 1 && shift.is_none() && blank(&ordered[0].start_date)
        && [&ordered[0].cost_per_qty2, &ordered[0].cost_per_qty3, &ordered[0].cost_per_qty4, &ordered[0].cost_per_qty5]
.into_iter().all(|cell| zero_or_blank(cell));
    // dated Max Units/Time cases): The 25.12 release filled the blank with the import time (70 of 70 such rows in the 36
    // development leveled cases, e.g. 2026-11-22 01:44, before every project's start) and applied that rate up to the
    // next one, so SAM takes it as effective from the project's start (the earlier of its Data Date and Planned
    // Start, on the hour). A project already under way at import time, and a blank later rate, are unverified.
    // A shifted resource: its blank-dated rows are its earliest set of period rates (sorted first
    // above), read the same way; the check below still requires each set to price every period exactly once.
    let first_blank = blank(&ordered[0].start_date) && if shift.is_some() { true } else {
        ordered[1..].iter().all(|rate| !blank(&rate.start_date))
    };
    let earliest = if first_blank {
        use chrono::Timelike;
        let at = date(data_date)?.min(date(start)?);
        let mut at = at.with_minute(0).unwrap_or(at);
        // A resource the Preview merged from same-named records of several projects (fuzzin fz-s6888099: RES1LABOR kept
        // the first project's rates, dated 2027-04-21, while a later project starts 2027-08-09) keeps the blank rate
        // before its first dated rate: The standard blank is the import time, earlier than every dated rate, so the capacity
        // and price tables stay strictly increasing.
        if let Some(Cell::Value(next)) = ordered.iter().map(|rate| &rate.start_date).find(|d| matches!(d, Cell::Value(v) if !v.trim().is_empty())) {
            if let Ok(next) = date(next) && next <= at {
                at = next - chrono::Duration::hours(1);
            }
        }
        at.format("%Y-%m-%d %H:%M").to_string()
    } else {
        String::new()
    };
    let mut effective_times = Vec::with_capacity(ordered.len());
    for rate in &ordered {
        effective_times.push(if undated { "" } else if first_blank && blank(&rate.start_date) { earliest.as_str() } else {
            text(&rate.start_date, "RSRCRATE effective date")?
        });
    }
    if let Some((source, catalog, _)) = shift {
        // Every effective time prices every period of the shift exactly once (the standard behaviour keeps one row per period per date).
        let n = catalog.periods.len();
        let expected: Vec<u8> = catalog.periods.iter().map(|p| p.1).collect();
        if ordered.len() % n != 0
            || effective_times.chunks(n).zip(periods.chunks(n))
.any(|(times, hours)| times.iter().any(|t| *t != times[0]) || hours != expected.as_slice())
            || effective_times.chunks(n).collect::<Vec<_>>().windows(2).any(|pair| pair[0][0] == pair[1][0])
        {
            return Err(format!("Resource {id}: each effective date must price every period of shift {source} exactly once."));
        }
    } else if effective_times.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(format!("Resource {id}: two rates have the same effective time."));
    }
    let effective = effective_times[0];
    if !undated && date(effective)? > date(data_date)?.min(date(start)?) {
        return Err(format!("Resource {id}: the earliest rate must already be effective at project start and Data Date."));
    }
    let mut amounts = Vec::with_capacity(ordered.len());
    for rate in &ordered {
        let price = Money { currency: currency.into(), amount: decimal(&rate.cost_per_qty, "Base resource price")?.into() };
        price.validate()?;
        amounts.push(price);
    }
    // Price types 2 to 5 per rate row; 0 or blank is unpriced (SAM keeps no zero price here), and trailing unpriced types drop.
    let other_prices: Vec<Vec<Option<Money>>> = ordered.iter().map(|rate| {
        let mut others = Vec::new();
        for cell in [&rate.cost_per_qty2, &rate.cost_per_qty3, &rate.cost_per_qty4, &rate.cost_per_qty5] {
            if zero_or_blank(cell) {
                others.push(None);
            } else {
                let price = Money { currency: currency.into(), amount: decimal(cell, "Resource price type 2 to 5")?.into() };
                price.validate()?;
                others.push(Some(price));
            }
        }
        while others.last().is_some_and(Option::is_none) {
            others.pop();
        }
        Ok(others)
    }).collect::<Result<_>>()?;
    if undated && !other_prices[0].is_empty() {
        return Err(format!("Resource {id}: its rate has no effective date and prices types 2 to 5; give the rate an explicit effective date in the source file."));
    }
    let overtime_factor = if row.unknown_columns.get("ot_flag").is_some_and(|v| v == "Y") && !zero_or_blank(&row.ot_factor) {
        Some(decimal(&row.ot_factor, "Overtime factor")?.to_owned())
    } else {
        None
    };
    // A shifted resource whose rows all lie outside its shift has no limit levels against (R12 hds-shift-target).
    let capacities: Vec<Option<String>> = ordered.iter().map(|rate| if unlimited || blank(&rate.max_qty_per_hr) { Ok(None) }
        else { decimal(&rate.max_qty_per_hr, "Resource capacity").map(|v| Some(v.to_owned())) }).collect::<Result<_>>()?;
    let calendar_id = if blank(&row.clndr_id) { None } else {
        let id = text(&row.clndr_id, "RSRC calendar")?;
        Some(calendars.get(id).ok_or("Resource calendar is not available in the projected schedule.")?.clone())
    };
    // RSRC email_addr, employee_code, office_phone and rsrc_title_name: the General tab's contact fields.
    let contact = {
        let column = |name: &str| row.unknown_columns.get(name).map(|v| v.trim().to_owned()).unwrap_or_default();
        let contact = sam_domain::workspace::ResourceContact {
            employee_id: column("employee_code"), title: column("rsrc_title_name"),
            email: column("email_addr"), office_phone: column("office_phone"),
        };
        contact.validate().map_err(|e| format!("Resource {id}: {e}"))?;
        (!contact.is_empty()).then_some(contact)
    };
    let mut target = LocalResource {
        contact,
        active: match row.unknown_columns.get("active_flag").map(String::as_str) {
            Some("Y") => Some(true),
            Some("N") => Some(false),
            _ => return Err(format!("Resource {id}: RSRC.active_flag must be Y or N.")),
        },
        dated_capacities: vec![],
        id: mapping.target_resource_id.clone(),
        name: text(&row.rsrc_name, "RSRC name")?.into(),
        resource_type: kind,
        flat_price_per_hour: None,
        dated_prices: Vec::new(),
        mspdi_rates: None,
        overtime_factor,
        shift: None,
        // The resource hierarchy (B29): the parent's reviewed destination ID is filled in once every resource of
        // the copy is mapped (`map_parents`).
        parent_id: None,
        capacity_units_per_hour: None,
        calendar_id,
        // RSRC.rsrc_notes stays in the retained source; the copy does not read it (X11 adds MPX resource notes only).
        notes: None,
    };
    let mut details = Vec::new();
    let mut source_unit = None;
    let mut material_price = None;
    if material {
        if ordered.len() > 1 {
            return Err(format!("Resource {id}: Material resources have one price per unit; several effective rates are not admitted for Material."));
        }
        // The standard behaviour gives a Material no calendar and no Max Units/Time to schedule or level by; the columns the standard behaviour writes for it stay in the
        // retained file and the copy holds none.
        target.calendar_id = None;
        let source_id = text(&row.unit_id, "RSRC unit of measure")?;
        if mapping.source_unit_id.as_deref() != Some(source_id) {
            return Err(format!("Resource {id}: the reviewed unit of measure differs from the XER (source_unit_id {source_id})."));
        }
        let target_unit = mapping.target_unit_id.as_deref().ok_or_else(|| format!("Resource {id}: name the SAM unit ID in target_unit_id."))?;
        project_identity(target_unit)?;
        let unit = units.get(source_id).ok_or_else(|| format!("Resource {id}: unit of measure {source_id} is missing from UMEASURE."))?;
        source_unit = Some(ReviewedUnit {
            source_unit_id: source_id.into(), source_unit_abbrev: unit.abbrev.into(),
            source_unit_name: unit.name.into(), target_unit_id: target_unit.into(),
        });
        material_price = Some(amounts[0].clone());
        details.push(Record::Material {
            resource_id: target.id.clone(), base_unit: target_unit.into(),
            units: Vec::new(), price_per_base_unit: Some(amounts[0].clone()),
        });
    } else if let Some((_, _, target_shift)) = shift {
        if mapping.source_unit_id.is_some() || mapping.target_unit_id.is_some() {
            return Err(format!("Resource {id}: a unit of measure is mapped but this resource is not Material."));
        }
        // SHIFTS-2: each rate row prices one period at one date, with that period's Max Units/Time.
        target.shift = Some(sam_domain::shifts::ResourceShift {
            shift_id: target_shift.into(),
            rates: effective_times.iter().enumerate().map(|(i, effective)| Ok(sam_domain::shifts::ShiftRate {
                effective: whole_hour(effective)?,
                period_start: periods[i],
                price_per_hour: amounts[i].clone(),
                other_prices: other_prices[i].clone(),
                max_units_per_hour: capacities[i].clone(),
            })).collect::<Result<_>>()?,
        });
    } else {
        if mapping.source_unit_id.is_some() || mapping.target_unit_id.is_some() {
            return Err(format!("Resource {id}: a unit of measure is mapped but this resource is not Material."));
        }
        if capacities.windows(2).all(|pair| pair[0] == pair[1]) {
            target.capacity_units_per_hour = capacities[0].clone();
        } else if capacities.iter().all(Option::is_some) {
            target.dated_capacities = effective_times.iter().zip(&capacities).map(|(effective, units)| Ok(sam_domain::resource_usage::DatedCapacity {
                effective: whole_hour(effective)?,
                units_per_hour: units.clone().unwrap_or_default(),
            })).collect::<Result<_>>()?;
        } else {
            return Err(format!("Resource {id}: rates with differing capacity must all state a capacity."));
        }
        if ordered.len() == 1 && other_prices[0].is_empty() {
            target.flat_price_per_hour = Some(amounts[0].clone());
        } else {
            // Max Units/Time stays on the rate rows when the capacities differ (they are the dated capacity table).
            let max_on_rows = !target.dated_capacities.is_empty();
            target.dated_prices = effective_times.iter().enumerate().map(|(i, effective)| Ok(sam_domain::dated_costs::DatedPrice {
                effective: whole_hour(effective)?,
                price_per_hour: amounts[i].clone(),
                other_prices: other_prices[i].clone(),
                max_units_per_hour: if max_on_rows { capacities[i].clone() } else { None },
            })).collect::<Result<_>>()?;
        }
    }
    let later = rate_ids.iter().zip(&effective_times).skip(1)
.map(|(rate, effective)| ReviewedLaterRate { source_rate_id: (*rate).into(), effective: (*effective).into() })
.collect();
    Ok((ReviewedResource {
        source_resource_id: id.into(),
        source_rate_id: rate_ids[0].into(),
        source_currency_id: currency_id.into(),
        source_rate_effective: effective.into(),
        source_later_rates: later,
        source_unit,
        material_price,
        source_shift: shift.map(|(source, catalog, target)| ReviewedShift {
            source_shift_id: source.into(),
            source_period_ids: catalog.periods.iter().map(|p| p.0.to_owned()).collect(),
            target_shift_id: target.into(),
        }),
        target,
    }, details))
}

struct RoleLink {
    target_role_id: String,
    minimum: Proficiency,
    /// The reviewed role's dated price rows: an assignment whose TASKRSRC price source is ST_Role copies them.
    rates: Vec<sam_domain::dated_costs::DatedPrice>,
}

/// A Task Dependent assignment's own duration (`sam_engine::own_assignment_duration`) on a Not Started activity, the
/// shape the real files hold (real-expressway: every activity Not Started). A started activity's assignments keep the
/// activity's durations, as before: how the standard behaviour holds a started assignment's own duration is unverified.
fn own_duration(activity: &sam_domain::schedule::Activity, units: &str, rate: &str, hours: sam_domain::schedule::Hours)
    -> Result<Option<sam_domain::schedule::Hours>> {
    if activity.status != "not_started" {
        return Ok(None);
    }
    sam_engine::own_assignment_duration(units, rate, hours)
}

/// A resource the Schedule of Task Dependent activities types by ID, name and type only (`build`'s lenient mode),
/// because the copy would refuse its rates, unit or calendar (real-expressway: Material resources with a calendar or
/// no unit of measure; real-hotel: resources with no RSRCRATE row). Nothing is priced.
/// `calendars` maps the file's calendar IDs to the project's: a resource without a rate row still works its own calendar
/// calendar stood in and the standard resource-calendar placement could not be followed).
fn minimal_resource(row: &ResourceRecord, mapping: &ResourceMapping, calendars: &BTreeMap<String, String>) -> Result<ReviewedResource> {
    let id = text(&row.rsrc_id, "RSRC identity")?;
    let resource_type = match text(&row.rsrc_type, "RSRC type")? {
        "RT_Labor" => ResourceType::Labor,
        "RT_Equip" => ResourceType::Nonlabor,
        "RT_Mat" => ResourceType::Material,
        other => return Err(format!("Resource {id}: resource type {other:?} is outside the Labor, Nonlabor and Material profile.")),
    };
    Ok(ReviewedResource {
        source_resource_id: id.into(),
        source_rate_id: mapping.source_rate_id.clone(),
        source_currency_id: mapping.source_currency_id.clone(),
        source_rate_effective: String::new(),
        source_later_rates: Vec::new(),
        source_unit: None,
        material_price: None,
        source_shift: None,
        target: LocalResource {
            contact: None, active: None, dated_capacities: vec![], capacity_units_per_hour: None, flat_price_per_hour: None,
            dated_prices: Vec::new(), mspdi_rates: None, overtime_factor: None, shift: None, parent_id: None,
            id: mapping.target_resource_id.clone(),
            name: match &row.rsrc_name { Cell::Value(name) if !name.trim().is_empty() => name.clone(), _ => mapping.target_resource_id.clone() },
            resource_type, notes: None,
            // A Material resource has no calendar in the standard behaviour (real-expressway writes one on RSRC rows but the standard behaviour places by the activity calendar).
            calendar_id: match &row.clndr_id { Cell::Value(id) if !id.trim().is_empty() && resource_type != ResourceType::Material => calendars.get(id.trim()).cloned(), _ => None },
        },
    })
}

/// `schedule` is true for the imported project's own Schedule (`schedule_projection`), which also types each Material
/// row of a Task Dependent activity as `schedule_material` for its TASKRSRC results.
/// Rdwin: the working minutes of the assignment's resource calendar in the window the standard behaviour derives a Not Started
/// Resource Dependent assignment's Units/Time over when it imports the file: from the import's data date to the data date plus
/// the activity's remaining duration counted on the activity's calendar, less the assignment's lag (the window
/// `resource_dependent::data_date_lengths` places Fixed Units rows by). None when it cannot be worked out (the file's rate stands).
/// Run8-lev: whether a Not Started Resource Dependent activity's assignment is on the Global calendar its activity's Project
/// calendar is based on (`rd_import_window` keeps the file's Units/Time for it).
fn rd_base_kept(doc: &sam_domain::workspace::ProjectDocument, activity: &sam_domain::schedule::Activity, resource_calendar: Option<&str>) -> bool {
    activity.activity_type == "resource_dependent" && activity.status == "not_started"
        && matches!((resource_calendar, doc.input.calendar_by_id(&activity.calendar).and_then(|c| c.base_calendar_id.as_deref())), (Some(id), Some(base)) if id == base)
}

fn rd_import_window(
    doc: &sam_domain::workspace::ProjectDocument, data_date: &str, activity: &sam_domain::schedule::Activity,
    resource_calendar: Option<&str>, row: &ResourceAssignmentRecord,
) -> Option<i64> {
    if activity.activity_type != "resource_dependent" || activity.status != "not_started" || data_date.trim().is_empty() {
        return None;
    }
    let input = &doc.input;
    // 25.12 fz-s1872545 A1200 and A1360: 30 units over 120 h on Project 5x8, based on Global 5x8 where both crews work, keep
    // 0.25/h; the window counted on the Global calendar, without the project's 16 and 20 Sep holidays, gave 0.2206/h). Over the
    // 397 Link-Budget-on rows of the reffuzz w3 captures this reading matches 384, the window alone 382, and changes no other row.
    if let (Some(id), Some(base)) = (resource_calendar, input.calendar_by_id(&activity.calendar).and_then(|c| c.base_calendar_id.as_deref()))
        && id == base
    {
        return None;
    }
    let resolved = |id: &str| input.calendar_by_id(id).and_then(|c| input.resolved(c).ok());
    let activity_calendar = resolved(&activity.calendar)?;
    // A resource without a calendar of its own works the activity's (engine `resource_dependent::rows`).
    let resource_calendar = match resource_calendar {
        Some(id) => resolved(id)?,
        None => activity_calendar.clone(),
    };
    let remaining = i64::from(activity.remaining_duration_hours.unwrap_or(activity.duration_hours).minutes());
    let (_, end) = sam_exchange::near::started_planned_dates(&activity_calendar, data_date, remaining, true).ok()?;
    let minutes = sam_exchange::near::working_minutes_between(&resource_calendar, data_date, &end?).ok()?;
    let lag = ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter()
.filter_map(|field| row.unknown_columns.get(*field))
.find(|v| !v.is_empty() && !sam_domain::assignments::zero_hours(v))
.map(|text| sam_domain::schedule::Hours::parse(text).map(|h| i64::from(h.minutes())))
.transpose().ok()?
.unwrap_or(0);
    Some(minutes - lag)
}

#[allow(clippy::too_many_arguments)]
fn review_assignment(
    id: &str, row: &ResourceAssignmentRecord, resource: &ReviewedResource, activity: &sam_domain::schedule::Activity,
    role: Option<RoleLink>, schedule: bool, lenient: bool, rd_window: Option<i64>, link_budget: bool, base_kept: bool, show: bool,
) -> Result<ReviewedAssignment> {
    let kind = resource.target.resource_type;
    let expected_type = match kind {
        ResourceType::Labor => "RT_Labor",
        ResourceType::Nonlabor => "RT_Equip",
        ResourceType::Material => "RT_Mat",
    };
    let price_type: u8 = match text_or(&row.rate_type, "TASKRSRC price type", "COST_PER_QTY")? {
        "COST_PER_QTY" => 1,
        "COST_PER_QTY2" => 2,
        "COST_PER_QTY3" => 3,
        "COST_PER_QTY4" => 4,
        "COST_PER_QTY5" => 5,
        _ => 0,
    };
    let assignment_factor = match row.unknown_columns.get("ot_factor") {
        Some(v) if !v.is_empty() && !decimal_zero(v) => {
            costs::decimal(v)?;
            Some(v.clone())
        }
        _ => None,
    };
    // An assignment lag and a resource type unlike the resource's are refused in Schedule too (a lag moves the
    // assignment's dates); the copy's pricing checks below are the copy's only.
    // after the activity and spreads its units over the rest of the activity's duration; no refusal of a file
    // schedules).
    let resource_dependent_activity = activity.activity_type == "resource_dependent";
    let lag_hours = ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter()
.filter_map(|field| row.unknown_columns.get(*field))
.find(|v| !v.is_empty() && !sam_domain::assignments::zero_hours(v)).cloned();
    let planned_start = row.unknown_columns.get("target_start_date").map(|v| v.trim()).filter(|v| !v.is_empty())
.map(|v| v.strip_suffix(":00").filter(|t| t.len() == 16).unwrap_or(v).to_owned());
    let planned_finish = row.unknown_columns.get("target_end_date").map(|v| v.trim()).filter(|v| !v.is_empty())
.map(|v| v.strip_suffix(":00").filter(|t| t.len() == 16).unwrap_or(v).to_owned());
    if text(&row.rsrc_type, "TASKRSRC resource type")? != expected_type
        || (lag_hours.is_some() && !resource_dependent_activity && !(lenient || schedule))
    {
        return Err(format!("Assignment {id}: unsupported work type, progress, assignment dates or pricing."));
    }
    // Rate Source = Role (ST_Role) on an assignment that names its resource: the role's dated prices price it, as
    // Assignment Pricing's Role source does. The role must be one the resource holds (checked by `role_link`) and have
    // reviewed prices; the file's price and costs come from the standard Data Date lookup, so they are kept, not compared.
    let role_priced = !lenient && text_or(&row.cost_per_qty_source_type, "TASKRSRC price source", "ST_Rsrc")? == "ST_Role";
    if role_priced && role.as_ref().map_or(true, |link| link.rates.is_empty()) {
        return Err(format!("Assignment {id}: a Rate Source of Role needs the assignment's role to hold reviewed prices."));
    }
    if !lenient && (price_type == 0
        || (!role_priced && text_or(&row.cost_per_qty_source_type, "TASKRSRC price source", "ST_Rsrc")? != "ST_Rsrc")
        // fuzzfix1 (2 reffuzz2 files, check against the expected result rows 34 to 58): a cost not linked to the units (cost_qty_link_flag N)
        // is admitted in the imported project's own Schedule beside Resource Dependent activities as it already is
        // beside Task Dependent ones: the file's costs stay as written, `resource_rate_costs`.
        || !matches!((text(&row.cost_qty_link_flag, "TASKRSRC cost link")?, schedule), ("Y", _) | ("N", true))
        // TASKRSRC rollup_dates_flag is the standard Drive Activity Dates: N is a nondriving assignment (`drives_activity`).
        || !matches!(text_or(&row.rollup_dates_flag, "TASKRSRC date rollup", "Y")?, "Y" | "N")
        // xchgacct: acct_id (the assignment's cost account) is admitted by `accounts` as a resource cost-account link.
        || ["target_crv", "remain_crv", "actual_crv"]
.iter().any(|field| row.unknown_columns.get(*field).is_some_and(|v| !v.is_empty()))
) {
        return Err(format!("Assignment {id}: unsupported work type, progress, assignment dates or pricing."));
    }
    let planned = decimal(&row.target_qty, "Planned units")?;
    let remaining = decimal(&row.remain_qty, "Remaining units")?;
    // A blank price stays blank in the Schedule of the imported project.
    let price_text = if (lenient || schedule) && !matches!(&row.cost_per_qty, Cell::Value(_)) { "0" } else { decimal(&row.cost_per_qty, "Assignment price")? };
    let compare_costs = resource.target.dated_prices.is_empty() && !role_priced;
    // The imported project's own Schedule keeps the file's price and costs (below), so a price type the resource's rates
    //: reffuzz fz-s5810578 assignment 6643, COST_PER_QTY2 on a resource whose only rate row has no Price / Unit 2,
    // target_cost 0.0000; also fz-s6642500, fz-s7562179). The reviewed resource copy still needs the price it types.
    if !lenient && !schedule && !role_priced && price_type != 1 && (compare_costs || kind == ResourceType::Material) {
        return Err(format!("Assignment {id}: price type {price_type} needs a resource with dated rates that carry that price."));
    }
    if lenient || schedule {
        // Schedule of the imported project (any activity type): prices and costs stay as the file holds them and move
        // -02, assignment 7007 at 60 an hour on a resource priced 45). The reviewed copy still compares them.
    } else if role_priced {
        // Priced by the role's rows (kept in the assignment's pricing); no resource rate to compare with.
    } else if compare_costs && resource.target.shift.is_some() {
        // tfR2: a shifted resource's prices are its shift-period rate rows, with no single flat price: the assignment's price
        // must be one of them (the period an hour falls in sets the cost, so the totals are not recomputed here).
        let shift = resource.target.shift.as_ref().unwrap();
        let mut known = false;
        for rate in &shift.rates {
            known |= same_amount(&rate.price_per_hour.amount, price_text)?;
        }
        if !known {
            return Err(format!("Assignment {id}: the assignment price matches none of the resource's shift-period rates."));
        }
    } else if compare_costs {
        let price = resource.target.flat_price_per_hour.as_ref()
.or(resource.material_price.as_ref()).ok_or("Reviewed base price is missing.")?;
        // An assignment that follows a resource curve in a started activity: The 25.12 release holds its remaining cost as the planned cost less the
        // actual cost (xv-curves.compat-25.12.xer assignment 6640: 12 units at 60, 9.2 actual for 480, 2.8 remaining for 240, not 168), whatever
        // the curve's units. That figure is as admissible as units times price (nightgaps).
        let curved = row.unknown_columns.get("curv_id").is_some_and(|v| !v.is_empty());
        let remaining_cost_ok = same_money(&costs::product(remaining, &price.amount)?, decimal(&row.remain_cost, "Remaining cost")?)?
            || (curved && {
                let held = |cell: &Cell<DecimalText>, label: &str| -> Result<String> { Ok(if blank(cell) { "0".into() } else { decimal(cell, label)?.to_owned() }) };
                let spent = costs::sum(&held(&row.act_reg_cost, "Actual regular cost")?, &held(&row.act_ot_cost, "Actual overtime cost")?)?;
                same_money(&costs::difference(decimal(&row.target_cost, "Planned cost")?, &spent)?, decimal(&row.remain_cost, "Remaining cost")?)?
            });
        if !same_amount(&price.amount, price_text)?
            || !same_money(&costs::product(planned, &price.amount)?, decimal(&row.target_cost, "Planned cost")?)?
            || !remaining_cost_ok
        {
            return Err(format!("Assignment {id}: source quantities, rates or costs disagree."));
        }
    } else {
        let mut known = false;
        for price in &resource.target.dated_prices {
            if let Some(of_type) = price.price_of_type(price_type) {
                known |= same_amount(&of_type.amount, price_text)?;
            }
        }
        if !known {
            return Err(format!("Assignment {id}: the assignment price matches none of the resource's reviewed rates."));
        }
    }
    let currency = resource.target.flat_price_per_hour.as_ref().or(resource.material_price.as_ref())
.map(|m| m.currency.clone())
.or_else(|| resource.target.dated_prices.first().map(|p| p.price_per_hour.currency.clone()))
        // A shifted resource's prices are its shift-period rate rows (tfR2).
.or_else(|| resource.target.shift.as_ref().and_then(|sh| sh.rates.first()).map(|r| r.price_per_hour.currency.clone()))
        // A resource with no price at all (pub-compat-mcp-typ-rd-lag-min, -ss): the imported project's Schedule has no
        // price to carry, so no currency either.
.or_else(|| (lenient || schedule).then(String::new))
.ok_or("Reviewed price currency is missing.")?;
    let factor = assignment_factor.clone().or_else(|| resource.target.overtime_factor.clone()).unwrap_or_else(|| "1".into());
    let mut progress = review_progress(id, row, activity, price_text, &currency, &factor)?;
    // The project's own import keeps the file's price where it is not the resource's (above). SAM prices the work done at the price it
    // holds (`cost_network::spent`), so there, and where the price changes with the date, the file's actual cost is kept as it is.
    if (lenient || schedule) && progress.cost.is_none() && progress.actual.is_some() && !currency.is_empty() && kind != ResourceType::Material {
        let only = |rows: &[sam_domain::dated_costs::DatedPrice]| match rows { [one] => one.price_of_type(price_type).cloned(), _ => None };
        let held = if role_priced { role.as_ref().and_then(|link| only(&link.rates)) }
            else { resource.target.flat_price_per_hour.clone().filter(|_| price_type == 1).or_else(|| only(&resource.target.dated_prices)) };
        if !held.map_or(Ok(false), |price| same_amount(&price.amount, price_text))? {
            let regular = if blank(&row.act_reg_cost) { costs::product(progress.actual.as_deref().unwrap_or("0"), price_text)? } else { decimal(&row.act_reg_cost, "Actual regular cost")?.to_owned() };
            progress.cost = Some(Money { currency: currency.clone(), amount: regular });
        }
    }
    if kind == ResourceType::Material {
        if progress.start.is_some() || progress.finish.is_some() || progress.overtime.is_some() || progress.cost.is_some() {
            return Err(format!("Assignment {id}: a Material assignment's actual dates, overtime or entered actual cost have no SAM destination (SAM keeps its actual quantity)."));
        }
        if role.is_some() {
            return Err(format!("Assignment {id}: a Material resource has no role (SAM roles qualify Labor and Nonlabor hours)."));
        }
        // A Material row of a Task Dependent activity has the standard Units/Time (real-expressway: 1,592 rows): its units over
        // the activity's duration, or over a duration of its own. The copy keeps the quantities, which give the rate
        // back over the activity's duration; a duration of its own has no copy destination. Schedule keeps both.
        let rates = [&row.target_qty_per_hr, &row.remain_qty_per_hr].iter().any(|value| !zero_or_blank(value));
        if rates && activity.activity_type != "task_dependent" {
            return Err(format!("Assignment {id}: a Material assignment has no units per time on a Resource Dependent activity in this profile."));
        }
        let schedule_material = if activity.activity_type == "task_dependent" {
            let rate_of = |cell: &Cell<DecimalText>, label: &str| -> Result<String> {
                Ok(if zero_or_blank(cell) { "0".into() } else { wide_decimal(cell, label)?.to_owned() })
            };
            let (planned_rate, remaining_rate) = (rate_of(&row.target_qty_per_hr, "Planned units/time")?, rate_of(&row.remain_qty_per_hr, "Remaining units/time")?);
            let activity_remaining = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
            let own = |units: &str, rate: &str, hours| own_duration(activity, units, rate, hours)
.map_err(|e| format!("Assignment {id}: a Material assignment's units per time: {e}"));
            let planned_own = own(planned, &planned_rate, activity.duration_hours)?;
            let remaining_own = own(remaining, &remaining_rate, activity_remaining)?;
            if !schedule && (planned_own.is_some() || remaining_own.is_some()) {
                return Err(format!("Assignment {id}: a Material assignment whose units per time give it a duration of its own (its units over its Units/Time differ from the activity's duration) has no destination in the reviewed copy; Schedule the imported project, which keeps it."));
            }
            let planned_held = (planned_rate != "0").then(|| planned_rate.clone());
            schedule.then(|| ResourceAssignment {
                distribution: None, overtime_factor: None, actual_overtime_units_hours: None, pricing: None,
                kind: AssignmentKind::LocalHours, resource_id: resource.target.id.clone(),
                planned_units_hours: planned.into(), remaining_units_hours: remaining.into(), actual_cost: None, planned_cost: None,
                actual_units_hours: progress.actual.clone(),
                remaining_units_per_hour: planned_held.as_ref().filter(|p| costs::difference(p, &remaining_rate).is_ok_and(|d| d != "0")).map(|_| remaining_rate.clone()),
                fixed_units_per_hour: planned_held,
                primary: false, drives_activity: true, actual_start: None, actual_finish: None,
                planned_duration_hours: planned_own, remaining_duration_hours: remaining_own, lag_hours: None, planned_start: None,
                planned_finish: None,
            })
        } else {
            None
        };
        // A Material resource Schedule typed by ID only (`minimal_resource`) has no unit, and no quantity record.
        let target = match resource.source_unit.as_ref() {
            Some(unit) => Some(Record::MaterialAssignment {
                activity_id: activity.id.clone(), resource_id: resource.target.id.clone(),
                unit: unit.target_unit_id.clone(), planned: planned.into(), actual: progress.actual.clone().unwrap_or_else(|| "0".into()), remaining: remaining.into(),
            }),
            None if lenient => None,
            None => return Err("Reviewed Material unit is missing.".into()),
        };
        return Ok(ReviewedAssignment {
            source_assignment_id: id.into(),
            source_task_id: text(&row.task_id, "TASKRSRC task")?.into(),
            target_activity_id: activity.id.clone(),
            target: None,
            target_material: target,
            source_costs_not_compared: false,
            target_role: None,
            source_curve_id: None,
            beyond: false,
            schedule_material,
        });
    }
    // Units/Time one on the resource calendars and the others by the activity's own duration, as the 25.12 release did with
    // as a new assignment does (unverified).
    let resource_dependent = activity.activity_type == "resource_dependent"
        && matches!(activity.duration_type.as_str(), "fixed_units" | "fixed_duration_and_units" | "fixed_duration" | "fixed_units_per_time");
    // Fixed Duration and Units (the standard DT_FixedDUR2, which SAM schedules and edits locally): The 25.12 release kept and placed them
    // as imported. Both keep Duration, so units = rate x duration is checked below.
    let shown_only = !resource_dependent && (activity.activity_type != "task_dependent"
        || !matches!(activity.duration_type.as_str(), "fixed_duration" | "fixed_duration_and_units"));
    if !show && !resource_dependent && (activity.activity_type != "task_dependent"
        || !matches!(activity.duration_type.as_str(), "fixed_duration" | "fixed_duration_and_units"))
    {
        return Err(format!("Assignment {id}: unsupported work type, progress, assignment dates or pricing."));
    }
    // An assignment's Units/Time is read as expected, up to 15 significant digits (1.05263157894737 for 20/19,
    // 10.0416666666667 for 241 over 24 hours; the standard exports carry such rates), past the 9 places money takes, and
    // SAM keeps the text. Coordinator,: no refusal for a file the standard behaviour opens. Resource Dependent: Schedule rounds the
    // work to the nearest minute (engine compat/resource_dependent.rs `minutes_of`). Task Dependent: its units are checked
    // as rate times duration to the standard precision (engine resources.rs `validate_fixed_duration_assignment`).
    let rate = wide_decimal(&row.target_qty_per_hr, "Planned units/time")?;
    let remaining_rate = wide_decimal(&row.remain_qty_per_hr, "Remaining units/time")?;
    let (file_rate, file_remaining_rate) = (rate, remaining_rate);
    // The 25.12 release's import of a Task Dependent assignment that holds no dates of its own (no planned or remaining start or finish, no lag)
    // on a Not Started activity: it spans its activity, so its Units/Time is its units over the activity's duration, whatever rate
    // the file holds (row 61 A1080 EXC: 8 units at 1 an hour on a 16 h activity, the 0.5 release for both rates and all four duration types).
    // An assignment with dates of its own keeps the duration its units over its Units/Time give (real-expressway, below).
    let own_dates = ["target_start_date", "target_end_date", "restart_date", "reend_date"].iter()
.any(|field| row.unknown_columns.get(*field).is_some_and(|v| !v.trim().is_empty()));
    // A Not Started Resource Dependent activity's Fixed Units and Fixed Duration assignments are spread over the activity the same way
    // (progressops2 rd2 capture: 8 units at 1 an hour on 16 h imported at 0.5, 24 on 64 h at 0.375); its Fixed Units/Time assignments keep
    // the file's rate, which sets their duration (e5 A1090).
    let spans_activity = (!resource_dependent || activity.duration_type != "fixed_units_per_time")
        && activity.status == "not_started" && !own_dates && lag_hours.is_none();
    let import_rate = |units: &str, rate: &str, hours: sam_domain::schedule::Hours| -> Result<String> {
        if !spans_activity || hours.minutes() == 0 || sam_domain::assignments::zero_hours(units) || sam_domain::assignments::zero_hours(rate)
            || sam_engine::units_fit(units, rate, hours)?
        {
            return Ok(rate.to_owned());
        }
        let quantity = units.parse::<f64>().map_err(|_| format!("Assignment {id}: units {units} are not a number"))?;
        Ok(sam_exchange::compat_number(quantity * 60.0 / f64::from(hours.minutes())))
    };
    let (mut rate_text, mut remaining_rate_text) = (
        import_rate(planned, rate, activity.duration_hours)?,
        import_rate(remaining, remaining_rate, activity.remaining_duration_hours.unwrap_or(activity.duration_hours))?,
);
    // Rdwin: a Not Started Resource Dependent activity's assignment without dates of its own takes, at import, its
    // remaining units over its RESOURCE calendar's working hours in the import window (`rd_import_window`: data date to data date
    // plus the activity's remaining duration on the activity's calendar, less its lag), when the project's Link Budget and At
    // Completion is on; with it off the standard behaviour keeps the file's Units/Time. Every duration type, driving or not; Schedule then places the
    // 526 not-started RD assignments on a resource calendar unlike the activity's): 503 match. fz-s5703016 ACT-0217: 56 units,
    // 56 h on a 17 h/day calendar, resource on 5x8: Thu 21 Oct 08:00 to Tue 26 Oct 13:00 holds 28 resource hours, so 2 an hour,
    // placed to (remaining duration 54.5 h), where the activity's own hours gave SAM 1 an hour and 56 h.
    // Flag N: fz-s4440901, fz-s4231416, fz-s6012603, fz-s9748898 kept every rate (128 rows). On the activity's own calendar the
    // window is the remaining duration, so the rule is the activity-hours one above.
    if resource_dependent && activity.status == "not_started" && !own_dates {
        if !link_budget {
            rate_text = file_rate.to_owned();
            remaining_rate_text = file_remaining_rate.to_owned();
        } else if let Some(window) = rd_window.filter(|w| *w > 0) {
            let over = |units: &str, file: &str| -> Result<String> {
                if sam_domain::assignments::zero_hours(units) || sam_domain::assignments::zero_hours(file) {
                    return Ok(file.to_owned());
                }
                let quantity = units.parse::<f64>().map_err(|_| format!("Assignment {id}: units {units} are not a number"))?;
                Ok(sam_exchange::compat_number(quantity * 60.0 / window as f64))
            };
            rate_text = over(planned, file_rate)?;
            remaining_rate_text = over(remaining, file_remaining_rate)?;
        }
    }
    let (rate, remaining_rate) = (rate_text.as_str(), remaining_rate_text.as_str());
    // Nightlev: an import window whose resource calendar has no working time after the assignment's lag (lag as long as the
    // activity's remaining duration, or the crew off throughout) leaves the assignment no units, Planned or Remaining, its Units/Time
    // kept; Schedule then sets it at the activity's start plus its lag. The 25.12 release fuzz fz-s7720473 A1200 RES2 (6.5 h activity, 16 h
    // lag, 13 units: 0 and 0 at 2 an hour, a point on 14 Apr 08:00, the activity running to it), A1170, A2570; fz-s4197739 A1090
    // (lags 8, 8 and 16 h on an 8 h activity: three points, the activity to 31 May 11:30); a reference case.
    // Fixed Duration types only: a Fixed Units or Fixed Units/Time row's zero window is Schedule's (engine `data_date_lengths`, no
    // units at the kept rate), and zeroing it here lost the units the standard behaviour writes 0 for (measure N6: hds2-shift-cal-* A1050 EARLYCREW).
    let zero_window = resource_dependent && activity.status == "not_started" && !own_dates && link_budget && rd_window.is_some_and(|w| w <= 0)
        && matches!(activity.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration");
    let (planned, remaining) = if zero_window { ("0", "0") } else { (planned, remaining) };
    // Real-expressway (the 7.0 release): The standard behaviour holds the remaining Units/Time apart from the planned one (3,454 of 3,519 rows) and
    // an assignment can hold durations of its own, its units over its Units/Time (56 rows end before their activity).
    // A Task Dependent assignment keeps both; a Resource Dependent one still takes one rate.
    // A Resource Dependent one keeps it too: The 25.12 release
    // scheduled a reference case (Fixed Units, 64 remaining units at 0.5 an hour beside a planned 2)
    // with the 128 h those units take (`project_import` reads that remaining duration).
    let separate = costs::difference(rate, remaining_rate)? != "0";
    // Nightlev: with Link Budget and At Completion off the standard behaviour keeps a Not Started Resource Dependent assignment's Units/Time from the file
    // (above); it is held as the remaining Units/Time, so Schedule works the units at that rate rather than over the import window
    // (engine `resource_dependent::data_date_lengths`).
    // Run8-lev: with the link on, a crew on the Global calendar the activity's Project calendar is based on keeps the file's
    // Units/Time (`rd_import_window`) and works its units at it too, as with the link off: The 25.12 release fz-s1872545 A1290 (Project
    // 5x8 with its own 16 / 20 Sep holidays, crews on Global 5x8: RES5 160 units at 2, RES1 20 at 0.25, 80 h each) early finish
    // Mon 25 Oct 12:00, where the import window's crew hours put SAM a day later; A1360 (30 at 0.25 = 120 h) 16 Dec 08:30.
    let hold_remaining = separate || (resource_dependent && activity.status == "not_started" && !own_dates && (!link_budget || base_kept));
    let (planned_own, remaining_own) = if resource_dependent || shown_only {
        (None, None)
    } else {
        let activity_remaining = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
        // Units that fit neither the activity's duration nor one of their own are refused below in the copy's words.
        // An assignment with no units at no Units/Time holds no duration of its own: The standard behaviour writes it the activity's dates
        //.
        let own = |units: &str, rate: &str, hours| -> Result<Option<sam_domain::schedule::Hours>> {
            if sam_domain::assignments::zero_hours(units) && sam_domain::assignments::zero_hours(rate) { return Ok(None); }
            Ok(own_duration(activity, units, rate, hours).unwrap_or(None))
        };
        (own(planned, rate, activity.duration_hours)?, own(remaining, remaining_rate, activity_remaining)?)
    };
    let target = ResourceAssignment {
        distribution:None, overtime_factor: assignment_factor, actual_overtime_units_hours: progress.overtime,
        pricing: if role_priced {
            let link = role.as_ref().expect("checked above");
            Some(sam_domain::assignments::AssignmentPricing {
                price_type, override_price_per_hour: None, rate_role: Some(link.target_role_id.clone()), role_prices: link.rates.clone(),
            })
        } else {
            (price_type != 1).then(|| sam_domain::assignments::AssignmentPricing { price_type, override_price_per_hour: None, rate_role: None, role_prices: Vec::new() })
        },
        kind: AssignmentKind::LocalHours,
        resource_id: resource.target.id.clone(),
        planned_units_hours: planned.into(),
        remaining_units_hours: remaining.into(),
        actual_cost: progress.cost,
        planned_cost: None,
        actual_units_hours: progress.actual,
        fixed_units_per_hour: Some(rate.into()),
        primary: false,
        // The standard Drive Activity Dates (TASKRSRC rollup_dates_flag): N sets no activity date.
        drives_activity: text_or(&row.rollup_dates_flag, "TASKRSRC date rollup", "Y").map_or(true, |flag| flag != "N"),
        actual_start: progress.start,
        actual_finish: progress.finish,
        remaining_units_per_hour: hold_remaining.then(|| remaining_rate.into()),
        planned_duration_hours: planned_own,
        remaining_duration_hours: remaining_own,
        lag_hours: lag_hours.filter(|_| resource_dependent_activity),
        planned_start: planned_start.filter(|_| resource_dependent_activity),
        planned_finish: planned_finish.filter(|_| resource_dependent_activity),
    };
    let mut target = target;
    // Its units are what the file says, whatever rate and duration it holds beside them.
    if shown_only { (target.fixed_units_per_hour, target.remaining_units_per_hour) = (None, None); }
    target.validate_units()?;
    if !resource_dependent && !shown_only {
        sam_engine::validate_fixed_duration_assignment(activity, &target)
.map_err(|error| format!("Assignment {id}: {error}"))?;
    }
    Ok(ReviewedAssignment {
        source_assignment_id: id.into(),
        source_task_id: text(&row.task_id, "TASKRSRC task")?.into(),
        target_activity_id: activity.id.clone(),
        target: Some(target),
        target_material: None,
        target_role: role.map(|link| Record::RoleAssignment {
            activity_id: activity.id.clone(), role_id: link.target_role_id,
            resource_id: resource.target.id.clone(), minimum_proficiency: link.minimum,
        }),
        source_costs_not_compared: !compare_costs || role_priced,
        source_curve_id: None,
        beyond: shown_only,
        schedule_material: None,
    })
}

#[derive(Default)]
struct Progress {
    /// Actual regular units (act_reg_qty); present for a started activity, absent for a not-started one.
    actual: Option<String>,
    /// Actual overtime units (act_ot_qty), when not zero.
    overtime: Option<String>,
    /// The actual regular cost (act_reg_cost), only when it differs from the actual units at the assignment's price.
    cost: Option<Money>,
    /// act_start_date and act_end_date.
    start: Option<String>,
    finish: Option<String>,
}

/// keeps its actual regular and overtime units, its actual dates and an actual cost that differs from SAM's pricing;
/// an overtime cost other than overtime units times factor times price has no SAM home and is refused, and so is an
/// actual-this-period figure other than zero or the whole actual (stored period performance is admitted separately,
/// from TRSRCFIN). The 25.12 release kept these values unchanged on import and export.
fn review_progress(
    id: &str, row: &ResourceAssignmentRecord, activity: &sam_domain::schedule::Activity, price: &str, currency: &str, factor: &str,
) -> Result<Progress> {
    let amount = |cell: &Cell<DecimalText>, label: &str| -> Result<String> {
        Ok(if blank(cell) { "0".into() } else { decimal(cell, label)?.to_owned() })
    };
    let regular = amount(&row.act_reg_qty, "Actual regular units")?;
    let overtime = amount(&row.act_ot_qty, "Actual overtime units")?;
    let date = |field: &str| row.unknown_columns.get(field).filter(|v| !v.is_empty()).cloned();
    let (start, finish) = (date("act_start_date"), date("act_end_date"));
    let zero = |v: &str| sam_domain::assignments::zero_hours(v);
    let regular_cost = if blank(&row.act_reg_cost) { costs::product(&regular, price)? } else { decimal(&row.act_reg_cost, "Actual regular cost")?.to_owned() };
    let overtime_cost = if blank(&row.act_ot_cost) { "0".to_owned() } else { decimal(&row.act_ot_cost, "Actual overtime cost")?.to_owned() };
    if activity.status == "not_started" {
        if !zero(&regular) || !zero(&overtime) || !decimal_zero(&regular_cost) || !decimal_zero(&overtime_cost) || start.is_some() || finish.is_some() {
            return Err(format!("Assignment {id}: actual units, costs or dates on an activity that has not started."));
        }
        return Ok(Progress::default());
    }
    let worked = costs::sum(&regular, &overtime)?;
    let total_cost = costs::sum(&regular_cost, &overtime_cost)?;
    for (field, whole) in [("act_this_per_qty", &worked), ("act_this_per_cost", &total_cost)] {
        if let Some(v) = row.unknown_columns.get(field).filter(|v| !v.is_empty()) {
            if !decimal_zero(v) && !(if field == "act_this_per_cost" { same_money(v, whole)? } else { same_amount(v, whole)? }) {
                return Err(format!("Assignment {id}: {field} {v} is neither zero nor the whole actual; stored period performance comes from TRSRCFIN."));
            }
        }
    }
    let priced_overtime = costs::product(&costs::product(&overtime, factor)?, price)?;
    if !same_money(&priced_overtime, &overtime_cost)? {
        return Err(format!("Assignment {id}: the actual overtime cost {overtime_cost} is not the overtime units at the overtime factor and price ({priced_overtime}); SAM has no field for it."));
    }
    let cost = (!same_money(&costs::product(&regular, price)?, &regular_cost)?)
.then(|| Money { currency: currency.to_owned(), amount: regular_cost.clone() });
    Ok(Progress { actual: Some(regular), overtime: (!zero(&overtime)).then_some(overtime), cost, start, finish })
}

/// An assignment by role without a resource becomes SAM's role demand. prices it from the role's rates; SAM
/// keeps hours only (no units per time, no cost), so the price and costs must agree with the reviewed role rates.
fn review_role_demand(
    id: &str, row: &ResourceAssignmentRecord, map: &Mapping, review: &RoleReview, activity: &sam_domain::schedule::Activity,
) -> Result<ReviewedAssignment> {
    let role = text(&row.role_id, "TASKRSRC role")?;
    let mapping = map.roles.get(role).ok_or_else(|| format!("Assignment {id}: role {role} is not in the reviewed roles."))?;
    if text(&row.rsrc_type, "TASKRSRC resource type")? != "RT_Labor"
        || text(&row.rate_type, "TASKRSRC price type")? != "COST_PER_QTY"
        || text(&row.cost_per_qty_source_type, "TASKRSRC price source")? != "ST_Role"
        || text(&row.cost_qty_link_flag, "TASKRSRC cost link")? != "Y"
        || text(&row.rollup_dates_flag, "TASKRSRC date rollup")? != "Y"
        || [&row.act_ot_qty, &row.act_ot_cost].iter().any(|value| !zero_or_blank(value))
        || ["curv_id", "target_crv", "remain_crv", "actual_crv"]
.iter().any(|field| row.unknown_columns.get(*field).is_some_and(|v| !v.is_empty()))
        || ["target_lag_drtn_hr_cnt", "relag_drtn_hr_cnt"]
.iter().any(|field| row.unknown_columns.get(*field).is_some_and(|v|
                !v.is_empty() && !sam_domain::assignments::zero_hours(v)))
    {
        return Err(format!("Assignment {id}: a role-only assignment with unsupported work type, progress, assignment dates, price source or pricing."));
    }
    // Actual this period: zero, or the whole actual (the 25.12 release writes the whole actual there while no period is stored,
    // fz-s3342332 assignment 6640 with act_this_per_qty 2.5 = act_reg_qty and act_this_per_cost 300 = act_reg_cost, were
    // refused for it). Stored period performance comes from TRSRCFIN.
    let whole_qty = if zero_or_blank(&row.act_reg_qty) { "0" } else { decimal(&row.act_reg_qty, "Actual units")? };
    let whole_cost = if blank(&row.act_reg_cost) {
        costs::product(whole_qty, if blank(&row.cost_per_qty) { "0" } else { decimal(&row.cost_per_qty, "Assignment price")? })?
    } else {
        decimal(&row.act_reg_cost, "Actual cost")?.to_owned()
    };
    for (field, whole) in [("act_this_per_qty", whole_qty), ("act_this_per_cost", whole_cost.as_str())] {
        if let Some(v) = row.unknown_columns.get(field).filter(|v| !v.is_empty())
            && !decimal_zero(v) && !(if field == "act_this_per_cost" { same_money(v, whole)? } else { same_amount(v, whole)? })
        {
            return Err(format!("Assignment {id}: {field} {v} on a role-only assignment is neither zero nor the whole actual; stored period performance comes from TRSRCFIN."));
        }
    }
    // fuzzfix1 (reffuzz2 seed 5375150, check against the expected result rows 34 to 58): Units/Time that is only the units over the
    // activity's duration (the standard behaviour writes it on every role assignment) holds nothing the hours do not (the standard behaviour rounds the units to two places: 10.38 over 20.75 hours at 0.5 an hour).
    let derived = |rate: &Cell<DecimalText>, units: &Cell<DecimalText>, hours: sam_domain::schedule::Hours| -> bool {
        zero_or_blank(rate) || {
            let (r, u) = (decimal(rate, "Units/time").ok().and_then(|v| v.parse::<f64>().ok()), decimal(units, "Units").ok().and_then(|v| v.parse::<f64>().ok()));
            let h = f64::from(hours.minutes()) / 60.0;
            matches!((r, u), (Some(r), Some(u)) if u == 0.0 || h > 0.0 && (r * h - u).abs() <= 0.0051)
        }
    };
    let remaining_hours = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
    if !derived(&row.target_qty_per_hr, &row.target_qty, activity.duration_hours)
        || !derived(&row.remain_qty_per_hr, &row.remain_qty, remaining_hours)
    {
        return Err(format!("Assignment {id}: a role demand keeps hours only; units per time on an assignment by role are not kept by SAM."));
    }
    if activity.activity_type == "wbs_summary" {
        return Err(format!("Assignment {id}: a role demand cannot sit on a WBS Summary activity."));
    }
    let planned = decimal(&row.target_qty, "Planned units")?;
    let remaining = decimal(&row.remain_qty, "Remaining units")?;
    let price = decimal(&row.cost_per_qty, "Assignment price")?;
    let rates: Vec<&sam_domain::resource_details::RoleRate> = review.records.iter().flat_map(|r| match r {
        Record::RoleRates { role_id, rates } if *role_id == mapping.target_role_id => rates.iter().collect(),
        _ => Vec::new(),
    }).collect();
    let priced = if rates.is_empty() {
        sam_domain::assignments::zero_hours(price)
    } else {
        let mut known = false;
        for rate in &rates {
            known |= same_amount(&rate.price_per_hour.amount, price)?;
        }
        known
    };
    if !priced
        || !same_money(&costs::product(planned, price)?, decimal(&row.target_cost, "Planned cost")?)?
        || !same_money(&costs::product(remaining, price)?, decimal(&row.remain_cost, "Remaining cost")?)?
    {
        return Err(format!("Assignment {id}: source quantities, rates or costs disagree with the role's reviewed rates."));
    }
    let level = row.unknown_columns.get("skill_level").map(String::as_str).unwrap_or_default();
    let minimum = if level.is_empty() { None } else { Some(proficiency(level, &format!("Assignment {id}: role demand"))?) };
    // Actual regular hours, their cost when it is not the hours at the role's price, and the assignment's actual dates
    // (fuzzfix1 seeds 4231416 and 5255498: The standard behaviour keeps them on a role-only assignment of a started activity).
    let actual_hours = (!zero_or_blank(&row.act_reg_qty)).then(|| decimal(&row.act_reg_qty, "Actual units")).transpose()?;
    let actual_cost = if zero_or_blank(&row.act_reg_cost) && actual_hours.is_none() {
        None
    } else {
        let held = if zero_or_blank(&row.act_reg_cost) { "0" } else { decimal(&row.act_reg_cost, "Actual cost")? };
        let derived = costs::product(actual_hours.unwrap_or("0"), price)?;
        (!same_money(&derived, held)?).then(|| held.to_owned())
    };
    let dated = |field: &str| row.unknown_columns.get(field).filter(|v| !v.is_empty()).cloned();
    let target = Record::RoleDemand {
        activity_id: activity.id.clone(), role_id: mapping.target_role_id.clone(),
        planned_hours: planned.into(), remaining_hours: remaining.into(), minimum_proficiency: minimum,
        actual_hours: actual_hours.map(str::to_owned), actual_cost, actual_start: dated("act_start_date"), actual_finish: dated("act_end_date"),
    };
    Ok(ReviewedAssignment {
        source_assignment_id: id.into(),
        source_task_id: text(&row.task_id, "TASKRSRC task")?.into(),
        target_activity_id: activity.id.clone(),
        target: None,
        target_material: None,
        target_role: Some(target),
        source_costs_not_compared: false,
        source_curve_id: None,
        beyond: false,
        schedule_material: None,
    })
}

/// What the source's role tables become, before the reviewed assignments are known.
struct RoleReview {
    reviewed: Vec<ReviewedRole>,
    /// Role dictionary and dated role rates, as SAM records.
    records: Vec<Record>,
    /// (source resource, source role) -> proficiency, one per RSRCROLE row.
    links: BTreeMap<(String, String), Proficiency>,
    /// Primary roles named by RSRC.role_id, filled in while resources are reviewed.
    primary: Vec<Record>,
    /// What the review adjusted or left out (reviewfix F16-2), one note per kind with a count and an example.
    notes: Vec<String>,
}

/// The 22.12 release stores a proficiency as a number 1 (Master) to 5 (Inexperienced); the text forms were not
/// observed in a source-scheduler-written export, so they are refused rather than guessed.
fn proficiency(value: &str, what: &str) -> Result<Proficiency> {
    Ok(match value.trim() {
        // A blank proficiency (refusefix F4): The 25.12 release accepts the file; its default for a role is 3 (Skilled).
        "" => Proficiency::Skilled,
        "1" => Proficiency::Master,
        "2" => Proficiency::Expert,
        "3" => Proficiency::Skilled,
        "4" => Proficiency::Proficient,
        "5" => Proficiency::Inexperienced,
        other => return Err(format!("{what}: proficiency {other:?} is not one of the numbers 1 (Master) to 5 (Inexperienced); other forms of proficiency were not observed in a source-scheduler-written export and are refused.")),
    })
}

fn column<'a>(table: &'a sam_exchange::Table, row: &'a [String], name: &str) -> Option<&'a str> {
    table.field(name).ok().map(|index| row[index].as_str())
}

fn decimal_zero(value: &str) -> bool {
    sam_domain::assignments::zero_hours(value)
}

fn review_roles(xer: &XerDocument, map: &Mapping, data_date: &str, start: &str) -> Result<RoleReview> {
    let roles = xer.table("ROLES").ok().filter(|table| !table.rows.is_empty());
    let links = xer.table("RSRCROLE").ok().filter(|table| !table.rows.is_empty());
    let rates = xer.table("ROLERATE").ok().filter(|table| !table.rows.is_empty());
    let mut review = RoleReview { reviewed: vec![], records: vec![], links: BTreeMap::new(), primary: vec![], notes: vec![] };
    let Some(roles) = roles else {
        if links.is_some() || rates.is_some() || !map.roles.is_empty() {
            return Err("Resource-role links and role rates need a ROLES row for each role; this XER has none, and the review names roles the XER does not hold.".into());
        }
        return Ok(review);
    };
    let (id_at, name_at) = (roles.field("role_id")?, roles.field("role_name")?);
    // The base currency is needed only by a role rate (a file of roles without rates carries none in its header).
    let base_currency = xer.header.get(8).filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()));
    let currency = || -> Result<String> { base_currency.cloned().ok_or_else(|| "Role rates need the three-letter base currency in the XER header.".to_string()) };
    if roles.rows.len() != map.roles.len() {
        return Err("Review must cover every role (ROLES row) in the XER.".into());
    }
    if let Some(table) = rates {
        let role_at = table.field("role_id")?;
        if table.rows.iter().any(|r| !roles.rows.iter().any(|role| role[id_at] == r[role_at])) {
            return Err("A role rate names a role that is not in ROLES.".into());
        }
    }
    let mut targets = BTreeSet::new();
    let mut used_rates = BTreeSet::new();
    let mut blank_dated: Vec<(String, String)> = Vec::new();
    let mut outside: Vec<String> = Vec::new();
    for row in &roles.rows {
        let source = row[id_at].as_str();
        if source.is_empty() {
            return Err("ROLES has an empty role identity.".into());
        }
        let mapping = map.roles.get(source).ok_or_else(|| format!("Role {source} has no reviewed mapping."))?;
        project_identity(&mapping.target_role_id)?;
        if !targets.insert(mapping.target_role_id.to_ascii_lowercase()) {
            // fuzzfix1 (reffuzz2 seeds 4269390, 5810578, check against the expected result rows 34 to 58): a file of several projects can list
            // the same role once per project (400 and 80400, both ENGINEER). Roles are global in SAM, so the repeat of a
            // role with the same name and no rows of its own is the one role already read, not a second one.
            let first = roles.rows.iter().find(|r| map.roles.get(r[id_at].as_str()).is_some_and(|m| m.target_role_id.eq_ignore_ascii_case(&mapping.target_role_id)));
            let same_name = first.is_some_and(|f| f[name_at] == row[name_at]);
            let has_rates = rates.is_some_and(|t| t.field("role_id").ok().is_some_and(|at| t.rows.iter().any(|r| r[at] == source)));
            if !same_name || has_rates {
                return Err("Reviewed roles must have distinct destination IDs.".into());
            }
            review.notes.push(format!("ROLES: role {source} repeats role {} ({}); one role is kept.", first.map_or("", |f| f[id_at].as_str()), mapping.target_role_id));
            continue;
        }
        let parent_source = column(roles, row, "parent_role_id").filter(|v| !v.is_empty());
        if let Some(parent) = parent_source {
            if parent == source {
                return Err(format!("Role {source}: a role cannot be its own parent."));
            }
            if !roles.rows.iter().any(|r| r[id_at] == parent) {
                return Err(format!("Role {source}: the parent role {parent} is not in ROLES."));
            }
            if !map.roles.contains_key(parent) {
                return Err(format!("Role {source}: the parent role {parent} has no reviewed mapping."));
            }
        }
        if column(roles, row, "pobs_id").is_some_and(|v| !v.is_empty())
            || column(roles, row, "cost_qty_type").is_some_and(|v| !v.is_empty() && v != "QT_Hour")
        {
            return Err(format!("Role {source}: only roles with no responsible manager (OBS; SAM keeps no OBS yet) and hourly quantities are supported."));
        }
        if row[name_at].trim().is_empty() {
            return Err(format!("Role {source}: the role needs a name."));
        }
        let parent_id = parent_source.map(|parent| map.roles[parent].target_role_id.clone());
        review.records.push(Record::Role { id: mapping.target_role_id.clone(), name: row[name_at].clone(), parent_id });
        let mut own: Vec<(&str, String, Option<String>, String, Vec<Option<Money>>)> = Vec::new();
        if let Some(table) = rates {
            // A ROLERATE table without a start_date column at all (fuzzfix1, 21 files; the 6.0 release files are written that way): every
                // rate reads as blank-dated, like a blank cell (refusefix F1). Check against the expected result rows 34 to 58 when they land.
                let (rate_at, role_at, price_at) =
                    (table.field("role_rate_id")?, table.field("role_id")?, table.field("cost_per_qty")?);
                let start_at = table.field("start_date").ok();
            for rate in table.rows.iter().filter(|r| r[role_at] == source) {
                let rate_id = rate[rate_at].as_str();
                if rate_id.is_empty() || !used_rates.insert(rate_id.to_owned()) {
                    return Err(format!("Role {source}: a role rate has an empty or duplicate identity."));
                }
                if column(table, rate, "shift_period_id").is_some_and(|v| !v.is_empty()) {
                    return Err(format!("Role {source}: role rates with shift periods belong to the shift profile and are not admitted (rate {rate_id})."));
                }
                let mut others: Vec<Option<Money>> = Vec::new();
                for name in ["cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"] {
                    match column(table, rate, name).filter(|v| !v.is_empty() && !decimal_zero(v)) {
                        None => others.push(None),
                        Some(value) => {
                            costs::decimal(value).map_err(|e| format!("Role rate {rate_id} {name}: {e}"))?;
                            let price = Money { currency: currency()?, amount: value.to_owned() };
                            price.validate()?;
                            others.push(Some(price));
                        }
                    }
                }
                while others.last().is_some_and(Option::is_none) {
                    others.pop();
                }
                costs::decimal(&rate[price_at]).map_err(|e| format!("Role rate {rate_id}: {e}"))?;
                // A blank ROLERATE.start_date (refusefix F1): The 25.12 release imports and schedules the file and fills the blank with
                // the import time (its export shows 2026-01-01 00:00), so a role's one blank rate is effective from the project's
                // start, as SAM reads a blank first resource rate (the earlier of the Data Date and Planned Start, on the hour).
                let dated = |r: &Vec<String>| start_at.map_or(String::new(), |at| r[at].clone());
                let start_text = if dated(rate).is_empty() {
                    let blanks = table.rows.iter().filter(|r| r[role_at] == source && dated(r).is_empty()).count();
                    if blanks > 1 {
                        return Err(format!("Role rate {rate_id}: more than one rate of role {source} has no effective date, so their order is unverified."));
                    }
                    use chrono::Timelike;
                    let at = date(data_date)?.min(date(start)?);
                    let stamp = at.with_minute(0).unwrap_or(at).format("%Y-%m-%d %H:%M").to_string();
                    blank_dated.push((rate_id.to_owned(), stamp.clone()));
                    stamp
                } else {
                    dated(rate)
                };
                date(&start_text).map_err(|e| format!("Role rate {rate_id}: {e}"))?;
                let capacity = column(table, rate, "max_qty_per_hr").filter(|v| !v.is_empty());
                if let Some(capacity) = capacity {
                    costs::decimal(capacity).map_err(|e| format!("Role rate {rate_id}: {e}"))?;
                }
                own.push((rate_id, start_text, capacity.map(str::to_owned), rate[price_at].clone(), others));
            }
        } else if !mapping.rate_ids.is_empty() {
            return Err(format!("Role {source}: the review names role rates the XER does not hold."));
        }
        if own.len() > sam_domain::resource_details::MAX_ROLE_RATES {
            return Err(format!("Role {source}: a role holds at most {} dated rates.", sam_domain::resource_details::MAX_ROLE_RATES));
        }
        own.sort_by(|a, b| a.1.cmp(&b.1));
        let ids: Vec<&str> = own.iter().map(|rate| rate.0).collect();
        if ids != mapping.rate_ids.iter().map(String::as_str).collect::<Vec<_>>() {
            return Err(format!("Role {source}: the reviewed role rate identities differ from the XER; name every ROLERATE row of the role in rate_ids, earliest effective time first."));
        }
        if own.windows(2).any(|pair| pair[0].1 == pair[1].1) {
            return Err(format!("Role {source}: two role rates have the same effective time."));
        }
        if !own.is_empty() {
            let rate_rows = own.iter().map(|(_, start, capacity, price, others)| {
                let money = Money { currency: currency()?, amount: price.clone() };
                money.validate()?;
                Ok(RoleRate { effective: start.clone(), price_per_hour: money, max_units_per_hour: capacity.clone(), other_prices: others.clone() })
            }).collect::<Result<Vec<_>>>()?;
            review.records.push(Record::RoleRates { role_id: mapping.target_role_id.clone(), rates: rate_rows });
        }
        review.reviewed.push(ReviewedRole {
            source_role_id: source.into(), source_rate_ids: mapping.rate_ids.clone(),
            target_role_id: mapping.target_role_id.clone(),
        });
    }
    if let Some(table) = links {
        let (resource_at, role_at, level_at) = (table.field("rsrc_id")?, table.field("role_id")?, table.field("skill_level")?);
        for row in &table.rows {
            let (resource, role) = (row[resource_at].as_str(), row[role_at].as_str());
            if !map.roles.contains_key(role) || !map.resources.contains_key(resource) {
                // A resource / role pair outside the reviewed copy (refusefix F2): The standard behaviour accepts such a pair when no assignment
                // uses it, and the copy has no resource or role to hang it on, so it is left out rather than refused.
                outside.push(format!("({resource}, {role})"));
                continue;
            }
            let level = proficiency(&row[level_at], &format!("Resource-role link ({resource}, {role})"))?;
            if review.links.insert((resource.into(), role.into()), level).is_some() {
                return Err(format!("Resource-role link ({resource}, {role}) appears twice."));
            }
        }
    }
    if let Some((id, stamp)) = blank_dated.first() {
        review.notes.push(format!(
            "ROLERATE: {} role rate(s) had no effective date; the copy dates each from the project's start (the earlier of the Data Date and Planned Start, on the hour), for example rate {id} from {stamp}. Such a blank is filled with the import time.",
            blank_dated.len()
));
    }
    if let Some(example) = outside.first() {
        review.notes.push(format!(
            "RSRCROLE: {} resource-role pair(s) name a resource or role that is not in the copy and were left out, for example {example}; they stay in the original project's XER.",
            outside.len()
));
    }
    Ok(review)
}

/// Every RSRCCURVDATA row becomes a SAM curve: the 21 percentages (at most four decimals, none negative, summing to
/// exactly 100) are kept as density weights of percent x 10 000, the exact inverse of the XER writer. Keyed by source ID.
fn review_curves(xer: &XerDocument, map: &Mapping) -> Result<BTreeMap<String, ReviewedCurve>> {
    let table = xer.table("RSRCCURVDATA").ok().filter(|table| !table.rows.is_empty());
    let mut out = BTreeMap::new();
    let Some(table) = table else {
        if !map.curves.is_empty() {
            return Err("The review names curves the XER does not hold.".into());
        }
        return Ok(out);
    };
    if table.rows.len() != map.curves.len() {
        return Err("Review must cover every curve (RSRCCURVDATA row) in the XER.".into());
    }
    let (id_at, name_at) = (table.field("curv_id")?, table.field("curv_name")?);
    let mut targets = BTreeSet::new();
    for row in &table.rows {
        let source = row[id_at].as_str();
        let mapping = map.curves.get(source).ok_or_else(|| format!("Curve {source} has no reviewed mapping."))?;
        identity(&mapping.target_curve_id)?;
        if !targets.insert(mapping.target_curve_id.to_ascii_lowercase()) {
            return Err("Reviewed curves must have distinct destination IDs.".into());
        }
        let mut weights = Vec::with_capacity(21);
        let mut total: u64 = 0;
        for index in 0..21 {
            let value = row[table.field(&format!("pct_usage_{index}"))?].as_str();
            let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
            let digits_ok = !whole.is_empty() && whole.len() <= 3 && whole.bytes().all(|b| b.is_ascii_digit())
                && fraction.len() <= 4 && fraction.bytes().all(|b| b.is_ascii_digit());
            if !digits_ok {
                return Err(format!("Curve {source}: pct_usage_{index} must be a percentage with at most four decimals (found '{value}')."));
            }
            let scaled = whole.parse::<u64>().map_err(crate::error)? * 10_000
                + format!("{fraction:0<4}").parse::<u64>().map_err(crate::error)?;
            if scaled > 1_000_000 {
                return Err(format!("Curve {source}: pct_usage_{index} is above 100 percent."));
            }
            total += scaled;
            weights.push(u32::try_from(scaled).map_err(crate::error)?);
        }
        if total != 1_000_000 {
            return Err(format!("Curve {source}: the 21 percentages must sum to exactly 100 (they sum to {}.{:04}).", total / 10_000, total % 10_000));
        }
        let name = row[name_at].clone();
        sam_domain::resource_distribution::validate_curve(&name, &weights)?;
        out.insert(source.to_owned(), ReviewedCurve {
            source_curve_id: source.to_owned(), target_curve_id: mapping.target_curve_id.clone(), name, weights,
        });
    }
    Ok(out)
}

fn role_link(
    id: &str, row: &ResourceAssignmentRecord, _resource_id: &str, map: &Mapping, review: &RoleReview,
) -> Result<RoleLink> {
    let role = text(&row.role_id, "TASKRSRC role")?;
    let mapping = map.roles.get(role).ok_or_else(|| format!("Assignment {id}: role {role} is not in the reviewed roles."))?;
    // An assignment whose resource has no RSRCROLE row for its role (refusefix F3) is accepted: The standard behaviour does not require the
    // link to assign a role to a resource; the assignment's own proficiency stands.
    let level = row.unknown_columns.get("skill_level").map(String::as_str).unwrap_or_default();
    let rates = review.records.iter().flat_map(|r| match r {
        Record::RoleRates { role_id, rates } if *role_id == mapping.target_role_id => rates.iter().collect(),
        _ => Vec::new(),
    }).map(|rate| sam_domain::dated_costs::DatedPrice {
        effective: rate.effective.clone(), price_per_hour: rate.price_per_hour.clone(),
        other_prices: rate.other_prices.clone(), max_units_per_hour: rate.max_units_per_hour.clone(),
    }).collect();
    Ok(RoleLink {
        target_role_id: mapping.target_role_id.clone(),
        minimum: proficiency(level, &format!("Assignment {id}: role assignment"))?,
        rates,
    })
}

/// An imported activity whose progress was edited after the import (Update Progress, Apply Actuals) keeps its source
/// assignments, so the typed assignments follow the activity: the share of the remaining units that the burned
/// remaining duration covers moves from remaining to actual (as `apply_actuals::assignment_rows` moves them for a
/// local project); a Finished activity holds all its units as actual. `source` is the activity as imported.
fn progress_to_assignments(activity: &mut sam_domain::schedule::Activity, source: &sam_domain::schedule::Activity) {
    let hours = |h: Option<sam_domain::schedule::Hours>| h.and_then(|h| h.whole());
    let (src_remaining, now_remaining) = (hours(source.remaining_duration_hours), hours(activity.remaining_duration_hours));
    if activity.status == "not_started" || (activity.status == source.status && now_remaining == src_remaining) {
        return;
    }
    let before = match (source.status.as_str(), src_remaining) {
        ("in_progress", Some(r)) => f64::from(r),
        _ => hours(Some(source.duration_hours)).map_or(0.0, f64::from),
    };
    let fraction = match (activity.status.as_str(), now_remaining) {
        ("completed", _) => 1.0,
        (_, Some(r)) if before > 0.0 => (1.0 - f64::from(r) / before).clamp(0.0, 1.0),
        _ => return,
    };
    let number = |v: &str| v.trim().parse::<f64>().unwrap_or(0.0);
    let text = |v: f64| {
        let t = format!("{:.6}", (v * 1e6).round() / 1e6);
        let t = t.trim_end_matches('0').trim_end_matches('.');
        if t.is_empty() { "0".to_owned() } else { t.to_owned() }
    };
    // An In Progress activity ahead of its plan whose Remaining Duration grew (probe2 upp1, Update Progress to Planned Finish less the Data
    // Date: 16 h to 56 h): nothing is burned and the remaining units grow with the duration, so a fixed-rate assignment still fits.
    let growth = match (activity.status.as_str(), now_remaining) {
        ("in_progress", Some(r)) if before > 0.0 && f64::from(r) > before => f64::from(r) / before,
        _ => 1.0,
    };
    for value in &mut activity.resources {
        let Ok(mut row) = ResourceAssignment::read(value) else { continue };
        let (actual, remaining) = (number(row.actual_units_hours.as_deref().unwrap_or("0")), number(&row.remaining_units_hours));
        let burned = if activity.status == "completed" { remaining } else { remaining * fraction };
        row.actual_units_hours = Some(text(actual + burned));
        row.remaining_units_hours = text((remaining - burned) * growth);
        if let Ok(v) = serde_json::to_value(&row) {
            *value = v;
        }
    }
}

#[cfg(test)]
mod effective_time_tests {
    /// F34-1: a rate's effective minute (the standard import-time stamp) is kept, not floored to the hour.
    #[test]
    fn a_rate_effective_time_keeps_its_minute() {
        assert_eq!(super::whole_hour("2026-11-24 03:48").unwrap(), "2026-11-24 03:48");
        assert_eq!(super::whole_hour("2026-11-24 03:00").unwrap(), "2026-11-24 03:00");
        assert!(super::whole_hour("2026-11-24 3:48").is_err());
    }
}

/// The document as the retained file types it (`adopt` on a copy): the baseline an adopted project's assignment edits
/// are compared with when the XER export writes them back.
pub fn typed_baseline(original: &sam_domain::workspace::ProjectDocument, current: &sam_domain::workspace::ProjectDocument) -> Option<sam_domain::workspace::ProjectDocument> {
    let mut typed = original.clone();
    // holds no resources, so its baseline holds none either: a table the document never typed is untouched by the export,
    // never compared as removed.
    if adopted(current) || !current.resource_details.is_empty() {
        // Assignments the file cannot type leave the notes and fields it can.
        let _ = adopt(&mut typed, None);
        // is typed in the baseline too, so its rate rows are compared with the file's, not read as rows the typing never held.
        for resource in &current.resource_directory {
            if !typed.resource_directory.iter().any(|r| r.id == resource.id) {
                let _ = adopt_resources(&mut typed, Some(&resource.id));
            }
        }
    }
    adopt_families(&mut typed);
    crate::adopt::keep_what_document_can_hold(&mut typed, current);
    // A file with no RSRC table (the retained projection of a Microsoft Project file holds none) types no resource at all: every
    // resource and assignment the document holds is new to it, so its typing is the empty one the document is compared with.
    // Without it the assignments were written and the resources they name were not (Microsoft Project XML lost its assignments).
    let file_has_resources = original.source_xer.as_ref().is_some_and(|source| source.bytes.windows(8).any(|w| &w[..7] == b"%T\tRSRC" && matches!(w[7], b'\r' | b'\n')));
    let document_typed = !current.resource_directory.is_empty() || current.input.activities.iter().any(|a| !a.resources.is_empty());
    (typed_in_place(&typed) || (!file_has_resources && document_typed)).then_some(typed)
}

/// Lets the XER writer compare an adopted project's assignments with the file's own typing (E-4). Called before an export.
pub fn install_baseline_typer() {
    sam_exchange::source_schedule::set_baseline_typer(typed_baseline);
}

/// What the retained file of an imported project holds as resources, roles and their rates, typed for display only
///.
pub struct FileView {
    pub directory: Vec<sam_domain::workspace::LocalResource>,
    pub details: Vec<serde_json::Value>,
    /// Each activity's assignments as the file types them, by current Activity ID.
    pub assignments: BTreeMap<String, Vec<serde_json::Value>>,
    /// What the file says those assignments cost.
    pub costs: FileCosts,
    /// The hours the file gives them.
    pub hours: FileHours,
    /// The assignments (activity, resource) that are only shown: on activities whose type or duration type Schedule places none for.
    pub beyond: BTreeSet<(String, String)>,
    /// Why an assignment of the file is not among them.
    pub skipped: Vec<String>,
    /// What every other family typed from the file sets into a shown document (`crate::adopt`).
    pub patches: Vec<crate::adopt::Patch>,
}

/// The file's resources for display, kept for the projects worked on last (reading parses the retained file).
/// None when the project is not an imported project, already holds its own typed records, or the file types none.
pub fn file_view(doc: &sam_domain::workspace::ProjectDocument) -> Option<std::sync::Arc<FileView>> {
    if typed_in_place(doc) { return None; }
    read_view(doc)
}

/// What the file has beside the records a project holds since its first edit: the assignments Schedule types none for, so SAM's own
/// records are without them. They stay in the file and in every export; here with their hours and costs. None for any other project.
pub fn file_rest(doc: &sam_domain::workspace::ProjectDocument) -> Option<std::sync::Arc<Rest>> {
    use std::hash::{Hash, Hasher};
    static REST: sam_domain::recent::Recent<Option<std::sync::Arc<Rest>>> = sam_domain::recent::Recent::new();
    if !typed_in_place(doc) { return None; }
    // The windows ask with every picture they draw: worked out again only when an activity, an assignment or a record of them changed.
    let mut now = std::hash::DefaultHasher::new();
    for activity in &doc.input.activities {
        activity.id.hash(&mut now);
        for row in &activity.resources { row["resource_id"].as_str().hash(&mut now); }
    }
    for record in &doc.resource_details {
        for field in ["kind", "activity_id", "resource_id", "role_id"] { record[field].as_str().hash(&mut now); }
    }
    let key = format!("{}|{:?}|{}|{}", doc.source_xer.as_ref()?.sha256, doc.settings, doc.resource_directory.is_empty(), now.finish());
    let project = doc.input.project.id.as_str();
    if let Some(rest) = REST.get(project, &key) { return rest; }
    let rest = read_rest(doc).map(std::sync::Arc::new);
    REST.put(project, key, rest.as_ref().map_or(0, |r| (r.costs.len() + r.hours.len()) * 200), rest.clone());
    rest
}

fn read_rest(doc: &sam_domain::workspace::ProjectDocument) -> Option<Rest> {
    use std::collections::{HashMap, HashSet};
    let view = read_view(doc)?;
    // Records of roles and materials, by the keys of the file's amounts.
    let keys = |records: Vec<Record>| records.into_iter().filter_map(|r| match r {
        Record::RoleDemand { activity_id, role_id, .. } => Some((activity_id, format!("role:{role_id}"))),
        Record::MaterialAssignment { activity_id, resource_id, .. } => Some((activity_id, resource_id)),
        _ => None,
    }).collect::<HashSet<(String, String)>>();
    fn rows<'r>(activity: &'r str, resources: &'r [serde_json::Value]) -> impl Iterator<Item = (&'r str, &'r str)> { resources.iter().filter_map(move |r| Some((activity, r["resource_id"].as_str()?))) }
    let now: HashMap<&str, ()> = doc.input.activities.iter().map(|a| (a.id.as_str(), ())).collect();
    let held: HashSet<(&str, &str)> = doc.input.activities.iter().flat_map(|a| rows(&a.id, &a.resources)).collect();
    // What the first edit typed. Whoever took one of these out since did so on purpose. Where the resources could not be typed at all, nothing was.
    let typed: HashSet<(&str, &str)> = if adopted(doc) { view.assignments.iter().flat_map(|(a, r)| rows(a, r)).collect() } else { HashSet::new() };
    let mut records = keys(sam_domain::resource_details::read(doc).unwrap_or_default());
    if adopted(doc) { records.extend(keys(view.details.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())); }
    let missing = |key: &(String, String)| {
        let at = (key.0.as_str(), key.1.as_str());
        now.contains_key(at.0) && !held.contains(&at) && !records.contains(key) && (view.beyond.contains(key) || !typed.contains(&at))
    };
    let costs: FileCosts = view.costs.iter().filter(|(k, _)| missing(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    let hours: FileHours = view.hours.iter().filter(|(k, _)| missing(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    drop(typed);
    (!costs.is_empty() || !hours.is_empty()).then_some(Rest { view, costs, hours })
}

/// See `file_rest`.
pub struct Rest {
    view: std::sync::Arc<FileView>,
    pub costs: FileCosts,
    pub hours: FileHours,
}

fn read_view(doc: &sam_domain::workspace::ProjectDocument) -> Option<std::sync::Arc<FileView>> {
    static VIEW: sam_domain::recent::Recent<Option<std::sync::Arc<FileView>>> = sam_domain::recent::Recent::new();
    if !doc.has_compat_source() || sam_exchange::msp_xml::is_xml_origin(doc) {
        return None;
    }
    let source = doc.source_xer.as_ref()?;
    let (project, key) = (doc.input.project.id.as_str(), format!("{}|{:?}", source.sha256, doc.settings));
    if let Some(view) = VIEW.get(project, &key) { return view; }
    // The resources and the notes and fields are typed apart: a file whose assignments cannot be typed still shows its notes.
    let typed = type_assignments(doc, None, true).ok();
    let patches = crate::adopt::patches(doc);
    let view = {
        let (directory, details, assignments, costs, hours, beyond, skipped) = typed.map_or_else(Default::default, |t| (t.directory, t.details, t.resources, t.costs, t.hours, t.beyond, t.skipped));
        let empty = directory.is_empty() && details.is_empty() && patches.is_empty() && costs.is_empty();
        (!empty).then(|| std::sync::Arc::new(FileView { directory, details, assignments, costs, hours, beyond, skipped, patches }))
    };
    VIEW.put(project, key, source.bytes.len(), view.clone());
    view
}

/// The resource directory a view shows: the document's own, or the file's for an imported project not yet typed.
pub fn view_directory(doc: &sam_domain::workspace::ProjectDocument) -> Vec<sam_domain::workspace::LocalResource> {
    file_view(doc).map_or_else(|| doc.resource_directory.clone(), |view| view.directory.clone())
}

/// The resource detail records a view shows (roles, rates, qualifications): the document's own, or the file's.
pub fn view_records(doc: &sam_domain::workspace::ProjectDocument) -> std::result::Result<Vec<Record>, String> {
    match file_view(doc) {
        Some(view) => view.details.iter().map(sam_domain::resource_details::read_one).collect(),
        None => sam_domain::resource_details::read(doc),
    }
}

/// Budgeted (planned) cost of each activity's assignments as the imported file types them, read at view time while
/// SAM holds none of its own: the Planned Cost held apart from the units,
/// else the planned units times the resource's flat price (an assignment's override price first). A line whose price is
/// not flat (dated or shift rates) is unknown (None), as the cost review leaves it. Empty for a project that is not an
/// imported file or that holds typed assignments (the cost review reads those). Material and role lines come from the
/// file's detail records through the cost review, not from here.
pub fn viewed_planned_costs(doc: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, Vec<Option<sam_domain::dated_costs::ExactMoney>>> {
    let mut out: BTreeMap<String, Vec<Option<sam_domain::dated_costs::ExactMoney>>> = BTreeMap::new();
    let Some(view) = file_view(doc) else { return out };
    for (activity, rows) in &view.assignments {
        for value in rows {
            let Ok(row) = sam_domain::assignments::ResourceAssignment::read(value) else { continue };
            let planned = if let Some((held, _)) = row.held_costs() {
                Some(held)
            } else {
                let resource = view.directory.iter().find(|r| r.id == row.resource_id);
                let price = row.pricing.as_ref().and_then(|p| p.override_price_per_hour.clone())
.or_else(|| resource.and_then(|r| r.flat_price_per_hour.clone()));
                price.and_then(|p| Some(sam_domain::costs::Money {
                    amount: sam_domain::costs::product(&row.planned_units_hours, &p.amount).ok()?,
                    currency: p.currency,
                }))
            };
            out.entry(activity.clone()).or_default()
.push(planned.map(|m| sam_domain::dated_costs::ExactMoney { currency: m.currency, amount: m.amount }));
        }
    }
    out
}

/// `view_document` as an owned local document for a report that refuses a retained source (the cost hub's
/// `costs::require_edit`): an imported project's assignments and resources as its file holds them, with the retained
/// source detached from the copy, which is only read. A document with no source is returned as it is.
pub fn view_detached(doc: &sam_domain::workspace::ProjectDocument) -> sam_domain::workspace::ProjectDocument {
    let mut shown = view_calculated(doc).into_owned();
    if shown.has_compat_source() && !sam_exchange::msp_xml::is_xml_origin(&shown) {
        shown.source_xer = None;
    }
    shown
}

/// `view_document` for what is calculated from it: with the assignments Schedule types, no more.
pub fn view_calculated(doc: &sam_domain::workspace::ProjectDocument) -> std::borrow::Cow<'_, sam_domain::workspace::ProjectDocument> {
    if typed_in_place(doc) { return std::borrow::Cow::Borrowed(doc); }
    let shown = view_document(doc);
    let Some(view) = file_view(doc).filter(|v| !v.beyond.is_empty()) else { return shown };
    let mut shown = shown.into_owned();
    for activity in &mut shown.input.activities {
        let id = activity.id.clone();
        activity.resources.retain(|v| !view.beyond.contains(&(id.clone(), v["resource_id"].as_str().unwrap_or_default().to_owned())));
    }
    std::borrow::Cow::Owned(shown)
}

/// Something calculated from all assignments the file holds; where that cannot be placed in time, from those Schedule types.
pub fn calculate<T>(doc: &sam_domain::workspace::ProjectDocument, work: impl Fn(&sam_domain::workspace::ProjectDocument) -> std::result::Result<T, String>) -> std::result::Result<T, String> {
    let shown = view_document(doc);
    let whole = work(&shown);
    if whole.is_ok() { return whole; }
    match view_calculated(doc) {
        std::borrow::Cow::Borrowed(_) if matches!(shown, std::borrow::Cow::Borrowed(_)) => whole,
        less => work(&less),
    }
}

/// The document with the file's resources and roles filled in for a report: the document itself when it holds its own.
pub fn view_document(doc: &sam_domain::workspace::ProjectDocument) -> std::borrow::Cow<'_, sam_domain::workspace::ProjectDocument> {
    match file_view(doc) {
        Some(view) => {
            let mut shown = doc.clone();
            shown.resource_directory = view.directory.clone();
            shown.resource_details = view.details.clone();
            for activity in &mut shown.input.activities {
                if let Some(resources) = view.assignments.get(&activity.id) {
                    activity.resources = resources.clone();
                }
            }
            for patch in &view.patches {
                patch(&mut shown);
            }
            std::borrow::Cow::Owned(shown)
        }
        None => {
            let Some(rest) = file_rest(doc) else { return std::borrow::Cow::Borrowed(doc) };
            let known: BTreeSet<&str> = doc.resource_directory.iter().map(|r| r.id.as_str()).collect();
            let mut more: BTreeMap<&str, Vec<&serde_json::Value>> = BTreeMap::new();
            for key in rest.view.beyond.iter().filter(|k| known.contains(k.1.as_str()) && rest.hours.contains_key(k)) {
                let row = rest.view.assignments.get(&key.0).and_then(|rows| rows.iter().find(|r| r["resource_id"].as_str() == Some(key.1.as_str())));
                more.entry(key.0.as_str()).or_default().extend(row);
            }
            if more.is_empty() { return std::borrow::Cow::Borrowed(doc); }
            let mut shown = doc.clone();
            for activity in &mut shown.input.activities {
                if let Some(rows) = more.get(activity.id.as_str()) { activity.resources.extend(rows.iter().map(|r| (*r).clone())); }
            }
            std::borrow::Cow::Owned(shown)
        }
    }
}
