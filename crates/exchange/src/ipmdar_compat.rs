//! The IPMDAR Schedule Performance Dataset as the 25.12 release writes it.
//! its own order (not the specification's), decimals with a point ("16.0"), lags and levels as whole numbers, and
//! JSON null for every field of the single-record tables and of TaskScheduleData that holds no value. The other
//! tables carry only the fields that hold a value. This module holds those rules; ipmdar.rs holds the content.
use serde_json::Value;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

/// How one table is written: its keys in the standard order, and whether a key with no value is written as null.
pub(crate) struct Order {
    pub keys: &'static [&'static str],
    pub nulls: bool,
}

pub(crate) fn order_of(table: &str) -> Order {
    let (keys, nulls): (&'static [&'static str], bool) = match table {
        "DatasetMetadata" => (
            &[
                "SecurityMarking", "DistributionStatement", "ReportingPeriodEndDate", "ContractorName", "ContractorIDCodeTypeID", "ContractorIDCode",
                "ContractorAddress_Street", "ContractorAddress_City", "ContractorAddress_State", "ContractorAddress_Country", "ContractorAddress_ZipCode",
                "PointOfContactName", "PointOfContactTitle", "PointOfContactTelephone", "PointOfContactEmail", "ContractName", "ContractNumber",
                "ContractType", "ContractTaskOrEffortName", "ProgramName", "ProgramPhase", "EVMSAccepted", "EVMSAcceptanceDate",
            ],
            true,
),
        "SourceSoftwareMetadata" => (
            &[
                "Data_SoftwareName", "Data_SoftwareVersion", "Data_SoftwareCompanyName", "Data_SoftwareComments", "Export_SoftwareName",
                "Export_SoftwareVersion", "Export_SoftwareCompanyName", "Export_SoftwareComments",
            ],
            true,
),
        "ProjectScheduleData" => (
            &["StatusDate", "DurationUnitsID", "CurrentStartDate", "CurrentFinishDate", "BaselineStartDate", "BaselineFinishDate", "ActualStartDate", "ActualFinishDate"],
            true,
),
        "TaskScheduleData" => (
            &[
                "TaskID", "CalendarID", "CurrentDuration", "CurrentStartDate", "CurrentFinishDate", "EarlyStartDate", "EarlyFinishDate", "LateStartDate",
                "LateFinishDate", "FreeFloatDuration", "TotalFloatDuration", "OnCriticalPath", "OnDrivingPath", "BaselineDuration", "BaselineStartDate",
                "BaselineFinishDate", "StartVarianceDuration", "FinishVarianceDuration", "CalculatedPercentComplete", "PhysicalPercentComplete",
                "RemainingDuration", "ActualStartDate", "ActualFinishDate",
            ],
            true,
),
        "Calendars" => (&["Name", "ID", "Comments"], false),
        "ProjectCustomFieldDefinitions" | "TaskCustomFieldDefinitions" | "ResourceCustomFieldDefinitions" => (&["CustomFieldID", "Name", "Comments"], false),
        "Tasks" => (&["ID", "Name", "TaskTypeID", "WBSElementID", "OBSElementID", "TaskPlanningLevelID"], false),
        "TaskRelationships" => (&["LagDuration", "LagCalendarID", "PredecessorTaskID", "SuccessorTaskID", "RelationshipTypeID"], false),
        "ProjectCustomFieldValues" => (&["CustomFieldID", "Value"], false),
        "TaskCustomFieldValues" => (&["CustomFieldID", "TaskID", "Value"], false),
        "ResourceCustomFieldValues" => (&["CustomFieldID", "ResourceID", "Value"], false),
        "ResourceAssignments" => (
            &[
                "ResourceID", "TaskID", "Budget_AtCompletion_Dollars", "Budget_AtCompletion_Hours", "Estimate_ToComplete_Dollars",
                "Estimate_ToComplete_Hours", "Actual_ToDate_Dollars", "Actual_ToDate_Hours", "PhysicalPercentComplete",
            ],
            false,
),
        _ => (&[], false),
    };
    Order { keys, nulls }
}

/// A decimal the standard behaviour writes with a point: 16.0, 71.42857142857143.
pub(crate) fn dec(x: f64) -> Value {
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

/// A number written exactly as given (the standard behaviour writes percents as 28-digit decimals).
pub(crate) fn raw(text: &str) -> Value {
    Value::String(format!("{RAW}{text}"))
}
const RAW: &str = "\u{1}RAW";

fn scalar(v: &Value) -> Result<String> {
    if let Some(text) = v.as_str().and_then(|s| s.strip_prefix(RAW)) {
        return Ok(text.to_owned());
    }
    serde_json::to_string(v).map_err(|e| e.to_string())
}

/// The standard percent complete, computed as the standard behaviour computes it in.NET decimal arithmetic: actual / (actual + remaining)
/// rounded to 28 decimals (exact quotients keep their shortest form), times 100, then scaled down until the
/// result fits a 96-bit mantissa. 40 of 56 gives 71.428571428571428571428571430 and 80 of 96 gives
/// 83.33333333333333333333333333, as in the standard files.
pub(crate) fn percent_text(actual: i64, remaining: i64) -> String {
    let total = (actual + remaining) as i128;
    if actual <= 0 || total <= 0 {
        return "0.0".into();
    }
    const SCALE: u32 = 28;
    const MAX_MANTISSA: i128 = 79_228_162_514_264_337_593_543_950_335;
    let numerator = (actual as i128) * 10i128.pow(SCALE);
    let (mut q, rest) = (numerator / total, numerator % total);
    let mut scale = SCALE;
    if rest == 0 {
        while scale > 0 && q % 10 == 0 {
            q /= 10;
            scale -= 1;
        }
    } else if rest * 2 > total || (rest * 2 == total && q % 2 == 1) {
        q += 1;
    }
    let mut m = q * 100;
    while m > MAX_MANTISSA {
        let (d, r) = (m / 10, m % 10);
        m = if r > 5 || (r == 5 && d % 2 == 1) { d + 1 } else { d };
        scale -= 1;
    }
    let digits = format!("{m:0>width$}", width = scale as usize + 1);
    let (whole, frac) = digits.split_at(digits.len() - scale as usize);
    if frac.is_empty() { format!("{whole}.0") } else { format!("{whole}.{frac}") }
}

fn object(rec: &serde_json::Map<String, Value>, order: &Order, indent: &str) -> Result<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for key in order.keys {
        seen.push(key);
        match rec.get(*key) {
            Some(v) => lines.push(format!("{indent}  \"{key}\": {}", scalar(v)?)),
            None if order.nulls => lines.push(format!("{indent}  \"{key}\": null")),
            None => {}
        }
    }
    // Keys the order does not name (none of the standard tables have them) follow alphabetically.
    let rest: BTreeMap<&String, &Value> = rec.iter().filter(|(k, _)| !seen.contains(&k.as_str())).collect();
    for (k, v) in rest {
        lines.push(format!("{indent}  {}: {}", scalar(&Value::String(k.clone()))?, scalar(v)?));
    }
    Ok(format!("{indent}{{\r\n{}\r\n{indent}}}", lines.join(",\r\n")))
}

/// The table's JSON text in the standard form.
pub(crate) fn table_text(name: &str, value: &Value) -> Result<String> {
    let order = order_of(name);
    match value {
        Value::Object(rec) => object(rec, &order, ""),
        Value::Array(items) if items.is_empty() => Ok("[]".into()),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                match item {
                    Value::Object(rec) => parts.push(object(rec, &order, "  ")?),
                    other => return Err(format!("{name}: a record must be an object, found {other}")),
                }
            }
            Ok(format!("[\r\n{}\r\n]", parts.join(",\r\n")))
        }
        other => Err(format!("{name}: unexpected {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Contract: The standard Calendars.json, byte for byte (evidence compat-export-ipmdar.zip).
    #[test]
    fn calendars_match_compat_bytes() {
        let value = json!([{"ID": "638", "Name": "5 days, 8 hours", "Comments": "Global"}]);
        let text = table_text("Calendars", &value).unwrap();
        assert_eq!(text, "[\r\n  {\r\n    \"Name\": \"5 days, 8 hours\",\r\n    \"ID\": \"638\",\r\n    \"Comments\": \"Global\"\r\n  }\r\n]");
    }

    /// Contract: a single-record table writes every field, null when it holds no value, and decimals keep their point.
    /// Contract: The standard percent decimals (evidence compat-export-ipmdar.zip: 71.428571428571428571428571430 and 83.33333333333333333333333333).
    #[test]
    fn percents_match_compat_decimals() {
        assert_eq!(percent_text(40, 16), "71.428571428571428571428571430");
        assert_eq!(percent_text(80, 16), "83.33333333333333333333333333");
        assert_eq!(percent_text(8, 8), "50.0");
        assert_eq!(percent_text(0, 8), "0.0");
        assert_eq!(scalar(&raw("71.5")).unwrap(), "71.5");
    }

    #[test]
    fn project_schedule_data_writes_nulls_in_compat_order() {
        let mut rec = serde_json::Map::new();
        rec.insert("StatusDate".into(), json!("2027-04-12"));
        rec.insert("DurationUnitsID".into(), json!("HOURS"));
        rec.insert("CurrentStartDate".into(), json!("2027-03-29"));
        rec.insert("CurrentFinishDate".into(), json!("2027-04-30"));
        let text = table_text("ProjectScheduleData", &Value::Object(rec)).unwrap();
        let compat = "{\r\n  \"StatusDate\": \"2027-04-12\",\r\n  \"DurationUnitsID\": \"HOURS\",\r\n  \"CurrentStartDate\": \"2027-03-29\",\r\n  \"CurrentFinishDate\": \"2027-04-30\",\r\n  \"BaselineStartDate\": null,\r\n  \"BaselineFinishDate\": null,\r\n  \"ActualStartDate\": null,\r\n  \"ActualFinishDate\": null\r\n}";
        assert_eq!(text, compat);
        assert_eq!(scalar(&dec(16.0)).unwrap(), "16.0");
        assert_eq!(scalar(&dec(-8.0)).unwrap(), "-8.0");
    }
}
