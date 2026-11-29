use crate::Result;
use sam_domain::{
    activity_codes::{self, ActivityCode, AssignmentKind, CodeAssignment, CodeKind, CodeValue, Direction},
    workspace::ProjectDocument,
};

pub fn read(doc: &ProjectDocument) -> Result<Vec<ActivityCode>> {
    // An imported project shows the code types its file holds (resource_copy::view_document).
    let shown = crate::resource_copy::view_document(doc);
    activity_codes::edit_document(&shown)
}
fn write(doc: &mut ProjectDocument, rows: Vec<ActivityCode>) -> Result<()> {
    activity_codes::validate_rows(&rows)?;
    let assignments = activity_codes::edit_assignments(doc)?;
    activity_codes::validate_assignments(doc, &rows, &assignments)?;
    doc.activity_code_directory = rows
.into_iter()
.map(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
.collect::<Result<_>>()?;
    Ok(())
}
pub fn save_definition(
    doc: &mut ProjectDocument,
    id: String,
    name: String,
    max_length: u16,
    replace: bool,
) -> Result<()> {
    let mut rows = read(doc)?;
    let index = rows.iter().position(|r| r.id == id);
    if index.is_some() != replace {
        return Err("Choose a new Code ID or explicitly replace an existing definition".into());
    }
    if let Some(i) = index {
        rows[i].name = name;
        rows[i].max_length = max_length;
    } else {
        rows.push(ActivityCode {
            kind: CodeKind::Local,
            id,
            name,
            max_length,
            values: vec![],
            secure: false,
            scope: None,
        });
    }
    write(doc, rows)
}

/// Mark an activity code type secure, or lift the mark. Setting the state it already has is refused as no change.
pub fn set_secure(doc: &mut ProjectDocument, id: &str, secure: bool) -> Result<()> {
    let mut rows = read(doc)?;
    let code = rows.iter_mut().find(|row| row.id == id).ok_or("Unknown Code ID")?;
    if code.secure == secure {
        return Err(if secure { "This code type is already secure" } else { "This code type is not secure" }.into());
    }
    code.secure = secure;
    write(doc, rows)
}

pub fn save_directory_entry(doc: &mut ProjectDocument, code: ActivityCode, replace: bool) -> Result<()> {
    let mut rows = read(doc)?;
    let index = rows.iter().position(|row| row.id == code.id);
    if index.is_some() != replace {
        return Err("Choose a new Code ID or explicitly replace an existing definition".into());
    }
    if let Some(index) = index {
        rows[index] = code;
    } else {
        rows.push(code);
    }
    write(doc, rows)
}
pub fn remove_definition(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let mut rows = read(doc)?;
    let i = rows
.iter()
.position(|r| r.id == id)
.ok_or("Unknown Code ID")?;
    if !rows[i].values.is_empty() {
        return Err("Remove this code's values explicitly before removing its definition".into());
    }
    rows.remove(i);
    write(doc, rows)
}
pub fn save_value(
    doc: &mut ProjectDocument,
    code_id: &str,
    mut value: CodeValue,
    replace: bool,
) -> Result<()> {
    let mut rows = read(doc)?;
    let row = rows
.iter_mut()
.find(|r| r.id == code_id)
.ok_or("Unknown Code ID")?;
    let i = row.values.iter().position(|v| v.id == value.id);
    if i.is_some() != replace {
        return Err("Choose a new Value ID or explicitly replace an existing value".into());
    }
    if let Some(i) = i {
        if value.parent_id.is_none() {
            value.parent_id.clone_from(&row.values[i].parent_id);
        }
        if value.color.is_none() {
            value.color.clone_from(&row.values[i].color);
        }
        row.values[i] = value;
    } else {
        row.values.push(value);
    }
    write(doc, rows)
}
pub fn set_parent(doc: &mut ProjectDocument, code_id: &str, id: &str, parent_id: Option<String>) -> Result<()> {
    let mut rows = read(doc)?;
    let code = rows.iter_mut().find(|row| row.id == code_id).ok_or("Unknown Code ID")?;
    let value = code.values.iter_mut().find(|value| value.id == id).ok_or("Unknown Value ID")?;
    value.parent_id = parent_id;
    write(doc, rows)
}

/// Swap a value with the previous or next value that has the same parent.
pub fn move_value(doc: &mut ProjectDocument, code_id: &str, id: &str, direction: Direction) -> Result<()> {
    let mut rows = read(doc)?;
    let code = rows.iter_mut().find(|row| row.id == code_id).ok_or("Unknown Code ID")?;
    activity_codes::move_value(&mut code.values, id, direction)?;
    write(doc, rows)
}

/// Set a value's color (`#RRGGBB`, uppercase) or clear it.
pub fn set_color(doc: &mut ProjectDocument, code_id: &str, id: &str, color: Option<String>) -> Result<()> {
    let mut rows = read(doc)?;
    let code = rows.iter_mut().find(|row| row.id == code_id).ok_or("Unknown Code ID")?;
    let value = code.values.iter_mut().find(|value| value.id == id).ok_or("Unknown Value ID")?;
    if value.color == color {
        return Err(if color.is_some() { "This value already has that color" } else { "This value has no color to clear" }.into());
    }
    value.color = color;
    write(doc, rows)
}

pub fn remove_value(doc: &mut ProjectDocument, code_id: &str, id: &str) -> Result<()> {
    let mut rows = read(doc)?;
    if activity_codes::edit_assignments(doc)?
.iter()
.any(|r| r.code_id == code_id && r.value_id == id)
    {
        return Err("Clear or replace activity assignments before removing this code value".into());
    }
    let row = rows
.iter_mut()
.find(|r| r.id == code_id)
.ok_or("Unknown Code ID")?;
    let i = row
.values
.iter()
.position(|v| v.id == id)
.ok_or("Unknown Value ID")?;
    if row.values.iter().any(|value| value.parent_id.as_deref() == Some(id)) {
        return Err("Move or remove child code values before removing their parent".into());
    }
    row.values.remove(i);
    write(doc, rows)
}

pub fn assignments(doc: &ProjectDocument) -> Result<Vec<CodeAssignment>> {
    let shown = crate::resource_copy::view_document(doc);
    activity_codes::edit_assignments(&shown)
}
pub fn assign(
    doc: &mut ProjectDocument,
    activity_id: String,
    code_id: String,
    value_id: String,
    replace: bool,
) -> Result<()> {
    let codes = read(doc)?;
    let mut rows = assignments(doc)?;
    let index = rows
.iter()
.position(|r| r.activity_id == activity_id && r.code_id == code_id);
    if index.is_some() != replace {
        return Err(
            "Assign a new activity/code pair or explicitly replace its existing value".into(),
);
    }
    let row = CodeAssignment {
        kind: AssignmentKind::Local,
        activity_id,
        code_id,
        value_id,
    };
    if let Some(i) = index {
        rows[i] = row;
    } else {
        rows.push(row);
    }
    activity_codes::validate_assignments(doc, &codes, &rows)?;
    doc.activity_code_assignments = rows
.into_iter()
.map(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
.collect::<Result<_>>()?;
    Ok(())
}
pub fn clear(doc: &mut ProjectDocument, activity_id: &str, code_id: &str) -> Result<()> {
    let rows = assignments(doc)?;
    let index = rows
.iter()
.position(|r| r.activity_id == activity_id && r.code_id == code_id)
.ok_or("No activity code assignment for this exact activity/code pair")?;
    doc.activity_code_assignments.remove(index);
    Ok(())
}
/// Edit > Assign > Activity Codes, Assign: `value_id` of the code type `code_id` to every one of `activity_ids`
/// in one step, added to an activity without a value of that type and replacing the value of one that has another, as
/// The standard Assign Activity Codes window assigns to the selected activities. `code_id` is matched ignoring ASCII case (code
/// type IDs are unique that way), so the project's own spelling of its copy is kept. With `workspace_code`, the
/// workspace's Global or EPS type as `assignment_command` resolved it, the project first takes its copy of that type, or
/// refreshes the copy it holds to the workspace's current definition; a refresh that would drop a value some activity
/// still carries is refused, naming it. Refused too: no activity, an activity listed twice, an unknown activity or
/// value, and a step that would change nothing.
pub fn assign_value(
    doc: &mut ProjectDocument,
    activity_ids: &[String],
    code_id: &str,
    value_id: &str,
    workspace_code: Option<ActivityCode>,
) -> Result<()> {
    if activity_ids.is_empty() {
        return Err("Select the activities to assign the code value to".into());
    }
    let mut listed = std::collections::BTreeSet::new();
    for id in activity_ids {
        if !listed.insert(id.as_str()) {
            return Err(format!("Activity {id} is listed twice"));
        }
        if !doc.input.activities.iter().any(|a| &a.id == id) {
            return Err(format!("Activity {id} is not in this project"));
        }
    }
    let mut codes = read(doc)?;
    let before_codes = codes.clone();
    if let Some(code) = workspace_code {
        if code.scope.is_none() {
            return Err("Only a Global or EPS code type of the workspace is copied into a project when its value is assigned".into());
        }
        if !code.id.eq_ignore_ascii_case(code_id) {
            return Err(format!("The workspace code type {} is not the code type {code_id} being assigned", code.id));
        }
        match codes.iter().position(|c| c.id.eq_ignore_ascii_case(&code.id)) {
            Some(i) => {
                let held = codes[i].id.clone();
                for row in activity_codes::edit_assignments(doc)? {
                    if row.code_id == held && !code.values.iter().any(|v| v.id == row.value_id) {
                        return Err(format!(
                            "The workspace's code type {} no longer has the value {}, which activity {} carries. Remove that value from its activities first.",
                            code.id, row.value_id, row.activity_id
));
                    }
                }
                codes[i] = ActivityCode { id: held, ..code };
            }
            None => codes.push(code),
        }
        write(doc, codes.clone())?;
    }
    let code = codes
.iter()
.find(|c| c.id.eq_ignore_ascii_case(code_id))
.ok_or_else(|| format!("This project has no activity code type {code_id}"))?;
    if !code.values.iter().any(|v| v.id == value_id) {
        return Err(format!("Code type {} has no value {value_id}", code.id));
    }
    let mut rows = activity_codes::edit_assignments(doc)?;
    let before_rows = rows.clone();
    for activity in activity_ids {
        match rows.iter_mut().find(|r| &r.activity_id == activity && r.code_id == code.id) {
            Some(row) => row.value_id = value_id.to_owned(),
            None => rows.push(CodeAssignment {
                kind: AssignmentKind::Local,
                activity_id: activity.clone(),
                code_id: code.id.clone(),
                value_id: value_id.to_owned(),
            }),
        }
    }
    if rows == before_rows && codes == before_codes {
        return Err(format!("The selected activities already carry value {value_id} of code type {}", code.id));
    }
    activity_codes::validate_assignments(doc, &codes, &rows)?;
    doc.activity_code_assignments = rows
.into_iter()
.map(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
.collect::<Result<_>>()?;
    Ok(())
}

/// Edit > Assign > Activity Codes, Remove: the value of the code type `code_id` (only `value_id`, when given)
/// taken off every one of `activity_ids` that carries it, in one step. Refused when none of them does.
pub fn clear_value(doc: &mut ProjectDocument, activity_ids: &[String], code_id: &str, value_id: Option<&str>) -> Result<()> {
    let rows = assignments(doc)?;
    let gone: Vec<usize> = rows
.iter()
.enumerate()
.filter(|(_, r)| {
            activity_ids.contains(&r.activity_id)
                && r.code_id.eq_ignore_ascii_case(code_id)
                && value_id.is_none_or(|v| r.value_id == v)
        })
.map(|(i, _)| i)
.collect();
    if gone.is_empty() {
        return Err(match value_id {
            Some(v) => format!("None of the selected activities carries value {v} of code type {code_id}"),
            None => format!("None of the selected activities carries a value of code type {code_id}"),
        });
    }
    for i in gone.into_iter().rev() {
        doc.activity_code_assignments.remove(i);
    }
    Ok(())
}

/// The command Edit > Assign > Activity Codes sends to assign `value_id` of the code type `code_id` to `activity_ids`
///. `lists` is the workspace's Global and EPS list and `eps_path` the project's EPS node with every node above
/// it (`global_dictionaries::eps_path`). A type of the workspace list is assigned through the project's copy: the
/// command carries the copy (`workspace_code`) when the project does not hold it yet or holds an older one, which makes
/// the step a reviewed activity-code-definition change; otherwise it assigns directly. Refused: a type of an EPS node
/// the project does not sit under (the standard behaviour shows a project only the EPS types of its own branch; this also holds for a copy
/// the project kept after it moved), an unknown type, and a value the type does not have.
pub fn assignment_command(
    doc: &ProjectDocument,
    lists: &sam_domain::global_dictionaries::GlobalDictionaries,
    eps_path: &[String],
    activity_ids: Vec<String>,
    code_id: &str,
    value_id: &str,
) -> Result<crate::Command> {
    let own = read(doc)?;
    let held = own.iter().find(|c| c.id.eq_ignore_ascii_case(code_id));
    let entry = lists.activity_codes.iter().find(|c| c.definition.id.eq_ignore_ascii_case(code_id));
    if let Some(scope) = entry.map(|e| &e.scope).or_else(|| held.and_then(|c| c.scope.as_ref()))
        && !scope.visible_on(eps_path)
    {
        return Err(format!(
            "Activity code type {code_id} belongs to {}, which this project does not sit under in the EPS, so its values cannot be assigned here.",
            scope.label()
));
    }
    let workspace_code = match entry {
        Some(entry) => {
            if !entry.definition.values.iter().any(|v| v.id == value_id) {
                return Err(format!("Code type {} has no value {value_id}", entry.definition.id));
            }
            let copy = sam_domain::global_dictionaries::project_copy(entry);
            let current = held.is_some_and(|c| ActivityCode { id: copy.id.clone(), ..c.clone() } == copy);
            (!current).then_some(copy)
        }
        None => {
            let code = held.ok_or_else(|| format!("This project has no activity code type {code_id}"))?;
            if !code.values.iter().any(|v| v.id == value_id) {
                return Err(format!("Code type {} has no value {value_id}", code.id));
            }
            None
        }
    };
    Ok(crate::Command::AssignActivityCodeValue {
        activity_ids,
        code_id: code_id.to_owned(),
        value_id: value_id.to_owned(),
        workspace_code,
    })
}

/// A workspace copy a reviewed request carries (`AssignActivityCodeValue`'s `workspace_code`, from a request file or
/// another client) checked against the workspace itself: it must be exactly the project copy of a listed Global or EPS
/// type the project sees. The desktop builds the copy through `assignment_command`, which checks the same.
pub fn require_workspace_copy(
    lists: &sam_domain::global_dictionaries::GlobalDictionaries,
    eps_path: &[String],
    code: &ActivityCode,
) -> Result<()> {
    let entry = lists
.activity_codes
.iter()
.find(|c| c.definition.id.eq_ignore_ascii_case(&code.id))
.ok_or_else(|| format!("The workspace lists no Global or EPS activity code type {}", code.id))?;
    if !entry.scope.visible_on(eps_path) {
        return Err(format!(
            "Activity code type {} belongs to {}, which this project does not sit under in the EPS, so its values cannot be assigned here.",
            code.id,
            entry.scope.label()
));
    }
    let copy = sam_domain::global_dictionaries::project_copy(entry);
    if (ActivityCode { id: copy.id.clone(), ..code.clone() }) != copy {
        return Err(format!("The copy of activity code type {} is not the workspace's current definition. Reload and assign again.", code.id));
    }
    Ok(())
}

pub fn require_unreferenced(doc: &ProjectDocument, activity_id: &str) -> Result<()> {
    if doc.activity_code_assignments.is_empty() {
        return Ok(());
    }
    if assignments(doc)?
.iter()
.any(|r| r.activity_id == activity_id)
    {
        return Err(
            "Clear this activity's code assignments before deleting it".into(),
);
    }
    Ok(())
}
