//! Read-only, loss-aware resource extraction. Never a scheduling/cost input.
//!
//! Field names follow the standard version-22 XER mappings. Values are not evidence
//! of calculations. The caller retains the authoritative XerDocument bytes.
use crate::{Table, XerDocument};
use sam_domain::sha256;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const PROFILE: &str = "xer-resource-inspection-v1";
const TABLES: &[&str] = &["RSRC", "RSRCRATE", "TASKRSRC", "SHIFT", "SHIFTPER"];

/// Exact lexical decimal: sign, leading/trailing zeroes and precision survive.
/// This bounded grammar accepts [+-]?[0-9]+(.[0-9]+)? only. It performs no math.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct DecimalText(String);
impl DecimalText {
    pub fn parse(raw: &str) -> Result<Self, String> {
        // The standard behaviour writes a very small computed number in exponent form (real-expressway, the 7.0 release: a Units/Time of
        // 4.05800238069473E-005); it is read as the exact plain decimal it names, digit for digit.
        // Only the standard form is read: a mantissa with a decimal point, an uppercase E and a signed exponent; any other
        // exponent text ("1e3") stays malformed.
        if let Some((mantissa, exponent)) = raw.split_once('E') {
            let signed = exponent.len() > 1 && exponent.starts_with(['+', '-']) && exponent[1..].bytes().all(|b| b.is_ascii_digit());
            if !mantissa.contains('.') || !signed {
                return Err("Expected signed plain decimal digits; no rounding was attempted".into());
            }
            let plain = Self::parse(mantissa)?;
            let shift: i64 = exponent.parse().map_err(|_| "Expected a decimal exponent; no rounding was attempted".to_string())?;
            return Ok(Self(shift_point(plain.as_str(), shift)?));
        }
        let unsigned = raw.strip_prefix(['+', '-']).unwrap_or(raw);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || (unsigned.contains('.') && fraction.is_empty())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("Expected signed plain decimal digits; no rounding was attempted".into());
        }
        Ok(Self(raw.to_owned()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Plain decimal text times 10^shift, exactly (the digits move; nothing is rounded).
fn shift_point(plain: &str, shift: i64) -> Result<String, String> {
    if shift.unsigned_abs() > 64 {
        return Err("Decimal exponent is out of range; no rounding was attempted".into());
    }
    let (sign, unsigned) = match plain.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", plain.strip_prefix('+').unwrap_or(plain)),
    };
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = format!("{whole}{fraction}");
    let point = whole.len() as i64 + shift;
    let (whole, fraction) = if point <= 0 {
        (String::from("0"), format!("{}{digits}", "0".repeat(point.unsigned_abs() as usize)))
    } else if point as usize >= digits.len() {
        (format!("{digits}{}", "0".repeat(point as usize - digits.len())), String::new())
    } else {
        (digits[..point as usize].to_owned(), digits[point as usize..].to_owned())
    };
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    Ok(if fraction.is_empty() { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") })
}

#[cfg(test)]
mod exponent_tests {
    use super::*;

    /// The 7.0 release's own writing (real-expressway TASKRSRC target_qty_per_hr).
    #[test]
    fn compat_exponent_form_reads_as_its_plain_decimal() {
        assert_eq!(DecimalText::parse("4.05800238069473E-005").unwrap().as_str(), "0.0000405800238069473");
        assert_eq!(DecimalText::parse("1.5E+002").unwrap().as_str(), "150");
        assert_eq!(DecimalText::parse("-2.5E-1").unwrap().as_str(), "-0.25");
        assert!(DecimalText::parse("4.0E").is_err());
        assert!(DecimalText::parse("1e3").is_err() && DecimalText::parse("1E3").is_err() && DecimalText::parse("1.5e-3").is_err());
    }
}

/// Missing column and blank cell have different meanings. Invalid cells retain
/// their original text and an accompanying diagnostic rather than becoming zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum Cell<T> {
    Missing,
    Empty,
    Value(T),
    Invalid(String),
}
impl<T> Cell<T> {
    fn value(&self) -> Option<&T> {
        if let Self::Value(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ResourceRecord {
    pub row: usize,
    pub rsrc_id: Cell<String>,
    pub rsrc_short_name: Cell<String>,
    pub rsrc_name: Cell<String>,
    pub rsrc_type: Cell<String>,
    pub parent_rsrc_id: Cell<String>,
    pub clndr_id: Cell<String>,
    pub curr_id: Cell<String>,
    pub unit_id: Cell<String>,
    pub role_id: Cell<String>,
    /// RSRC.shift_id (STRUCTURE-013): the resource's shift.
    pub shift_id: Cell<String>,
    pub def_qty_per_hr: Cell<DecimalText>,
    pub ot_factor: Cell<DecimalText>,
    pub unknown_columns: BTreeMap<String, String>,
}

/// One SHIFT row (STRUCTURE-013): a named shift.
#[derive(Debug, Serialize)]
pub struct ShiftRecord {
    pub row: usize,
    pub shift_id: Cell<String>,
    pub shift_name: Cell<String>,
    pub unknown_columns: BTreeMap<String, String>,
}

/// One SHIFTPER row: a period of a shift, by its start hour of the day.
#[derive(Debug, Serialize)]
pub struct ShiftPeriodRecord {
    pub row: usize,
    pub shift_period_id: Cell<String>,
    pub shift_id: Cell<String>,
    pub shift_start_hr_num: Cell<DecimalText>,
    pub unknown_columns: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct ResourceRateRecord {
    pub row: usize,
    pub rsrc_rate_id: Cell<String>,
    pub rsrc_id: Cell<String>,
    /// Source text only: no timezone/date normalization or effective-rate choice.
    pub start_date: Cell<String>,
    pub shift_period_id: Cell<String>,
    pub cost_per_qty: Cell<DecimalText>,
    pub cost_per_qty2: Cell<DecimalText>,
    pub cost_per_qty3: Cell<DecimalText>,
    pub cost_per_qty4: Cell<DecimalText>,
    pub cost_per_qty5: Cell<DecimalText>,
    pub max_qty_per_hr: Cell<DecimalText>,
    pub unknown_columns: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct ResourceAssignmentRecord {
    pub row: usize,
    pub taskrsrc_id: Cell<String>,
    pub proj_id: Cell<String>,
    pub task_id: Cell<String>,
    pub rsrc_id: Cell<String>,
    pub role_id: Cell<String>,
    pub rsrc_type: Cell<String>,
    pub rate_type: Cell<String>,
    pub cost_per_qty_source_type: Cell<String>,
    pub cost_qty_link_flag: Cell<String>,
    pub rollup_dates_flag: Cell<String>,
    pub target_qty: Cell<DecimalText>,
    pub remain_qty: Cell<DecimalText>,
    pub act_reg_qty: Cell<DecimalText>,
    pub act_ot_qty: Cell<DecimalText>,
    pub target_qty_per_hr: Cell<DecimalText>,
    pub remain_qty_per_hr: Cell<DecimalText>,
    pub target_cost: Cell<DecimalText>,
    pub remain_cost: Cell<DecimalText>,
    pub act_reg_cost: Cell<DecimalText>,
    pub act_ot_cost: Cell<DecimalText>,
    pub cost_per_qty: Cell<DecimalText>,
    pub unknown_columns: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub table: String,
    /// One-based data row, excluding the %T/%F lines; None for table issues.
    pub row: Option<usize>,
    pub column: Option<String>,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct ResourceProjection {
    pub profile: &'static str,
    pub source_sha256: String,
    pub source_version: String,
    pub source_bytes: usize,
    pub resources: Vec<ResourceRecord>,
    pub rates: Vec<ResourceRateRecord>,
    pub assignments: Vec<ResourceAssignmentRecord>,
    pub shifts: Vec<ShiftRecord>,
    pub shift_periods: Vec<ShiftPeriodRecord>,
    /// Tables not extracted here. Their contents stay in the original source.
    pub unprojected_tables: BTreeMap<String, usize>,
    pub diagnostics: Vec<Diagnostic>,
    pub warning: &'static str,
}
impl ResourceProjection {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
.iter()
.any(|d| d.severity == Severity::Error)
    }
}

fn diagnostic(
    diagnostics: &mut Vec<Diagnostic>,
    severity: Severity,
    code: &'static str,
    table: &str,
    row: Option<usize>,
    column: Option<&str>,
    message: String,
) {
    diagnostics.push(Diagnostic {
        severity,
        code,
        table: table.into(),
        row,
        column: column.map(str::to_owned),
        message,
    });
}

struct RowReader<'a, 'd> {
    table: &'a Table,
    cells: &'a [String],
    row: usize,
    used: BTreeSet<String>,
    diagnostics: &'d mut Vec<Diagnostic>,
}
impl RowReader<'_, '_> {
    fn text(&mut self, field: &str) -> Cell<String> {
        self.used.insert(field.into());
        match self.table.field(field).ok().and_then(|i| self.cells.get(i)) {
            None => Cell::Missing,
            Some(raw) if raw.is_empty() => Cell::Empty,
            Some(raw) => Cell::Value(raw.clone()),
        }
    }
    fn id(&mut self, field: &str) -> Cell<String> {
        let cell = self.text(field);
        // Missing columns have one table-level diagnostic, even for empty tables.
        if cell == Cell::Empty {
            diagnostic(
                self.diagnostics,
                Severity::Error,
                "empty_identity",
                &self.table.name,
                Some(self.row),
                Some(field),
                "Required identity is blank; row retained".into(),
);
        }
        cell
    }
    fn decimal(&mut self, field: &str) -> Cell<DecimalText> {
        match self.text(field) {
            Cell::Missing => Cell::Missing,
            Cell::Empty => Cell::Empty,
            Cell::Value(raw) => match DecimalText::parse(&raw) {
                Ok(value) => Cell::Value(value),
                Err(message) => {
                    diagnostic(
                        self.diagnostics,
                        Severity::Error,
                        "invalid_decimal",
                        &self.table.name,
                        Some(self.row),
                        Some(field),
                        message,
);
                    Cell::Invalid(raw)
                }
            },
            Cell::Invalid(raw) => Cell::Invalid(raw),
        }
    }
    fn unknown(&self) -> BTreeMap<String, String> {
        self.table
.fields
.iter()
.zip(self.cells)
.filter(|(field, _)| !self.used.contains(*field))
.map(|(field, value)| (field.clone(), value.clone()))
.collect()
    }
}

/// Pure extraction from a structurally parsed XER; every resource row survives.
/// Diagnostics describe this profile, not validity or scheduling readiness.
pub fn project(xer: &XerDocument) -> ResourceProjection {
    let mut result = ResourceProjection {
        profile: PROFILE,
        source_sha256: sha256(xer.original_bytes()),
        source_version: xer.header.get(1).cloned().unwrap_or_default(),
        source_bytes: xer.original_bytes().len(),
        resources: vec![],
        rates: vec![],
        assignments: vec![],
        shifts: vec![],
        shift_periods: vec![],
        unprojected_tables: BTreeMap::new(),
        diagnostics: vec![],
        warning: "Inspection only. Exact decimal text and unprojected columns are retained; original XER bytes remain authoritative. No cost calculation, resource leveling, semantic round-trip or observed resource compatibility claim. Dates, flags and enumeration tokens are source text only. Existing scheduling guards remain unchanged.",
    };
    if !["22.12", "22.12.0"].contains(&result.source_version.as_str()) {
        diagnostic(
            &mut result.diagnostics,
            Severity::Warning,
            "unverified_version",
            "ERMHDR",
            None,
            None,
            "Field mapping is documented for version 22; this source version is unverified".into(),
);
    }
    for table in &xer.tables {
        if !TABLES.contains(&table.name.as_str()) {
            result
.unprojected_tables
.insert(table.name.clone(), table.rows.len());
            continue;
        }
        let required: &[&str] = match table.name.as_str() {
            "RSRC" => &["rsrc_id"],
            "RSRCRATE" => &["rsrc_rate_id", "rsrc_id"],
            "SHIFT" => &["shift_id"],
            "SHIFTPER" => &["shift_period_id", "shift_id"],
            _ => &["taskrsrc_id", "proj_id", "task_id"],
        };
        for field in required {
            if table.field(field).is_err() {
                diagnostic(
                    &mut result.diagnostics,
                    Severity::Error,
                    "missing_column",
                    &table.name,
                    None,
                    Some(field),
                    "Required identity column is absent; available row data retained".into(),
);
            }
        }
        let mut unknown_fields = BTreeSet::new();
        for (index, cells) in table.rows.iter().enumerate() {
            let mut r = RowReader {
                table,
                cells,
                row: index + 1,
                used: BTreeSet::new(),
                diagnostics: &mut result.diagnostics,
            };
            match table.name.as_str() {
                "RSRC" => {
                    let record = ResourceRecord {
                        row: r.row,
                        rsrc_id: r.id("rsrc_id"),
                        rsrc_short_name: r.text("rsrc_short_name"),
                        rsrc_name: r.text("rsrc_name"),
                        rsrc_type: r.text("rsrc_type"),
                        parent_rsrc_id: r.text("parent_rsrc_id"),
                        clndr_id: r.text("clndr_id"),
                        curr_id: r.text("curr_id"),
                        unit_id: r.text("unit_id"),
                        role_id: r.text("role_id"),
                        shift_id: r.text("shift_id"),
                        def_qty_per_hr: r.decimal("def_qty_per_hr"),
                        ot_factor: r.decimal("ot_factor"),
                        unknown_columns: r.unknown(),
                    };
                    unknown_fields.extend(record.unknown_columns.keys().cloned());
                    result.resources.push(record);
                }
                "SHIFT" => {
                    let record = ShiftRecord {
                        row: r.row,
                        shift_id: r.id("shift_id"),
                        shift_name: r.text("shift_name"),
                        unknown_columns: r.unknown(),
                    };
                    unknown_fields.extend(record.unknown_columns.keys().cloned());
                    result.shifts.push(record);
                }
                "SHIFTPER" => {
                    let record = ShiftPeriodRecord {
                        row: r.row,
                        shift_period_id: r.id("shift_period_id"),
                        shift_id: r.id("shift_id"),
                        shift_start_hr_num: r.decimal("shift_start_hr_num"),
                        unknown_columns: r.unknown(),
                    };
                    unknown_fields.extend(record.unknown_columns.keys().cloned());
                    result.shift_periods.push(record);
                }
                "RSRCRATE" => {
                    let record = ResourceRateRecord {
                        row: r.row,
                        rsrc_rate_id: r.id("rsrc_rate_id"),
                        rsrc_id: r.id("rsrc_id"),
                        start_date: r.text("start_date"),
                        shift_period_id: r.text("shift_period_id"),
                        cost_per_qty: r.decimal("cost_per_qty"),
                        cost_per_qty2: r.decimal("cost_per_qty2"),
                        cost_per_qty3: r.decimal("cost_per_qty3"),
                        cost_per_qty4: r.decimal("cost_per_qty4"),
                        cost_per_qty5: r.decimal("cost_per_qty5"),
                        max_qty_per_hr: r.decimal("max_qty_per_hr"),
                        unknown_columns: r.unknown(),
                    };
                    unknown_fields.extend(record.unknown_columns.keys().cloned());
                    result.rates.push(record);
                }
                _ => {
                    let record = ResourceAssignmentRecord {
                        row: r.row,
                        taskrsrc_id: r.id("taskrsrc_id"),
                        proj_id: r.id("proj_id"),
                        task_id: r.id("task_id"),
                        rsrc_id: r.text("rsrc_id"),
                        role_id: r.text("role_id"),
                        rsrc_type: r.text("rsrc_type"),
                        rate_type: r.text("rate_type"),
                        cost_per_qty_source_type: r.text("cost_per_qty_source_type"),
                        cost_qty_link_flag: r.text("cost_qty_link_flag"),
                        rollup_dates_flag: r.text("rollup_dates_flag"),
                        target_qty: r.decimal("target_qty"),
                        remain_qty: r.decimal("remain_qty"),
                        act_reg_qty: r.decimal("act_reg_qty"),
                        act_ot_qty: r.decimal("act_ot_qty"),
                        target_qty_per_hr: r.decimal("target_qty_per_hr"),
                        remain_qty_per_hr: r.decimal("remain_qty_per_hr"),
                        target_cost: r.decimal("target_cost"),
                        remain_cost: r.decimal("remain_cost"),
                        act_reg_cost: r.decimal("act_reg_cost"),
                        act_ot_cost: r.decimal("act_ot_cost"),
                        cost_per_qty: r.decimal("cost_per_qty"),
                        unknown_columns: r.unknown(),
                    };
                    unknown_fields.extend(record.unknown_columns.keys().cloned());
                    result.assignments.push(record);
                }
            }
        }
        for field in unknown_fields {
            diagnostic(
                &mut result.diagnostics,
                Severity::Warning,
                "unprojected_column",
                &table.name,
                None,
                Some(&field),
                "Column retained verbatim in each record's unknown_columns; not interpreted".into(),
);
        }
    }
    validate_references(xer, &mut result);
    result
}

/// Reference lookup distinguishes unavailable context from a dangling or
/// ambiguous ID. No row is merged, dropped or resolved by order.
type ReferenceIndex<'a> = BTreeMap<(&'a str, &'a str), Option<BTreeMap<&'a str, usize>>>;

fn reference(
    index: &ReferenceIndex<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    source: (&str, usize, &str),
    cell: &Cell<String>,
    target: (&str, &str),
) {
    let Some(id) = cell.value() else { return };
    let (table, row, field) = source;
    let (target_table, target_field) = target;
    let Some(column) = index.get(&(target_table, target_field)) else {
        diagnostic(
            diagnostics,
            Severity::Warning,
            "reference_table_absent",
            table,
            Some(row),
            Some(field),
            format!("Cannot resolve {id:?}: {target_table} table is absent"),
);
        return;
    };
    let Some(ids) = column else {
        diagnostic(
            diagnostics,
            Severity::Warning,
            "reference_column_absent",
            table,
            Some(row),
            Some(field),
            format!("Cannot resolve {id:?}: {target_table}.{target_field} is absent"),
);
        return;
    };
    let count = ids.get(id.as_str()).copied().unwrap_or(0);
    // A resource whose currency the file's CURRTYPE table does not hold: The 25.12 release imports it and gives the resource its
    // base currency (a reference case and a reference case: RSRC curr_id 17 with only USD in the file; the standard export writes curr_id 1 for every
    // resource), so the reference is a warning, not a refusal.
    if count == 0 && field == "curr_id" && target_table == "CURRTYPE" {
        diagnostic(
            diagnostics,
            Severity::Warning,
            "dangling_currency_reads_as_base",
            table,
            Some(row),
            Some(field),
            format!("Currency {id:?} is not in CURRTYPE; read as the base currency"),
);
        return;
    }
    if count != 1 {
        diagnostic(
            diagnostics,
            Severity::Error,
            if count == 0 {
                "dangling_reference"
            } else {
                "ambiguous_reference"
            },
            table,
            Some(row),
            Some(field),
            format!("Reference {id:?} matches {count} {target_table} rows; no match selected"),
);
    }
}

fn validate_references(xer: &XerDocument, result: &mut ResourceProjection) {
    // Build each identity index once rather than scan the resource/task tables
    // for every assignment. Retain multiplicity so duplicate keys stay ambiguous.
    let mut index = ReferenceIndex::new();
    for (table, field) in [
        ("RSRC", "rsrc_id"),
        ("SHIFT", "shift_id"),
        ("SHIFTPER", "shift_period_id"),
        ("CALENDAR", "clndr_id"),
        ("CURRTYPE", "curr_id"),
        ("UMEASURE", "unit_id"),
        ("ROLES", "role_id"),
        ("PROJECT", "proj_id"),
        ("TASK", "task_id"),
    ] {
        if let Ok(t) = xer.table(table) {
            let ids = t.field(field).ok().map(|column| {
                let mut ids = BTreeMap::new();
                for cells in &t.rows {
                    if let Some(value) = cells.get(column) {
                        *ids.entry(value.as_str()).or_insert(0) += 1;
                    }
                }
                ids
            });
            index.insert((table, field), ids);
        }
    }
    let mut task_projects: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    if let Ok(t) = xer.table("TASK")
        && let (Ok(task_column), Ok(project_column)) = (t.field("task_id"), t.field("proj_id"))
    {
        for row in &t.rows {
            if let (Some(task), Some(project)) = (row.get(task_column), row.get(project_column)) {
                task_projects.entry(task).or_default().push(project);
            }
        }
    }
    for (table, field) in [
        ("RSRC", "rsrc_id"),
        ("RSRCRATE", "rsrc_rate_id"),
        ("TASKRSRC", "taskrsrc_id"),
        ("SHIFT", "shift_id"),
        ("SHIFTPER", "shift_period_id"),
    ] {
        if let Ok(t) = xer.table(table)
            && let Ok(column) = t.field(field)
        {
            let mut seen = BTreeSet::new();
            for (row, cells) in t.rows.iter().enumerate() {
                if let Some(id) = cells.get(column)
                    && !id.is_empty()
                    && !seen.insert(id)
                {
                    diagnostic(
                        &mut result.diagnostics,
                        Severity::Error,
                        "duplicate_identity",
                        table,
                        Some(row + 1),
                        Some(field),
                        format!("Duplicate identity {id:?}; all rows retained"),
);
                }
            }
        }
    }
    for r in &result.resources {
        for (field, cell, target) in [
            ("parent_rsrc_id", &r.parent_rsrc_id, ("RSRC", "rsrc_id")),
            ("clndr_id", &r.clndr_id, ("CALENDAR", "clndr_id")),
            ("curr_id", &r.curr_id, ("CURRTYPE", "curr_id")),
            ("unit_id", &r.unit_id, ("UMEASURE", "unit_id")),
            ("role_id", &r.role_id, ("ROLES", "role_id")),
            ("shift_id", &r.shift_id, ("SHIFT", "shift_id")),
        ] {
            reference(
                &index,
                &mut result.diagnostics,
                ("RSRC", r.row, field),
                cell,
                target,
);
        }
    }
    for r in &result.rates {
        reference(
            &index,
            &mut result.diagnostics,
            ("RSRCRATE", r.row, "rsrc_id"),
            &r.rsrc_id,
            ("RSRC", "rsrc_id"),
);
        reference(
            &index,
            &mut result.diagnostics,
            ("RSRCRATE", r.row, "shift_period_id"),
            &r.shift_period_id,
            ("SHIFTPER", "shift_period_id"),
);
    }
    for r in &result.shift_periods {
        reference(
            &index,
            &mut result.diagnostics,
            ("SHIFTPER", r.row, "shift_id"),
            &r.shift_id,
            ("SHIFT", "shift_id"),
);
    }
    for r in &result.assignments {
        for (field, cell, target) in [
            ("proj_id", &r.proj_id, ("PROJECT", "proj_id")),
            ("task_id", &r.task_id, ("TASK", "task_id")),
            ("rsrc_id", &r.rsrc_id, ("RSRC", "rsrc_id")),
            ("role_id", &r.role_id, ("ROLES", "role_id")),
        ] {
            reference(
                &index,
                &mut result.diagnostics,
                ("TASKRSRC", r.row, field),
                cell,
                target,
);
        }
        if r.rsrc_id.value().is_none() && r.role_id.value().is_none() {
            diagnostic(&mut result.diagnostics, Severity::Warning, "assignment_target_unspecified", "TASKRSRC",
                Some(r.row), None, "Neither resource nor role identity is populated; record retained without inferring a target".into());
        }
        if let (Some(task), Some(project)) = (r.task_id.value(), r.proj_id.value())
            && let Some(matches) = task_projects.get(task.as_str())
            && matches.len() == 1
            && matches[0] != project
        {
            diagnostic(
                &mut result.diagnostics,
                Severity::Error,
                "assignment_project_mismatch",
                "TASKRSRC",
                Some(r.row),
                Some("proj_id"),
                "Assignment project differs from its referenced activity project".into(),
);
        }
    }
}
