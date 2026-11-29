//! commands side is `sam_commands::adopt`, whose header says how to add a family).
use sam_domain::workspace::ProjectDocument;

/// Tables whose typed rows are compared with the file's own typing: a row the edit changed is written as the cells that
/// differ, in the file's own row; a row gone from the document goes from the file.
pub const TYPED_TABLES: &[&str] = &["UDFTYPE", "UDFVALUE", "TASKRSRC", "TASKMEMO", "TASKPROC", "ACTVTYPE", "ACTVCODE", "TASKACTV", "PCATTYPE", "PCATVAL", "PROJPCAT", "RCATTYPE", "RCATVAL", "RSRCRCAT", "ROLECATTYPE", "ROLECATVAL", "ROLERCAT", "ASGNMNTCATTYPE", "ASGNMNTCATVAL", "ASGNMNTACAT"];

/// Every table a family typed from the file projects (the typed rows are never rewritten wholesale: a row the file has
/// stays as the file has it, a row it lacks is added).
pub const FAMILY_TABLES: &[&str] = &[
    "RSRC", "RSRCRATE", "ROLES", "RSRCROLE", "ROLERATE", "RSRCCURVDATA", "SHIFT", "SHIFTPER", "TASKRSRC",
    "TASKMEMO", "TASKPROC", "UDFTYPE", "UDFVALUE", "ACTVTYPE", "ACTVCODE", "TASKACTV", "PCATTYPE", "PCATVAL", "PROJPCAT",
    "RCATTYPE", "RCATVAL", "RSRCRCAT", "ROLECATTYPE", "ROLECATVAL", "ROLERCAT", "ASGNMNTCATTYPE", "ASGNMNTCATVAL", "ASGNMNTACAT",
    "ACCOUNT", "COSTTYPE", "PROJCOST", "PROJISSU", "PROJTHRS", "THRSPARM", "PRORISK", "PROJRISK", "RISKTYPE",
];

/// Tables of a typed family in which only new rows are added (the file's own are never changed through SAM).
pub const ADDED_ONLY_TABLES: &[&str] = &["THRSPARM"];

/// The resource and role records typed with the file's resources: compared with the file's own typing
/// like `TYPED_TABLES`, but written by record (`source_schedule::merge_records`): a changed resource or role is written
/// as the cells that differ into the file's own RSRC / ROLES row, its rates into the file's own RSRCRATE / ROLERATE
/// rows of that resource or role in their order; a record the file lacks is added. A file row is never dropped for a
/// record the document does not hold (removing a resource or role is refused where it is made, commands
/// `resource_writeback`).
pub const RECORD_TABLES: &[&str] = &["RSRC", "RSRCRATE", "ROLES", "ROLERATE"];

/// The document holds records typed from its file, one line per family (the `held` check of its `Family`).
pub fn holds_typed(d: &ProjectDocument) -> bool {
    !d.resource_directory.is_empty() || !d.resource_details.is_empty()
        || !d.activity_notes.is_empty() || !d.activity_udf_definitions.is_empty()
        || d.activity_details.iter().any(|v| v["kind"] == "sam_weighted_step_v1")
        || !d.activity_code_directory.is_empty() || !d.activity_code_assignments.is_empty()
        || !d.structure_codes.is_empty() || !d.subject_udfs.is_empty()
        || d.input.activities.iter().any(|a| !a.resources.is_empty())
        || !d.adopted_families.is_empty()
        || !d.cost_accounts.is_empty() || !d.expense_categories.is_empty() || !d.activity_expenses.is_empty()
        || !d.project_risks.is_empty() || !d.project_issues.is_empty() || !d.thresholds.is_empty()
}

/// The project code types of the file (PCATTYPE / PCATVAL) and this project's own project-code assignments (PROJPCAT), as
/// SAM types them (`enterprise_codes_xer`, `structure_codes_xer`). Only the project's own codes (`structure_codes` below
/// types resource and role codes too); an assignment of a value the file does not define is an error.
pub fn project_codes(
    source: &sam_domain::workspace::XerSource,
    project_code: &str,
    project_id: &str,
) -> Result<(Vec<sam_domain::structure_codes::CodeType>, Vec<sam_domain::structure_codes::Assignment>), String> {
    use sam_domain::structure_codes::Subject;
    let (xer, _) = crate::retained_project(source, Some(project_code))?;
    let imported = crate::enterprise_codes_xer::read(&xer)?;
    let types: Vec<_> = imported.types.iter().filter(|t| t.subject == Subject::Project).cloned().collect();
    let none = std::collections::BTreeSet::new();
    let (assignments, _) = crate::structure_codes_xer::assignments(&xer, &imported, project_id, &none, &none)?;
    Ok((types, assignments.into_iter().filter(|a| a.subject == Subject::Project).collect()))
}

/// The project and WBS fields of the file (UDFTYPE rows of PROJECT and PROJWBS, one SAM field each) and their values
/// (UDFVALUE), as SAM types them. A field is left in the file when its type is not one SAM writes (an Indicator), or a
/// value is not in SAM's one spelling for its type. `wbs_of`: the file's WBS code (PROJWBS.wbs_short_name) to the
/// project's WBS ID. Resource fields are typed with their values by the resource's short name; assignment
/// fields are not (they need typed assignments).
pub fn subject_udfs(
    source: &sam_domain::workspace::XerSource,
    project_code: &str,
    project_id: &str,
    wbs_of: &dyn Fn(&str) -> Option<String>,
    activity_of: &dyn Fn(&str) -> Option<String>,
) -> Result<(Vec<sam_domain::subject_udf::Definition>, Vec<sam_domain::subject_udf::FieldValue>), String> {
    use sam_domain::subject_udf::{DataType, Definition, FieldValue, Subject, check_value};
    let (xer, source_project) = crate::retained_project(source, Some(project_code))?;
    let (Ok(types), Ok(values)) = (xer.table("UDFTYPE"), xer.table("UDFVALUE")) else { return Ok((Vec::new(), Vec::new())) };
    let (type_id, table_name, label, logical) = (types.field("udf_type_id")?, types.field("table_name")?, types.field("udf_type_label")?, types.field("logical_data_type")?);
    let (v_type, v_fk) = (values.field("udf_type_id")?, values.field("fk_id")?);
    let (v_date, v_number, v_text) = (values.field("udf_date")?, values.field("udf_number")?, values.field("udf_text")?);
    let wbs_codes: std::collections::BTreeMap<String, String> = match xer.table("PROJWBS") {
        Ok(t) => {
            let (id, owner, code) = (t.field("wbs_id")?, t.field("proj_id")?, t.field("wbs_short_name")?);
            t.rows.iter().filter(|r| r[owner] == source_project).map(|r| (r[id].clone(), r[code].clone())).collect()
        }
        Err(_) => Default::default(),
    };
    // A resource field's value names the resource by its short name, as the typed resource directory does.
    let resource_names: std::collections::BTreeMap<String, String> = match xer.table("RSRC") {
        Ok(t) => match (t.field("rsrc_id"), t.field("rsrc_short_name")) {
            (Ok(id), Ok(short)) => t.rows.iter().map(|r| (r[id].clone(), r[short].trim().to_owned())).collect(),
            _ => Default::default(),
        },
        Err(_) => Default::default(),
    };
    // An assignment field's value names the assignment `<activity ID>/<resource short name>`.
    let assignment_names: std::collections::BTreeMap<String, String> = match (xer.table("TASKRSRC"), xer.table("TASK")) {
        (Ok(a), Ok(t)) => match (a.field("taskrsrc_id"), a.field("task_id"), a.field("rsrc_id"), t.field("task_id"), t.field("task_code")) {
            (Ok(id), Ok(task), Ok(rsrc), Ok(t_id), Ok(t_code)) => {
                let codes: std::collections::BTreeMap<&str, &str> = t.rows.iter().map(|r| (r[t_id].as_str(), r[t_code].as_str())).collect();
                a.rows.iter().filter_map(|r| {
                    let (code, short) = (codes.get(r[task].as_str())?, resource_names.get(&r[rsrc])?);
                    let activity = activity_of(code)?;
                    (!short.is_empty()).then(|| (r[id].clone(), format!("{activity}/{short}")))
                }).collect()
            }
            _ => Default::default(),
        },
        _ => Default::default(),
    };
    let mut definitions: Vec<Definition> = Vec::new();
    let mut out_values: Vec<FieldValue> = Vec::new();
    for row in &types.rows {
        let subject = match row[table_name].as_str() {
            "PROJECT" => Subject::Project,
            "PROJWBS" => Subject::Wbs,
            "RSRC" => Subject::Resource,
            "TASKRSRC" => Subject::Assignment,
            _ => continue,
        };
        let data_type = match row[logical].as_str() {
            "FT_TEXT" => DataType::Text,
            "FT_INT" => DataType::Integer,
            "FT_FLOAT" | "FT_DOUBLE" => DataType::Number,
            "FT_MONEY" => DataType::Cost,
            "FT_START_DATE" => DataType::StartDate,
            "FT_END_DATE" => DataType::FinishDate,
            _ => continue,
        };
        let field_id = format!("UDF{}", row[type_id]);
        let mut mine = Vec::new();
        let mut ok = true;
        for v in values.rows.iter().filter(|v| v[v_type] == row[type_id]) {
            let subject_id = match subject {
                Subject::Project if v[v_fk] == source_project => project_id.to_owned(),
                Subject::Wbs => match wbs_codes.get(&v[v_fk]).and_then(|code| wbs_of(code)) {
                    Some(id) => id,
                    None => continue,
                },
                Subject::Resource => match resource_names.get(&v[v_fk]) {
                    Some(short) if !short.is_empty() => short.clone(),
                    _ => continue,
                },
                Subject::Assignment => match assignment_names.get(&v[v_fk]) {
                    Some(name) => name.clone(),
                    None => continue,
                },
                _ => continue,
            };
            let cell = match data_type {
                DataType::Text => &v[v_text],
                DataType::StartDate | DataType::FinishDate => &v[v_date],
                _ => &v[v_number],
            };
            if cell.is_empty() || check_value(data_type, cell).is_err() {
                ok = false;
                break;
            }
            mine.push(FieldValue { subject, subject_id, field_id: field_id.clone(), value: cell.clone() });
        }
        if !ok {
            continue;
        }
        definitions.push(Definition { subject, id: field_id, name: row[label].clone(), data_type, default_value: None });
        out_values.extend(mine);
    }
    Ok((definitions, out_values))
}

/// The project, resource and role code types of the file (PCATTYPE / RCATTYPE / ROLECATTYPE and their values) and the
/// assignments of this project and of the file's resources and roles (PROJPCAT / RSRCRCAT / ROLERCAT), as SAM types
/// them. A resource or role is named by its short name, as the typed resource directory names it; the
/// caller keeps only the assignments whose resource or role the document holds (`ProjectDocument` typing decides that).
/// An assignment of a value the file does not define is an error.
pub fn structure_codes(
    source: &sam_domain::workspace::XerSource,
    project_code: &str,
    project_id: &str,
) -> Result<(Vec<sam_domain::structure_codes::CodeType>, Vec<sam_domain::structure_codes::Assignment>, Vec<crate::structure_codes_xer::AssignmentLink>), String> {
    use sam_domain::structure_codes::Subject;
    let (xer, _) = crate::retained_project(source, Some(project_code))?;
    let imported = crate::enterprise_codes_xer::read(&xer)?;
    let types: Vec<_> = imported.types.clone();
    let names = |table: &str, column: &str| -> std::collections::BTreeSet<String> {
        xer.table(table).ok().and_then(|t| t.field(column).ok().map(|i| t.rows.iter().map(|r| r[i].trim().to_owned()).collect())).unwrap_or_default()
    };
    let (resources, roles) = (names("RSRC", "rsrc_short_name"), names("ROLES", "role_short_name"));
    let (assignments, _) = crate::structure_codes_xer::assignments(&xer, &imported, project_id, &resources, &roles)?;
    let links = crate::structure_codes_xer::assignment_links(&xer, &imported)?;
    Ok((types, assignments.into_iter().filter(|a| a.subject != Subject::Assignment).collect(), links))
}
