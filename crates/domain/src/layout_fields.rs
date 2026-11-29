//! Custom Activities table fields (INTERFACE-007, INTERFACE-014, INTERFACE-015): activity code,
//! activity field (user-defined field), project code and resource code values shown as table
//! columns, read by filter rules and used as group levels. SAM's own structure; the 22.12 release is the
//! model for the behaviour and no parity with the standard column or filter dialogs is claimed.
use crate::layouts::{date_minute, scaled, FilterOperator, FilterRule, MAX_RULE_VALUE_BYTES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Custom columns a layout may show after its catalog columns.
pub const MAX_CUSTOM_COLUMNS: usize = 16;
/// Longest code type or field ID a layout may name.
pub const MAX_FIELD_ID_BYTES: usize = 64;

/// Where a custom field's value comes from.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FieldSource {
    /// The value an activity code assigns to the activity (its value ID).
    ActivityCode,
    /// An activity field (user-defined field) of the activity.
    ActivityUdf,
    /// The project's value of a project code type.
    ProjectCode,
    /// The activity's primary resource's value of a resource code type.
    ResourceCode,
    /// The project's value of a project field (user-defined field; LAYOUTS-3).
    ProjectUdf,
    /// The activity's WBS element's value of a WBS field.
    WbsUdf,
    /// The activity's primary resource's value of a resource field.
    ResourceUdf,
}
impl FieldSource {
    pub const ALL: [FieldSource; 7] =
        [Self::ActivityCode, Self::ActivityUdf, Self::ProjectCode, Self::ResourceCode, Self::ProjectUdf, Self::WbsUdf, Self::ResourceUdf];
    pub fn label(self) -> &'static str {
        match self {
            Self::ActivityCode => "Activity Code",
            Self::ActivityUdf => "Activity Field",
            Self::ProjectCode => "Project Code",
            Self::ResourceCode => "Resource Code",
            Self::ProjectUdf => "Project Field",
            Self::WbsUdf => "WBS Field",
            Self::ResourceUdf => "Resource Field",
        }
    }
    /// A user-defined field: it compares by its data type and has no "is within".
    pub fn is_udf(self) -> bool {
        matches!(self, Self::ActivityUdf | Self::ProjectUdf | Self::WbsUdf | Self::ResourceUdf)
    }
}

/// How a custom field's values compare. Codes compare as text; an activity field compares by its
/// data type (text and indicator as text, integer, number and cost as exact numbers, start and
/// finish dates as dates at the minute).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FieldCompare {
    #[default]
    Text,
    Number,
    Date,
}
impl FieldCompare {
    pub fn is_text(&self) -> bool {
        *self == Self::Text
    }
    fn hint(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Date => "date (YYYY-MM-DD or YYYY-MM-DD HH:MM)",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct CustomField {
    pub source: FieldSource,
    /// The activity code, field or code type ID. The project must hold it when the layout is
    /// saved and when it is reported.
    pub id: String,
    /// How the values compare; text unless this is an activity field of a numeric or date type.
    #[serde(default, skip_serializing_if = "FieldCompare::is_text")]
    pub compare: FieldCompare,
}
impl CustomField {
    pub fn new(source: FieldSource, id: impl Into<String>, compare: FieldCompare) -> Self {
        Self { source, id: id.into(), compare }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() || self.id.len() > MAX_FIELD_ID_BYTES || self.id.chars().any(char::is_control) {
            return Err(format!("The ID of a {} column or rule must be 1 to {MAX_FIELD_ID_BYTES} bytes without control characters.", self.source.label().to_lowercase()));
        }
        if !self.source.is_udf() && self.compare != FieldCompare::Text {
            return Err(format!("{} values compare as text.", self.source.label()));
        }
        Ok(())
    }
    /// What the layout calls the field when the project is not at hand.
    pub fn describe(&self) -> String {
        format!("{} {}", self.source.label(), self.id)
    }
    /// The operators a rule on this field offers.
    pub fn operators(&self) -> Vec<FilterOperator> {
        FilterOperator::ALL
.iter()
.copied()
.filter(|o| match o {
                FilterOperator::Contains | FilterOperator::DoesNotContain | FilterOperator::StartsWith => {
                    self.compare == FieldCompare::Text
                }
                FilterOperator::LessThan
                | FilterOperator::LessOrEqual
                | FilterOperator::GreaterThan
                | FilterOperator::GreaterOrEqual
                | FilterOperator::IsBetween
                | FilterOperator::IsNotBetween => self.compare != FieldCompare::Text,
                FilterOperator::IsWithin | FilterOperator::IsNotWithin => !self.source.is_udf(),
                _ => true,
            })
.collect()
    }
}

/// How an activity field's values compare, from its data type.
pub fn compare_of(data_type: &crate::activity_udf::DataType) -> FieldCompare {
    use crate::activity_udf::DataType::*;
    match data_type {
        Text | Indicator => FieldCompare::Text,
        Integer | Number | Cost => FieldCompare::Number,
        StartDate | FinishDate => FieldCompare::Date,
    }
}

/// How a project, WBS or resource field's values compare, from its data type.
pub fn compare_of_subject(data_type: crate::subject_udf::DataType) -> FieldCompare {
    use crate::subject_udf::DataType::*;
    match data_type {
        Text | Indicator => FieldCompare::Text,
        Integer | Number | Cost => FieldCompare::Number,
        StartDate | FinishDate => FieldCompare::Date,
    }
}

/// The custom columns of a layout: at most 16, each valid, none repeated.
pub fn validate_columns(columns: &[CustomField]) -> Result<(), String> {
    if columns.len() > MAX_CUSTOM_COLUMNS {
        return Err(format!("A layout shows at most {MAX_CUSTOM_COLUMNS} activity code and field columns."));
    }
    let mut seen = BTreeSet::new();
    for column in columns {
        column.validate()?;
        if !seen.insert((column.source, column.id.as_str())) {
            return Err(format!("{} is shown twice; each code or field is one column.", column.describe()));
        }
    }
    Ok(())
}

/// An exact decimal in millionths: an optional sign, up to 19 whole digits (the local signed-64
/// Integer range) and at most six decimals.
pub fn exact_number(text: &str) -> Option<i128> {
    let body = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    if whole.len() > 18 {
        // `scaled` stops at 18 whole digits; take a 19-digit integer in two parts.
        if whole.len() != 19 || !fraction.bytes().all(|b| b.is_ascii_digit()) || fraction.len() > 6 {
            return None;
        }
        let high: i128 = whole[..1].parse().ok()?;
        let rest = scaled(&format!("{}{}{}", &whole[1..], if fraction.is_empty() { "" } else { "." }, fraction))?;
        let value = high * 10i128.pow(18 + 6) + rest;
        return Some(if text.starts_with('-') { -value } else { value });
    }
    scaled(text)
}

impl FilterRule {
    pub(crate) fn validate_custom(&self, field: &CustomField) -> Result<(), String> {
        field.validate()?;
        let label = field.describe();
        let operator = self.operator;
        if !field.operators().contains(&operator) {
            return Err(format!(
                "{label} cannot be filtered with \"{}\". Offered: {}.",
                operator.label(),
                field.operators().iter().map(|o| o.label()).collect::<Vec<_>>().join(", ")
));
        }
        if !operator.takes_high_value() && !self.high_value.is_empty() {
            return Err(format!(
                "Only \"is between\" and \"is not between\" take a high value; remove it from {label} {}.",
                operator.label()
));
        }
        if !operator.takes_value() {
            return if self.value.is_empty() { Ok(()) } else { Err(format!("\"{}\" on {label} takes no value.", operator.label())) };
        }
        if self.value.is_empty() {
            return Err(format!("Give a value for {label} {}.", operator.label()));
        }
        for v in [&self.value, &self.high_value] {
            if v.len() > MAX_RULE_VALUE_BYTES || v.chars().any(char::is_control) {
                return Err(format!("A filter value must be at most {MAX_RULE_VALUE_BYTES} bytes without control characters."));
            }
        }
        let bad = |v: &str| format!("{label} compares {}; \"{v}\" is not one.", field.compare.hint());
        let parse = |v: &str| -> Result<String, String> {
            match field.compare {
                FieldCompare::Text => Ok(v.to_lowercase()),
                FieldCompare::Number => exact_number(v).map(|n| n.to_string()).ok_or_else(|| bad(v)),
                FieldCompare::Date => date_minute(v, false).ok_or_else(|| bad(v)),
            }
        };
        parse(&self.value)?;
        if operator.takes_high_value() {
            parse(&self.high_value)?;
            let ordered = match field.compare {
                FieldCompare::Number => exact_number(&self.value) <= exact_number(&self.high_value),
                _ => date_minute(&self.value, false) <= date_minute(&self.high_value, false),
            };
            if !ordered {
                return Err(format!("{label} {}: the first value must not be above the second.", operator.label()));
            }
        }
        Ok(())
    }

    /// Whether a present custom field value passes a positive operator; None when it cannot be
    /// compared. `FilterRule::matches_in` handles blanks and negative operators.
    pub(crate) fn passes_custom(&self, field: &CustomField, operator: FilterOperator, value: &str) -> Option<bool> {
        if operator == FilterOperator::IsWithin {
            // The caller reads the value of an "is within" rule as the value ID followed by its
            // ancestors' IDs, joined by U+0001: the rule passes when any of them is the named value.
            let named = self.value.to_lowercase();
            return Some(value.split('\u{1}').any(|v| v.to_lowercase() == named));
        }
        let ordering = match field.compare {
            FieldCompare::Text => {
                let (v, w) = (value.to_lowercase(), self.value.to_lowercase());
                return match operator {
                    FilterOperator::Equals => Some(v == w),
                    FilterOperator::NotEquals => Some(v != w),
                    FilterOperator::Contains => Some(v.contains(&w)),
                    FilterOperator::StartsWith => Some(v.starts_with(&w)),
                    _ => None,
                };
            }
            FieldCompare::Number => {
                let v = exact_number(value)?;
                if operator == FilterOperator::IsBetween {
                    return Some(exact_number(&self.value)? <= v && v <= exact_number(&self.high_value)?);
                }
                v.cmp(&exact_number(&self.value)?)
            }
            FieldCompare::Date => {
                let v = date_minute(value, true)?;
                if operator == FilterOperator::IsBetween {
                    return Some(date_minute(&self.value, false)? <= v && v <= date_minute(&self.high_value, false)?);
                }
                v.cmp(&date_minute(&self.value, false)?)
            }
        };
        crate::layouts::ordered(operator, ordering)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn udf(compare: FieldCompare) -> CustomField {
        CustomField::new(FieldSource::ActivityUdf, "Cost Owner", compare)
    }
    #[test]
    fn numbers_compare_exactly_up_to_the_signed_64_range() {
        let r = FilterRule::on_field(udf(FieldCompare::Number), FilterOperator::GreaterThan, "9223372036854775806");
        assert!(r.validate().is_ok());
        assert!(r.matches_in(Some("9223372036854775807"), &|_, _| false));
        assert!(!r.matches_in(Some("9223372036854775806"), &|_, _| false));
        let low = FilterRule::on_field(udf(FieldCompare::Number), FilterOperator::LessThan, "-9223372036854775807");
        assert!(low.matches_in(Some("-9223372036854775808"), &|_, _| false));
        let cents = FilterRule::on_field(udf(FieldCompare::Number), FilterOperator::Equals, "12.50");
        assert!(cents.matches_in(Some("12.5"), &|_, _| false) && !cents.matches_in(Some("12.51"), &|_, _| false));
    }
    #[test]
    fn blank_passes_only_is_blank_and_codes_offer_within() {
        let code = CustomField::new(FieldSource::ActivityCode, "AREA", FieldCompare::Text);
        for op in code.operators().into_iter().filter(|o| o.takes_value()) {
            assert!(!FilterRule::on_field(code.clone(), op, "x").matches_in(None, &|_, _| true), "{op:?}");
        }
        assert!(FilterRule::on_field(code.clone(), FilterOperator::IsBlank, "").matches_in(None, &|_, _| false));
        assert!(code.operators().contains(&FilterOperator::IsWithin));
        assert!(!udf(FieldCompare::Text).operators().contains(&FilterOperator::IsWithin));
    }
    #[test]
    fn dates_compare_at_the_minute_and_refusals_are_plain() {
        let d = udf(FieldCompare::Date);
        let r = FilterRule::on_field(d.clone(), FilterOperator::GreaterOrEqual, "2026-03-02");
        assert!(r.matches_in(Some("2026-03-02 08:00"), &|_, _| false) && !r.matches_in(Some("2026-03-01 23:59"), &|_, _| false));
        assert!(FilterRule::on_field(d.clone(), FilterOperator::Equals, "2026-13-02").validate().is_err());
        assert!(FilterRule::on_field(d, FilterOperator::Contains, "x").validate().is_err());
        assert!(validate_columns(&[udf(FieldCompare::Text), udf(FieldCompare::Text)]).is_err());
    }
}
