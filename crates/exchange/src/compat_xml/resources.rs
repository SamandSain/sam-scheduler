//! Resources, roles, curves, cost accounts, assignments, expenses and notebook topics in the 25.12 release XML (xchgacct).
//!
//! Every element, field and value below is the 25.12 release's own, read from its XER and XML exports of the same projects
//!: h2-batch-20261121-steps-ref6 (trial-steps-level-recalc-costs: Resource,
//! ResourceRate, ResourceAssignment with actuals; trial-steps-apply-actuals: CostAccount, ActivityExpense and
//! CostAccountObjectId), h2-batch-20261122-xerver-ref4 (xv-curves: ResourceCurve; xv-codes: UnitOfMeasure),
//! RoleLimit, ResourceRole, ActivityExpense) and h2-batch-20261123-recheck-ref3 pub-xer-checker-expressway-project-rc
//! (ProjectNote). From them:
//! - Root order: ProjectList, DisplayCurrency, UnitOfMeasure, CostAccount, Currency, UDFType, ExpenseCategory,
//!   NotebookTopic, WBSCategory, OBS, Shift, Calendar, codes, ResourceCurve, Role, RoleRateNew, RoleRate, RoleLimit,
//!   Resource, ResourceRate, ActivityCodeType, ActivityCode, FinancialPeriodTemplate, ResourceRole, Project (where the standard
//!   exports show no ExpenseCategory, its place is the schema's: after UDFType, before NotebookTopic). A Project holds
//!   Calendar, WBS, ProjectNote, codes, Activity, ResourceAssignment, ActivityExpense, ActivityNote, ActivityStep,
//!   Relationship, ScheduleOptions.
//! - Fields in ordinal order except ResourceCurve's Values (Value0, Value5,... Value100 in number order). Empty
//!   references, dates and memo texts are nil; a memo (ProjectNote Note, Role Responsibilities, cost account and
//!   expense descriptions, resource notes) starts with U+FEFF and holds the standard XER memo with its line breaks (0x7F 0x7F)
//!   as line breaks and, for a standard-written memo (every quote doubled), single quotes.
//! - Assignment values the standard behaviour computes: ActualUnits and ActualCost are regular plus overtime; AtCompletion adds the remaining
//!   figure; RemainingDuration is remaining units over remaining units per hour (0 without a rate); UnitsPercentComplete
//!   is actual over at-completion units; StartDate and FinishDate are the actual dates, else the remaining ones;
//!   IsPrimaryResource is whether TASK.rsrc_id names the resource; WBSObjectId is the activity's WBS element (its own
//!   project element too, unlike Activity's); a blank proficiency is "3 - Skilled". Expense ActualUnits and
//!   RemainingUnits are the costs over the price, ExpensePercentComplete actual over actual plus remaining cost.
//! - RoleRateNew repeats RoleRate (25.12); RoleLimit is each rate's effective date and maximum units, or the XER's
//!   ROLELIMIT rows when the file has them (the standard 15.2-and-older layout).
//! Not captured, written from the schema's names: ExpenseCategory, an assignment's curve texts (ActualCurve, PlannedCurve,
//! RemainingCurve: the XER text as is), a Rate Source other than Resource or Role.
use super::*;

/// The XER tables written here.
pub(super) const WRITTEN: &[&str] = &[
    "UMEASURE", "ACCOUNT", "COSTTYPE", "MEMOTYPE", "RSRCCURVDATA", "ROLES", "ROLERATE", "ROLELIMIT", "RSRC", "RSRCRATE", "RSRCROLE",
    "TASKRSRC", "PROJCOST", "WBSMEMO", "TASKMEMO", "DOCCATG", "DOCSTAT", "DOCUMENT", "TASKDOC", "WBSSTEP", "THRSPARM", "PROJTHRS", "NONWORK", "PHASE",
];

const RESOURCE_TYPE: &[(&str, &str)] = &[("RT_Labor", "Labor"), ("RT_Equip", "Nonlabor"), ("RT_Mat", "Material")];
const RATE_SOURCE: &[(&str, &str)] = &[("ST_Rsrc", "Resource"), ("ST_Role", "Role"), ("ST_Override", "Override"), ("ST_Custom", "Override")];
const ACCRUAL: &[(&str, &str)] = &[("CL_Start", "Start of Activity"), ("CL_End", "End of Activity"), ("CL_Uniform", "Uniform Over Activity")];

/// The standard Proficiency label for an XER skill level (blank is the standard default, Skilled).
pub(super) fn proficiency(v: &str) -> V {
    text(match v.trim() {
        "1" => "1 - Master",
        "2" => "2 - Expert",
        "4" => "4 - Proficient",
        "5" => "5 - Inexperienced",
        _ => "3 - Skilled",
    })
}

/// A flag the standard behaviour writes 1 / 0, `empty` for a blank cell.
fn flag_or(v: &str, empty: &str) -> V {
    match flag(v) {
        V::Nil => text(empty),
        other => other,
    }
}

/// An XER memo cell as the standard behaviour writes the XML text: U+FEFF first, 0x7F 0x7F a line break, and the standard doubled quotes single
/// when every run of quotes in the cell is even (a standard-written memo); nil when empty.
pub(super) fn memo(v: &str) -> V {
    if v.is_empty() {
        return V::Nil;
    }
    let t = crate::xer_memo::halve_doubled_quotes(v).replace("\u{7f}\u{7f}", "\n").replace('\u{7f}', "\n");
    V::Text(format!("\u{feff}{t}"))
}

fn n0(v: &str) -> V {
    num(v, text("0"))
}

fn sum(a: &str, b: &str) -> f64 {
    value(a) + value(b)
}

/// UnitOfMeasure and CostAccount, at the top of the file before Currency.
pub(super) fn before_currency(out: &mut Out, xer: &XerDocument) {
    for u in rows(xer, "UMEASURE") {
        out.plain(1, "UnitOfMeasure", &BTreeMap::from([
            ("Abbreviation", text(g(&u, "unit_abbrev"))),
            ("Name", text(g(&u, "unit_name"))),
            ("ObjectId", text(g(&u, "unit_id"))),
            ("SequenceNumber", n0(g(&u, "seq_num"))),
        ]));
    }
    for a in rows(xer, "ACCOUNT") {
        out.plain(1, "CostAccount", &BTreeMap::from([
            ("Description", memo(g(&a, "acct_descr"))),
            ("Id", text(g(&a, "acct_short_name"))),
            ("Name", text(g(&a, "acct_name"))),
            ("ObjectId", text(g(&a, "acct_id"))),
            ("ParentObjectId", opt(g(&a, "parent_acct_id"))),
            ("SequenceNumber", n0(g(&a, "acct_seq_num"))),
        ]));
    }
}

/// ExpenseCategory and NotebookTopic, after Currency (and UDFType) and before OBS.
pub(super) fn after_currency(out: &mut Out, xer: &XerDocument) {
    // UDFType: the user fields the XER defines, for the records SAM imports (lpxml: the XML writer dropped them and every value).
    for t in rows(xer, "UDFTYPE") {
        let (Some(subject), Some(data)) = (udf_subject(g(&t, "table_name")), udf_data_type(g(&t, "logical_data_type"))) else { continue };
        out.plain(1, "UDFType", &BTreeMap::from([
            ("DataType", text(data)),
            ("IsSecureCode", text(if g(&t, "super_flag") == "Y" { "1" } else { "0" })),
            ("ObjectId", text(g(&t, "udf_type_id"))),
            ("SubjectArea", text(subject)),
            ("Title", text(g(&t, "udf_type_label"))),
        ]));
    }
    for c in rows(xer, "COSTTYPE") {
        out.plain(1, "ExpenseCategory", &BTreeMap::from([
            ("Name", text(g(&c, "cost_type"))),
            ("ObjectId", text(g(&c, "cost_type_id"))),
            ("SequenceNumber", n0(g(&c, "seq_num"))),
        ]));
    }
    for t in rows(xer, "MEMOTYPE") {
        out.plain(1, "NotebookTopic", &BTreeMap::from([
            ("AvailableForActivity", flag_or(g(&t, "task_flag"), "0")),
            ("AvailableForEPS", flag_or(g(&t, "eps_flag"), "0")),
            ("AvailableForProject", flag_or(g(&t, "proj_flag"), "0")),
            ("AvailableForWBS", flag_or(g(&t, "wbs_flag"), "0")),
            ("Name", text(g(&t, "memo_type"))),
            ("ObjectId", text(g(&t, "memo_type_id"))),
            ("SequenceNumber", n0(g(&t, "seq_num"))),
        ]));
    }
    // WBSCategory (PHASE), after NotebookTopic: a WBS element's WBSCategoryObjectId names one of them, and the import refuses
    // one that names none.
    for c in rows(xer, "PHASE") {
        out.plain(1, "WBSCategory", &BTreeMap::from([
            ("Name", text(g(&c, "phase_name"))),
            ("ObjectId", text(g(&c, "phase_id"))),
            ("SequenceNumber", n0(g(&c, "seq_num"))),
        ]));
    }
    document_lists(out, xer);
    threshold_lists(out, xer);
}

/// A rate with no start date of its own: The standard XML always carries an EffectiveDate (every rate of its captures holds the moment the
/// rate was made), so a blank one is written as the project's Planned Start (else its last recalculation date), never blank.
fn default_effective_date(xer: &XerDocument) -> String {
    let project = rows(xer, "PROJECT");
    let Some(p) = project.first() else { return String::new() };
    [g(p, "plan_start_date"), g(p, "last_recalc_date")].into_iter().find(|d| !d.is_empty()).unwrap_or_default().to_owned()
}

fn rate_fields<'a>(r: &Row, id: &'a str, owner: &'static str, owner_id: &'a str, fallback: &str) -> BTreeMap<&'static str, V> {
    let mut f = BTreeMap::from([
        ("EffectiveDate", date(if g(r, "start_date").is_empty() { fallback } else { g(r, "start_date") })),
        ("MaxUnitsPerTime", num(g(r, "max_qty_per_hr"), V::Nil)),
        ("ObjectId", text(id)),
        ("PricePerUnit", n0(g(r, "cost_per_qty"))),
        ("PricePerUnit2", n0(g(r, "cost_per_qty2"))),
        ("PricePerUnit3", n0(g(r, "cost_per_qty3"))),
        ("PricePerUnit4", n0(g(r, "cost_per_qty4"))),
        ("PricePerUnit5", n0(g(r, "cost_per_qty5"))),
    ]);
    f.insert(owner, text(owner_id));
    f
}

/// ResourceCurve, Role, RoleRateNew, RoleRate, RoleLimit, Resource and ResourceRate, after the calendars.
pub(super) fn after_calendars(out: &mut Out, xer: &XerDocument, currencies: &BTreeSet<String>) -> Result<()> {
    for c in rows(xer, "RSRCCURVDATA") {
        let fields = BTreeMap::from([("Name", text(g(&c, "curv_name"))), ("ObjectId", text(g(&c, "curv_id")))]);
        out.object(1, "ResourceCurve", "", &fields, |out, d| {
            out.line(d, "<Values>".into());
            for i in 0..=20 {
                out.leaf(d + 1, &format!("Value{}", i * 5), &n0(g(&c, &format!("pct_usage_{i}"))));
            }
            out.line(d, "</Values>".into());
            Ok(())
        })?;
    }
    for r in rows(xer, "ROLES") {
        out.plain(1, "Role", &BTreeMap::from([
            ("CalculateCostFromUnits", flag_or(g(&r, "def_cost_qty_link_flag"), "1")),
            ("Id", text(g(&r, "role_short_name"))),
            ("Name", text(g(&r, "role_name"))),
            ("ObjectId", text(g(&r, "role_id"))),
            ("ParentObjectId", opt(g(&r, "parent_role_id"))),
            ("Responsibilities", memo(g(&r, "role_descr"))),
            ("SequenceNumber", n0(g(&r, "seq_num"))),
        ]));
    }
    let fallback = default_effective_date(xer);
    let role_rates = rows(xer, "ROLERATE");
    for name in ["RoleRateNew", "RoleRate"] {
        for r in &role_rates {
            out.plain(1, name, &rate_fields(r, g(r, "role_rate_id"), "RoleObjectId", g(r, "role_id"), &fallback));
        }
    }
    let limits = rows(xer, "ROLELIMIT");
    if limits.is_empty() {
        for r in &role_rates {
            out.plain(1, "RoleLimit", &BTreeMap::from([
                ("EffectiveDate", date(g(r, "start_date"))),
                ("MaxUnitsPerTime", num(g(r, "max_qty_per_hr"), V::Nil)),
                ("ObjectId", text(g(r, "role_rate_id"))),
                ("RoleObjectId", text(g(r, "role_id"))),
            ]));
        }
    } else {
        for l in &limits {
            out.plain(1, "RoleLimit", &BTreeMap::from([
                ("EffectiveDate", date(g(l, "start_date"))),
                ("MaxUnitsPerTime", num(g(l, "max_qty_per_hr"), V::Nil)),
                ("ObjectId", text(g(l, "rolelimit_id"))),
                ("RoleObjectId", text(g(l, "role_id"))),
            ]));
        }
    }
    let resource_udfs = udfs(xer, "", "RSRC");
    for r in rows(xer, "RSRC") {
        let fields = BTreeMap::from([
            ("AutoComputeActuals", flag_or(g(&r, "auto_compute_act_flag"), "0")),
            ("CalculateCostFromUnits", flag_or(g(&r, "def_cost_qty_link_flag"), "1")),
            ("CalendarObjectId", opt(g(&r, "clndr_id"))),
            ("CurrencyObjectId", if currencies.contains(g(&r, "curr_id")) { opt(g(&r, "curr_id")) } else { V::Nil }),
            ("DefaultUnitsPerTime", num(g(&r, "def_qty_per_hr"), text("1"))),
            ("EmailAddress", opt(g(&r, "email_addr"))),
            ("EmployeeId", opt(g(&r, "employee_code"))),
            ("GUID", guid(g(&r, "guid"))),
            ("Id", text(g(&r, "rsrc_short_name"))),
            ("IsActive", flag_or(g(&r, "active_flag"), "1")),
            ("IsOverTimeAllowed", flag_or(g(&r, "ot_flag"), "0")),
            ("Name", text(g(&r, "rsrc_name"))),
            ("ObjectId", text(g(&r, "rsrc_id"))),
            ("OfficePhone", opt(g(&r, "office_phone"))),
            ("OtherPhone", opt(g(&r, "other_phone"))),
            ("OvertimeFactor", num(g(&r, "ot_factor"), V::Nil)),
            ("ParentObjectId", opt(g(&r, "parent_rsrc_id"))),
            ("PrimaryRoleObjectId", opt(g(&r, "role_id"))),
            ("ResourceNotes", memo(g(&r, "rsrc_notes"))),
            ("ResourceType", choice(RESOURCE_TYPE, g(&r, "rsrc_type"))),
            ("SequenceNumber", n0(g(&r, "rsrc_seq_num"))),
            ("ShiftObjectId", opt(g(&r, "shift_id"))),
            ("TimesheetApprovalManagerObjectId", V::Nil),
            ("Title", opt(g(&r, "rsrc_title_name"))),
            // A unit of measure belongs to Material resources only (the reader refuses it on any other kind).
            ("UnitOfMeasureObjectId", if g(&r, "rsrc_type") == "RT_Mat" { opt(g(&r, "unit_id")) } else { V::Nil }),
            ("UseTimesheets", flag_or(g(&r, "timesheet_flag"), "0")),
            ("UserObjectId", opt(g(&r, "user_id"))),
        ]);
        let _ = out.object(1, "Resource", "", &fields, |out, d| {
            for udf in resource_udfs.get(g(&r, "rsrc_id")).map(Vec::as_slice).unwrap_or_default() {
                out.plain(d, "UDF", udf);
            }
            Ok(())
        });
    }
    // A resource with no price in SAM has no RSRCRATE row, and XML import refuses a resource without a ResourceRate, so SAM's own XML did not read back (integration_structure_011 round trip). The standard behaviour keeps such a resource
    let priced: BTreeSet<String> = rows(xer, "RSRCRATE").iter().map(|r| g(r, "rsrc_id").to_owned()).collect();
    for r in rows(xer, "RSRC").iter().filter(|r| !priced.contains(g(r, "rsrc_id"))) {
        let rate = Row::from([
            ("start_date".to_owned(), String::new()),
            ("cost_per_qty".to_owned(), "0".to_owned()),
        ]);
        let id = format!("99{}", g(r, "rsrc_id"));
        out.plain(1, "ResourceRate", &rate_fields(&rate, &id, "ResourceObjectId", g(r, "rsrc_id"), &fallback));
    }
    for r in rows(xer, "RSRCRATE") {
        let mut f = rate_fields(&r, g(&r, "rsrc_rate_id"), "ResourceObjectId", g(&r, "rsrc_id"), &fallback);
        f.insert("ShiftPeriodObjectId", opt(g(&r, "shift_period_id")));
        out.plain(1, "ResourceRate", &f);
    }
    Ok(())
}

/// ResourceRole, after FinancialPeriodTemplate and before the Project.
pub(super) fn resource_roles(out: &mut Out, xer: &XerDocument) {
    for r in rows(xer, "RSRCROLE") {
        out.plain(1, "ResourceRole", &BTreeMap::from([
            ("Proficiency", proficiency(g(&r, "skill_level"))),
            ("ResourceObjectId", text(g(&r, "rsrc_id"))),
            ("RoleObjectId", text(g(&r, "role_id"))),
        ]));
    }
}

/// The project's notebook (WBSMEMO): ProjectNote elements after the WBS, the project's own topics with WBSObjectId nil.
pub(super) fn project_notes(out: &mut Out, d: usize, xer: &XerDocument, pid: &str, root_wbs: &str, wbs_ids: &BTreeSet<&str>) {
    for m in rows(xer, "WBSMEMO") {
        let wbs = g(&m, "wbs_id");
        if !(g(&m, "proj_id") == pid || g(&m, "proj_id").is_empty()) || !(wbs == root_wbs || wbs_ids.contains(wbs)) {
            continue;
        }
        out.plain(d, "ProjectNote", &BTreeMap::from([
            ("Note", match memo(g(&m, "wbs_memo")) { V::Nil => text(""), v => v }),
            ("NotebookTopicObjectId", text(g(&m, "memo_type_id"))),
            ("ObjectId", text(g(&m, "wbs_memo_id"))),
            ("ProjectObjectId", text(pid)),
            ("WBSObjectId", if wbs == root_wbs { V::Nil } else { text(wbs) }),
        ]));
    }
}

/// One TASKRSRC row as the standard ResourceAssignment; `task` is its activity's TASK row.
pub(super) fn assignment_fields(a: &Row, task: Option<&Row>) -> BTreeMap<&'static str, V> {
    let actual_units = sum(g(a, "act_reg_qty"), g(a, "act_ot_qty"));
    let actual_cost = sum(g(a, "act_reg_cost"), g(a, "act_ot_cost"));
    let remaining = value(g(a, "remain_qty"));
    let at_completion_units = actual_units + remaining;
    let rate = value(g(a, "remain_qty_per_hr"));
    let finished = !g(a, "act_end_date").is_empty();
    let units_pct = if at_completion_units > 0.0 { actual_units / at_completion_units } else if finished { 1.0 } else { 0.0 };
    let or_else = |first: &str, second: &str| date(if first.is_empty() { g(a, second) } else { first });
    let primary = task.is_some_and(|t| !g(t, "rsrc_id").is_empty() && g(t, "rsrc_id") == g(a, "rsrc_id"));
    BTreeMap::from([
        ("ActivityObjectId", text(g(a, "task_id"))),
        ("ActualCost", number(actual_cost)),
        ("ActualCurve", opt(g(a, "actual_crv"))),
        ("ActualFinishDate", date(g(a, "act_end_date"))),
        ("ActualOvertimeCost", n0(g(a, "act_ot_cost"))),
        ("ActualOvertimeUnits", n0(g(a, "act_ot_qty"))),
        ("ActualRegularCost", n0(g(a, "act_reg_cost"))),
        ("ActualRegularUnits", n0(g(a, "act_reg_qty"))),
        ("ActualStartDate", date(g(a, "act_start_date"))),
        ("ActualThisPeriodCost", n0(g(a, "act_this_per_cost"))),
        ("ActualThisPeriodUnits", n0(g(a, "act_this_per_qty"))),
        ("ActualUnits", number(actual_units)),
        ("AtCompletionCost", number(actual_cost + value(g(a, "remain_cost")))),
        // The standard behaviour writes an integral total as "12.0" when it is the sum of a fractional actual and remaining (xv-curves: 9.2 + 2.8) and
        // as "16" when both parts are whole.
        ("AtCompletionUnits", if at_completion_units.fract() == 0.0 && (actual_units.fract() != 0.0 || remaining.fract() != 0.0) { V::Text(format!("{at_completion_units:.1}")) } else { number(at_completion_units) }),
        ("CostAccountObjectId", opt(g(a, "acct_id"))),
        ("DrivingActivityDatesFlag", flag_or(g(a, "rollup_dates_flag"), "1")),
        ("FinishDate", or_else(g(a, "act_end_date"), "reend_date")),
        ("GUID", guid(g(a, "guid"))),
        ("IsCostUnitsLinked", flag_or(g(a, "cost_qty_link_flag"), "1")),
        ("IsPrimaryResource", text(if primary { "1" } else { "0" })),
        ("ObjectId", text(g(a, "taskrsrc_id"))),
        ("OvertimeFactor", num(g(a, "ot_factor"), text("0"))),
        ("PlannedCost", n0(g(a, "target_cost"))),
        ("PlannedCurve", opt(g(a, "target_crv"))),
        ("PlannedFinishDate", date(g(a, "target_end_date"))),
        ("PlannedLag", n0(g(a, "target_lag_drtn_hr_cnt"))),
        ("PlannedStartDate", date(g(a, "target_start_date"))),
        ("PlannedUnits", n0(g(a, "target_qty"))),
        ("PlannedUnitsPerTime", n0(g(a, "target_qty_per_hr"))),
        ("PricePerUnit", num(g(a, "cost_per_qty"), V::Nil)),
        ("Proficiency", proficiency(g(a, "skill_level"))),
        ("ProjectObjectId", text(g(a, "proj_id"))),
        ("RateSource", choice(RATE_SOURCE, g(a, "cost_per_qty_source_type"))),
        ("RateType", choice(RATE_TYPE, g(a, "rate_type"))),
        ("RemainingCost", n0(g(a, "remain_cost"))),
        ("RemainingCurve", opt(g(a, "remain_crv"))),
        ("RemainingDuration", number(if rate > 0.0 { remaining / rate } else { 0.0 })),
        ("RemainingFinishDate", date(g(a, "reend_date"))),
        ("RemainingLag", n0(g(a, "relag_drtn_hr_cnt"))),
        ("RemainingStartDate", date(g(a, "restart_date"))),
        ("RemainingUnits", n0(g(a, "remain_qty"))),
        ("RemainingUnitsPerTime", n0(g(a, "remain_qty_per_hr"))),
        ("ResourceCurveObjectId", opt(g(a, "curv_id"))),
        ("ResourceObjectId", opt(g(a, "rsrc_id"))),
        ("ResourceType", choice(RESOURCE_TYPE, g(a, "rsrc_type"))),
        ("RoleObjectId", opt(g(a, "role_id"))),
        ("StartDate", or_else(g(a, "act_start_date"), "restart_date")),
        ("UnitsPercentComplete", number(units_pct)),
        ("WBSObjectId", opt(task.map_or("", |t| g(t, "wbs_id")))),
    ])
}

/// One PROJCOST row as the standard ActivityExpense.
pub(super) fn expense_fields(e: &Row, task: Option<&Row>) -> BTreeMap<&'static str, V> {
    let (actual, remaining, price) = (value(g(e, "act_cost")), value(g(e, "remain_cost")), value(g(e, "cost_per_qty")));
    let units = |cost: f64| number(if price != 0.0 { cost / price } else { 0.0 });
    BTreeMap::from([
        ("AccrualType", match g(e, "cost_load_type") { "" => V::Nil, v => ACCRUAL.iter().find(|(c, _)| *c == v).map_or(V::Nil, |(_, l)| text(l)) }),
        ("ActivityObjectId", text(g(e, "task_id"))),
        ("ActualCost", n0(g(e, "act_cost"))),
        ("ActualUnits", units(actual)),
        ("AutoComputeActuals", flag_or(g(e, "auto_compute_act_flag"), "0")),
        ("CostAccountObjectId", opt(g(e, "acct_id"))),
        ("DocumentNumber", opt(g(e, "po_number"))),
        ("ExpenseCategoryObjectId", opt(g(e, "cost_type_id"))),
        ("ExpenseDescription", memo(g(e, "cost_descr"))),
        ("ExpenseItem", text(g(e, "cost_name"))),
        ("ExpensePercentComplete", number(if actual + remaining > 0.0 { actual / (actual + remaining) } else { 0.0 })),
        ("ObjectId", text(g(e, "cost_item_id"))),
        ("PlannedCost", n0(g(e, "target_cost"))),
        ("PlannedUnits", n0(g(e, "target_qty"))),
        ("PricePerUnit", n0(g(e, "cost_per_qty"))),
        ("ProjectObjectId", text(g(e, "proj_id"))),
        ("RemainingCost", n0(g(e, "remain_cost"))),
        ("RemainingUnits", units(remaining)),
        ("UnitOfMeasure", opt(g(e, "qty_name"))),
        ("Vendor", opt(g(e, "vendor_name"))),
        ("WBSObjectId", opt(task.map_or("", |t| g(t, "wbs_id")))),
    ])
}

/// RoleRateNew is the 25.12 release's; the 22.12 schema has none (refapibo-22.12.xsd), so a file for a release before 23.1 leaves it
/// out (RoleRate carries the same prices).
pub(super) fn without_role_rate_new(text: &str) -> Option<String> {
    if !text.contains("<RoleRateNew>") {
        return None;
    }
    let mut out = Vec::new();
    let mut skipping = false;
    for line in text.split("\r\n") {
        if line == "  <RoleRateNew>" {
            skipping = true;
            continue;
        }
        if skipping {
            if line == "  </RoleRateNew>" {
                skipping = false;
            }
            continue;
        }
        out.push(line);
    }
    Some(out.join("\r\n"))
}

/// schemacov5: root DocumentCategory and DocumentStatusCode elements (DOCCATG, DOCSTAT), after the notebook topics.
pub(super) fn document_lists(out: &mut Out, xer: &XerDocument) {
    for c in rows(xer, "DOCCATG") {
        out.plain(1, "DocumentCategory", &BTreeMap::from([
            ("Name", text(g(&c, "doc_catg_name"))),
            ("ObjectId", text(g(&c, "doc_catg_id"))),
            ("SequenceNumber", n0(g(&c, "seq_num"))),
        ]));
    }
    for c in rows(xer, "DOCSTAT") {
        out.plain(1, "DocumentStatusCode", &BTreeMap::from([
            ("Name", text(g(&c, "doc_status_code"))),
            ("ObjectId", text(g(&c, "doc_status_id"))),
            ("SequenceNumber", n0(g(&c, "seq_num"))),
        ]));
    }
}

/// A DOCUMENT row as the standard Document element (field names from the standard XML export).
pub(super) fn document_fields(r: &Row) -> BTreeMap<&'static str, V> {
    BTreeMap::from([
        ("Author", opt(g(r, "author_name"))),
        ("Deliverable", flag_or(g(r, "deliv_flag"), "0")),
        ("Description", memo(g(r, "doc_content"))),
        ("DocumentCategoryObjectId", opt(g(r, "doc_catg_id"))),
        ("DocumentStatusCodeObjectId", opt(g(r, "doc_status_id"))),
        ("DocumentType", text(if g(r, "doc_mgmt_type").is_empty() { "DM_Local" } else { g(r, "doc_mgmt_type") })),
        ("GUID", opt(g(r, "guid"))),
        ("ObjectId", text(g(r, "doc_id"))),
        ("ParentObjectId", opt(g(r, "parent_doc_id"))),
        ("PrivateLocation", opt(g(r, "private_loc"))),
        ("ProjectObjectId", text(g(r, "proj_id"))),
        ("PublicLocation", opt(g(r, "public_loc"))),
        ("ReferenceNumber", opt(g(r, "doc_short_name"))),
        ("RevisionDate", date(g(r, "doc_date"))),
        ("SequenceNumber", n0(g(r, "doc_seq_num"))),
        ("Title", text(g(r, "doc_name"))),
        ("Version", opt(g(r, "version_name"))),
    ])
}

/// A TASKDOC row as the standard ProjectDocument element.
pub(super) fn project_document_fields(r: &Row, pid: &str) -> BTreeMap<&'static str, V> {
    BTreeMap::from([
        ("ActivityObjectId", opt(g(r, "task_id"))),
        ("DocumentObjectId", text(g(r, "doc_id"))),
        ("IsWorkProduct", flag_or(g(r, "wp_flag"), "0")),
        ("ObjectId", text(g(r, "taskdoc_id"))),
        ("ProjectObjectId", text(pid)),
        ("WBSObjectId", opt(g(r, "wbs_id"))),
    ])
}

/// A WBSSTEP row as the standard WBSMilestone element (a root WBS element is nil, as in the ProjectNote).
pub(super) fn milestone_fields(r: &Row, pid: &str, root_wbs: &str) -> BTreeMap<&'static str, V> {
    BTreeMap::from([
        ("IsCompleted", flag_or(g(r, "complete_flag"), "0")),
        ("Name", text(g(r, "step_name"))),
        ("ObjectId", text(g(r, "wbs_step_id"))),
        ("ProjectObjectId", text(pid)),
        ("SequenceNumber", n0(g(r, "seq_num"))),
        ("WBSObjectId", if g(r, "wbs_id") == root_wbs { V::Nil } else { opt(g(r, "wbs_id")) }),
        ("Weight", n0(g(r, "step_wt"))),
    ])
}

const THRESHOLD_STATUS: &[(&str, &str)] = &[("TS_Enable", "Enabled"), ("TS_Disable", "Disabled"), ("TS_Enabled", "Enabled"), ("TS_Disabled", "Disabled")];
const THRESHOLD_PRIORITY: &[(&str, &str)] = &[("PT_Top", "Top"), ("PT_High", "High"), ("PT_Normal", "Normal"), ("PT_Low", "Low"), ("PT_Lowest", "Lowest")];

/// schemacov5: root ThresholdParameter and OverheadCode elements (THRSPARM, NONWORK), written beside the document lists.
pub(super) fn threshold_lists(out: &mut Out, xer: &XerDocument) {
    for p in rows(xer, "THRSPARM") {
        out.plain(1, "ThresholdParameter", &BTreeMap::from([
            ("Name", text(g(&p, "thresh_parm_name"))),
            ("ObjectId", text(g(&p, "thresh_parm_id"))),
        ]));
    }
    for c in rows(xer, "NONWORK") {
        out.plain(1, "OverheadCode", &BTreeMap::from([
            ("Description", opt(g(&c, "nonwork_type"))),
            ("Name", text(g(&c, "nonwork_code"))),
            ("ObjectId", text(g(&c, "nonwork_type_id"))),
            ("SequenceNumber", n0(g(&c, "seq_num"))),
        ]));
    }
}

/// A PROJTHRS row as the standard ProjectThreshold element; a window text that reads as a date is the date, anything else the
/// expression.
pub(super) fn threshold_fields(r: &Row, pid: &str) -> BTreeMap<&'static str, V> {
    let pick = |table: &[(&str, &str)], v: &str, default: &'static str| text(table.iter().find(|(k, _)| *k == v).map_or(default, |(_, l)| *l));
    let window = |v: &str| -> (V, V) {
        if v.is_empty() {
            (V::Nil, V::Nil)
        } else if v.len() >= 10 && v.as_bytes()[..4].iter().all(u8::is_ascii_digit) && v.as_bytes()[4] == b'-' {
            (date(v), V::Nil)
        } else {
            (V::Nil, text(v))
        }
    };
    let (from, from_expression) = window(g(r, "window_start"));
    let (to, to_expression) = window(g(r, "window_end"));
    BTreeMap::from([
        ("DetailToMonitor", text(if g(r, "thresh_type") == "TM_WBS" { "WBS" } else { "Activity" })),
        ("FromDate", from),
        ("FromDateExpression", from_expression),
        ("IssuePriority", pick(THRESHOLD_PRIORITY, g(r, "priority_type"), "Normal")),
        ("LowerThreshold", match g(r, "lo_parm_value") { "" => V::Nil, v => n0(v) }),
        ("OBSObjectId", match g(r, "obs_id") { "" => V::Nil, v => text(v) }),
        ("ObjectId", text(g(r, "thresh_id"))),
        ("ProjectObjectId", text(pid)),
        ("Status", pick(THRESHOLD_STATUS, g(r, "status_code"), "Enabled")),
        ("ThresholdParameterObjectId", text(g(r, "thresh_parm_id"))),
        ("ToDate", to),
        ("ToDateExpression", to_expression),
        ("UpperThreshold", match g(r, "hi_parm_value") { "" => V::Nil, v => n0(v) }),
        ("WBSObjectId", opt(g(r, "wbs_id"))),
    ])
}

fn udf_subject(table: &str) -> Option<&'static str> {
    Some(match table {
        "TASK" => "Activity", "PROJECT" => "Project", "PROJWBS" => "WBS", "RSRC" => "Resource", "TASKRSRC" => "Resource Assignment",
        "PROJCOST" => "Activity Expense", "TASKPROC" => "Activity Step", "PROJISSU" => "Project Issue", "PRORISK" | "PROJRISK" => "Project Risk",
        "DOCUMENT" => "Work Products and Documents",
        _ => return None,
    })
}

fn udf_data_type(logical: &str) -> Option<&'static str> {
    Some(match logical {
        "FT_TEXT" => "Text", "FT_START_DATE" => "Start Date", "FT_END_DATE" => "Finish Date", "FT_MONEY" => "Cost",
        "FT_FLOAT" => "Double", "FT_INT" => "Integer",
        _ => return None,
    })
}

/// The UDF children of a record of `table` (TASK, PROJWBS, PROJECT, RSRC or TASKRSRC), by the record's id: its UDFVALUE rows
/// of the fields the file defines for that subject.
pub(super) fn udfs(xer: &XerDocument, pid: &str, table: &str) -> BTreeMap<String, Vec<BTreeMap<&'static str, V>>> {
    let types: BTreeMap<String, &'static str> = rows(xer, "UDFTYPE").iter()
.filter(|t| g(t, "table_name") == table)
.filter_map(|t| udf_data_type(g(t, "logical_data_type")).map(|d| (g(t, "udf_type_id").to_owned(), d)))
.collect();
    let mut out: BTreeMap<String, Vec<BTreeMap<&'static str, V>>> = BTreeMap::new();
    for v in rows(xer, "UDFVALUE") {
        let Some(&data) = types.get(g(&v, "udf_type_id")) else { continue };
        // A resource's value has no project; every other subject's belongs to the project written.
        if table != "RSRC" && !g(&v, "proj_id").is_empty() && g(&v, "proj_id") != pid {
            continue;
        }
        let value = match data {
            "Text" => ("TextValue", text(g(&v, "udf_text"))),
            "Start Date" => ("StartDateValue", date(g(&v, "udf_date"))),
            "Finish Date" => ("FinishDateValue", date(g(&v, "udf_date"))),
            "Cost" => ("CostValue", text(g(&v, "udf_number"))),
            "Double" => ("DoubleValue", text(g(&v, "udf_number"))),
            _ => ("IntegerValue", text(g(&v, "udf_number"))),
        };
        out.entry(g(&v, "fk_id").to_owned()).or_default().push(BTreeMap::from([("TypeObjectId", text(g(&v, "udf_type_id"))), value]));
    }
    out
}
