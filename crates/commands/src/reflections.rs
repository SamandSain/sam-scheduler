//! Reviewed reflections (CONTROLS-005, headless): create a working copy of one local project,
//! edit it, compare it field by field with the source since creation, and merge explicitly
//! selected changes back with an explicit rule for every conflict. Undo merge restores the
//! exact source values while the merge result is unchanged. Records are matched through the
//! identity ledger in `sam_domain::reflections`, never by ID text. Shared by SQLite and
//! Axum/PostgreSQL through Request, stage, preview and report.
use crate::{Command, RenumberRow, Result, Session, json, lan::ProjectRevision, validate};
use sam_domain::{
    activity_codes::CodeAssignment,
    project_issues::{self, ProjectIssue},
    reflections::{self as rf, IdMap, MergeRecord, Reflection, Status},
    schedule::{Hours, SignedHours},
    workspace::{ProjectDocument, ProjectState},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[path = "reflection_dictionaries.rs"]
mod dictionaries;

/// The storage limit of a saved project state, shared with summarization: reflection work
/// refuses at Preview when the state would exceed it, on both stores.
pub const MAX_STATE_BYTES: usize = crate::summaries::MAX_STATE_BYTES;

/// The commands a reflection accepts; each changes only tracked fields.
pub const EDIT_COMMANDS: [&str; 62] = [
    "upsert_activity", "upsert_activity_precise", "upsert_typed_activity", "delete_activity", "renumber_activities",
    "add_wbs", "edit_wbs", "delete_wbs", "add_resource", "edit_resource", "delete_resource",
    "assign_activity_code", "clear_activity_code", "save_issue", "remove_issue",
    // Relationships, progress and constraints (CONTROLS-005 part 1).
    "link", "add_relationship", "add_relationship_precise", "set_relationship", "set_relationship_precise", "set_relationship_lag", "unlink",
    "activity_progress",
    "as_late_as_possible", "start_on_or_after", "start_on_or_before", "start_on", "finish_on_or_after", "finish_on_or_before",
    "finish_on", "mandatory_start", "mandatory_finish",
    // Code dictionaries, activity fields (UDFs) and calendars (CONTROLS-005 part 2).
    "save_activity_code_definition", "remove_activity_code_definition", "save_activity_code_value", "set_activity_code_value_parent",
    "remove_activity_code_value", "set_activity_code_value_color",
    "save_activity_text_field", "remove_activity_text_field", "save_activity_indicator_field", "remove_activity_indicator_field",
    "save_activity_integer_field", "remove_activity_integer_field", "save_activity_number_field", "remove_activity_number_field",
    "save_activity_exact_field", "remove_activity_exact_field",
    "set_activity_field_text", "clear_activity_field_text", "set_activity_field_indicator", "clear_activity_field_indicator",
    "set_activity_field_integer", "clear_activity_field_integer", "set_activity_field_number", "clear_activity_field_number",
    "set_activity_field_exact", "clear_activity_field_exact",
    "add_calendar", "calendar_update", "delete_calendar", "assign_activity_calendar",
];

/// Activity fields added to the comparison by CONTROLS-005 part 1. A reflection created
/// before then has a base without them (and without relationships); those are left out of
/// its comparison and merge check, so an older reflection behaves exactly as it did.
const PROGRESS_FIELDS: [&str; 4] = ["status", "actual_start", "actual_finish", "remaining_duration_hours"];
const PART1_ACTIVITY_FIELDS: [&str; 5] = ["status", "actual_start", "actual_finish", "remaining_duration_hours", "constraints"];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    CreateReflection { id: String, name: String },
    EditReflection { commands: Vec<Value> },
    MergeReflection {
        select: Vec<String>,
        #[serde(default)]
        resolutions: BTreeMap<String, Use>,
    },
    UndoMerge,
    DiscardReflection,
}

/// The explicit rule for one conflicting change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    Reflection,
    Source,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub reflection_report: Value,
    pub preview_sha256: String,
}

pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one reflection change; use reflection-report for a read-only view".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before working with a reflection".into());
    }
    for change in &r.changes {
        crate::on_command_stack(|| match change {
            Change::CreateReflection { id, name } => s.create_reflection(id, name),
            Change::EditReflection { commands } => s.edit_reflection(commands),
            Change::MergeReflection { select, resolutions } => s.merge_reflection(select, resolutions),
            Change::UndoMerge => s.undo_reflection_merge(),
            Change::DiscardReflection => s.discard_reflection(),
        })?;
    }
    Ok(s)
}

pub fn preview(s: &Session) -> Result<Preview> {
    let reflection_report = report(s)?;
    let preview_sha256 = sam_domain::sha256(&json(&(s.revision(), s.state(), &reflection_report))?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, reflection_report, preview_sha256 })
}

fn state_bytes(state: &ProjectState) -> Result<usize> {
    Ok(json(state)?.len())
}

/// Read-only view: the reflection, how each tracked record's identity stands on both sides,
/// and (while open) every change with its conflict state and allowed rules.
pub fn report(s: &Session) -> Result<Value> {
    let bytes = state_bytes(s.state())?;
    let reflection = match rf::edit_state(&s.state().reflections) {
        Ok(r) => r,
        Err(error) => return Ok(json!({"scope": rf::SCOPE, "unavailable": error, "records_retained": s.state().reflections.len()})),
    };
    let Some(r) = reflection else {
        return Ok(json!({"scope": rf::SCOPE, "reflection": Value::Null, "state_bytes": bytes, "state_limit_bytes": MAX_STATE_BYTES}));
    };
    let mut out = json!({
        "scope": rf::SCOPE,
        "reflection": {"id": r.id, "name": r.name, "status": r.status, "created_from_revision": r.created_from_revision},
        "identity": identity_rows(&r, s.document()),
        "state_bytes": bytes,
        "state_limit_bytes": MAX_STATE_BYTES,
    });
    match &r.merge {
        None => match compare(&r, s.document()) {
            Ok(rows) => {
                let count = |state: &str| rows.iter().filter(|row| row.state == state).count();
                out["counts"] = json!({"changes": rows.len(), "clean": count("clean"), "conflicts": count("conflict"), "already_in_source": count("already_in_source")});
                out["changes"] = serde_json::to_value(&rows).map_err(|e| e.to_string())?;
            }
            Err(error) => out["changes_unavailable"] = error.into(),
        },
        Some(merge) => {
            out["merge"] = json!({"rows": merge.rows, "undo_available": source_sha(s.state())? == merge.after_sha256});
        }
    }
    Ok(out)
}

// ---- Identity ----------------------------------------------------------------------------

/// Current IDs of every tracked kind, read leniently so that the ledger can follow any
/// document, including records this build does not recognize.
fn current_ids(doc: &ProjectDocument) -> BTreeMap<&'static str, BTreeSet<String>> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut out = BTreeMap::new();
    out.insert("activity", doc.input.activities.iter().map(|a| a.id.clone()).collect());
    out.insert("wbs", doc.input.wbs.iter().map(|w| w.id.clone()).collect());
    out.insert("resource", doc.resource_directory.iter().map(|r| r.id.clone()).collect());
    out.insert("code_value", doc.activity_code_directory.iter().flat_map(|code| {
        let id = text(code, "id");
        code.get("values").and_then(Value::as_array).into_iter().flatten()
.filter_map(move |v| Some(format!("{}/{}", id.clone()?, text(v, "id")?)))
    }).collect());
    out.insert("issue", doc.project_issues.iter().filter_map(|i| text(i, "id")).collect());
    // they had no tokens, so every existing one showed as added in the reflection).
    out.insert("code_type", doc.activity_code_directory.iter().filter_map(|c| text(c, "id")).collect());
    out.insert("udf", doc.activity_udf_definitions.iter().filter_map(|d| text(d, "id")).collect());
    out.insert("calendar", doc.input.calendars().map(|c| c.id.clone()).collect());
    // Activity expenses (REFLECT-4, costs).
    out.insert("expense", doc.activity_expenses.iter().filter_map(|e| text(e, "id")).collect());
    out
}

fn tokens(doc: &ProjectDocument) -> IdMap {
    current_ids(doc).into_iter()
.map(|(kind, ids)| (kind.to_owned(), ids.into_iter().map(|id| (id.clone(), Some(id))).collect()))
.collect()
}

/// Follow one state change: activities renamed together (named by the change) keep their
/// tokens; a token whose record is gone becomes null and never comes back.
pub(crate) fn follow(before: &ProjectDocument, after: &ProjectDocument, renames: &[(String, String)], ids: &mut IdMap) {
    let (b, a) = (current_ids(before), current_ids(after));
    for (kind, tokens) in ids.iter_mut() {
        let (Some(was), Some(now)) = (b.get(kind.as_str()), a.get(kind.as_str())) else { continue };
        let moved: BTreeMap<&str, &str> = if kind == "activity" {
            renames.iter().filter(|(old, new)| was.contains(old) && now.contains(new)).map(|(o, n)| (o.as_str(), n.as_str())).collect()
        } else {
            BTreeMap::new()
        };
        for current in tokens.values_mut() {
            let Some(id) = current.clone() else { continue };
            if let Some(new) = moved.get(id.as_str()) {
                *current = Some((*new).to_owned());
            } else if !now.contains(&id) {
                *current = None;
            }
        }
    }
}

/// The source side of the ledger follows the source's own changes in the same state change.
/// A change that also rewrites the reflection record is the reflection workflow itself,
/// which sets the ledger explicitly.
pub(crate) fn follow_source(previous: &ProjectState, next: &mut ProjectState, renames: &[(String, String)]) {
    if next.reflections.len() != 1 || previous.reflections != next.reflections {
        return;
    }
    if renames.is_empty() && current_ids(&previous.document) == current_ids(&next.document) {
        return;
    }
    let Ok(Some(mut r)) = rf::edit_state(&next.reflections) else { return };
    let before = r.source_ids.clone();
    follow(&previous.document, &next.document, renames, &mut r.source_ids);
    if r.source_ids != before
        && let Ok(value) = r.write()
    {
        next.reflections[0] = value;
    }
}

fn identity_rows(r: &Reflection, source: &ProjectDocument) -> Vec<Value> {
    let (src_now, refl_now) = (current_ids(source), current_ids(&r.document));
    let state = |id: &Option<String>, token: &str| match id {
        None => "deleted",
        Some(id) if id == token => "same",
        Some(_) => "renamed",
    };
    let mut rows = vec![];
    for (kind, tokens) in &r.source_ids {
        for (token, source_id) in tokens {
            let reflection_id = r.reflection_ids.get(kind).and_then(|t| t.get(token)).cloned().flatten();
            let (s, f) = (state(source_id, token), state(&reflection_id, token));
            if s == "same" && f == "same" {
                continue;
            }
            // Another record now holds the token's original ID on that side.
            let reused = |now: &BTreeMap<&str, BTreeSet<String>>, id: &Option<String>| {
                id.as_deref() != Some(token.as_str()) && now.get(kind.as_str()).is_some_and(|ids| ids.contains(token))
            };
            rows.push(json!({
                "kind": kind, "token": token,
                "source": source_id, "source_state": s, "source_id_reused": reused(&src_now, source_id),
                "reflection": reflection_id, "reflection_state": f, "reflection_id_reused": reused(&refl_now, &reflection_id),
            }));
        }
    }
    rows
}

// ---- Normalized view -----------------------------------------------------------------------

/// Tracked records by kind and key, with references written as keys. A key is a token, or
/// "+ID" for a record that has none (added after the reflection was created).
type Fields = BTreeMap<String, Value>;
type View = BTreeMap<String, BTreeMap<String, Fields>>;

const KINDS: [&str; 12] = ["wbs", "resource", "activity", "code_type", "code_value", "assignment", "udf", "udf_value", "calendar", "relationship", "issue", "expense"];

fn relationship_key(predecessor: &str, successor: &str) -> String {
    format!("{predecessor}>{successor}")
}

/// Which build wrote a base: 0 before part 1 (no relationship kind), 1 before part 2 (no
/// calendar kind), 2 before part 4 (no expense kind, no resource price), 3 now. A reflection
/// keeps comparing and merging exactly what its base recorded; what it never recorded is
/// dropped from both views and the merge self-check.
fn generation(base: &View) -> u8 {
    if !base.contains_key("relationship") {
        0
    } else if !base.contains_key("calendar") {
        1
    } else if !base.contains_key("expense") {
        2
    } else {
        3
    }
}

fn fit(view: &mut View, generation: u8) {
    if generation < 1 {
        view.remove("relationship");
        for record in view.get_mut("activity").into_iter().flat_map(|k| k.values_mut()) {
            for field in PART1_ACTIVITY_FIELDS {
                record.remove(field);
            }
        }
    }
    if generation < 2 {
        for kind in dictionaries::PART2_KINDS {
            view.remove(kind);
        }
        for record in view.get_mut("activity").into_iter().flat_map(|k| k.values_mut()) {
            record.remove("calendar");
        }
    }
    if generation < 3 {
        view.remove("expense");
        for record in view.get_mut("resource").into_iter().flat_map(|k| k.values_mut()) {
            record.remove("price");
        }
    }
}

struct Keys(BTreeMap<String, BTreeMap<String, String>>);

impl Keys {
    fn new(ids: &IdMap) -> Self {
        Self(ids.iter().map(|(kind, tokens)| {
            (kind.clone(), tokens.iter().filter_map(|(token, id)| Some((id.clone()?, token.clone()))).collect())
        }).collect())
    }
    fn key(&self, kind: &str, id: &str) -> String {
        self.0.get(kind).and_then(|m| m.get(id)).cloned().unwrap_or_else(|| format!("+{id}"))
    }
}

fn to_value(value: &impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

fn fields(pairs: Vec<(&str, Value)>) -> Fields {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn view(doc: &ProjectDocument, ids: &IdMap) -> Result<View> {
    // the file that are not typed yet (issues, expenses) are not compared, so a merge never touches them.
    let retained = doc.source_xer.is_some();
    let typed = crate::resource_copy::view_document(doc);
    let doc: &ProjectDocument = &typed;
    let keys = Keys::new(ids);
    let mut out: View = KINDS.iter().map(|k| ((*k).to_owned(), BTreeMap::new())).collect();
    for w in &doc.input.wbs {
        out.get_mut("wbs").unwrap().insert(keys.key("wbs", &w.id), fields(vec![
            ("id", w.id.clone().into()),
            ("name", doc.wbs_names.get(&w.id).cloned().map_or(Value::Null, Value::from)),
            ("parent", w.parent.as_deref().map_or(Value::Null, |p| keys.key("wbs", p).into())),
        ]));
    }
    for r in &doc.resource_directory {
        out.get_mut("resource").unwrap().insert(keys.key("resource", &r.id), fields(vec![
            ("id", r.id.clone().into()), ("name", r.name.clone().into()), ("resource_type", to_value(&r.resource_type)?),
            // The resource's price per unit (REFLECT-4, costs).
            ("price", to_value(&r.flat_price_per_hour)?),
        ]));
    }
    for a in &doc.input.activities {
        out.get_mut("activity").unwrap().insert(keys.key("activity", &a.id), fields(vec![
            ("id", a.id.clone().into()),
            ("name", doc.activity_names.get(&a.id).cloned().map_or(Value::Null, Value::from)),
            ("wbs", keys.key("wbs", &a.wbs).into()),
            ("duration_hours", to_value(&a.duration_hours)?),
            ("type", a.activity_type.clone().into()),
            ("status", a.status.clone().into()),
            ("actual_start", a.actual_start.clone().map_or(Value::Null, Value::from)),
            ("actual_finish", a.actual_finish.clone().map_or(Value::Null, Value::from)),
            ("remaining_duration_hours", to_value(&a.remaining_duration_hours)?),
            ("constraints", Value::Array(a.constraints.clone())),
            ("calendar", keys.key("calendar", &a.calendar).into()),
        ]));
    }
    // A relationship is identified by the tokens of its two activities, so it follows
    // renumbers and swaps; a relationship between a pair that did not exist at creation has
    // a "+ID" end. Type and lag are its fields.
    for rel in &doc.input.relationships {
        let (predecessor, successor) = (keys.key("activity", &rel.predecessor), keys.key("activity", &rel.successor));
        let previous = out.get_mut("relationship").unwrap().insert(relationship_key(&predecessor, &successor), fields(vec![
            ("predecessor", predecessor.into()),
            ("successor", successor.into()),
            ("type", rel.relationship_type.clone().into()),
            ("lag_hours", to_value(&rel.lag_hours)?),
        ]));
        if previous.is_some() {
            return Err("Reflections require a single relationship per predecessor and successor pair.".into());
        }
    }
    dictionaries::dictionary_view(doc, &keys, &mut out)?;
    for raw in &doc.activity_code_assignments {
        let a = CodeAssignment::read(raw).map_err(|e| format!("Reflections need recognized activity code assignments: {e}"))?;
        let key = format!("{}/{}", keys.key("activity", &a.activity_id), a.code_id);
        let value = keys.key("code_value", &format!("{}/{}", a.code_id, a.value_id));
        out.get_mut("assignment").unwrap().insert(key, fields(vec![("value", value.into())]));
    }
    for issue in (if retained { Vec::new() } else { project_issues::edit_document(doc).map_err(|e| format!("Reflections need recognized issue records: {e}"))? }) {
        let mut pairs = vec![
            ("id", issue.id.clone().into()),
            ("title", issue.title.clone().into()),
            ("description", issue.description.clone().into()),
            ("status", to_value(&issue.status)?),
            ("priority", to_value(&issue.priority)?),
            ("owner", issue.owner_resource_id.as_deref().map_or(Value::Null, |r| keys.key("resource", r).into())),
            ("activities", issue.activity_ids.iter().map(|a| Value::from(keys.key("activity", a))).collect()),
        ];
        // Identified by and date identified (CONTROLS-009) are compared only where set, so an issue without
        // them projects exactly as it did before the fields existed.
        if let Some(name) = &issue.identified_by {
            pairs.push(("identified_by", name.clone().into()));
        }
        if let Some(date) = &issue.date_identified {
            pairs.push(("date_identified", date.clone().into()));
        }
        out.get_mut("issue").unwrap().insert(keys.key("issue", &issue.id), fields(pairs));
    }
    // An expense is identified by its token; its activity is a reference, and the rest of the
    // record (cost, units, account, category, accrual, vendor, name) is compared whole.
    for e in (if retained { crate::expenses_rows(doc).unwrap_or_default() } else { crate::expenses_rows(doc)? }) {
        let mut record = to_value(&e)?;
        if let Some(object) = record.as_object_mut() {
            object.remove("id");
            object.remove("activity_id");
        }
        out.get_mut("expense").unwrap().insert(keys.key("expense", &e.id), fields(vec![
            ("id", e.id.clone().into()),
            ("activity", keys.key("activity", &e.activity_id).into()),
            ("record", record),
        ]));
    }
    Ok(out)
}

/// The kind a reference field names, if it is one.
fn reference_kind(kind: &str, field: &str) -> Option<&'static str> {
    match (kind, field) {
        ("activity", "wbs") | ("wbs", "parent") => Some("wbs"),
        ("issue", "owner") => Some("resource"),
        ("issue", "activities") | ("expense", "activity") => Some("activity"),
        ("assignment", "value") => Some("code_value"),
        ("relationship", "predecessor" | "successor") => Some("activity"),
        ("code_value", "parent") => Some("code_value"),
        ("calendar", "base") | ("activity", "calendar") => Some("calendar"),
        _ => None,
    }
}

fn references(kind: &str, field: &str, value: &Value) -> Vec<(&'static str, String)> {
    let Some(target) = reference_kind(kind, field) else { return vec![] };
    let keys: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    keys.into_iter().filter_map(|k| k.as_str()).map(|k| (target, k.to_owned())).collect()
}

fn token_deleted(ids: &IdMap, kind: &str, key: &str) -> bool {
    !key.starts_with('+') && ids.get(kind).and_then(|t| t.get(key)).is_some_and(Option::is_none)
}

// ---- Comparison ----------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
struct Row {
    change: String,
    kind: String,
    key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    op: &'static str,
    base: Value,
    source: Value,
    reflection: Value,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    conflict: Option<&'static str>,
    resolutions: Vec<&'static str>,
}

impl Row {
    fn conflict(&mut self, kind: &'static str, reflection_allowed: bool) {
        self.state = "conflict";
        self.conflict = Some(kind);
        self.resolutions = if reflection_allowed { vec!["reflection", "source"] } else { vec!["source"] };
    }
    fn fields(&self, side: &Value) -> Fields {
        side.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
    }
}

fn record_value(f: Option<&Fields>) -> Value {
    f.map_or(Value::Null, |f| Value::Object(f.iter().map(|(k, v)| (k.clone(), v.clone())).collect()))
}

/// Every difference between the reflection and its base, with the source side of each.
fn compare(r: &Reflection, source: &ProjectDocument) -> Result<Vec<Row>> {
    let base: View = serde_json::from_value(r.base.clone()).map_err(|_| "Reflection base is malformed".to_string())?;
    let generation = generation(&base);
    let (mut src, mut refl) = (view(source, &r.source_ids)?, view(&r.document, &r.reflection_ids)?);
    fit(&mut src, generation);
    fit(&mut refl, generation);
    let empty = BTreeMap::new();
    let mut rows = vec![];
    for kind in KINDS.iter().filter(|k| !(generation < 2 && **k == "code_value") && !(generation < 1 && **k == "relationship")) {
        let (b, s, f) = (base.get(*kind).unwrap_or(&empty), src.get(*kind).unwrap_or(&empty), refl.get(*kind).unwrap_or(&empty));
        let keys: BTreeSet<&String> = b.keys().chain(f.keys()).collect();
        for key in keys {
            let source_record = s.get(key);
            // An assignment exists only while its activity does; the activity's own
            // deletion in the source is what makes the assignment unreachable there.
            let activity_gone = matches!(*kind, "assignment" | "udf_value") && key.split_once('/').is_some_and(|(a, _)| token_deleted(&r.source_ids, "activity", a));
            let mut push = |field: Option<&str>, op: &'static str, bv: Value, sv: Value, fv: Value| {
                let change = match field {
                    Some(field) => format!("{kind}:{key}:{field}"),
                    None => format!("{kind}:{key}"),
                };
                let mut row = Row { change, kind: (*kind).into(), key: key.clone(), field: field.map(str::to_owned), op, base: bv, source: sv, reflection: fv, state: "clean", conflict: None, resolutions: vec![] };
                let present = source_record.is_some() || (matches!(*kind, "assignment" | "udf_value") && !activity_gone) || (*kind == "relationship" && op == "add");
                classify(&mut row, r, kind, present, &src, &refl);
                rows.push(row);
            };
            match (b.get(key), f.get(key)) {
                (Some(bf), Some(ff)) => {
                    for (field, bv) in bf {
                        let fv = ff.get(field).cloned().unwrap_or(Value::Null);
                        if *bv != fv {
                            let sv = source_record.and_then(|sf| sf.get(field)).cloned().unwrap_or(Value::Null);
                            push(Some(field), "modify", bv.clone(), sv, fv);
                        }
                    }
                }
                (Some(bf), None) => push(None, "delete", record_value(Some(bf)), record_value(source_record), Value::Null),
                (None, Some(ff)) => push(None, "add", Value::Null, record_value(source_record), record_value(Some(ff))),
                (None, None) => {}
            }
        }
    }
    Ok(rows)
}

fn classify(row: &mut Row, r: &Reflection, kind: &str, source_present: bool, src: &View, refl: &View) {
    match row.op {
        "modify" => {
            if !source_present {
                return row.conflict("deleted_in_source", false);
            }
            if row.source == row.reflection {
                row.state = "already_in_source";
                return;
            }
            if row.source != row.base {
                row.conflict("changed_in_source", true);
            }
        }
        "delete" => {
            if row.source.is_null() {
                row.state = "already_in_source";
                return;
            }
            if row.source != row.base {
                row.conflict("changed_in_source", true);
            }
            return;
        }
        _ => {
            // add
            if matches!(kind, "assignment" | "relationship" | "udf_value") {
                if !source_present {
                    return row.conflict("deleted_in_source", false);
                }
                if row.source == row.reflection {
                    row.state = "already_in_source";
                    return;
                }
                if !row.source.is_null() {
                    row.conflict("changed_in_source", true);
                }
            } else if let Some(id) = row.reflection.get("id").and_then(Value::as_str)
                && occupied(kind, id, None, src, refl)
            {
                return row.conflict("id_in_use", false);
            }
        }
    }
    // An activity field value whose field the source no longer has.
    if kind == "udf_value" && row.op != "delete"
        && let Some((_, field)) = row.key.split_once('/')
        && token_deleted(&r.source_ids, "udf", field)
    {
        return row.conflict("reference_deleted_in_source", false);
    }
    // References the source no longer has.
    let target = if row.op == "add" { row.fields(&row.reflection) } else { fields(vec![(row.field.as_deref().unwrap_or(""), row.reflection.clone())]) };
    for (field, value) in &target {
        for (ref_kind, key) in references(kind, field, value) {
            if token_deleted(&r.source_ids, ref_kind, &key) {
                return row.conflict("reference_deleted_in_source", false);
            }
        }
    }
    if kind == "activity" && row.field.as_deref() == Some("id")
        && let Some(id) = row.reflection.as_str()
        && occupied(kind, id, Some(&row.key), src, refl)
    {
        row.conflict("id_in_use", false);
    }
}

/// Whether another source record holds this ID (ASCII case ignored for activities and
/// issues, as their commands do), unless the reflection renames that record away.
fn occupied(kind: &str, id: &str, own: Option<&str>, src: &View, refl: &View) -> bool {
    let fold = matches!(kind, "activity" | "issue" | "code_type" | "code_value" | "udf" | "calendar");
    src.get(kind).into_iter().flatten().any(|(other, fields)| {
        let holds = fields.get("id").and_then(Value::as_str).is_some_and(|o| if fold { o.eq_ignore_ascii_case(id) } else { o == id });
        let moves_away = !other.starts_with('+')
            && refl.get(kind).and_then(|k| k.get(other)).is_some_and(|f| f.get("id") != fields.get("id"));
        own != Some(other.as_str()) && holds && !moves_away
    })
}

// ---- Session workflow ------------------------------------------------------------------------

fn open_reflection(state: &ProjectState) -> Result<Reflection> {
    let r = rf::edit_state(&state.reflections)?.ok_or("This project has no reflection; create one first")?;
    if r.status == Status::Merged {
        return Err("The reflection is already merged; Undo merge or discard it first".into());
    }
    Ok(r)
}

/// Bind values and creation-time identity: identical re-added IDs are different records.
fn source_sha(state: &ProjectState) -> Result<String> {
    let ids = rf::edit_state(&state.reflections)?.map(|r| r.source_ids);
    Ok(sam_domain::sha256(&json(&(&state.document, &state.activity_planned_finishes, ids))?))
}

fn current_source(kind: &str, key: &str, ids: &IdMap, added: &BTreeSet<(String, String)>, change: &str) -> Result<String> {
    if let Some(id) = key.strip_prefix('+') {
        if added.contains(&(kind.to_owned(), key.to_owned())) {
            return Ok(id.to_owned());
        }
        return Err(format!("Change {change} refers to {kind} {id}, which was added in the reflection; select that addition too"));
    }
    ids.get(kind).and_then(|t| t.get(key)).cloned().flatten()
.ok_or_else(|| format!("Change {change} refers to {kind} {key}, which the source no longer has"))
}

fn text(f: &Fields, key: &str) -> String {
    f.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

impl Session {
    pub(crate) fn create_reflection(&mut self, id: &str, name: &str) -> Result<()> {
        rf::valid_id(id)?;
        rf::valid_name(name)?;
        if rf::edit_state(&self.state.reflections)?.is_some() {
            return Err("This project already has a reflection; merge or discard it before creating another".into());
        }
        let ids = tokens(self.document());
        let base = to_value(&view(self.document(), &ids)?)?;
        let record = Reflection {
            kind: rf::KIND.into(),
            id: id.into(),
            name: name.into(),
            status: Status::Open,
            created_from_revision: self.revision(),
            base,
            source_ids: ids.clone(),
            reflection_ids: ids,
            document: self.document().clone(),
            merge: None,
        }
.write()?;
        let mut next = self.state.clone();
        next.reflections = vec![record];
        self.replace_reflection_state(next)
    }

    pub(crate) fn edit_reflection(&mut self, commands: &[Value]) -> Result<()> {
        let mut r = open_reflection(&self.state)?;
        if commands.is_empty() {
            return Err("Enter at least one reflection edit command".into());
        }
        let mut copy = Session::new(r.document.clone())?;
        for raw in commands {
            let tag = raw.get("command").and_then(Value::as_str).unwrap_or_default();
            if !EDIT_COMMANDS.contains(&tag) {
                return Err(format!("{tag:?} is not a reflection edit in this profile; a reflection accepts {}", EDIT_COMMANDS.join(", ")));
            }
            dictionaries::refuse_secure_edit(copy.document(), raw)?;
            let command: Command = serde_json::from_value(raw.clone()).map_err(|e| format!("Malformed reflection edit {tag}: {e}"))?;
            let before = copy.document().clone();
            copy.last_renames.clear();
            copy.execute_local_resource_review(command)?;
            let renames = std::mem::take(&mut copy.last_renames);
            follow(&before, copy.document(), &renames, &mut r.reflection_ids);
        }
        view(copy.document(), &r.reflection_ids)?;
        r.document = copy.document().clone();
        let mut next = self.state.clone();
        next.reflections = vec![r.write()?];
        self.replace_reflection_state(next)
    }

    pub(crate) fn merge_reflection(&mut self, select: &[String], resolutions: &BTreeMap<String, Use>) -> Result<()> {
        let r = open_reflection(&self.state)?;
        let rows = compare(&r, self.document())?;
        if select.is_empty() {
            return Err("Select at least one change to merge; reflection-report lists them".into());
        }
        let by_id: BTreeMap<&str, &Row> = rows.iter().map(|row| (row.change.as_str(), row)).collect();
        let mut chosen = BTreeSet::new();
        for id in select {
            let row = by_id.get(id.as_str()).ok_or_else(|| format!("Unknown change {id:?}; select changes that reflection-report lists"))?;
            if !chosen.insert(id.as_str()) {
                return Err(format!("Change {id} is selected twice"));
            }
            if row.state == "already_in_source" {
                return Err(format!("Change {id} is already in the source; there is nothing to merge"));
            }
        }
        for id in resolutions.keys() {
            if !chosen.contains(id.as_str()) {
                return Err(format!("A rule names {id:?}, which is not a selected change"));
            }
            if by_id[id.as_str()].conflict.is_none() {
                return Err(format!("Change {id} has no conflict; remove its rule"));
            }
        }
        let mut missing = vec![];
        for id in &chosen {
            let row = by_id[id];
            if let Some(conflict) = row.conflict {
                match resolutions.get(*id) {
                    None => missing.push(*id),
                    Some(Use::Reflection) if !row.resolutions.contains(&"reflection") => {
                        return Err(format!("Change {id} conflicts ({conflict}); only the source value can be kept"));
                    }
                    _ => {}
                }
            }
        }
        if !missing.is_empty() {
            return Err(format!("Selected changes conflict with source changes made since the reflection was created; state the rule (reflection or source) for each: {}", missing.join(", ")));
        }
        let apply: Vec<&Row> = rows.iter()
.filter(|row| chosen.contains(row.change.as_str()) && resolutions.get(&row.change) != Some(&Use::Source))
.collect();
        let before_document = self.document().clone();
        let before_planned_finishes = self.state.activity_planned_finishes.clone();
        let generation = generation(&serde_json::from_value::<View>(r.base.clone()).map_err(|_| "Reflection base is malformed".to_string())?);
        dictionaries::refuse_secure_merge(self.document(), &apply)?;
        let mut src = view(self.document(), &r.source_ids)?;
        let mut refl = view(&r.document, &r.reflection_ids)?;
        fit(&mut src, generation);
        fit(&mut refl, generation);
        let expected = expected_view(&src, &refl, &apply);
        let mut ids = r.source_ids.clone();
        self.apply_rows(&apply, &refl, &mut ids)?;
        let mut merged = rf::edit_state(&self.state.reflections)?.ok_or("The reflection is gone")?;
        if merged.source_ids != ids {
            return Err("The identity ledger did not follow the merge; nothing was written".into());
        }
        let mut after = view(self.document(), &ids)?;
        fit(&mut after, generation);
        if let Some(difference) = first_difference(&expected, &after) {
            return Err(format!("The merge result differs from the selected changes at {difference}; select the related changes too. Nothing was written"));
        }
        let rows_out = rows.iter().filter(|row| chosen.contains(row.change.as_str())).map(|row| {
            let mut value = to_value(row)?;
            value["rule"] = resolutions.get(&row.change).map_or(Value::Null, |u| to_value(u).unwrap_or(Value::Null));
            value["applied"] = (resolutions.get(&row.change) != Some(&Use::Source)).into();
            Ok(value)
        }).collect::<Result<Vec<_>>>()?;
        merged.status = Status::Merged;
        merged.merge = Some(MergeRecord {
            rows: rows_out,
            before_document,
            before_planned_finishes,
            before_source_ids: r.source_ids,
            after_sha256: source_sha(&self.state)?,
        });
        let mut next = self.state.clone();
        next.reflections = vec![merged.write()?];
        self.replace_reflection_state(next)
    }

    /// Apply the selected changes through the existing commands, in an order where every
    /// reference exists when it is used: additions and edits first, ID changes together,
    /// then assignments and issues, deletions last.
    fn apply_rows(&mut self, apply: &[&Row], refl: &View, ids: &mut IdMap) -> Result<()> {
        let added: BTreeSet<(String, String)> = apply.iter().filter(|r| r.op == "add").map(|r| (r.kind.clone(), r.key.clone())).collect();
        // Selected fields per record; None means add (all fields) or delete.
        let mut records: BTreeMap<(&str, &str), (&'static str, Vec<&Row>)> = BTreeMap::new();
        for row in apply {
            records.entry((row.kind.as_str(), row.key.as_str())).or_insert((row.op, vec![])).1.push(row);
        }
        let of = |kind: &str, op: &str| -> Vec<(&str, Vec<&Row>)> {
            records.iter().filter(|((k, _), (o, _))| *k == kind && *o == op).map(|((_, key), (_, rows))| (*key, rows.clone())).collect()
        };
        let target = |kind: &str, key: &str, rows: &[&Row], source: &View| -> Fields {
            let mut f = if rows[0].op == "add" { refl[kind][key].clone() } else { source.get(kind).and_then(|k| k.get(key)).cloned().unwrap_or_default() };
            for row in rows {
                if let Some(field) = &row.field {
                    f.insert(field.clone(), row.reflection.clone());
                }
            }
            f
        };
        let source_now = view(self.document(), ids)?;
        let plan = dictionaries::Plan::new(apply, refl);
        // 0. Calendars, code dictionaries and activity field definitions, before anything that uses them.
        self.apply_dictionaries(&plan, &source_now, ids, &added)?;
        // 1. WBS additions, parents first.
        let mut pending: Vec<(&str, Vec<&Row>)> = of("wbs", "add");
        while !pending.is_empty() {
            let ready = pending.iter().position(|(key, rows)| {
                let parent = text(&target("wbs", key, rows, &source_now), "parent");
                !pending.iter().any(|(other, _)| *other == parent)
            }).ok_or("The added WBS nodes form a cycle")?;
            let (key, rows) = pending.remove(ready);
            let f = target("wbs", key, &rows, &source_now);
            let parent = current_source("wbs", &text(&f, "parent"), ids, &added, &rows[0].change)?;
            self.run(&rows[0].change, Command::AddWbs { id: text(&f, "id"), name: text(&f, "name"), parent }, ids)?;
        }
        // 2. WBS edits.
        for (key, rows) in of("wbs", "modify") {
            let f = target("wbs", key, &rows, &source_now);
            let id = current_source("wbs", key, ids, &added, &rows[0].change)?;
            let parent = match f.get("parent").and_then(Value::as_str) {
                Some(p) => Some(current_source("wbs", p, ids, &added, &rows[0].change)?),
                None => None,
            };
            self.run(&rows[0].change, Command::EditWbs { id, name: text(&f, "name"), parent }, ids)?;
        }
        // 3. Resources.
        for op in ["add", "modify"] {
            for (key, rows) in of("resource", op) {
                let f = target("resource", key, &rows, &source_now);
                let resource_type = serde_json::from_value(f.get("resource_type").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
                let id = if op == "add" { text(&f, "id") } else { current_source("resource", key, ids, &added, &rows[0].change)? };
                let command = if op == "add" {
                    Command::AddResource { id: id.clone(), name: text(&f, "name"), resource_type }
                } else {
                    Command::EditResource { id: id.clone(), name: text(&f, "name"), resource_type }
                };
                self.run(&rows[0].change, command, ids)?;
                // The price per unit, when the merge sets it (REFLECT-4).
                let price = f.get("price").cloned().unwrap_or(Value::Null);
                if (op == "add" && !price.is_null()) || rows.iter().any(|r| r.field.as_deref() == Some("price")) {
                    let price = serde_json::from_value(price).map_err(|e| e.to_string())?;
                    self.run(&rows[0].change, Command::SetResourcePrice { resource_id: id, price }, ids)?;
                }
            }
        }
        // 4. Activity additions and 5. edits other than the ID.
        for op in ["add", "modify"] {
            for (key, rows) in of("activity", op) {
                if op == "modify" && rows.iter().all(|r| r.field.as_deref() == Some("id")) {
                    continue;
                }
                let f = target("activity", key, &rows, &source_now);
                let wbs = current_source("wbs", &text(&f, "wbs"), ids, &added, &rows[0].change)?;
                let duration_hours = serde_json::from_value(f.get("duration_hours").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
                let (previous_id, id, activity_type) = if op == "add" {
                    (None, text(&f, "id"), Some(text(&f, "type")))
                } else {
                    let current = current_source("activity", key, ids, &added, &rows[0].change)?;
                    let typed = rows.iter().any(|r| r.field.as_deref() == Some("type"));
                    (Some(current.clone()), current, typed.then(|| text(&f, "type")))
                };
                self.run(&rows[0].change, Command::UpsertActivityPrecise { previous_id, id: id.clone(), name: text(&f, "name"), wbs, duration_hours, activity_type }, ids)?;
                self.apply_activity_extras(&rows, op == "add", &f, &id, ids, &added)?;
            }
        }
        // 6. Activity ID changes together, so swaps never collide.
        let mut renumber = vec![];
        for (key, rows) in of("activity", "modify") {
            if let Some(row) = rows.iter().find(|r| r.field.as_deref() == Some("id")) {
                let original = current_source("activity", key, ids, &added, &row.change)?;
                renumber.push(RenumberRow { original, proposed: text(&target("activity", key, &rows, &source_now), "id") });
            }
        }
        if !renumber.is_empty() {
            self.run("the selected Activity ID changes", Command::RenumberActivities { rows: renumber }, ids)?;
        }
        // 6b. Relationships: added and changed ones, once every activity they join exists
        // under its final ID; a pair the source already has is changed, not added.
        for op in ["add", "modify"] {
            for (key, rows) in of("relationship", op) {
                let f = target("relationship", key, &rows, &source_now);
                let change = &rows[0].change;
                let predecessor = current_source("activity", &text(&f, "predecessor"), ids, &added, change)?;
                let successor = current_source("activity", &text(&f, "successor"), ids, &added, change)?;
                let relationship_type = text(&f, "type");
                let lag_hours: SignedHours = serde_json::from_value(f.get("lag_hours").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
                let exists = self.document().input.relationships.iter().any(|r| r.predecessor == predecessor && r.successor == successor);
                let command = if exists {
                    Command::SetRelationshipPrecise { predecessor, successor, relationship_type, lag_hours }
                } else {
                    Command::AddRelationshipPrecise { predecessor, successor, relationship_type, lag_hours }
                };
                self.run(change, command, ids)?;
            }
        }
        // 7. Activity code assignments.
        for op in ["add", "modify", "delete"] {
            for (key, rows) in of("assignment", op) {
                let (activity, code_id) = key.split_once('/').ok_or("Malformed assignment key")?;
                let activity_id = current_source("activity", activity, ids, &added, &rows[0].change)?;
                let assigned = self.document().activity_code_assignments.iter()
.filter_map(|v| CodeAssignment::read(v).ok())
.any(|a| a.activity_id == activity_id && a.code_id == code_id);
                let command = if op == "delete" {
                    Command::ClearActivityCode { activity_id, code_id: code_id.into() }
                } else {
                    let f = target("assignment", key, &rows, &source_now);
                    let value = current_source("code_value", &text(&f, "value"), ids, &added, &rows[0].change)?;
                    let value_id = value.split_once('/').map(|(_, v)| v.to_owned()).ok_or("Malformed code value key")?;
                    Command::AssignActivityCode { activity_id, code_id: code_id.into(), value_id, replace: assigned }
                };
                self.run(&rows[0].change, command, ids)?;
            }
        }
        // 7b. Activity field values (UDFs), before the activities or fields they name can go.
        self.apply_field_values(&plan, &source_now, ids, &added)?;
        // 8. Issues.
        for op in ["add", "modify", "delete"] {
            for (key, rows) in of("issue", op) {
                let command = if op == "delete" {
                    Command::RemoveIssue { id: current_source("issue", key, ids, &added, &rows[0].change)? }
                } else {
                    let f = target("issue", key, &rows, &source_now);
                    let change = &rows[0].change;
                    let owner_resource_id = match f.get("owner").and_then(Value::as_str) {
                        Some(owner) => Some(current_source("resource", owner, ids, &added, change)?),
                        None => None,
                    };
                    let activity_ids = f.get("activities").and_then(Value::as_array).into_iter().flatten()
.map(|k| current_source("activity", k.as_str().unwrap_or_default(), ids, &added, change))
.collect::<Result<Vec<_>>>()?;
                    let id = if op == "add" { text(&f, "id") } else { current_source("issue", key, ids, &added, change)? };
                    // A reflection carries the compared issue fields only; the source issue keeps its own WBS,
                    // resource, parameter and Tracking layout links and its history notes (UI-06).
                    let tracking = if op == "add" { Default::default() } else {
                        sam_domain::project_issues::edit_document(self.document())?.into_iter()
.find(|row| row.id.eq_ignore_ascii_case(&id)).map(|row| row.tracking).unwrap_or_default()
                    };
                    let issue = ProjectIssue {
                        tracking,
                        id,
                        title: text(&f, "title"),
                        description: text(&f, "description"),
                        status: serde_json::from_value(f.get("status").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?,
                        owner_resource_id,
                        priority: serde_json::from_value(f.get("priority").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?,
                        activity_ids,
                        identified_by: f.get("identified_by").and_then(Value::as_str).map(str::to_owned),
                        date_identified: f.get("date_identified").and_then(Value::as_str).map(str::to_owned),
                    };
                    Command::SaveIssue { issue, replace: op == "modify" }
                };
                self.run(&rows[0].change, command, ids)?;
            }
        }
        // 8a. Expenses added or changed (REFLECT-4), after the activities they name.
        for op in ["add", "modify"] {
            for (key, rows) in of("expense", op) {
                let f = target("expense", key, &rows, &source_now);
                let change = &rows[0].change;
                let mut record = f.get("record").cloned().unwrap_or(Value::Null);
                let id = if op == "add" { text(&f, "id") } else { current_source("expense", key, ids, &added, change)? };
                let activity_id = current_source("activity", &text(&f, "activity"), ids, &added, change)?;
                let object = record.as_object_mut().ok_or("Malformed expense record in the reflection")?;
                object.insert("id".into(), id.into());
                object.insert("activity_id".into(), activity_id.into());
                let expense = serde_json::from_value(record).map_err(|e| format!("{change}: {e}"))?;
                self.run(change, Command::SaveExpense { expense, replace: op == "modify" }, ids)?;
            }
        }
        // 8a'. Expense deletions, before the activities they name can be deleted.
        for (key, rows) in of("expense", "delete") {
            let id = current_source("expense", key, ids, &added, &rows[0].change)?;
            self.run(&rows[0].change, Command::RemoveExpense { id }, ids)?;
        }
        // 8b. Relationship deletions, before the activities they join are deleted.
        for (key, rows) in of("relationship", "delete") {
            let f = target("relationship", key, &rows, &source_now);
            let change = &rows[0].change;
            let predecessor = current_source("activity", &text(&f, "predecessor"), ids, &added, change)?;
            let successor = current_source("activity", &text(&f, "successor"), ids, &added, change)?;
            self.run(change, Command::Unlink { predecessor, successor }, ids)?;
        }
        // 9. Deletions: activities, resources, then WBS nodes deepest first.
        for (key, rows) in of("activity", "delete") {
            let id = current_source("activity", key, ids, &added, &rows[0].change)?;
            self.run(&rows[0].change, Command::DeleteActivity { id }, ids)?;
        }
        for (key, rows) in of("resource", "delete") {
            let id = current_source("resource", key, ids, &added, &rows[0].change)?;
            self.run(&rows[0].change, Command::DeleteResource { id }, ids)?;
        }
        let mut wbs_deletes = vec![];
        for (key, rows) in of("wbs", "delete") {
            let id = current_source("wbs", key, ids, &added, &rows[0].change)?;
            let mut depth = 0;
            let mut at = Some(id.clone());
            while let Some(node) = at {
                at = self.document().input.wbs.iter().find(|w| w.id == node).and_then(|w| w.parent.clone());
                depth += 1;
            }
            wbs_deletes.push((std::cmp::Reverse(depth), id, rows[0].change.clone()));
        }
        wbs_deletes.sort();
        for (_, id, change) in wbs_deletes {
            self.run(&change, Command::DeleteWbs { id }, ids)?;
        }
        // 10. Removed activity field definitions, code values and code types, calendars.
        self.apply_dictionary_removals(&plan, ids, &added)?;
        Ok(())
    }

    /// Run one existing command on the source and follow its identity changes locally,
    /// exactly as the state change hook does for the stored ledger.
    fn run(&mut self, change: &str, command: Command, ids: &mut IdMap) -> Result<()> {
        let before = self.document().clone();
        self.last_renames.clear();
        self.execute_local_resource_review(command).map_err(|e| format!("Merging {change}: {e}"))?;
        let renames = std::mem::take(&mut self.last_renames);
        follow(&before, self.document(), &renames, ids);
        Ok(())
    }

    /// After an activity is added or its fields edited: its constraint and its progress
    /// (status, actual dates, remaining duration), each through the existing command, when
    /// the selected changes (or, for an added activity, the whole record) differ from what
    /// the source holds now. A reflection older than part 1 carries neither field.
    fn apply_activity_extras(&mut self, rows: &[&Row], add: bool, f: &Fields, id: &str, ids: &mut IdMap, added: &BTreeSet<(String, String)>) -> Result<()> {
        let change = rows[0].change.clone();
        let selected = |name: &str| f.contains_key(name) && (add || rows.iter().any(|r| r.field.as_deref() == Some(name)));
        let now = self.document().input.activities.iter().find(|a| a.id == id).cloned().ok_or_else(|| format!("Merging {change}: the activity is gone"))?;
        if selected("constraints") {
            let want = f.get("constraints").and_then(Value::as_array).cloned().unwrap_or_default();
            if want != now.constraints {
                let command = constraint_command(id, &want).map_err(|e| format!("Merging {change}: {e}"))?;
                self.run(&change, command, ids)?;
            }
        }
        if selected("calendar") {
            let calendar_id = current_source("calendar", &text(f, "calendar"), ids, added, &change)?;
            if calendar_id != now.calendar {
                self.run(&change, Command::AssignActivityCalendar { activity_id: id.to_owned(), calendar_id }, ids)?;
            }
        }
        if PROGRESS_FIELDS.iter().any(|name| selected(name)) {
            let optional = |name: &str| f.get(name).and_then(Value::as_str).map(str::to_owned);
            let remaining: Option<Hours> = serde_json::from_value(f.get("remaining_duration_hours").cloned().unwrap_or(Value::Null)).map_err(|e| format!("Merging {change}: {e}"))?;
            let (status, actual_start, actual_finish) = (text(f, "status"), optional("actual_start"), optional("actual_finish"));
            let now = self.document().input.activities.iter().find(|a| a.id == id).cloned().ok_or_else(|| format!("Merging {change}: the activity is gone"))?;
            if status != now.status || actual_start != now.actual_start || actual_finish != now.actual_finish || remaining != now.remaining_duration_hours {
                let remaining_duration_hours = remaining.unwrap_or_else(|| if status == "not_started" { now.duration_hours } else { Hours::ZERO });
                self.run(&change, Command::ActivityProgress { id: id.to_owned(), status, actual_start, actual_finish, remaining_duration_hours }, ids)?;
            }
        }
        Ok(())
    }

    pub(crate) fn undo_reflection_merge(&mut self) -> Result<()> {
        let mut r = rf::edit_state(&self.state.reflections)?.ok_or("This project has no reflection; there is no merge to undo")?;
        let merge = r.merge.take().ok_or("The reflection has not been merged; there is no merge to undo")?;
        if source_sha(&self.state)? != merge.after_sha256 {
            return Err("The source changed after the merge; Undo merge restores only an unchanged merge result. Nothing was written".into());
        }
        let mut next = self.state.clone();
        next.document = merge.before_document;
        next.activity_planned_finishes = merge.before_planned_finishes;
        validate(&next.document)?;
        let inputs_changed = json(&self.state.document.input)? != json(&next.document.input)?
            || json(&self.state.document.resource_directory)? != json(&next.document.resource_directory)?;
        if inputs_changed || json(&self.state.document.settings)? != json(&next.document.settings)? {
            next.calculation = None;
        }
        if inputs_changed {
            next.prior_options_schedule_v1 = None;
        }
        if json(&next.document)? != json(&self.state.document)? {
            next.accepted_leveling = None;
        }
        r.source_ids = merge.before_source_ids;
        r.status = Status::Open;
        next.reflections = vec![r.write()?];
        self.replace_reflection_state(next)
    }

    pub(crate) fn discard_reflection(&mut self) -> Result<()> {
        if rf::edit_state(&self.state.reflections)?.is_none() {
            return Err("This project has no reflection to discard".into());
        }
        let mut next = self.state.clone();
        next.reflections.clear();
        self.replace_reflection_state(next)
    }

    fn replace_reflection_state(&mut self, next: ProjectState) -> Result<()> {
        let bytes = state_bytes(&next)?;
        if bytes > MAX_STATE_BYTES {
            return Err(format!(
                "With this reflection the project would be {bytes} bytes, over the 16 MiB ({MAX_STATE_BYTES}-byte) storage limit. Nothing was written"
));
        }
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }
}

/// The source view the selected changes should produce.
fn expected_view(src: &View, refl: &View, apply: &[&Row]) -> View {
    let mut out = src.clone();
    for row in apply {
        let records = out.entry(row.kind.clone()).or_default();
        match (row.op, &row.field) {
            ("delete", _) => {
                records.remove(&row.key);
                if row.kind == "activity" {
                    // Deleting an activity removes the relationships that join it.
                    if let Some(relationships) = out.get_mut("relationship") {
                        relationships.retain(|_, f| f.get("predecessor").and_then(Value::as_str) != Some(row.key.as_str()) && f.get("successor").and_then(Value::as_str) != Some(row.key.as_str()));
                    }
                }
            }
            ("add", _) | (_, None) => {
                if let Some(f) = refl.get(&row.kind).and_then(|k| k.get(&row.key)) {
                    records.insert(row.key.clone(), f.clone());
                }
            }
            (_, Some(field)) => {
                records.entry(row.key.clone()).or_default().insert(field.clone(), row.reflection.clone());
            }
        }
    }
    out
}

fn first_difference(expected: &View, actual: &View) -> Option<String> {
    let empty = BTreeMap::new();
    for kind in KINDS {
        let (e, a) = (expected.get(kind).unwrap_or(&empty), actual.get(kind).unwrap_or(&empty));
        for key in e.keys().chain(a.keys()).collect::<BTreeSet<_>>() {
            match (e.get(key), a.get(key)) {
                (Some(x), Some(y)) if x != y => {
                    let field = x.keys().chain(y.keys()).find(|f| x.get(*f) != y.get(*f)).cloned().unwrap_or_default();
                    return Some(format!("{kind} {key} {field}"));
                }
                (Some(_), None) | (None, Some(_)) => return Some(format!("{kind} {key}")),
                _ => {}
            }
        }
    }
    None
}

/// Every saved reflection record must be intact, and its documents valid.
pub(crate) fn validate_saved(state: &ProjectState) -> Result<()> {
    if let Some(r) = rf::edit_state(&state.reflections).ok().flatten() {
        validate(&r.document)?;
        if let Some(merge) = &r.merge {
            validate(&merge.before_document)?;
        }
    } else {
        rf::validate_state(&state.reflections)?;
    }
    Ok(())
}

/// The existing command that sets or clears an activity's one constraint. Retained or
/// secondary constraints, and kinds this build does not name, cannot be merged.
fn constraint_command(id: &str, want: &[Value]) -> std::result::Result<Command, String> {
    let id = id.to_owned();
    let [one] = want else {
        return if want.is_empty() {
            Ok(Command::AsLateAsPossible { id, enabled: false })
        } else {
            Err("a record with more than one constraint cannot be merged".into())
        };
    };
    let object = one.as_object().ok_or("a retained constraint record cannot be merged")?;
    let kind = object.get("kind").and_then(Value::as_str).ok_or("a retained constraint record cannot be merged")?;
    if kind == "sam_as_late_as_possible_v1" {
        return if object.len() == 1 { Ok(Command::AsLateAsPossible { id, enabled: true }) } else { Err("a retained constraint record cannot be merged".into()) };
    }
    let date = match (object.get("date"), object.len()) {
        (Some(Value::String(date)), 2) => Some(date.clone()),
        _ => return Err("a retained constraint record cannot be merged".into()),
    };
    Ok(match kind {
        "sam_start_on_or_after_v1" => Command::StartOnOrAfter { id, date },
        "sam_start_on_or_before_v1" => Command::StartOnOrBefore { id, date },
        "sam_start_on_v1" => Command::StartOn { id, date },
        "sam_finish_on_or_after_v1" => Command::FinishOnOrAfter { id, date },
        "sam_finish_on_or_before_v1" => Command::FinishOnOrBefore { id, date },
        "sam_finish_on_v1" => Command::FinishOn { id, date },
        "sam_mandatory_start_v1" => Command::MandatoryStart { id, date },
        "sam_mandatory_finish_v1" => Command::MandatoryFinish { id, date },
        other => return Err(format!("constraint kind {other:?} cannot be merged")),
    })
}
