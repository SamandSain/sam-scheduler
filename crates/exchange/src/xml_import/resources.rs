//! Resources, rates and assignments in XML (EXCHANGE-004 part 2).
//!
//! The profile is the one the reviewed XER resource copy admits (`commands/resource_copy.rs`): active Labor,
//! Nonlabor and Material resources in the base currency with flat or dated prices, a unit of measure on Material
//! only, hour assignments with planned and remaining units, no hierarchy, shifts, overtime, roles, curves, cost
//! accounts, actuals or assignment dates. The elements are read into the same XER-shaped tables the XER writer
//! emits (CURRTYPE, UMEASURE, RSRC, RSRCRATE, TASKRSRC) inside the retained slot, so an XML-origin project holds
//! its resources exactly where an XER-origin one does. SAM does not turn them into SAM resources on import: as
//! with XER, that is the reviewed resource copy. The element names and labels come from the standard 22.12 XML
//! mapping, not from a retained export, and are to be confirmed by behaviour.
//!
//! in `compat_xml/resources.rs`), and what the standard behaviour writes that SAM's tables hold is read: a Resource's IsOverTimeAllowed and
//! OvertimeFactor, its parent, a rate's five prices, an assignment's cost account (CostAccountObjectId to acct_id),
//! curve (ResourceCurveObjectId to curv_id), price type (all five RateType labels), Proficiency, overtime factor, lags
//! and the Drive Activity Dates and Cost/Units link flags. A reference to a cost account or curve the file lacks is a
//! note and the link stays empty, as the standard import leaves it.
use super::*;

const RESOURCE: &[&str] = &[
    "AutoComputeActuals", "CalculateCostFromUnits", "CalendarName", "CalendarObjectId", "CreateDate", "CreateUser", "CurrencyId",
    "CurrencyName", "CurrencyObjectId", "DefaultUnitsPerTime", "EffectiveDate", "EmailAddress", "EmployeeId", "GUID", "Id",
    "IntegratedType", "IsActive", "IsOverTimeAllowed", "LastUpdateDate", "LastUpdateUser", "MaxUnitsPerTime", "Name", "ObjectId",
    "OfficePhone", "OtherPhone", "OvertimeAllowed", "OvertimeFactor", "ParentObjectId", "PricePerUnit", "PrimaryRoleId",
    "PrimaryRoleName", "PrimaryRoleObjectId", "ResourceNotes", "ResourceType", "SequenceNumber", "ShiftObjectId",
    "TimesheetApprovalManager", "TimesheetApprovalManagerObjectId", "Title", "UnitOfMeasureObjectId", "UseTimesheets", "UserName",
    "UserObjectId",
];
const RATE: &[&str] = &[
    "CreateDate", "CreateUser", "EffectiveDate", "GUID", "LastUpdateDate", "LastUpdateUser", "MaxUnitsPerTime", "ObjectId", "PricePerUnit",
    "PricePerUnit2", "PricePerUnit3", "PricePerUnit4", "PricePerUnit5", "ResourceId", "ResourceName", "ResourceObjectId",
    "ShiftPeriodObjectId",
];
const ASSIGNMENT: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "ActualCost", "ActualCurve", "ActualDuration", "ActualFinishDate", "ActualOvertimeCost",
    "ActualOvertimeUnits", "ActualRegularCost", "ActualRegularUnits", "ActualStartDate", "ActualThisPeriodCost", "ActualThisPeriodUnits",
    "ActualUnits", "AtCompletionCost", "AtCompletionDuration", "AtCompletionUnits", "AutoComputeActuals", "CalendarName", "CalendarObjectId",
    "CostAccountId", "CostAccountName", "CostAccountObjectId", "CreateDate", "CreateUser", "DrivingActivityDatesFlag", "FinishDate", "GUID",
    "HasFutureBucketData", "IsActive", "IsBaseline", "IsCostUnitsLinked", "IsOvertimeAllowed", "IsPrimaryResource", "IsTemplate",
    "LastUpdateDate", "LastUpdateUser", "ObjectId", "OvertimeFactor", "PendingActualOvertimeUnits", "PendingActualRegularUnits",
    "PendingPercentComplete", "PendingRemainingUnits", "PlannedCost", "PlannedCurve", "PlannedDuration", "PlannedFinishDate", "PlannedLag",
    "PlannedStartDate", "PlannedUnits", "PlannedUnitsPerTime", "PricePerUnit", "PriorActualOvertimeUnits", "PriorActualRegularUnits",
    "Proficiency", "ProjectId", "ProjectObjectId", "RateSource", "RateType", "RemainingCost", "RemainingCurve", "RemainingDuration",
    "RemainingFinishDate", "RemainingLag", "RemainingLateFinishDate", "RemainingLateStartDate", "RemainingStartDate", "RemainingUnits",
    "RemainingUnitsPerTime", "ResourceCalendarName", "ResourceCurveName", "ResourceCurveObjectId", "ResourceId", "ResourceName",
    "ResourceObjectId", "ResourceType", "RoleId", "RoleName", "RoleObjectId", "StaffedRemainingCost", "StaffedRemainingUnits", "StartDate",
    "UnitsPercentComplete", "UnstaffedRemainingCost", "UnstaffedRemainingUnits", "WBSObjectId",
];
/// The standard RateType labels and the XER rate_type codes (the 25.12 release writes "Price / Unit"; the others are its labels for price
/// types 2 to 5, as SAM's XML writer writes them).
const RATE_TYPES: &[(&str, &str)] = &[
    ("Price / Unit", "COST_PER_QTY"), ("Price / Unit 2", "COST_PER_QTY2"), ("Price / Unit 3", "COST_PER_QTY3"),
    ("Price / Unit 4", "COST_PER_QTY4"), ("Price / Unit 5", "COST_PER_QTY5"),
];
const PROFICIENCY: &[(&str, &str)] =
    &[("1 - Master", "1"), ("2 - Expert", "2"), ("3 - Skilled", "3"), ("4 - Proficient", "4"), ("5 - Inexperienced", "5")];

/// The cost accounts and curves of the file an assignment may name (xchgacct).
#[derive(Default)]
pub(super) struct Links {
    pub accounts: BTreeSet<String>,
    pub curves: BTreeSet<String>,
}
const RESOURCE_TYPES: &[(&str, &str)] = &[("Labor", "RT_Labor"), ("Nonlabor", "RT_Equip"), ("Material", "RT_Mat")];
const FLAG: &[(&str, &str)] = &[("0", "N"), ("1", "Y")];

#[derive(Default)]
pub(super) struct Tables {
    pub currencies: Vec<Vec<String>>,
    pub units: Vec<Vec<String>>,
    pub resources: Vec<Vec<String>>,
    pub rates: Vec<Vec<String>>,
    /// schemacov5: one row of CONTACT_FIELDS per resource (same order as `resources`), written beside RSRC only when a file fills one.
    pub contacts: Vec<Vec<String>>,
    pub assignments: Vec<Vec<String>>,
    /// ObjectIds of the activities that hold at least one assignment.
    pub assigned: BTreeSet<String>,
}
impl Tables {
    pub fn any(&self) -> bool {
        !self.resources.is_empty() || !self.assignments.is_empty() || !self.rates.is_empty()
    }
}

fn first(doc: &CompatXmlDocument, node: usize, name: &str) -> Option<String> {
    doc.kids(node).iter().copied().find(|&k| doc.compat_name(k) == Some(name) && doc.plain_leaf(k) && !doc.is_nil(k)).map(|k| doc.text_of(k).to_owned())
}
fn count(kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, s: &Scope, path: &str) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}
fn need(s: &mut Scope, name: &'static str) -> Result<String> {
    let doc = s.doc;
    let node = s.at;
    match s.nonnegative(name)? {
        Some(v) => Ok(v),
        None => Err(at(doc, node, &format!("{}: element {name} is missing", s.what))),
    }
}

/// Currencies and units of measure at the top of the file, read only for the identities resources name.
fn dictionary(doc: &CompatXmlDocument, nodes: &[usize], what: &str, fields: [&str; 2], extra: &str) -> Result<Vec<Vec<String>>> {
    let mut out: Vec<Vec<String>> = vec![];
    for &n in nodes {
        let id = first(doc, n, "ObjectId").filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
        let a = first(doc, n, fields[0]);
        let (Some(id), Some(a)) = (id, a) else {
            return Err(at(doc, n, &format!("{what}: it needs an ObjectId number and its {}", fields[0])));
        };
        let b = first(doc, n, fields[1]).unwrap_or_else(|| a.clone());
        for t in [&a, &b] {
            cell(t, what)?;
        }
        if out.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{what}: ObjectId {id} appears twice")));
        }
        out.push(vec![id, a, b, extra.to_owned()]);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn read(
    doc: &CompatXmlDocument, project: usize, pid: &str, resource_nodes: &[usize], rate_nodes: &[usize], unit_nodes: &[usize], currency_nodes: &[usize],
    links: &Links, notes: &mut Vec<String>, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>,
) -> Result<Tables> {
    let assignment_nodes: Vec<usize> = doc.kids(project).iter().copied().filter(|&k| doc.compat_name(k) == Some("ResourceAssignment")).collect();
    let mut t = Tables::default();
    if resource_nodes.is_empty() && rate_nodes.is_empty() && assignment_nodes.is_empty() {
        return Ok(t);
    }
    // CURRTYPE: curr_id, curr_type (name), curr_short_name (Id); UMEASURE: unit_id, unit_name, unit_abbrev.
    let currencies = dictionary(doc, currency_nodes, "Currency", ["Id", "Name"], "")?;
    let units = dictionary(doc, unit_nodes, "UnitOfMeasure", ["Name", "Abbreviation"], "")?;
    t.currencies = currencies.iter().map(|r| vec![r[0].clone(), r[2].clone(), r[1].clone()]).collect();
    t.units = units.iter().enumerate().map(|(i, r)| vec![r[0].clone(), (i + 1).to_string(), r[1].clone(), r[2].clone()]).collect();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    for &n in resource_nodes {
        let mut s = Scope::new(doc, n, "Resource", RESOURCE, &["UDF", "Code"])?;
        let id = s.number("ObjectId")?;
        let short = s.req("Id")?;
        s.what = format!("Resource {short}");
        let name = s.req("Name")?;
        let kind = s.pick("ResourceType", RESOURCE_TYPES)?;
        let material = kind == "RT_Mat";
        // xchgacct: the resource hierarchy (RSRC.parent_rsrc_id; the parent must be a Resource of the file, checked below).
        let parent = if s.opt("ParentObjectId")?.is_some() { s.number("ParentObjectId")? } else { String::new() };
        // B30 follow-up (h): the primary role becomes RSRC.role_id (checked against the file's roles in xml_import).
        let primary = if s.opt("PrimaryRoleObjectId")?.is_some() { s.number("PrimaryRoleObjectId")? } else { String::new() };
        // tfR2: files carry shifts and SAM never refuses what the standard behaviour accepts: the resource is read without its shift (the
        // retained XML keeps the reference) and a note says so.
        if let Some(shift) = s.opt("ShiftObjectId")? {
            notes.push(format!("{}: Shift {shift} is not imported; the resource is read without its shift and the retained XML keeps the reference.", s.what));
        }
        let active = s.pick("IsActive", FLAG)?;
        // The 25.12 release writes IsOverTimeAllowed (22.12's mapping named OvertimeAllowed); either is RSRC.ot_flag.
        let ot = match s.pick_opt("IsOverTimeAllowed", FLAG)? {
            Some(v) => v,
            None => s.pick_opt("OvertimeAllowed", FLAG)?.unwrap_or_else(|| "N".into()),
        };
        let auto = s.pick_opt("AutoComputeActuals", FLAG)?.unwrap_or_else(|| "Y".into());
        let link = s.pick_opt("CalculateCostFromUnits", FLAG)?.unwrap_or_else(|| "Y".into());
        let per_hour = s.nonnegative("DefaultUnitsPerTime")?.unwrap_or_else(|| "1".into());
        // The 25.12 release writes OvertimeFactor 1 on every resource (RSRC.ot_factor).
        let ot_factor = s.nonnegative("OvertimeFactor")?.unwrap_or_default();
        // SAM's own export writes a nil CurrencyObjectId for a resource that names no currency; it reads back as none.
        let mut currency = if s.opt("CurrencyObjectId")?.is_some() { s.number("CurrencyObjectId")? } else { String::new() };
        // A resource that has rates and names no currency is priced in the file's base currency (the one at exchange rate 1),
        // as a price needs a currency to be read by Schedule.
        if currency.is_empty() && rate_nodes.iter().any(|&r| first(doc, r, "ResourceObjectId").as_deref() == Some(id.as_str())) {
            let base: Vec<String> = currency_nodes.iter()
.filter(|&&c| first(doc, c, "ExchangeRate").and_then(|v| v.trim().parse::<f64>().ok()) == Some(1.0))
.filter_map(|&c| first(doc, c, "ObjectId"))
.collect();
            if let [only] = base.as_slice() {
                currency = only.clone();
            }
        }
        if !currency.is_empty() && !currencies.iter().any(|c| c[0] == currency) {
            return Err(at(doc, s.map["CurrencyObjectId"], &format!("{}: CurrencyObjectId {currency} names no Currency in the file", s.what)));
        }
        let unit = s.opt("UnitOfMeasureObjectId")?.unwrap_or_default();
        // A Material resource with no unit of measure reads as one with none, as an XER holds it (SAM's own export writes a nil
        // UnitOfMeasureObjectId for it); a unit on any other kind is refused.
        if !material && !unit.is_empty() {
            return Err(at(doc, n, &format!("{}: a unit of measure belongs to Material resources only", s.what)));
        }
        if !unit.is_empty() && !units.iter().any(|u| u[0] == unit) {
            return Err(at(doc, s.map["UnitOfMeasureObjectId"], &format!("{}: UnitOfMeasureObjectId {unit} names no UnitOfMeasure in the file", s.what)));
        }
        // schemacov4: UseTimesheets (the standard "Uses Timesheets", RSRC.timesheet_flag; filled in 8 real files, written by the XER -> XML export).
        let timesheets = s.pick_opt("UseTimesheets", FLAG)?.unwrap_or_else(|| "N".into());
        let calendar = s.opt("CalendarObjectId")?.unwrap_or_default();
        let seq = s.opt("SequenceNumber")?.unwrap_or_default();
        if t.resources.iter().any(|r| r[0] == id || r[7] == short) {
            return Err(at(doc, n, &format!("{}: ObjectId or Id appears twice", s.what)));
        }
        types.insert(id.clone(), kind.clone());
        let notes_text = {
            let node = s.node("ResourceNotes").filter(|&i| doc.plain_leaf(i) && !doc.is_nil(i));
            node.map(|i| super::accounts::memo_cell(doc.text_of(i)).replace('"', "\"\"")).unwrap_or_default()
        };
        t.contacts.push(vec![
            s.opt("EmployeeId")?.unwrap_or_default(), s.opt("EmailAddress")?.unwrap_or_default(), s.opt("OfficePhone")?.unwrap_or_default(),
            s.opt("OtherPhone")?.unwrap_or_default(), s.opt("Title")?.unwrap_or_default(), s.opt("GUID")?.unwrap_or_default(), notes_text,
        ]);
        t.resources.push(vec![
            id, parent, calendar, primary, String::new(), seq, name, short, per_hour, "QT_Hour".into(), ot_factor, active,
            auto, link, ot, currency, unit, kind, timesheets,
        ]);
        count(kept, used, &s, "Resource");
    }
    let resource_ids: BTreeSet<String> = t.resources.iter().map(|r| r[0].clone()).collect();
    for r in &mut t.resources {
        if !r[1].is_empty() && (r[1] == r[0] || !resource_ids.contains(&r[1])) {
            notes.push(format!("Resource {}: ParentObjectId {} names no other Resource in the file; it is read as a top-level resource.", r[7], r[1]));
            r[1].clear();
        }
    }
    for &n in rate_nodes {
        let mut s = Scope::new(doc, n, "ResourceRate", RATE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ResourceRate {id}");
        let resource = s.number("ResourceObjectId")?;
        if !t.resources.iter().any(|r| r[0] == resource) {
            return Err(at(doc, s.map["ResourceObjectId"], &format!("{}: ResourceObjectId {resource} names no Resource in the file", s.what)));
        }
        let period = s.opt("ShiftPeriodObjectId")?;
        // End round: The 25.12 release writes the rate's EffectiveDate with seconds ("2026-11-23T17:43:36"), read to the minute like an XER
        // date; SAM's own export can leave it blank for a rate with no date, which is read as no date (as an XER rate without one).
        let start = match s.opt("EffectiveDate")? {
            None => String::new(),
            Some(v) => {
                let v = if v.len() == 19 && v.as_bytes()[16] == b':' { format!("{}:00", &v[..16]) } else { v };
                super::date_cell(&v).map_err(|e| at(doc, s.map["EffectiveDate"], &format!("{}: element EffectiveDate {e}", s.what)))?
            }
        };
        let max = s.nonnegative("MaxUnitsPerTime")?.unwrap_or_default();
        let price = need(&mut s, "PricePerUnit")?;
        // xchgacct: prices 2 to 5 (RSRCRATE cost_per_qty2..5), as the standard behaviour writes all five.
        let mut others = Vec::with_capacity(4);
        for extra in ["PricePerUnit2", "PricePerUnit3", "PricePerUnit4", "PricePerUnit5"] {
            others.push(s.nonnegative(extra)?.unwrap_or_else(|| "0.0000".into()));
        }
        // A shifted resource holds one rate row per shift period for each effective date (F60-1). Shifts are not imported from
        // XML, so the first period's row stands for the date and the other periods are named in a note, never read as a
        // second rate of the same date (which the resource review refuses). The retained XML keeps every row.
        if let Some(period) = period {
            if t.rates.iter().any(|x| x[1] == resource && x[4] == start) {
                notes.push(format!("{}: ShiftPeriod {period}'s rate on {start} is not imported (shifts are not imported from XML; the first period's rate stands for the date); the retained XML keeps it.", s.what));
                count(kept, used, &s, "ResourceRate");
                continue;
            }
            notes.push(format!("{}: ShiftPeriod {period} is not imported; the rate is read as a rate without a shift period and the retained XML keeps the reference.", s.what));
        }
        let mut row = vec![id, resource, max, price, start, String::new()];
        row.extend(others);
        t.rates.push(row);
        count(kept, used, &s, "ResourceRate");
    }
    // A resource with no ResourceRate has no price: The standard behaviour allows it, SAM's own XER writer writes no rate row for one with no price
    // and no capacity, and an XER read of that file is the same, so it is read, not refused.
    for &n in &assignment_nodes {
        let mut s = Scope::new(doc, n, "ResourceAssignment", ASSIGNMENT, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ResourceAssignment {id}");
        if s.number("ProjectObjectId")? != pid {
            return Err(at(doc, n, &format!("{}: it belongs to another project", s.what)));
        }
        // B30 follow-up (h): an assignment's role becomes TASKRSRC.role_id; a role assignment (a role and no resource)
        // is a Labor demand priced from the role, as XML's RateSource Role names it.
        let task = s.number("ActivityObjectId")?;
        let role = if s.opt("RoleObjectId")?.is_some() { s.number("RoleObjectId")? } else { String::new() };
        let resource = if s.opt("ResourceObjectId")?.is_some() || role.is_empty() { s.number("ResourceObjectId")? } else { String::new() };
        let kind = if resource.is_empty() {
            "RT_Labor".to_owned()
        } else {
            match types.get(&resource) {
                Some(kind) => kind.clone(),
                None => return Err(at(doc, s.map["ResourceObjectId"], &format!("{}: ResourceObjectId {resource} names no Resource in the file", s.what))),
            }
        };
        // An assigned resource with no ResourceRate has no price: The standard behaviour allows it (the assignment costs nothing), and SAM's own
        // XML and XER writers write no rate row for a resource with no price, so a project that SAM exported must read back
        // (integration CONTROLS-006: Pump, no price, assigned to C). Read unpriced, with a note, as the XER read does.
        if !resource.is_empty() && !t.rates.iter().any(|x| x[1] == resource) {
            let name = t.resources.iter().find(|r| r[0] == resource).map_or(resource.as_str(), |r| r[7].as_str());
            notes.push(format!("{}: resource {name} has no ResourceRate, so the assignment is read with no price.", s.what));
        }
        // The same resource or role may be assigned to one activity twice (files from other programs carry it, and so does an XER);
        // each assignment is its own ObjectId and is read as one.
        // xchgacct: the curve and the cost account, when the file holds them (a note otherwise; the standard behaviour leaves the link empty).
        let mut reference = |s: &mut Scope, name: &'static str, held: &BTreeSet<String>, what: &str| -> Result<String> {
            let Some(v) = s.opt(name)? else { return Ok(String::new()) };
            if held.contains(&v) {
                Ok(v)
            } else {
                notes.push(format!("{}: {name} {v} names no {what} in the file; the assignment is imported without it.", s.what));
                Ok(String::new())
            }
        };
        let curve = reference(&mut s, "ResourceCurveObjectId", &links.curves, "ResourceCurve")?;
        let account = reference(&mut s, "CostAccountObjectId", &links.accounts, "CostAccount")?;
        let skill = s.pick_opt("Proficiency", PROFICIENCY)?.filter(|level| level != "3").unwrap_or_default();
        let ot_factor = s.nonnegative("OvertimeFactor")?.unwrap_or_default();
        let (actual_start, actual_finish) = (s.opt_date("ActualStartDate")?, s.opt_date("ActualFinishDate")?);
        // The assignment's own planned and remaining windows (TASKRSRC target_start_date, target_end_date, restart_date, reend_date): a
        // Resource Dependent activity is scheduled from them, so an XML-origin project must hold them as the XER-origin one does.
        let (planned_start, planned_finish) = (s.opt_date("PlannedStartDate")?, s.opt_date("PlannedFinishDate")?);
        let (remaining_start, remaining_finish) = (s.opt_date("RemainingStartDate")?, s.opt_date("RemainingFinishDate")?);
        let rate_type = s.pick_opt("RateType", RATE_TYPES)?.unwrap_or_else(|| "COST_PER_QTY".into());
        let source = match s.pick_opt("RateSource", &[("Resource", "ST_Rsrc"), ("Role", "ST_Role"), ("Override", "ST_Override")])? {
            Some(source) => source,
            // A nil or empty RateSource (an imported file whose assignment holds no source type, written back as nil) is read
            // from the assignment: a role when it names no resource.
            None if resource.is_empty() => "ST_Role".to_owned(),
            None => "ST_Rsrc".to_owned(),
        };
        if (source == "ST_Role" && role.is_empty()) || (source == "ST_Rsrc" && resource.is_empty()) {
            return Err(at(doc, n, &format!("{}: RateSource {} needs a {}", s.what, if source == "ST_Role" { "Role" } else { "Resource" }, if source == "ST_Role" { "RoleObjectId" } else { "ResourceObjectId" })));
        }
        // xchgacct: Cost/Units linked and Drive Activity Dates as TASKRSRC cost_qty_link_flag and rollup_dates_flag (the standard behaviour writes
        // either way; the reviewed copy and Schedule read them).
        let cost_link = s.pick_opt("IsCostUnitsLinked", FLAG)?.unwrap_or_else(|| "Y".into());
        let driving = s.pick_opt("DrivingActivityDatesFlag", FLAG)?.unwrap_or_else(|| "Y".into());
        // and the This Period figures are their totals and stay in the original bytes. A file that states an
        // ActualUnits other than regular plus overtime units is refused rather than read one way.
        let actual = |s: &mut Scope, name: &'static str| -> Result<String> { Ok(s.nonnegative(name)?.unwrap_or_else(|| "0".into())) };
        let (actual_regular, actual_overtime) = (actual(&mut s, "ActualRegularUnits")?, actual(&mut s, "ActualOvertimeUnits")?);
        let (actual_regular_cost, actual_overtime_cost) = (actual(&mut s, "ActualRegularCost")?, actual(&mut s, "ActualOvertimeCost")?);
        if let Some(total) = s.nonnegative("ActualUnits")? {
            let worked = sam_domain::costs::sum(&actual_regular, &actual_overtime).map_err(|e| at(doc, n, &e))?;
            if sam_domain::costs::decimal(&total).ok() != sam_domain::costs::decimal(&worked).ok() {
                return Err(at(doc, s.map["ActualUnits"], &format!("{}: ActualUnits {total} is not ActualRegularUnits plus ActualOvertimeUnits ({worked})", s.what)));
            }
        }
        // xchgacct: assignment lags in hours (TASKRSRC target_lag_drtn_hr_cnt and relag_drtn_hr_cnt) as expected.
        let mut lags = Vec::with_capacity(2);
        for name in ["PlannedLag", "RemainingLag"] {
            lags.push(match s.opt(name)? {
                Some(v) if v.trim_start_matches('-').parse::<f64>().is_ok_and(f64::is_finite) => if zero(v.trim_start_matches('-')) { "0".to_owned() } else { v },
                Some(v) => {
                    notes.push(format!("{}: element {name} {v:?} is not a number of hours; it stays in the original file only.", s.what));
                    "0".to_owned()
                }
                None => "0".to_owned(),
            });
        }
        let (planned, remaining) = (need(&mut s, "PlannedUnits")?, need(&mut s, "RemainingUnits")?);
        let (planned_cost, remaining_cost) = (need(&mut s, "PlannedCost")?, need(&mut s, "RemainingCost")?);
        let planned_rate = s.nonnegative("PlannedUnitsPerTime")?.unwrap_or_default();
        let remaining_rate = s.nonnegative("RemainingUnitsPerTime")?.unwrap_or_default();
        let price = match s.nonnegative("PricePerUnit")? {
            Some(p) => p,
            // A role-priced assignment's price is filled from the role's rate in xml_import.
            None if source == "ST_Role" => String::new(),
            None => t.rates.iter().filter(|r| r[1] == resource).min_by(|a, b| a[4].cmp(&b[4])).map(|r| r[3].clone()).unwrap_or_default(),
        };
        let type_name = kind;
        t.assigned.insert(task.clone());
        t.assignments.push(vec![
            id, task, pid.to_owned(), cost_link, role, account, resource, String::new(), skill, remaining, planned,
            remaining_rate, lags[0].clone(), planned_rate, actual_overtime, actual_regular, lags[1].clone(), ot_factor, price, planned_cost,
            actual_regular_cost, actual_overtime_cost, remaining_cost, driving, "N".into(), rate_type, "0.0000".into(), "0".into(),
            curve, type_name, source, actual_start, actual_finish, planned_start, planned_finish, remaining_start, remaining_finish,
        ]);
        count(kept, used, &s, "ResourceAssignment");
    }
    Ok(t)
}
pub(super) const CURRTYPE_FIELDS: &[&str] = &["curr_id", "curr_type", "curr_short_name"];
/// schemacov5: RSRC columns read from the Resource's contact elements (EmployeeId, EmailAddress, OfficePhone, OtherPhone, Title,
/// GUID, ResourceNotes).
pub(super) const CONTACT_FIELDS: &[&str] = &["employee_code", "email_addr", "office_phone", "other_phone", "rsrc_title_name", "guid", "rsrc_notes"];
pub(super) const UMEASURE_FIELDS: &[&str] = &["unit_id", "seq_num", "unit_name", "unit_abbrev"];
pub(super) const RSRC_FIELDS: &[&str] = &[
    "rsrc_id", "parent_rsrc_id", "clndr_id", "role_id", "shift_id", "rsrc_seq_num", "rsrc_name", "rsrc_short_name", "def_qty_per_hr",
    "cost_qty_type", "ot_factor", "active_flag", "auto_compute_act_flag", "def_cost_qty_link_flag", "ot_flag", "curr_id", "unit_id", "rsrc_type",
    "timesheet_flag",
];
pub(super) const RSRCRATE_FIELDS: &[&str] = &[
    "rsrc_rate_id", "rsrc_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3",
    "cost_per_qty4", "cost_per_qty5",
];
pub(super) const TASKRSRC_FIELDS: &[&str] = &[
    "taskrsrc_id", "task_id", "proj_id", "cost_qty_link_flag", "role_id", "acct_id", "rsrc_id", "pobs_id", "skill_level", "remain_qty",
    "target_qty", "remain_qty_per_hr", "target_lag_drtn_hr_cnt", "target_qty_per_hr", "act_ot_qty", "act_reg_qty", "relag_drtn_hr_cnt",
    "ot_factor", "cost_per_qty", "target_cost", "act_reg_cost", "act_ot_cost", "remain_cost", "rollup_dates_flag", "ts_pend_act_end_flag",
    "rate_type", "act_this_per_cost", "act_this_per_qty", "curv_id", "rsrc_type", "cost_per_qty_source_type",
    "act_start_date", "act_end_date", "target_start_date", "target_end_date", "restart_date", "reend_date",
];
