//! Reflections, part 2 (CONTROLS-005): project code types and values, activity field
//! definitions and values (UDFs), and calendars join the tracked kinds. A child of
//! `reflections`; the comparison, conflict states, Preview and Undo are the parent's. This
//! file holds what is specific to these records: how each is read into the normalized view,
//! the existing commands that merge it, and the refusal to touch secure code types (a
//! reflection never grants the access item edit_secure_codes).
use super::{Command, Fields, IdMap, Keys, Result, Row, Session, View, current_source, fields, text, to_value};
use sam_domain::{
    activity_codes::{ActivityCode, CodeValue},
    activity_udf::{self, DataType, FieldValue},
    workspace::ProjectDocument,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Kinds a base written before part 2 does not record.
pub(super) const PART2_KINDS: [&str; 4] = ["code_type", "udf", "udf_value", "calendar"];

/// Code commands a reflection edit may carry; each names its code type in `id` or `code_id`.
const CODE_EDITS: [&str; 6] = [
    "save_activity_code_definition", "remove_activity_code_definition", "save_activity_code_value",
    "set_activity_code_value_parent", "remove_activity_code_value", "set_activity_code_value_color",
];

fn scalar(value: &FieldValue) -> Result<Value> {
    let mut object = to_value(value)?;
    let map = object.as_object_mut().ok_or("Malformed activity field value")?;
    for key in ["kind", "activity_id", "field_id"] {
        map.remove(key);
    }
    map.values().next().cloned().ok_or_else(|| "Malformed activity field value".into())
}

fn type_name(data_type: &DataType) -> Result<String> {
    to_value(data_type)?.as_str().map(str::to_owned).ok_or_else(|| "Malformed activity field type".into())
}

/// Code types and values, activity field definitions and values, and calendars, by key.
/// A code value's key is its token "CODE/VALUE"; a field value's key is "ACTIVITY/FIELD"
/// (each end a key of its own kind), like a code assignment's.
pub(super) fn dictionary_view(doc: &ProjectDocument, keys: &Keys, out: &mut View) -> Result<()> {
    for raw in &doc.activity_code_directory {
        let code = ActivityCode::read(raw).map_err(|e| format!("Reflections need recognized activity code records: {e}"))?;
        out.get_mut("code_type").unwrap().insert(keys.key("code_type", &code.id), fields(vec![
            ("id", code.id.clone().into()),
            ("name", code.name.clone().into()),
            ("max_length", code.max_length.into()),
        ]));
        for value in &code.values {
            let id = format!("{}/{}", code.id, value.id);
            let parent = value.parent_id.as_ref().map_or(Value::Null, |p| keys.key("code_value", &format!("{}/{p}", code.id)).into());
            out.get_mut("code_value").unwrap().insert(keys.key("code_value", &id), fields(vec![
                ("id", id.into()),
                ("name", value.name.clone().into()),
                ("description", value.description.clone().into()),
                ("parent", parent),
                ("color", value.color.clone().map_or(Value::Null, Value::from)),
            ]));
        }
    }
    let (definitions, values) = activity_udf::edit_document(doc).map_err(|e| format!("Reflections need recognized activity field records: {e}"))?;
    for d in &definitions {
        out.get_mut("udf").unwrap().insert(keys.key("udf", &d.id), fields(vec![
            ("id", d.id.clone().into()),
            ("name", d.name.clone().into()),
            ("data_type", type_name(&d.data_type)?.into()),
        ]));
    }
    for v in &values {
        let key = format!("{}/{}", keys.key("activity", v.activity_id()), keys.key("udf", v.field_id()));
        out.get_mut("udf_value").unwrap().insert(key, fields(vec![("value", scalar(v)?)]));
    }
    for c in doc.input.calendars() {
        out.get_mut("calendar").unwrap().insert(keys.key("calendar", &c.id), fields(vec![
            ("id", c.id.clone().into()),
            ("working_weekdays", to_value(&c.working_weekdays)?),
            ("work_intervals", to_value(&c.work_intervals)?),
            ("weekday_intervals", to_value(&c.weekday_intervals)?),
            ("exceptions", Value::Array(c.exceptions.clone())),
            ("hours_per_day", to_value(&c.hours_per_day)?),
            ("hours_per_week", to_value(&c.hours_per_week)?),
            ("hours_per_month", to_value(&c.hours_per_month)?),
            ("hours_per_year", to_value(&c.hours_per_year)?),
            ("calendar_type", to_value(&c.calendar_type)?),
            ("base", c.base_calendar_id.as_deref().map_or(Value::Null, |b| keys.key("calendar", b).into())),
        ]));
    }
    Ok(())
}

// ---- Secure code types -----------------------------------------------------------------------

fn secure_codes(doc: &ProjectDocument) -> BTreeSet<String> {
    doc.activity_code_directory.iter().filter_map(|raw| ActivityCode::read(raw).ok())
.filter(|code| code.secure).map(|code| code.id.to_ascii_lowercase()).collect()
}

fn secure_refusal(code: &str) -> String {
    format!("Code type {code} is secure; a reflection never edits or merges a secure code type, which needs the access item edit_secure_codes. Nothing was written")
}

/// A reflection edit of a code type that is secure in the working copy is refused.
pub(super) fn refuse_secure_edit(doc: &ProjectDocument, raw: &Value) -> Result<()> {
    let tag = raw.get("command").and_then(Value::as_str).unwrap_or_default();
    if !CODE_EDITS.contains(&tag) {
        return Ok(());
    }
    let code = raw.get("code_id").or_else(|| raw.get("id")).and_then(Value::as_str).unwrap_or_default();
    if secure_codes(doc).contains(&code.to_ascii_lowercase()) {
        return Err(secure_refusal(code));
    }
    Ok(())
}

/// A merge of code type or value changes into a code type that is secure in the source is refused.
pub(super) fn refuse_secure_merge(source: &ProjectDocument, apply: &[&Row]) -> Result<()> {
    let secure = secure_codes(source);
    for row in apply.iter().filter(|r| matches!(r.kind.as_str(), "code_type" | "code_value")) {
        let code = row.key.trim_start_matches('+').split('/').next().unwrap_or_default();
        if secure.contains(&code.to_ascii_lowercase()) {
            return Err(secure_refusal(code));
        }
    }
    Ok(())
}

// ---- Merge -------------------------------------------------------------------------------------

/// The selected changes grouped by record, as the parent's merge groups them.
pub(super) struct Plan<'a> {
    records: BTreeMap<(&'a str, &'a str), (&'static str, Vec<&'a Row>)>,
    refl: &'a View,
}

impl<'a> Plan<'a> {
    pub(super) fn new(apply: &[&'a Row], refl: &'a View) -> Self {
        let mut records: BTreeMap<(&str, &str), (&'static str, Vec<&Row>)> = BTreeMap::new();
        for row in apply {
            records.entry((row.kind.as_str(), row.key.as_str())).or_insert((row.op, vec![])).1.push(row);
        }
        Self { records, refl }
    }

    fn of(&self, kind: &str, op: &str) -> Vec<(&'a str, Vec<&'a Row>)> {
        self.records.iter().filter(|((k, _), (o, _))| *k == kind && *o == op).map(|((_, key), (_, rows))| (*key, rows.clone())).collect()
    }

    /// The record as the merge should leave it: the reflection's whole record for an
    /// addition, otherwise the source's with the selected fields replaced.
    fn target(&self, kind: &str, key: &str, rows: &[&Row], source: &View) -> Fields {
        let mut f = if rows[0].op == "add" {
            self.refl[kind][key].clone()
        } else {
            source.get(kind).and_then(|k| k.get(key)).cloned().unwrap_or_default()
        };
        for row in rows {
            if let Some(field) = &row.field {
                f.insert(field.clone(), row.reflection.clone());
            }
        }
        f
    }
}

fn selected(rows: &[&Row], field: &str) -> bool {
    rows.iter().any(|r| r.field.as_deref() == Some(field))
}

fn split(id: &str) -> Result<(String, String)> {
    id.split_once('/').map(|(a, b)| (a.to_owned(), b.to_owned())).ok_or_else(|| "Malformed code value key".into())
}

fn optional(f: &Fields, key: &str) -> Option<String> {
    f.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn calendar_json(f: &Fields, base: Option<String>) -> Result<sam_domain::schedule::Calendar> {
    let mut object = serde_json::Map::new();
    for key in ["id", "working_weekdays", "work_intervals", "exceptions", "hours_per_day", "hours_per_week", "hours_per_month", "hours_per_year"] {
        object.insert(key.into(), f.get(key).cloned().unwrap_or(Value::Null));
    }
    if let Some(shifts) = f.get("weekday_intervals").filter(|v| v.as_object().is_some_and(|m| !m.is_empty())) {
        object.insert("weekday_intervals".into(), shifts.clone());
    }
    if let Some(kind) = f.get("calendar_type").filter(|v| !v.is_null()) {
        object.insert("calendar_type".into(), kind.clone());
    }
    if let Some(base) = base {
        object.insert("base_calendar_id".into(), base.into());
    }
    serde_json::from_value(Value::Object(object)).map_err(|e| format!("The calendar record cannot be merged: {e}"))
}

fn definition_command(id: String, name: String, data_type: &str, replace: bool) -> Result<Command> {
    Ok(match data_type {
        "text" => Command::SaveActivityTextField { id, name, replace },
        "indicator" => Command::SaveActivityIndicatorField { id, name, replace },
        "integer" => Command::SaveActivityIntegerField { id, name, replace },
        "number" => Command::SaveActivityNumberField { id, name, replace },
        "cost" | "start_date" | "finish_date" => Command::SaveActivityExactField {
            id, name, replace,
            data_type: serde_json::from_value(Value::String(data_type.into())).map_err(|e| e.to_string())?,
        },
        other => return Err(format!("activity field type {other:?} cannot be merged")),
    })
}

fn removal_command(id: String, data_type: &str) -> Result<Command> {
    Ok(match data_type {
        "text" => Command::RemoveActivityTextField { id },
        "indicator" => Command::RemoveActivityIndicatorField { id },
        "integer" => Command::RemoveActivityIntegerField { id },
        "number" => Command::RemoveActivityNumberField { id },
        "cost" | "start_date" | "finish_date" => Command::RemoveActivityExactField { id },
        other => return Err(format!("activity field type {other:?} cannot be merged")),
    })
}

fn set_command(activity_id: String, field_id: String, data_type: &str, value: &Value, replace: bool) -> Result<Command> {
    let bad = |e: serde_json::Error| format!("The field value cannot be merged: {e}");
    Ok(match data_type {
        "text" => Command::SetActivityFieldText { activity_id, field_id, text: value.as_str().ok_or("A text value is required")?.to_owned(), replace },
        "indicator" => Command::SetActivityFieldIndicator { activity_id, field_id, color: serde_json::from_value(value.clone()).map_err(bad)?, replace },
        "integer" => Command::SetActivityFieldInteger { activity_id, field_id, integer: serde_json::from_value(value.clone()).map_err(bad)?, replace },
        "number" => Command::SetActivityFieldNumber { activity_id, field_id, number: serde_json::from_value(value.clone()).map_err(bad)?, replace },
        "cost" | "start_date" | "finish_date" => Command::SetActivityFieldExact { activity_id, field_id, value: value.as_str().ok_or("A text value is required")?.to_owned(), replace },
        other => return Err(format!("activity field type {other:?} cannot be merged")),
    })
}

fn clear_command(activity_id: String, field_id: String, data_type: &str) -> Result<Command> {
    Ok(match data_type {
        "text" => Command::ClearActivityFieldText { activity_id, field_id },
        "indicator" => Command::ClearActivityFieldIndicator { activity_id, field_id },
        "integer" => Command::ClearActivityFieldInteger { activity_id, field_id },
        "number" => Command::ClearActivityFieldNumber { activity_id, field_id },
        "cost" | "start_date" | "finish_date" => Command::ClearActivityFieldExact { activity_id, field_id },
        other => return Err(format!("activity field type {other:?} cannot be merged")),
    })
}

impl Session {
    /// The data type name of one activity field in the source as it stands.
    fn field_type(&self, field_id: &str, change: &str) -> Result<String> {
        let (definitions, _) = activity_udf::edit_document(self.document())?;
        let definition = definitions.iter().find(|d| d.id == field_id).ok_or_else(|| format!("Merging {change}: the activity field {field_id} is not in the source; select its addition too"))?;
        type_name(&definition.data_type)
    }

    /// Calendars, code types and values, activity field definitions: additions (a base or
    /// parent first), then edits, before anything that uses them.
    pub(super) fn apply_dictionaries(&mut self, plan: &Plan, source: &View, ids: &mut IdMap, added: &BTreeSet<(String, String)>) -> Result<()> {
        let mut pending = plan.of("calendar", "add");
        while !pending.is_empty() {
            let ready = pending.iter().position(|(key, rows)| {
                let base = text(&plan.target("calendar", key, rows, source), "base");
                !pending.iter().any(|(other, _)| *other == base)
            }).ok_or("The added calendars form a cycle")?;
            let (key, rows) = pending.remove(ready);
            let f = plan.target("calendar", key, &rows, source);
            let base = match f.get("base").and_then(Value::as_str) {
                Some(b) => Some(current_source("calendar", b, ids, added, &rows[0].change)?),
                None => None,
            };
            self.run(&rows[0].change, Command::AddCalendar { calendar: calendar_json(&f, base)? }, ids)?;
        }
        for (key, rows) in plan.of("calendar", "modify") {
            let f = plan.target("calendar", key, &rows, source);
            let base = match f.get("base").and_then(Value::as_str) {
                Some(b) => Some(current_source("calendar", b, ids, added, &rows[0].change)?),
                None => None,
            };
            self.run(&rows[0].change, Command::CalendarUpdate { calendar: calendar_json(&f, base)? }, ids)?;
        }
        for op in ["add", "modify"] {
            for (key, rows) in plan.of("code_type", op) {
                let f = plan.target("code_type", key, &rows, source);
                let max_length = f.get("max_length").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).ok_or("The code type length is not valid")?;
                self.run(&rows[0].change, Command::SaveActivityCodeDefinition { id: text(&f, "id"), name: text(&f, "name"), max_length, replace: op == "modify" }, ids)?;
            }
        }
        let mut pending = plan.of("code_value", "add");
        while !pending.is_empty() {
            let ready = pending.iter().position(|(key, rows)| {
                let parent = text(&plan.target("code_value", key, rows, source), "parent");
                !pending.iter().any(|(other, _)| *other == parent)
            }).ok_or("The added code values form a cycle")?;
            let (key, rows) = pending.remove(ready);
            let f = plan.target("code_value", key, &rows, source);
            let change = &rows[0].change;
            let (code_id, id) = split(&text(&f, "id"))?;
            let parent_id = match f.get("parent").and_then(Value::as_str) {
                Some(p) => Some(split(&current_source("code_value", p, ids, added, change)?)?.1),
                None => None,
            };
            let value = CodeValue { id, name: text(&f, "name"), description: text(&f, "description"), parent_id, color: optional(&f, "color") };
            self.run(change, Command::SaveActivityCodeValue { code_id, value, replace: false }, ids)?;
        }
        for (key, rows) in plan.of("code_value", "modify") {
            let f = plan.target("code_value", key, &rows, source);
            let change = &rows[0].change;
            let (code_id, id) = split(&current_source("code_value", key, ids, added, change)?)?;
            let value = CodeValue { id: id.clone(), name: text(&f, "name"), description: text(&f, "description"), parent_id: None, color: None };
            self.run(change, Command::SaveActivityCodeValue { code_id: code_id.clone(), value, replace: true }, ids)?;
            if selected(&rows, "parent") {
                let parent_id = match f.get("parent").and_then(Value::as_str) {
                    Some(p) => Some(split(&current_source("code_value", p, ids, added, change)?)?.1),
                    None => None,
                };
                self.run(change, Command::SetActivityCodeValueParent { code_id: code_id.clone(), id: id.clone(), parent_id }, ids)?;
            }
            if selected(&rows, "color") {
                self.run(change, Command::SetActivityCodeValueColor { code_id, id, color: optional(&f, "color") }, ids)?;
            }
        }
        for op in ["add", "modify"] {
            for (key, rows) in plan.of("udf", op) {
                let f = plan.target("udf", key, &rows, source);
                let command = definition_command(text(&f, "id"), text(&f, "name"), &text(&f, "data_type"), op == "modify")?;
                self.run(&rows[0].change, command, ids)?;
            }
        }
        Ok(())
    }

    /// Activity field values set and cleared, after the activities and definitions exist
    /// and before any activity or definition is removed.
    pub(super) fn apply_field_values(&mut self, plan: &Plan, source: &View, ids: &mut IdMap, added: &BTreeSet<(String, String)>) -> Result<()> {
        for op in ["add", "modify", "delete"] {
            for (key, rows) in plan.of("udf_value", op) {
                let change = &rows[0].change;
                let (activity, field) = key.split_once('/').ok_or("Malformed field value key")?;
                let activity_id = current_source("activity", activity, ids, added, change)?;
                let field_id = current_source("udf", field, ids, added, change)?;
                let data_type = self.field_type(&field_id, change)?;
                let command = if op == "delete" {
                    clear_command(activity_id, field_id, &data_type)?
                } else {
                    let (_, values) = activity_udf::edit_document(self.document())?;
                    let replace = values.iter().any(|v| v.activity_id() == activity_id && v.field_id() == field_id);
                    let f = plan.target("udf_value", key, &rows, source);
                    set_command(activity_id, field_id, &data_type, f.get("value").unwrap_or(&Value::Null), replace)?
                };
                self.run(change, command, ids)?;
            }
        }
        Ok(())
    }

    /// Removals, after every activity, value and assignment that used the record has been
    /// changed: field definitions, code values (children first), code types, calendars
    /// (those no other calendar is based on first).
    pub(super) fn apply_dictionary_removals(&mut self, plan: &Plan, ids: &mut IdMap, added: &BTreeSet<(String, String)>) -> Result<()> {
        for (key, rows) in plan.of("udf", "delete") {
            let change = &rows[0].change;
            let id = current_source("udf", key, ids, added, change)?;
            let data_type = self.field_type(&id, change)?;
            self.run(change, removal_command(id, &data_type)?, ids)?;
        }
        let mut pending = vec![];
        for (key, rows) in plan.of("code_value", "delete") {
            pending.push((current_source("code_value", key, ids, added, &rows[0].change)?, rows[0].change.clone()));
        }
        while !pending.is_empty() {
            let parents: BTreeSet<String> = self.document().activity_code_directory.iter().filter_map(|raw| ActivityCode::read(raw).ok())
.flat_map(|code| code.values.into_iter().filter_map(move |v| Some(format!("{}/{}", code.id, v.parent_id?)))).collect();
            let ready = pending.iter().position(|(id, _)| !parents.contains(id)).unwrap_or(0);
            let (id, change) = pending.remove(ready);
            let (code_id, id) = split(&id)?;
            self.run(&change, Command::RemoveActivityCodeValue { code_id, id }, ids)?;
        }
        for (key, rows) in plan.of("code_type", "delete") {
            let id = current_source("code_type", key, ids, added, &rows[0].change)?;
            self.run(&rows[0].change, Command::RemoveActivityCodeDefinition { id }, ids)?;
        }
        let mut pending = vec![];
        for (key, rows) in plan.of("calendar", "delete") {
            pending.push((current_source("calendar", key, ids, added, &rows[0].change)?, rows[0].change.clone()));
        }
        while !pending.is_empty() {
            let ready = pending.iter().position(|(id, _)| sam_domain::calendars::dependents(&self.document().input, id).is_empty()).unwrap_or(0);
            let (id, change) = pending.remove(ready);
            self.run(&change, Command::DeleteCalendar { id }, ids)?;
        }
        Ok(())
    }
}
