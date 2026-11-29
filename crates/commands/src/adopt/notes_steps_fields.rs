//! Notebook topics (TASKMEMO), weighted steps (TASKPROC) and Text fields (UDFTYPE / UDFVALUE) of an activity.
use super::{Family, Patch};
use sam_domain::workspace::ProjectDocument;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "notes, steps and activity Text fields", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.activity_notes.is_empty() || !doc.activity_udf_definitions.is_empty()
        || doc.activity_details.iter().any(|v| v["kind"] == "sam_weighted_step_v1")
}

/// What the file holds that SAM cannot type (other field types, an unreadable memo) stays in the retained source only.
#[derive(Default)]
struct Typed {
    notes: Vec<serde_json::Value>,
    field_definitions: Vec<serde_json::Value>,
    field_values: Vec<serde_json::Value>,
    /// Weighted steps (activity details records); only an activity whose file steps run 0, 1, 2... with whole weights.
    steps: Vec<serde_json::Value>,
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let mut out = Typed::default();
    let source = doc.source_xer.as_ref()?;
    let project = doc.source_project_code().to_owned();
    // The file's Activity ID to the project's current one.
    let current_of: BTreeMap<String, String> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).cloned().unwrap_or_else(|| a.id.clone()), a.id.clone()))
.collect();
    if let Ok(notes) = sam_exchange::source_details::notebook_all(source, &project, &current_of) {
        out.notes = notes.iter().filter_map(|n| sam_domain::activity_notebook::write_record(n).ok()).collect();
    }
    if let Ok(steps) = sam_exchange::source_details::steps_all(source, &project, &current_of) {
        let mut by_activity: BTreeMap<String, Vec<&sam_exchange::steps_exchange::XerStep>> = BTreeMap::new();
        for step in &steps {
            by_activity.entry(step.activity_id.clone()).or_default().push(step);
        }
        for (activity, rows) in by_activity {
            // The export numbers an activity's steps 0, 1, 2...: a file that numbers them otherwise is left in its source.
            let consecutive = rows.iter().enumerate().all(|(i, s)| s.sequence == i as i64);
            let weights: Option<Vec<u32>> = rows.iter().map(|s| s.weight.parse::<u32>().ok()).collect();
            let (true, Some(weights)) = (consecutive, weights) else { continue };
            for (i, (step, weight)) in rows.iter().zip(weights).enumerate() {
                let record = sam_domain::activity_details::Record::Step {
                    activity_id: activity.clone(), id: format!("P{}", i + 1), name: step.name.clone(), weight,
                    completed: step.completed, percent_complete: None, description: step.description.clone(),
                };
                if let Ok(value) = serde_json::to_value(record) {
                    out.steps.push(value);
                }
            }
        }
    }
    if let Ok(fields) = sam_exchange::source_activity_fields::read_for_project(source, &project) {
        use sam_domain::activity_udf::{DataType, Definition, DefinitionKind, FieldValue, TextValue, ValueKind};
        let field_id = |source_id: &str| format!("UDF{source_id}");
        out.field_definitions = fields.definitions.iter()
.filter_map(|d| serde_json::to_value(Definition { kind: DefinitionKind::Local, id: field_id(&d.source_field_id), name: d.name.clone(), data_type: DataType::Text }).ok())
.collect();
        out.field_values = fields.values.iter()
.filter_map(|v| {
                let activity_id = current_of.get(&v.source_activity_id)?.clone();
                serde_json::to_value(FieldValue::Text(TextValue { kind: ValueKind::Local, activity_id, field_id: field_id(&v.source_field_id), text: v.text.clone() })).ok()
            })
.collect();
    }
    // Integer, Number, Cost, Start Date and Finish Date fields (FT_INT, FT_FLOAT / FT_DOUBLE, FT_MONEY, FT_START_DATE,
    // FT_END_DATE): typed beside the Text ones. A field whose values SAM cannot hold exactly (a Number with more than two
    // places, a malformed date) stays in the retained source whole; an Indicator is never typed.
    if let Ok(report) = sam_exchange::source_activity_fields::read_activity_udfs(source, &project) {
        let (definitions, mut values) = typed_other_fields(&report, &current_of);
        out.field_definitions.extend(definitions);
        out.field_values.append(&mut values);
    }
    if out.notes.is_empty() && out.field_definitions.is_empty() && out.steps.is_empty() {
        return None;
    }
    Some(Arc::new(move |doc: &mut ProjectDocument| {
        doc.activity_details.extend(out.steps.iter().cloned());
        doc.activity_notes = out.notes.clone();
        doc.activity_udf_definitions = out.field_definitions.clone();
        doc.activity_udf_values = out.field_values.clone();
    }))
}

/// The non-Text activity fields of the file as typed definitions and values (see `type_from_file`).
fn typed_other_fields(report: &sam_exchange::source_activity_fields::RetainedActivityUdfs, current_of: &BTreeMap<String, String>) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    use sam_domain::activity_udf::{DataType, Definition, DefinitionKind, ExactKind, ExactValue, FieldValue, Integer, IntegerKind, IntegerValue, Number, NumberKind, NumberValue};
    let json = serde_json::to_value(report).unwrap_or_default();
    let (mut definitions, mut values) = (Vec::new(), Vec::new());
    let cell = |v: &serde_json::Value, name: &str| v["source_cells"][name].as_str().unwrap_or("").trim().to_owned();
    for d in json["definitions"].as_array().into_iter().flatten() {
        let data_type = match d["source_data_type"].as_str().unwrap_or("") {
            "FT_INT" => DataType::Integer,
            "FT_FLOAT" | "FT_DOUBLE" => DataType::Number,
            "FT_MONEY" => DataType::Cost,
            "FT_START_DATE" => DataType::StartDate,
            "FT_END_DATE" => DataType::FinishDate,
            _ => continue,
        };
        let (Some(source_id), Some(name)) = (d["source_field_id"].as_str(), d["name"].as_str()) else { continue };
        let field_id = format!("UDF{source_id}");
        let mut rows = Vec::new();
        let mut typable = true;
        for v in json["values"].as_array().into_iter().flatten().filter(|v| v["source_field_id"] == source_id) {
            let Some(activity_id) = v["source_activity_id"].as_str().and_then(|a| current_of.get(a)).cloned() else { continue };
            let record = match data_type {
                DataType::Integer => {
                    let n = cell(v, "udf_number");
                    let n = n.strip_suffix(".0").map_or(n.clone(), str::to_owned);
                    Integer::try_from(n).ok().and_then(|integer| serde_json::to_value(FieldValue::Integer(IntegerValue { kind: IntegerKind::Local, activity_id, field_id: field_id.clone(), integer })).ok())
                }
                DataType::Number => {
                    let n = cell(v, "udf_number");
                    let two = n.split_once('.').map_or(format!("{n}.00"), |(w, f)| format!("{w}.{:0<2}", f));
                    Number::try_from(two).ok().filter(|_| n.split_once('.').is_none_or(|(_, f)| f.trim_end_matches('0').len() <= 2))
.and_then(|number| serde_json::to_value(FieldValue::Number(NumberValue { kind: NumberKind::Local, activity_id, field_id: field_id.clone(), number })).ok())
                }
                DataType::Cost | DataType::StartDate | DataType::FinishDate => {
                    let kind = ExactKind::for_type(&data_type);
                    let text = if data_type == DataType::Cost { cell(v, "udf_number") } else { cell(v, "udf_date") };
                    kind.filter(|k| k.check(&text).is_ok())
.and_then(|kind| serde_json::to_value(FieldValue::Exact(ExactValue { kind, activity_id, field_id: field_id.clone(), value: text })).ok())
                }
                _ => None,
            };
            match record {
                Some(r) => rows.push(r),
                None => { typable = false; break; }
            }
        }
        if typable {
            if let Ok(def) = serde_json::to_value(Definition { kind: DefinitionKind::Local, id: field_id, name: name.to_owned(), data_type }) {
                definitions.push(def);
                values.append(&mut rows);
            }
        }
    }
    (definitions, values)
}
