//! XLSX exchange, part 2: the subjects layout (EXCHANGE-007, SAM's own specification; the project documentation).
//!
//! The same XER tables as part 1, but each worksheet is named for its subject (Activities,
//! Resources, Relationships,...) and row 1 shows display column titles ("Activity Name") instead of
//! XER field names. The `_SAM` sheet lists which worksheet holds which XER table, so import never
//! guesses: it maps each title back to its XER field, or accepts the XER field name itself, and a
//! title or name it does not know is refused with the cell named. Titles are modelled on the standard
//! column names but are SAM's; no parity is claimed.
use crate::Table;
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, String>;

/// One worksheet of the subjects layout: its name and the title shown over each field of its table.
#[derive(Debug)]
pub struct SheetLayout {
    pub sheet: String,
    pub titles: Vec<String>,
}

/// The subject a table is shown under; a table without a subject keeps its XER table name.
pub fn subject(table: &str) -> Option<&'static str> {
    Some(match table {
        "PROJECT" => "Projects",
        "PROJWBS" => "WBS",
        "TASK" => "Activities",
        "TASKPRED" => "Relationships",
        "RSRC" => "Resources",
        "TASKRSRC" => "Resource Assignments",
        "RSRCRATE" => "Resource Rates",
        "ROLES" => "Roles",
        "CALENDAR" => "Calendars",
        "ACTVTYPE" => "Activity Code Types",
        "ACTVCODE" => "Activity Codes",
        "TASKACTV" => "Activity Code Assignments",
        "UDFTYPE" => "UDF Types",
        "UDFVALUE" => "UDF Values",
        "CURRTYPE" => "Currencies",
        "UMEASURE" => "Units of Measure",
        _ => return None,
    })
}

/// Every (table, field, display title). A field not listed shows its XER field name.
const TITLES: &[(&str, &str, &str)] = &[
    // PROJECT
    ("PROJECT", "proj_id", "Project Internal ID"),
    ("PROJECT", "proj_short_name", "Project ID"),
    ("PROJECT", "clndr_id", "Default Calendar Internal ID"),
    ("PROJECT", "plan_start_date", "Planned Start"),
    ("PROJECT", "scd_end_date", "Scheduled Finish"),
    ("PROJECT", "last_recalc_date", "Data Date"),
    ("PROJECT", "add_date", "Date Added"),
    // PROJWBS
    ("PROJWBS", "wbs_id", "WBS Internal ID"),
    ("PROJWBS", "proj_id", "Project Internal ID"),
    ("PROJWBS", "obs_id", "OBS Internal ID"),
    ("PROJWBS", "seq_num", "Sequence Number"),
    ("PROJWBS", "wbs_short_name", "WBS Code"),
    ("PROJWBS", "wbs_name", "WBS Name"),
    ("PROJWBS", "parent_wbs_id", "Parent WBS Internal ID"),
    // TASK
    ("TASK", "task_id", "Activity Internal ID"),
    ("TASK", "task_code", "Activity ID"),
    ("TASK", "task_name", "Activity Name"),
    ("TASK", "proj_id", "Project Internal ID"),
    ("TASK", "wbs_id", "WBS Internal ID"),
    ("TASK", "clndr_id", "Calendar Internal ID"),
    ("TASK", "task_type", "Activity Type"),
    ("TASK", "duration_type", "Duration Type"),
    ("TASK", "status_code", "Activity Status"),
    ("TASK", "complete_pct_type", "Percent Complete Type"),
    ("TASK", "phys_complete_pct", "Physical Percent Complete"),
    ("TASK", "target_drtn_hr_cnt", "Original Duration (h)"),
    ("TASK", "remain_drtn_hr_cnt", "Remaining Duration (h)"),
    ("TASK", "total_float_hr_cnt", "Total Float (h)"),
    ("TASK", "free_float_hr_cnt", "Free Float (h)"),
    ("TASK", "target_start_date", "Planned Start"),
    ("TASK", "target_end_date", "Planned Finish"),
    ("TASK", "act_start_date", "Actual Start"),
    ("TASK", "act_end_date", "Actual Finish"),
    ("TASK", "early_start_date", "Early Start"),
    ("TASK", "early_end_date", "Early Finish"),
    ("TASK", "late_start_date", "Late Start"),
    ("TASK", "late_end_date", "Late Finish"),
    ("TASK", "restart_date", "Remaining Early Start"),
    ("TASK", "reend_date", "Remaining Early Finish"),
    ("TASK", "cstr_type", "Primary Constraint"),
    ("TASK", "cstr_date", "Primary Constraint Date"),
    ("TASK", "cstr_type2", "Secondary Constraint"),
    ("TASK", "cstr_date2", "Secondary Constraint Date"),
    ("TASK", "rsrc_id", "Primary Resource Internal ID"),
    // TASKPRED
    ("TASKPRED", "task_pred_id", "Relationship Internal ID"),
    ("TASKPRED", "task_id", "Successor Internal ID"),
    ("TASKPRED", "pred_task_id", "Predecessor Internal ID"),
    ("TASKPRED", "proj_id", "Successor Project Internal ID"),
    ("TASKPRED", "pred_proj_id", "Predecessor Project Internal ID"),
    ("TASKPRED", "pred_type", "Relationship Type"),
    ("TASKPRED", "lag_hr_cnt", "Lag (h)"),
    // RSRC
    ("RSRC", "rsrc_id", "Resource Internal ID"),
    ("RSRC", "parent_rsrc_id", "Parent Resource Internal ID"),
    ("RSRC", "rsrc_name", "Resource Name"),
    ("RSRC", "rsrc_short_name", "Resource ID"),
    ("RSRC", "rsrc_type", "Resource Type"),
    ("RSRC", "clndr_id", "Calendar Internal ID"),
    ("RSRC", "email_addr", "Email Address"),
    ("RSRC", "employee_code", "Employee ID"),
    ("RSRC", "role_id", "Primary Role Internal ID"),
    // TASKRSRC
    ("TASKRSRC", "taskrsrc_id", "Assignment Internal ID"),
    ("TASKRSRC", "task_id", "Activity Internal ID"),
    ("TASKRSRC", "proj_id", "Project Internal ID"),
    ("TASKRSRC", "rsrc_id", "Resource Internal ID"),
    ("TASKRSRC", "role_id", "Role Internal ID"),
    ("TASKRSRC", "target_qty", "Budgeted Units"),
    ("TASKRSRC", "remain_qty", "Remaining Units"),
    ("TASKRSRC", "act_reg_qty", "Actual Regular Units"),
    ("TASKRSRC", "target_start_date", "Planned Start"),
    ("TASKRSRC", "target_end_date", "Planned Finish"),
    // RSRCRATE
    ("RSRCRATE", "rsrc_rate_id", "Rate Internal ID"),
    ("RSRCRATE", "rsrc_id", "Resource Internal ID"),
    ("RSRCRATE", "max_qty_per_hr", "Max Units per Hour"),
    ("RSRCRATE", "start_date", "Effective Date"),
    ("RSRCRATE", "cost_per_qty", "Price per Unit"),
    // ROLES
    ("ROLES", "role_id", "Role Internal ID"),
    ("ROLES", "parent_role_id", "Parent Role Internal ID"),
    ("ROLES", "role_name", "Role Name"),
    ("ROLES", "role_short_name", "Role ID"),
    ("ROLES", "seq_num", "Sequence Number"),
    // CALENDAR
    ("CALENDAR", "clndr_id", "Calendar Internal ID"),
    ("CALENDAR", "clndr_name", "Calendar Name"),
    ("CALENDAR", "clndr_type", "Calendar Type"),
    ("CALENDAR", "proj_id", "Project Internal ID"),
    ("CALENDAR", "default_flag", "Default"),
    ("CALENDAR", "day_hr_cnt", "Hours per Day"),
    ("CALENDAR", "week_hr_cnt", "Hours per Week"),
    ("CALENDAR", "month_hr_cnt", "Hours per Month"),
    ("CALENDAR", "year_hr_cnt", "Hours per Year"),
    ("CALENDAR", "clndr_data", "Calendar Data"),
    // ACTVTYPE
    ("ACTVTYPE", "actv_code_type_id", "Code Type Internal ID"),
    ("ACTVTYPE", "actv_code_type", "Code Type Name"),
    ("ACTVTYPE", "actv_short_len", "Code Length"),
    ("ACTVTYPE", "seq_num", "Sequence Number"),
    ("ACTVTYPE", "proj_id", "Project Internal ID"),
    ("ACTVTYPE", "actv_code_type_scope", "Scope"),
    // ACTVCODE
    ("ACTVCODE", "actv_code_id", "Code Internal ID"),
    ("ACTVCODE", "actv_code_type_id", "Code Type Internal ID"),
    ("ACTVCODE", "parent_actv_code_id", "Parent Code Internal ID"),
    ("ACTVCODE", "short_name", "Code Value"),
    ("ACTVCODE", "actv_code_name", "Code Description"),
    ("ACTVCODE", "seq_num", "Sequence Number"),
    // TASKACTV
    ("TASKACTV", "task_id", "Activity Internal ID"),
    ("TASKACTV", "actv_code_type_id", "Code Type Internal ID"),
    ("TASKACTV", "actv_code_id", "Code Internal ID"),
    ("TASKACTV", "proj_id", "Project Internal ID"),
    // UDFTYPE
    ("UDFTYPE", "udf_type_id", "UDF Internal ID"),
    ("UDFTYPE", "table_name", "Subject Area"),
    ("UDFTYPE", "udf_type_name", "UDF Title"),
    ("UDFTYPE", "udf_type_label", "UDF Label"),
    ("UDFTYPE", "logical_data_type", "UDF Data Type"),
    // UDFVALUE
    ("UDFVALUE", "udf_type_id", "UDF Internal ID"),
    ("UDFVALUE", "fk_id", "Record Internal ID"),
    ("UDFVALUE", "proj_id", "Project Internal ID"),
    ("UDFVALUE", "udf_text", "Text Value"),
    ("UDFVALUE", "udf_number", "Number Value"),
    ("UDFVALUE", "udf_date", "Date Value"),
    ("UDFVALUE", "udf_code_id", "Code Internal ID"),
];

/// The display title of a field of a table; `None` shows the XER field name itself.
pub fn title(table: &str, field: &str) -> Option<&'static str> {
    TITLES.iter().find(|(t, f, _)| *t == table && *f == field).map(|(_, _, title)| *title)
}

/// The worksheet name and column titles for a table. A title is used only if it is unique within the
/// table and is not another field's XER name, so the reverse mapping on import is never ambiguous;
/// otherwise the field keeps its XER name. A worksheet name is the subject, or the table name when
/// the table has no subject or the subject is already taken (compared without regard to case).
pub fn layout(table: &Table, taken: &mut BTreeSet<String>) -> Result<SheetLayout> {
    let mut titles: Vec<String> = table.fields.iter().map(|f| title(&table.name, f).unwrap_or(f).to_owned()).collect();
    let fields: BTreeSet<&str> = table.fields.iter().map(String::as_str).collect();
    for i in 0..titles.len() {
        let clash = titles[i] != table.fields[i]
            && (fields.contains(titles[i].as_str()) || titles.iter().enumerate().any(|(j, t)| j != i && *t == titles[i]));
        if clash {
            titles[i] = table.fields[i].clone();
        }
    }
    // A second pass: a field that fell back to its name must not equal another field's title either.
    for i in 0..titles.len() {
        if titles.iter().enumerate().any(|(j, t)| j != i && *t == titles[i]) {
            return Err(format!("Table {} has two columns that would show the title \"{}\"", table.name, titles[i]));
        }
    }
    let wanted = subject(&table.name).map(str::to_owned);
    let sheet = match wanted {
        Some(name) if !taken.contains(&name.to_ascii_lowercase()) => name,
        _ => table.name.clone(),
    };
    if !taken.insert(sheet.to_ascii_lowercase()) {
        return Err(format!("Worksheet name {sheet} is used twice (table {})", table.name));
    }
    Ok(SheetLayout { sheet, titles })
}

/// The XER field names behind the title cells of a worksheet. A cell is a known title of the table or
/// the XER field name itself; anything else is refused with its address.
pub fn fields_from_titles(table: &str, sheet: &str, cells: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(cells.len());
    for (c, cell) in cells.iter().enumerate() {
        if let Some((_, field, _)) = TITLES.iter().find(|(t, _, title)| *t == table && title == cell) {
            out.push((*field).to_owned());
        } else if !cell.is_empty() && !cell.chars().any(char::is_whitespace) {
            out.push(cell.clone()); // an XER field name
        } else {
            return Err(format!(
                "Worksheet {sheet} cell {}: \"{cell}\" is neither a column title of table {table} nor an XER field name",
                crate::xlsx::address(0, c)
));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &str, fields: &[&str]) -> Table {
        Table { name: name.into(), fields: fields.iter().map(|f| (*f).to_owned()).collect(), rows: vec![] }
    }

    #[test]
    fn no_two_fields_of_one_table_share_a_title_and_no_title_is_a_field_name() {
        for (t, f, ti) in TITLES {
            assert_eq!(title(t, f), Some(*ti));
            assert!(ti.chars().any(char::is_whitespace) || ti.chars().next().unwrap().is_uppercase(), "{ti}");
            assert_eq!(TITLES.iter().filter(|(t2, _, ti2)| t2 == t && ti2 == ti).count(), 1, "{t} repeats the title {ti}");
            assert_eq!(TITLES.iter().filter(|(t2, f2, _)| t2 == t && f2 == f).count(), 1, "{t}.{f} is listed twice");
        }
    }

    #[test]
    fn layout_uses_subject_and_titles_and_falls_back_to_names() {
        let mut taken = BTreeSet::new();
        let l = layout(&table("TASK", &["task_id", "task_name", "mystery_field"]), &mut taken).unwrap();
        assert_eq!(l.sheet, "Activities");
        assert_eq!(l.titles, ["Activity Internal ID", "Activity Name", "mystery_field"]);
        let other = layout(&table("ZZTABLE", &["a"]), &mut taken).unwrap();
        assert_eq!(other.sheet, "ZZTABLE");
        // The subject is already taken (case-insensitively): the table name is used instead.
        let again = layout(&table("TASK", &["task_id"]), &mut taken).unwrap();
        assert_eq!(again.sheet, "TASK");
        assert!(layout(&table("TASK", &["task_id"]), &mut taken).is_err(), "the table name is taken too");
    }

    #[test]
    fn a_title_that_equals_another_field_name_is_not_used() {
        let mut taken = BTreeSet::new();
        // "Activity Name" cannot be a XER field name (it has a space), but a field literally named so would clash.
        let l = layout(&table("TASK", &["task_name", "Activity Name"]), &mut taken).unwrap();
        assert_eq!(l.titles, ["task_name", "Activity Name"]);
    }

    #[test]
    fn titles_map_back_to_fields_and_unknown_cells_are_refused() {
        let cells: Vec<String> = ["Activity ID", "task_name", "Duration (made up)"].iter().map(|s| (*s).to_owned()).collect();
        let err = fields_from_titles("TASK", "Activities", &cells).unwrap_err();
        assert!(err.contains("C1") && err.contains("Duration (made up)"), "{err}");
        let ok = fields_from_titles("TASK", "Activities", &cells[..2]).unwrap();
        assert_eq!(ok, ["task_code", "task_name"]);
    }
}
