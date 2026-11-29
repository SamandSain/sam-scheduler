use crate::Result;
use sam_domain::{
    activity_udf::{
        self, DataType, Definition, DefinitionKind, FieldValue, IndicatorColor, IndicatorKind,
        IndicatorValue, TextValue, ValueKind,
    },
    workspace::ProjectDocument,
};

pub fn read(doc: &ProjectDocument) -> Result<(Vec<Definition>, Vec<FieldValue>)> {
    // An imported project shows the Text fields its file holds (resource_copy::file_view).
    let shown = crate::resource_copy::view_document(doc);
    let rows = activity_udf::edit_document(&shown)?;
    Ok(rows)
}
fn write(
    doc: &mut ProjectDocument,
    definitions: Vec<Definition>,
    values: Vec<FieldValue>,
) -> Result<()> {
    activity_udf::validate_rows(doc, &definitions, &values)?;
    let definitions = definitions
.into_iter()
.map(serde_json::to_value)
.collect::<std::result::Result<Vec<_>, _>>()
.map_err(|e| e.to_string())?;
    let values = values
.into_iter()
.map(serde_json::to_value)
.collect::<std::result::Result<Vec<_>, _>>()
.map_err(|e| e.to_string())?;
    doc.activity_udf_definitions = definitions;
    doc.activity_udf_values = values;
    Ok(())
}
pub fn save_definition(
    doc: &mut ProjectDocument,
    id: String,
    name: String,
    replace: bool,
    data_type: DataType,
) -> Result<()> {
    let (mut definitions, values) = read(doc)?;
    let index = definitions.iter().position(|d| d.id == id);
    if index.is_some() != replace {
        return Err("Choose a new Field ID or explicitly replace an existing definition".into());
    }
    if let Some(i) = index
        && definitions[i].data_type != data_type
    {
        return Err("Existing Field types stay fixed; clear values and remove the definition before recreating it".into());
    }
    let row = Definition {
        kind: DefinitionKind::Local,
        id,
        name,
        data_type,
    };
    if let Some(i) = index {
        definitions[i] = row;
    } else {
        definitions.push(row);
    }
    write(doc, definitions, values)
}
pub fn remove_definition(doc: &mut ProjectDocument, id: &str, data_type: DataType) -> Result<()> {
    let (mut definitions, values) = read(doc)?;
    let index = definitions
.iter()
.position(|d| d.id == id)
.ok_or("Unknown Field ID")?;
    if definitions[index].data_type != data_type {
        return Err("Choose the command for this field's type".into());
    }
    if values.iter().any(|v| v.field_id() == id) {
        return Err("Clear every value for this field before removing its definition".into());
    }
    definitions.remove(index);
    write(doc, definitions, values)
}
pub fn set_text(
    doc: &mut ProjectDocument,
    activity_id: String,
    field_id: String,
    text: String,
    replace: bool,
) -> Result<()> {
    set_value(
        doc,
        FieldValue::Text(TextValue {
            kind: ValueKind::Local,
            activity_id,
            field_id,
            text,
        }),
        replace,
)
}
pub fn set_indicator(
    doc: &mut ProjectDocument,
    activity_id: String,
    field_id: String,
    color: IndicatorColor,
    replace: bool,
) -> Result<()> {
    set_value(
        doc,
        FieldValue::Indicator(IndicatorValue {
            kind: IndicatorKind::Local,
            activity_id,
            field_id,
            color,
        }),
        replace,
)
}
pub fn set_integer(
    doc: &mut ProjectDocument,
    activity_id: String,
    field_id: String,
    integer: activity_udf::Integer,
    replace: bool,
) -> Result<()> {
    set_value(
        doc,
        FieldValue::Integer(activity_udf::IntegerValue {
            kind: activity_udf::IntegerKind::Local,
            activity_id,
            field_id,
            integer,
        }),
        replace,
)
}
pub fn set_number(
    doc: &mut ProjectDocument,
    activity_id: String,
    field_id: String,
    number: activity_udf::Number,
    replace: bool,
) -> Result<()> {
    set_value(
        doc,
        FieldValue::Number(activity_udf::NumberValue {
            kind: activity_udf::NumberKind::Local,
            activity_id,
            field_id,
            number,
        }),
        replace,
)
}
/// Cost, Start date and Finish date definitions: one command family, the type chosen by `data_type`.
pub fn save_exact_definition(
    doc: &mut ProjectDocument,
    id: String,
    name: String,
    replace: bool,
    data_type: DataType,
) -> Result<()> {
    if activity_udf::ExactKind::for_type(&data_type).is_none() {
        return Err("Exact field commands accept the cost, start_date and finish_date types".into());
    }
    save_definition(doc, id, name, replace, data_type)
}
pub fn remove_exact_definition(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let (definitions, _) = read(doc)?;
    let data_type = definitions
.iter()
.find(|d| d.id == id)
.ok_or("Unknown Field ID")?
.data_type
.clone();
    if activity_udf::ExactKind::for_type(&data_type).is_none() {
        return Err("Choose the command for this field's type".into());
    }
    remove_definition(doc, id, data_type)
}
/// Set a Cost, Start date or Finish date value; the field's definition decides which, and the
/// value must be that type's one canonical spelling.
pub fn set_exact(
    doc: &mut ProjectDocument,
    activity_id: String,
    field_id: String,
    value: String,
    replace: bool,
) -> Result<()> {
    let (definitions, _) = read(doc)?;
    let definition = definitions
.iter()
.find(|d| d.id == field_id)
.ok_or("Unknown Field ID")?;
    let kind = activity_udf::ExactKind::for_type(&definition.data_type)
.ok_or("Choose the command for this field's type")?;
    kind.check(&value)?;
    set_value(
        doc,
        FieldValue::Exact(activity_udf::ExactValue { kind, activity_id, field_id, value }),
        replace,
)
}
pub fn clear_exact(doc: &mut ProjectDocument, activity_id: &str, field_id: &str) -> Result<()> {
    let (_, values) = read(doc)?;
    let data_type = values
.iter()
.find(|v| v.activity_id() == activity_id && v.field_id() == field_id)
.ok_or("No value for this exact activity/field pair")?
.data_type();
    if activity_udf::ExactKind::for_type(&data_type).is_none() {
        return Err("Choose the command for this field's type".into());
    }
    clear(doc, activity_id, field_id, data_type)
}
fn set_value(doc: &mut ProjectDocument, row: FieldValue, replace: bool) -> Result<()> {
    let (definitions, mut values) = read(doc)?;
    let index = values
.iter()
.position(|v| v.activity_id() == row.activity_id() && v.field_id() == row.field_id());
    if index.is_some() != replace {
        return Err(
            "Set a new activity/field pair or explicitly replace its existing value".into(),
);
    }
    if let Some(i) = index {
        values[i] = row;
    } else {
        values.push(row);
    }
    write(doc, definitions, values)
}
pub fn clear(
    doc: &mut ProjectDocument,
    activity_id: &str,
    field_id: &str,
    data_type: DataType,
) -> Result<()> {
    let (definitions, mut values) = read(doc)?;
    let index = values
.iter()
.position(|v| v.activity_id() == activity_id && v.field_id() == field_id)
.ok_or("No value for this exact activity/field pair")?;
    if values[index].data_type() != data_type {
        return Err("Choose the command for this field's type".into());
    }
    values.remove(index);
    write(doc, definitions, values)
}
pub fn require_unreferenced(doc: &ProjectDocument, activity_id: &str) -> Result<()> {
    // Opaque definitions may contain references too: do not infer their shape.
    if doc.activity_udf_definitions.is_empty() && doc.activity_udf_values.is_empty() {
        return Ok(());
    }
    if read(doc)?.1.iter().any(|v| v.activity_id() == activity_id) {
        return Err(
            "Clear this activity's custom field values before deleting it"
.into(),
);
    }
    Ok(())
}
