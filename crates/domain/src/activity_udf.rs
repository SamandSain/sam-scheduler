//! Project-local Activity Text, Indicator, Integer, Number, Cost, Start date and Finish date fields. Original model; no exchange mapping.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub const SCOPE: &str = "Local activity Text, Indicator, Integer, Number, Cost, Start date and Finish date fields. Cost is an exact fixed-two-decimal amount (a reader without the see-costs access item never receives Cost values); Start and Finish date are YYYY-MM-DD HH:MM, canonical spelling only. Cost and date values are SAM-specified, with no source range, rounding or date-handling claim. Indicator accepts red/yellow/green/blue. Integer is a canonical signed-64 decimal string; these bounds are local, not source bounds. Number is an exact fixed-two-decimal string in local signed-64 hundredths range; no rounding or source range claim. Other subjects, shared definitions, expressions, dynamic table columns and source exchange are unavailable; compatibility is unverified. Text preserves spaces and empty values; local bound is 255 Unicode characters without controls. Edits clear accepted leveling; Undo restores it.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefinitionKind {
    #[serde(rename = "sam_activity_udf_definition_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum DataType {
    Text,
    Indicator,
    Integer,
    Number,
    Cost,
    StartDate,
    FinishDate,
}
impl TryFrom<String> for DataType {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "text" => Ok(Self::Text),
            "indicator" => Ok(Self::Indicator),
            "integer" => Ok(Self::Integer),
            "number" => Ok(Self::Number),
            "cost" => Ok(Self::Cost),
            "start_date" => Ok(Self::StartDate),
            "finish_date" => Ok(Self::FinishDate),
            _ => Err("Activity field type must be text, indicator, integer, number, cost, start_date or finish_date".into()),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub kind: DefinitionKind,
    pub id: String,
    pub name: String,
    pub data_type: DataType,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueKind {
    #[serde(rename = "sam_activity_udf_text_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextValue {
    pub kind: ValueKind,
    pub activity_id: String,
    pub field_id: String,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum IndicatorColor {
    Red,
    Yellow,
    Green,
    Blue,
}
impl TryFrom<String> for IndicatorColor {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "red" => Ok(Self::Red),
            "yellow" => Ok(Self::Yellow),
            "green" => Ok(Self::Green),
            "blue" => Ok(Self::Blue),
            _ => Err("Indicator color must be red, yellow, green or blue".into()),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndicatorKind {
    #[serde(rename = "sam_activity_udf_indicator_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndicatorValue {
    pub kind: IndicatorKind,
    pub activity_id: String,
    pub field_id: String,
    pub color: IndicatorColor,
}
/// Exact local integer; string encoding avoids JSON consumer float rounding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Integer(i64);
impl TryFrom<String> for Integer {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let error = "Integer requires a canonical decimal string in local signed-64 range (-9223372036854775808..9223372036854775807); source bounds unverified";
        let parsed = value.parse::<i64>().map_err(|_| error.to_owned())?;
        if parsed.to_string() != value {
            return Err(error.into());
        }
        Ok(Self(parsed))
    }
}
impl From<Integer> for String {
    fn from(value: Integer) -> String {
        value.0.to_string()
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntegerKind {
    #[serde(rename = "sam_activity_udf_integer_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegerValue {
    pub kind: IntegerKind,
    pub activity_id: String,
    pub field_id: String,
    pub integer: Integer,
}
/// Local exact hundredths; neither floating point nor range/rounding semantics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Number(i64);
impl TryFrom<String> for Number {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let error = "Number requires a canonical decimal string with exactly two places in local range (-92233720368547758.08..92233720368547758.07); source bounds unverified";
        // At most a sign, 17 whole digits, a dot and two fractional digits.
        if value.len() > 21 {
            return Err(error.into());
        }
        let digits = value.strip_prefix('-').unwrap_or(&value);
        let (whole, fraction) = digits.split_once('.').ok_or(error)?;
        if whole.is_empty()
            || (whole.len() > 1 && whole.starts_with('0'))
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || fraction.len() != 2
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(error.into());
        }
        let sign = if value.starts_with('-') { "-" } else { "" };
        let units = format!("{sign}{whole}{fraction}")
.parse::<i64>()
.map_err(|_| error.to_owned())?;
        let number = Self(units);
        if String::from(number.clone()) != value {
            return Err(error.into());
        }
        Ok(number)
    }
}
impl From<Number> for String {
    fn from(value: Number) -> String {
        let magnitude = value.0.unsigned_abs();
        let sign = if value.0 < 0 { "-" } else { "" };
        format!("{sign}{}.{:02}", magnitude / 100, magnitude % 100)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberKind {
    #[serde(rename = "sam_activity_udf_number_v1")]
    Local,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberValue {
    pub kind: NumberKind,
    pub activity_id: String,
    pub field_id: String,
    pub number: Number,
}
/// Cost, Start date and Finish date values: one exact string, parsed by `udf::check_cost` and
/// `udf::check_date` against the field's type. The record kind names the type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExactKind {
    #[serde(rename = "sam_activity_udf_cost_v1")]
    Cost,
    #[serde(rename = "sam_activity_udf_start_date_v1")]
    StartDate,
    #[serde(rename = "sam_activity_udf_finish_date_v1")]
    FinishDate,
}
impl ExactKind {
    pub fn data_type(self) -> DataType {
        match self {
            Self::Cost => DataType::Cost,
            Self::StartDate => DataType::StartDate,
            Self::FinishDate => DataType::FinishDate,
        }
    }
    pub fn for_type(data_type: &DataType) -> Option<Self> {
        match data_type {
            DataType::Cost => Some(Self::Cost),
            DataType::StartDate => Some(Self::StartDate),
            DataType::FinishDate => Some(Self::FinishDate),
            _ => None,
        }
    }
    pub fn check(self, value: &str) -> Result<(), String> {
        match self {
            Self::Cost => crate::udf::check_cost(value),
            Self::StartDate => crate::udf::check_date("Start date", value),
            Self::FinishDate => crate::udf::check_date("Finish date", value),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExactValue {
    pub kind: ExactKind,
    pub activity_id: String,
    pub field_id: String,
    pub value: String,
}
// Untagged preserves the exact legacy Text record shape. Each inner kind is strict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    Text(TextValue),
    Indicator(IndicatorValue),
    Integer(IntegerValue),
    Number(NumberValue),
    Exact(ExactValue),
}
impl FieldValue {
    pub fn read(value: &Value) -> Result<Self, String> {
        if !Self::recognized(value) {
            return Err("Unknown activity field value kind; original retained".into());
        }
        serde_json::from_value(value.clone())
.map_err(|_| "Unknown or malformed activity field value; original retained".into())
    }
    pub fn recognized(value: &Value) -> bool {
        matches!(
            value.get("kind").and_then(Value::as_str),
            Some(
                "sam_activity_udf_text_v1"
                    | "sam_activity_udf_indicator_v1"
                    | "sam_activity_udf_integer_v1"
                    | "sam_activity_udf_number_v1"
                    | "sam_activity_udf_cost_v1"
                    | "sam_activity_udf_start_date_v1"
                    | "sam_activity_udf_finish_date_v1"
)
)
    }
    pub fn activity_id(&self) -> &str {
        match self {
            Self::Text(v) => &v.activity_id,
            Self::Indicator(v) => &v.activity_id,
            Self::Integer(v) => &v.activity_id,
            Self::Number(v) => &v.activity_id,
            Self::Exact(v) => &v.activity_id,
        }
    }
    pub fn field_id(&self) -> &str {
        match self {
            Self::Text(v) => &v.field_id,
            Self::Indicator(v) => &v.field_id,
            Self::Integer(v) => &v.field_id,
            Self::Number(v) => &v.field_id,
            Self::Exact(v) => &v.field_id,
        }
    }
    pub fn data_type(&self) -> DataType {
        match self {
            Self::Text(_) => DataType::Text,
            Self::Indicator(_) => DataType::Indicator,
            Self::Integer(_) => DataType::Integer,
            Self::Number(_) => DataType::Number,
            Self::Exact(v) => v.kind.data_type(),
        }
    }
}
impl Definition {
    pub fn read(value: &Value) -> Result<Self, String> {
        if !Self::recognized(value) {
            return Err("Unknown activity field definition kind; original retained".into());
        }
        serde_json::from_value(value.clone())
.map_err(|_| "Unknown or malformed activity field definition; original retained".into())
    }
    pub fn recognized(value: &Value) -> bool {
        value.get("kind").and_then(Value::as_str) == Some("sam_activity_udf_definition_v1")
    }
}
impl TextValue {
    pub fn read(value: &Value) -> Result<Self, String> {
        if !Self::recognized(value) {
            return Err("Unknown activity field text kind; original retained".into());
        }
        serde_json::from_value(value.clone())
.map_err(|_| "Unknown or malformed activity field value; original retained".into())
    }
    pub fn recognized(value: &Value) -> bool {
        value.get("kind").and_then(Value::as_str) == Some("sam_activity_udf_text_v1")
    }
}
pub fn validate_rows(
    doc: &ProjectDocument,
    definitions: &[Definition],
    values: &[FieldValue],
) -> Result<(), String> {
    let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
    for row in definitions {
        crate::expenses::identity_named(&row.id, "Activity field")?;
        if row.name.is_empty()
            || row.name.len() > 256
            || row.name.trim() != row.name
            || row.name.chars().any(char::is_control)
        {
            return Err(
                "Field names require 1..256 UTF-8 bytes without outer whitespace or controls"
.into(),
);
        }
        if !ids.insert(row.id.to_ascii_lowercase()) || !names.insert(row.name.to_lowercase()) {
            return Err("Duplicate activity field ID or name (ignoring case)".into());
        }
    }
    let mut keys = BTreeSet::new();
    for row in values {
        if !doc
.input
.activities
.iter()
.any(|a| a.id == row.activity_id())
        {
            return Err("Activity field value references unknown Activity ID".into());
        }
        let definition = definitions
.iter()
.find(|d| d.id == row.field_id())
.ok_or("Activity field value references unknown Field ID")?;
        if definition.data_type != row.data_type() {
            return Err("Activity field value type does not match its definition".into());
        }
        if !keys.insert((row.activity_id(), row.field_id())) {
            return Err("Only one value per activity and field is allowed".into());
        }
        if let FieldValue::Text(row) = row
            && (row.text.chars().count() > 255 || row.text.chars().any(char::is_control))
        {
            return Err(
                "Local field text allows 0..255 Unicode characters without controls".into(),
);
        }
        if let FieldValue::Exact(row) = row {
            row.kind.check(&row.value)?;
        }
    }
    Ok(())
}
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    let definitions = doc
.activity_udf_definitions
.iter()
.filter(|v| Definition::recognized(v))
.map(Definition::read)
.collect::<Result<Vec<_>, _>>()?;
    let values = doc
.activity_udf_values
.iter()
.filter(|v| FieldValue::recognized(v))
.map(FieldValue::read)
.collect::<Result<Vec<_>, _>>()?;
    validate_rows(doc, &definitions, &values)
}
pub fn edit_document(doc: &ProjectDocument) -> Result<(Vec<Definition>, Vec<FieldValue>), String> {
    validate_document(doc)?;
    Ok((
        doc.activity_udf_definitions
.iter()
.map(Definition::read)
.collect::<Result<_, _>>()?,
        doc.activity_udf_values
.iter()
.map(FieldValue::read)
.collect::<Result<_, _>>()?,
))
}
