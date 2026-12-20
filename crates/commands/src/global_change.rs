//! Bounded SAM global change shared by both persistence paths: named rule lifecycle,
//! exact read-only evaluation, one-step apply through existing activity commands and
//! durable undo of the most recent application.
use crate::{Command, Result, Session, lan::ProjectRevision};
use sam_domain::{
    activity_codes::CodeAssignment,
    activity_udf::{self, DataType, Definition, FieldValue, IndicatorColor},
    global_change_expr::{self as expr, Value as ExprValue},
    global_change::{
        self as gc, Applied, Assignment, AssignmentOperator as Op, Branch, Condition,
        ConditionOperator as Test, DateField, Field, FieldChange, PathChange, Record, RowChange, RowKey, Rule,
        AssignmentField as AF, ExpenseField as EF, Subject,
    },
    assignments::ResourceAssignment,
    expenses::ActivityExpense,
    planner_profiles::SpecificationPin,
    schedule::{Activity, Hours},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Values a rule reads, loaded once and only for the fields it names.
#[derive(Default)]
struct Lookup {
    codes: Vec<CodeAssignment>,
    texts: Vec<(String, String, String)>,
    /// (activity, field, canonical value) of the non-Text activity fields a rule names.
    udfs: Vec<(String, String, String)>,
}

/// The activity field types Global Change can read and write besides Text. Cost is left out: the shared
/// server's cost redaction keys on record kinds, and a rule preview carries values as plain strings, so a
/// reader without the see-costs access item could otherwise see Cost values through a preview.
fn udf_supported(data_type: &DataType) -> bool {
    !matches!(data_type, DataType::Text | DataType::Cost)
}

/// A value of the named field type in its one canonical spelling, or why it is refused.
fn udf_value(data_type: &DataType, text: &str) -> Result<()> {
    match data_type {
        DataType::Indicator => IndicatorColor::try_from(text.to_owned()).map(|_| ()),
        DataType::Integer => activity_udf::Integer::try_from(text.to_owned()).map(|_| ()),
        DataType::Number => activity_udf::Number::try_from(text.to_owned()).map(|_| ()),
        DataType::StartDate => sam_domain::udf::check_date("Start date", text),
        DataType::FinishDate => sam_domain::udf::check_date("Finish date", text),
        DataType::Text | DataType::Cost => Err("Global Change does not read or write this field type".into()),
    }
}

fn is_numeric(data_type: &DataType) -> bool {
    matches!(data_type, DataType::Integer | DataType::Number)
}

/// The activity field definition a `udf_field:` reference names, if it is a type Global Change supports.
fn udf_definition<'a>(definitions: &'a [Definition], id: &str) -> Result<&'a DataType> {
    let found = definitions.iter().find(|d| d.id == id).ok_or_else(|| format!("Rule names unknown activity field {id}"))?;
    if found.data_type == DataType::Text {
        return Err(format!("Rule names {id}, a Text activity field; use text_field:{id}"));
    }
    if !udf_supported(&found.data_type) {
        return Err(format!("Rule names {id}, a Cost activity field; Global Change does not read or write Cost fields"));
    }
    Ok(&found.data_type)
}

/// Operator and value checks that need the field's type: conditions and assignments on `udf_field:`.
fn udf_rule(doc: &ProjectDocument, rule: &Rule) -> Result<()> {
    let has = |f: &Field| matches!(f, Field::UdfField(_));
    let mut any = false;
    for c in rule.all_conditions() {
        any |= has(&c.validate()?);
    }
    for a in rule.then.iter().chain(&rule.otherwise) {
        any |= has(&a.validate()?);
        // GC-3: expressions read udf_field: values (Integer and Number as numbers, dates as dates).
        any |= a.reads()?.iter().any(has);
    }
    if !any {
        return Ok(());
    }
    let definitions = crate::activity_udf::read(doc)?.0;
    for c in rule.all_conditions() {
        let Field::UdfField(id) = c.validate()? else { continue };
        let data_type = udf_definition(&definitions, &id)?;
        if matches!(c.operator, Test::GreaterThan | Test::AtLeast | Test::LessThan | Test::AtMost | Test::Between | Test::NotBetween) && *data_type == DataType::Indicator {
            return Err(format!("Indicator field {id} supports equals, not equals, is empty and is not empty"));
        }
        for v in [&c.value, &c.high_value].into_iter().flatten() {
            udf_value(data_type, v).map_err(|e| format!("Condition on {id}: {e}"))?;
        }
    }
    for a in rule.then.iter().chain(&rule.otherwise) {
        for read in a.reads()? {
            if let Field::UdfField(id) = read {
                udf_definition(&definitions, &id)?;
            }
        }
        let Field::UdfField(id) = a.validate()? else { continue };
        let data_type = udf_definition(&definitions, &id)?;
        if a.operator == Op::Expression {
            continue;
        }
        if matches!(a.operator, Op::Add | Op::Subtract) && !is_numeric(data_type) {
            return Err(format!("Add and subtract apply to Integer and Number fields; {id} is not one"));
        }
        if let Some(v) = &a.value {
            udf_value(data_type, v).map_err(|e| format!("Assignment to {id}: {e}"))?;
            if matches!(a.operator, Op::Add | Op::Subtract) && v.trim_start_matches('-').bytes().all(|b| b == b'0' || b == b'.') {
                return Err("Add or subtract a nonzero value".into());
            }
        }
    }
    Ok(())
}

fn fields(rule: &Rule) -> Result<Vec<Field>> {
    let mut out = vec![];
    for c in rule.all_conditions() {
        out.push(c.validate()?);
    }
    for a in rule.then.iter().chain(&rule.otherwise) {
        out.push(a.validate()?);
        out.extend(a.reads()?);
    }
    Ok(out)
}

/// Every WBS, calendar, activity code, code value and Text field a rule names must exist,
/// in conditions and assignments alike. Checked when the rule is saved and again at apply,
/// so a mistyped ID never silently matches nothing or everything.
fn references(doc: &ProjectDocument, rule: &Rule) -> Result<()> {
    let mut named = vec![];
    for c in rule.all_conditions() {
        named.push((c.validate()?, c.value.as_deref()));
    }
    for a in rule.then.iter().chain(&rule.otherwise) {
        named.push((a.validate()?, a.value.as_deref()));
        // Fields an expression reads must exist like any other named field; their values are
        // computed, so there is no value ID to check.
        for read in a.reads()? {
            named.push((read, None));
        }
    }
    udf_rule(doc, rule)?;
    let codes = if named.iter().any(|(f, _)| matches!(f, Field::ActivityCode(_))) { crate::activity_codes::read(doc)? } else { vec![] };
    let texts = if named.iter().any(|(f, _)| matches!(f, Field::TextField(_))) { crate::activity_udf::read(doc)?.0 } else { vec![] };
    for (field, value) in named {
        match (&field, value) {
            (Field::WbsId, Some(id)) if !doc.input.wbs.iter().any(|w| w.id == id) => {
                return Err(format!("Rule names unknown WBS {id}"));
            }
            (Field::CalendarId, Some(id)) if doc.input.calendar_by_id(id).is_none() => {
                return Err(format!("Rule names unknown calendar {id}"));
            }
            (Field::ActivityCode(code), value) => {
                let found = codes.iter().find(|c| &c.id == code).ok_or_else(|| format!("Rule names unknown activity code {code}"))?;
                if let Some(v) = value {
                    if !found.values.iter().any(|x| x.id == v) {
                        return Err(format!("Rule names unknown value {v} of activity code {code}"));
                    }
                }
            }
            (Field::TextField(id), _) if !texts.iter().any(|d| &d.id == id && d.data_type == DataType::Text) => {
                return Err(format!("Rule names {id}, which is not a Text activity field"));
            }
            _ => {}
        }
    }
    Ok(())
}

fn lookup(doc: &ProjectDocument, rule: &Rule) -> Result<Lookup> {
    let named = fields(rule)?;
    let mut found = Lookup::default();
    if named.iter().any(|f| matches!(f, Field::ActivityCode(_))) {
        let codes = crate::activity_codes::read(doc)?;
        for field in &named {
            if let Field::ActivityCode(id) = field {
                if !codes.iter().any(|c| &c.id == id) {
                    return Err(format!("Rule names unknown activity code {id}"));
                }
            }
        }
        found.codes = crate::activity_codes::assignments(doc)?;
    }
    if named.iter().any(|f| matches!(f, Field::TextField(_))) {
        let (definitions, values) = crate::activity_udf::read(doc)?;
        for field in &named {
            if let Field::TextField(id) = field {
                if !definitions.iter().any(|d| &d.id == id && d.data_type == DataType::Text) {
                    return Err(format!("Rule names {id}, which is not a Text activity field"));
                }
            }
        }
        found.texts = values
.into_iter()
.filter_map(|v| match v {
                FieldValue::Text(t) => Some((t.activity_id, t.field_id, t.text)),
                _ => None,
            })
.collect();
    }
    if named.iter().any(|f| matches!(f, Field::UdfField(_))) {
        let (definitions, values) = crate::activity_udf::read(doc)?;
        for field in &named {
            if let Field::UdfField(id) = field {
                udf_definition(&definitions, id)?;
            }
        }
        found.udfs = values
.into_iter()
.filter_map(|v| {
                let data_type = v.data_type();
                let (activity, field) = (v.activity_id().to_owned(), v.field_id().to_owned());
                let text = match v {
                    FieldValue::Indicator(i) => serde_json::to_value(i.color).ok()?.as_str()?.to_owned(),
                    FieldValue::Integer(i) => String::from(i.integer),
                    FieldValue::Number(n) => String::from(n.number),
                    FieldValue::Exact(e) => e.value,
                    FieldValue::Text(_) => return None,
                };
                udf_supported(&data_type).then_some((activity, field, text))
            })
.collect();
    }
    Ok(found)
}

fn value(doc: &ProjectDocument, found: &Lookup, a: &Activity, field: &Field) -> Option<String> {
    match field {
        Field::ActivityId => Some(a.id.clone()),
        Field::ActivityName => doc.activity_names.get(&a.id).cloned(),
        Field::WbsId => Some(a.wbs.clone()),
        Field::Status => Some(a.status.clone()),
        Field::ActivityType => Some(a.activity_type.clone()),
        Field::CalendarId => Some(a.calendar.clone()),
        Field::OriginalDurationHours => Some(a.duration_hours.to_string()),
        Field::RemainingDurationHours => Some(remaining_text(a)),
        Field::ActualDurationHours => Some(actual_duration_text(doc, a)),
        Field::Date(DateField::ActualStart) => a.actual_start.clone(),
        Field::Date(DateField::ActualFinish) => a.actual_finish.clone(),
        Field::Date(DateField::ExpectedFinish) => a.expected_finish.clone(),
        Field::Date(DateField::ConstraintDate) => match sam_engine::primary_constraint(a) {
            Ok(Some((_, Some(date)))) => Some(date.to_owned()),
            _ => None,
        },
        Field::ActivityCode(code) => found
.codes
.iter()
.find(|r| r.activity_id == a.id && &r.code_id == code)
.map(|r| r.value_id.clone()),
        Field::TextField(id) => found
.texts
.iter()
.find(|(activity, field, _)| activity == &a.id && field == id)
.map(|(_, _, text)| text.clone()),
        Field::UdfField(id) => found
.udfs
.iter()
.find(|(activity, field, _)| activity == &a.id && field == id)
.map(|(_, _, text)| text.clone()),
        // Assignment and expense fields are read from their own rows (GC-3).
        Field::Assignment(_) | Field::Expense(_) => None,
    }
}

/// The standard Remaining Duration of an activity: held once started, the original duration before, nothing once completed.
/// The standard Actual Duration of an activity in hours: the working time of its calendar from the Actual Start to the Actual
/// Finish, or to the Data Date while it is in progress; zero before it has started (a span SAM cannot measure reads 0).
fn actual_duration_text(doc: &ProjectDocument, a: &Activity) -> String {
    let Some(start) = a.actual_start.as_deref() else { return Hours::ZERO.to_string() };
    let end = a.actual_finish.as_deref().unwrap_or(doc.input.project.data_date.as_str());
    let minutes = doc.input.calendars().find(|c| c.id == a.calendar)
.and_then(|c| doc.input.resolved(c).ok())
.and_then(|calendar| sam_engine::compat::actual_duration_minutes(&calendar, start, end).ok())
.and_then(|m| u32::try_from(m).ok())
.unwrap_or(0);
    Hours::from_minutes(minutes).to_string()
}

fn remaining_text(a: &Activity) -> String {
    match (a.status.as_str(), a.remaining_duration_hours) {
        ("completed", _) => Hours::ZERO.to_string(),
        (_, Some(remaining)) => remaining.to_string(),
        _ => a.duration_hours.to_string(),
    }
}

/// Role links of the project's assignments: (activity, resource, role), read once for a rule over assignments.
fn role_links(doc: &ProjectDocument) -> Result<Vec<(String, String, String)>> {
    if doc.resource_details.is_empty() {
        return Ok(vec![]);
    }
    Ok(sam_domain::resource_details::read(doc)?
.into_iter()
.filter_map(|r| match r {
            sam_domain::resource_details::Record::RoleAssignment { activity_id, role_id, resource_id, .. } => Some((activity_id, resource_id, role_id)),
            _ => None,
        })
.collect())
}

/// An assignment's Planned Cost (Budgeted Cost): the cost held apart from its units, else its planned units at the price the
/// cost estimate uses (engine costs.rs `attach_in`: an override price first; a price type other than 1 reads only a shift's
/// uniform price of that type; type 1 the resource's flat price, else a shift's uniform price). None when SAM has no single
/// price for the assignment: None. A resource with no price at all costs nothing (the standard behaviour too), so the row is left alone; a
/// resource whose price needs the hours placed in time (dated rates, a shift whose rates differ) is `price_unresolved`
/// and the rule refuses instead of reading a cost SAM does not show (review F43-1).
fn planned_cost(doc: &ProjectDocument, r: &ResourceAssignment) -> Option<String> {
    if let Some((held, _)) = r.held_costs() {
        return Some(held.amount);
    }
    let price = price_at_data_date(doc, r)?;
    sam_domain::costs::product(&r.planned_units_hours, &price.amount).ok()
}

/// The price the standard behaviour keeps on an assignment (TASKRSRC cost_per_qty) and prices its Budgeted Cost with: its override, else
/// its price type at the role's or the resource's rate row in effect at the Data Date (a shifted resource: the period
/// covering the Data Date's hour); a flat price is price type 1 only. None: nothing prices it (a resource with no price
/// costs nothing) or no row is in effect at the Data Date.
fn price_at_data_date(doc: &ProjectDocument, r: &ResourceAssignment) -> Option<sam_domain::costs::Money> {
    let resource = doc.resource_directory.iter().find(|x| x.id == r.resource_id)?;
    let pricing = r.pricing.clone().unwrap_or_default();
    let data_date = doc.input.project.data_date.as_str();
    if let Some(price) = pricing.override_price_per_hour {
        return Some(price);
    }
    if pricing.rate_role.is_some() {
        return pricing.role_prices.iter().filter(|p| p.effective.as_str() <= data_date).next_back()
.and_then(|p| p.price_of_type(pricing.price_type).cloned());
    }
    if let Some(price) = &resource.flat_price_per_hour {
        return (pricing.price_type == 1).then(|| price.clone());
    }
    if let Some(carried) = &resource.shift {
        use chrono::Timelike;
        let hour = chrono::NaiveDateTime::parse_from_str(data_date, "%Y-%m-%d %H:%M").ok()?.hour();
        let starts: Vec<u8> = sam_domain::shifts::catalog(doc).iter().find(|s| s.id == carried.shift_id).map(|s| s.period_starts.clone()).unwrap_or_default();
        let period = sam_domain::shifts::period_covering(&starts, hour);
        return carried.rates.iter().filter(|x| x.effective.as_str() <= data_date && Some(x.period_start) == period).next_back()
.and_then(|x| if pricing.price_type == 1 { Some(x.price_per_hour.clone()) } else { x.other_prices.get(usize::from(pricing.price_type) - 2).and_then(Option::as_ref).cloned() });
    }
    resource.dated_prices.iter().filter(|p| p.effective.as_str() <= data_date).next_back().and_then(|p| p.price_of_type(pricing.price_type).cloned())
}

/// True when an assignment is priced (by dated rates, a shift, a role or a price type) but no price is in effect at the
/// Data Date, so SAM cannot state its Budgeted Cost the way the standard behaviour does and the rule refuses instead of skipping the row.
fn price_unresolved(doc: &ProjectDocument, r: &ResourceAssignment) -> bool {
    if r.held_costs().is_some() {
        return false;
    }
    let by_role = r.pricing.as_ref().is_some_and(|p| p.rate_role.is_some());
    let typed = r.pricing.as_ref().is_some_and(|p| p.price_type != 1 && p.override_price_per_hour.is_none());
    doc.resource_directory.iter().find(|x| x.id == r.resource_id)
.is_some_and(|x| (!x.dated_prices.is_empty() || x.shift.is_some() || by_role || typed) && price_at_data_date(doc, r).is_none())
}

/// An assignment field of one assignment row (GC-3).
fn assignment_value(doc: &ProjectDocument, roles: &[(String, String, String)], activity: &str, r: &ResourceAssignment, f: AF) -> Option<String> {
    match f {
        AF::ResourceId => Some(r.resource_id.clone()),
        AF::PlannedUnits => Some(r.planned_units_hours.clone()),
        AF::RemainingUnits => Some(r.remaining_units_hours.clone()),
        AF::ActualUnits => r.actual_units_hours.clone(),
        AF::RoleId => roles.iter().find(|(a, x, _)| a == activity && *x == r.resource_id).map(|(_, _, role)| role.clone()),
        AF::Start => r.actual_start.clone().or_else(|| r.planned_start.clone()),
        AF::PlannedCost => planned_cost(doc, r),
    }
}

/// An expense field of one expense row (GC-3); costs are their amounts.
fn expense_value(e: &ActivityExpense, f: EF) -> Option<String> {
    match f {
        EF::Name => Some(e.name.clone()),
        EF::Vendor => (!e.vendor.is_empty()).then(|| e.vendor.clone()),
        EF::PlannedUnits => e.planned_units.clone(),
        EF::PricePerUnit => e.price_per_unit.as_ref().map(|m| m.amount.clone()),
        EF::ActualCost => e.actual_cost.as_ref().map(|m| m.amount.clone()),
        EF::RemainingCost => e.remaining_cost.as_ref().map(|m| m.amount.clone()),
        EF::AccrualType => e.accrual_type.and_then(|t| serde_json::to_value(t).ok()).and_then(|v| v.as_str().map(str::to_owned)),
    }
}

/// Order of two non-negative exact decimals (GC-3).
fn decimal_order(a: &str, b: &str) -> Result<std::cmp::Ordering> {
    let ((x, xs), (y, ys)) = (sam_domain::costs::decimal(a)?, sam_domain::costs::decimal(b)?);
    let scale = xs.max(ys);
    let widen = |v: u128, s: u32| v.checked_mul(10u128.pow(scale - s)).ok_or_else(|| "A value is too large to compare exactly".to_string());
    Ok(widen(x, xs)?.cmp(&widen(y, ys)?))
}

/// A scaled integer as decimal text with `places` decimals, trailing zeros removed.
fn scaled_text(value: u128, places: u32) -> String {
    let power = 10u128.pow(places);
    let (whole, fraction) = (value / power, value % power);
    if places == 0 || fraction == 0 {
        return whole.to_string();
    }
    let digits = format!("{fraction:0width$}", width = places as usize);
    format!("{whole}.{}", digits.trim_end_matches('0'))
}

/// `have` divided by a positive factor, exactly, as a decimal (GC-3); a quotient that is not an exact decimal
/// within twelve more places refuses.
fn divide_exact(have: &str, factor: &str) -> Result<String> {
    let (value, places) = sam_domain::costs::decimal(have)?;
    let (n, d) = gc::factor(factor)?;
    let overflow = || "A quotient is too large to keep exactly".to_string();
    let numerator = value.checked_mul(d).ok_or_else(overflow)?;
    let denominator = n.checked_mul(10u128.pow(places)).ok_or_else(overflow)?;
    for extra in 0..=12u32 {
        let scaled = numerator.checked_mul(10u128.pow(extra)).ok_or_else(overflow)?;
        if scaled % denominator == 0 {
            return Ok(scaled_text(scaled / denominator, extra));
        }
    }
    Err(format!("{have} divided by {factor} is not an exact decimal; nothing was changed"))
}

fn minutes(text: &str) -> Result<u64> {
    Ok(u64::from(Hours::parse(text)?.minutes()))
}

fn within(doc: &ProjectDocument, wbs: &str, ancestor: &str) -> Result<bool> {
    if !doc.input.wbs.iter().any(|w| w.id == ancestor) {
        return Err(format!("Rule condition names unknown WBS {ancestor}"));
    }
    let mut cursor = Some(wbs.to_owned());
    for _ in 0..=128 {
        match cursor {
            Some(id) if id == ancestor => return Ok(true),
            Some(id) => cursor = doc.input.wbs.iter().find(|w| w.id == id).and_then(|w| w.parent.clone()),
            None => return Ok(false),
        }
    }
    Err("WBS hierarchy exceeds 128 levels".into())
}

/// An Integer or Number value as an exact integer (a Number's decimal point removed); None for a date.
fn exact_scaled(text: &str) -> Option<i128> {
    if text.contains(' ') {
        return None;
    }
    text.replace('.', "").parse().ok()
}

/// Add or subtract two Integer or Number values exactly; the result keeps the given value's spelling
/// (a decimal point means Number) and must stay in the field type's local range.
fn udf_arithmetic(current: Option<&str>, given: &str, subtract: bool) -> Result<String> {
    let have = current.ok_or("the field has no value to add to or subtract from")?;
    let number = given.contains('.');
    let (a, b) = (exact_scaled(have).ok_or("the field value is not numeric")?, exact_scaled(given).ok_or("the value is not numeric")?);
    let result = if subtract { a - b } else { a + b };
    let text = if number {
        let sign = if result < 0 { "-" } else { "" };
        format!("{sign}{}.{:02}", result.unsigned_abs() / 100, result.unsigned_abs() % 100)
    } else {
        result.to_string()
    };
    let in_range = if number { activity_udf::Number::try_from(text.clone()).is_ok() } else { activity_udf::Integer::try_from(text.clone()).is_ok() };
    if !in_range {
        return Err(format!("{have} {} {given} is out of the field's range; nothing was changed", if subtract { "minus" } else { "plus" }));
    }
    Ok(text)
}

fn test(doc: &ProjectDocument, field: &Field, current: Option<&str>, c: &Condition) -> Result<bool> {
    let target = c.value.as_deref().unwrap_or("");
    let duration = field.duration();
    Ok(match c.operator {
        // A blank ID names no record (the standard unresolved delivered filter value): "is" it selects nothing.
        Test::Equals if field.reference() && target.is_empty() => false,
        Test::NotEquals if field.reference() && target.is_empty() => true,
        Test::IsEmpty => current.is_none_or(str::is_empty),
        Test::IsNotEmpty => !current.is_none_or(str::is_empty),
        Test::Equals | Test::NotEquals if field.decimal() => {
            let equal = match current {
                Some(have) => decimal_order(have, target)?.is_eq(),
                None => false,
            };
            equal == (c.operator == Test::Equals)
        }
        Test::GreaterThan | Test::AtLeast | Test::LessThan | Test::AtMost if field.decimal() => match current {
            None => false,
            Some(have) => {
                let order = decimal_order(have, target)?;
                match c.operator {
                    Test::GreaterThan => order.is_gt(),
                    Test::AtLeast => order.is_ge(),
                    Test::LessThan => order.is_lt(),
                    _ => order.is_le(),
                }
            }
        },
        Test::Equals | Test::NotEquals => {
            let equal = if duration {
                current.map(minutes).transpose()? == Some(minutes(target)?)
            } else {
                current == Some(target)
            };
            equal == (c.operator == Test::Equals)
        }
        Test::Contains => current.is_some_and(|v| v.contains(target)),
        Test::StartsWith => current.is_some_and(|v| v.starts_with(target)),
        Test::EndsWith => current.is_some_and(|v| v.ends_with(target)),
        Test::GreaterThan | Test::AtLeast | Test::LessThan | Test::AtMost if matches!(field, Field::UdfField(_)) => {
            // Integer and Number fields compare as exact scaled integers (Number is fixed two decimals, so both
            // sides share one scale); Start and Finish dates are fixed-width and compare as text. A blank value
            // is neither before nor after anything.
            current.is_some_and(|have| {
                let order = match (exact_scaled(have), exact_scaled(target)) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    _ => have.cmp(target),
                };
                match c.operator {
                    Test::GreaterThan => order.is_gt(),
                    Test::AtLeast => order.is_ge(),
                    Test::LessThan => order.is_lt(),
                    _ => order.is_le(),
                }
            })
        }
        Test::GreaterThan | Test::AtLeast | Test::LessThan | Test::AtMost if field.dated() => {
            // Dates are fixed-width YYYY-MM-DD HH:MM, so text order is time order. A blank date is
            // neither before nor after anything.
            current.is_some_and(|have| match c.operator {
                Test::GreaterThan => have > target,
                Test::AtLeast => have >= target,
                Test::LessThan => have < target,
                _ => have <= target,
            })
        }
        Test::GreaterThan | Test::AtLeast | Test::LessThan | Test::AtMost => {
            let (have, want) = (minutes(current.unwrap_or("0"))?, minutes(target)?);
            match c.operator {
                Test::GreaterThan => have > want,
                Test::AtLeast => have >= want,
                Test::LessThan => have < want,
                _ => have <= want,
            }
        }
        Test::Within => within(doc, current.unwrap_or(""), target)?,
        // The standard "does not contain" (gapsF2c): a blank value contains nothing.
        Test::NotContains => !current.is_some_and(|v| v.contains(target)),
        // The standard "is within range of" / "is not within range of": Value to High Value, both ends included, each end
        // compared by the field's own rule; a blank value is in no range and outside none.
        Test::Between | Test::NotBetween => {
            if current.is_none_or(str::is_empty) {
                false
            } else {
                let end = |operator: Test, at: Option<&String>| Condition { field: c.field.clone(), operator, value: at.cloned(), high_value: None };
                let inside = test(doc, field, current, &end(Test::AtLeast, c.value.as_ref()))?
                    && test(doc, field, current, &end(Test::AtMost, c.high_value.as_ref()))?;
                inside == (c.operator == Test::Between)
            }
        }
    })
}

/// A starting field value as the typed value an expression reads.
fn typed(field: &Field, text: Option<String>) -> Result<ExprValue> {
    Ok(match (field, text) {
        (_, None) => ExprValue::Blank,
        (f, Some(t)) if f.duration() => ExprValue::Number(expr::parse_number(&t)?),
        (f, Some(t)) if f.dated() => ExprValue::Date(expr::parse_date(&t)?),
        (f, Some(t)) if f.decimal() => ExprValue::Number(expr::parse_number(&t)?),
        // GC-3: an Integer or Number field reads as a number, a Start or Finish date as a date, an Indicator as text.
        (Field::UdfField(_), Some(t)) => match (expr::parse_number(&t), expr::parse_date(&t)) {
            (Ok(n), _) => ExprValue::Number(n),
            (_, Ok(d)) => ExprValue::Date(d),
            _ => ExprValue::Text(t),
        },
        (_, Some(t)) => ExprValue::Text(t),
    })
}

/// The result of an expression, converted to what the target field stores.
fn expression_result(field: &Field, result: ExprValue, text: &str) -> Result<String> {
    match (field, result) {
        (f, ExprValue::Number(n)) if f.duration() => Ok(Hours::parse(&expr::format_number(n))
.map_err(|e| format!("Expression {text} gives {} h: {e}", expr::format_number(n)))?
.to_string()),
        (f, _) if f.duration() => Err(format!("Expression {text} must give a number of hours")),
        (Field::Date(_), ExprValue::Date(d)) => Ok(expr::format_date(d)),
        (Field::Date(_), _) => Err(format!("Expression {text} must give a date")),
        (f, ExprValue::Number(n)) if f.decimal() => {
            let value = expr::format_number(n);
            sam_domain::costs::decimal(&value).map_err(|_| format!("Expression {text} gives {value}, which is not a non-negative amount"))?;
            Ok(value)
        }
        (f, _) if f.decimal() => Err(format!("Expression {text} must give a number")),
        (_, ExprValue::Blank) => Err(format!("Expression {text} gives a blank value; use clear for optional fields")),
        (_, ExprValue::Text(t)) if t.is_empty() => Err(format!("Expression {text} gives empty text; use clear for optional fields")),
        (_, ExprValue::Text(t)) => Ok(t),
        (_, ExprValue::Number(n)) => Ok(expr::format_number(n)),
        (_, ExprValue::Date(d)) => Ok(expr::format_date(d)),
    }
}

fn assign(working: &mut Option<String>, field: &Field, a: &Assignment, read: &dyn Fn(&Field) -> Option<String>) -> Result<()> {
    let given = a.value.clone().unwrap_or_default();
    let current = working.clone().unwrap_or_default();
    *working = match a.operator {
        Op::Clear => None,
        Op::Add | Op::Subtract if matches!(field, Field::UdfField(_)) => Some(udf_arithmetic(working.as_deref(), &given, a.operator == Op::Subtract)?),
        Op::Set if field.duration() => Some(Hours::parse(&given)?.to_string()),
        // A cost nothing prices stays unpriced (the standard behaviour: a cost of 0 times 1.1 is 0).
        Op::Add | Op::Subtract | Op::Multiply | Op::Divide if matches!(field, Field::Assignment(AF::PlannedCost)) && working.is_none() => None,
        Op::Add | Op::Subtract | Op::Multiply | Op::Divide if field.decimal() => {
            let have = working.clone().ok_or("the field has no value to change")?;
            Some(match a.operator {
                Op::Add => sam_domain::costs::sum(&have, &given)?,
                Op::Subtract => {
                    if decimal_order(&have, &given)?.is_lt() {
                        return Err(format!("subtracting {given} from {have} would make it negative"));
                    }
                    sam_domain::costs::difference(&have, &given)?
                }
                Op::Multiply => sam_domain::costs::product(&have, &given)?,
                _ => divide_exact(&have, &given)?,
            })
        }
        Op::Set => Some(given),
        Op::Expression => {
            let node = expr::parse(&given)?;
            let result = expr::eval(&node, &|f| typed(f, read(f)))?;
            Some(expression_result(field, result, &given)?)
        }
        Op::Append => Some(current + &given),
        Op::Prepend => Some(given + &current),
        Op::Add | Op::Subtract | Op::Multiply | Op::Divide => {
            let have = u128::from(minutes(&current)?);
            let result = match a.operator {
                Op::Add => have + u128::from(minutes(&given)?),
                Op::Subtract => have.checked_sub(u128::from(minutes(&given)?)).ok_or_else(|| {
                    format!("subtracting {given} h from {current} h would make the original duration negative")
                })?,
                _ => {
                    let (n, d) = gc::factor(&given)?;
                    let (top, bottom) = if a.operator == Op::Multiply { (have * n, d) } else { (have * d, n) };
                    if top % bottom != 0 {
                        return Err(format!(
                            "{current} h {} {given} is not a whole number of minutes; nothing was changed",
                            if a.operator == Op::Multiply { "times" } else { "divided by" }
));
                    }
                    top / bottom
                }
            };
            let result = u32::try_from(result).map_err(|_| "Original duration is out of range".to_string())?;
            Some(Hours::from_minutes(result).to_string())
        }
    };
    Ok(())
}

/// Exact read-only evaluation of one rule against the project's activities, in document order.
pub struct Plan {
    pub evaluated: usize,
    pub then_rows: usize,
    pub else_rows: usize,
    pub rows: Vec<RowChange>,
}

fn report_row(doc: &ProjectDocument, activity: &Activity, item: Option<String>, branch: Branch, changes: Vec<FieldChange>) -> RowChange {
    RowChange {
        activity_id: activity.id.clone(),
        project_id: Some(doc.input.project.id.clone()),
        wbs_code: Some(activity.wbs.clone()),
        item, branch, changes,
    }
}

/// One row's outcome: the branch it took and the fields that change; None when its branch is empty.
fn evaluate(rule: &Rule, read: &dyn Fn(&Field) -> Option<String>, doc: &ProjectDocument) -> Result<Option<(Branch, Vec<FieldChange>)>> {
    // The standard If tree (gapsF2c): the rule's own conditions and nested groups, each combined by its All / Any.
    let matched = rule.matches(&mut |c| {
        let field = c.validate()?;
        test(doc, &field, read(&field).as_deref(), c)
    })?;
    let (branch, statements) = if matched { (Branch::Then, &rule.then) } else { (Branch::Else, &rule.otherwise) };
    if statements.is_empty() {
        return Ok(None);
    }
    let mut working: BTreeMap<Field, Option<String>> = BTreeMap::new();
    let mut order = vec![];
    for statement in statements {
        let field = statement.validate()?;
        // A later row reads what the earlier rows on a field left (rows apply in order).
        let done = working.clone();
        let slot = working.entry(field.clone()).or_insert_with(|| read(&field));
        assign(slot, &field, statement, &|f| done.get(f).cloned().unwrap_or_else(|| read(f)))?;
        order.push((statement.field.clone(), field));
    }
    let mut named = BTreeSet::new();
    let changes = order
.into_iter()
.filter(|(name, _)| named.insert(name.clone()))
.filter_map(|(name, field)| {
            let before = read(&field);
            let after = working[&field].clone();
            (before != after).then_some(FieldChange { field: name, before, after })
        })
.collect();
    Ok(Some((branch, changes)))
}

/// Assignment and expense rules (GC-3): each assignment of each activity, or each expense, in document order.
fn plan_items(doc: &ProjectDocument, rule: &Rule, found: &Lookup) -> Result<Plan> {
    let mut plan = Plan { evaluated: 0, then_rows: 0, else_rows: 0, rows: vec![] };
    let mut take = |activity: &Activity, item: String, outcome: Option<(Branch, Vec<FieldChange>)>| {
        plan.evaluated += 1;
        if let Some((branch, changes)) = outcome {
            if branch == Branch::Then { plan.then_rows += 1 } else { plan.else_rows += 1 }
            if !changes.is_empty() {
                plan.rows.push(report_row(doc, activity, Some(item), branch, changes));
            }
        }
    };
    match rule.subject {
        Subject::Assignment => {
            let roles = role_links(doc)?;
            for a in &doc.input.activities {
                for value in &a.resources {
                    let r = ResourceAssignment::read(value).map_err(|e| format!("Activity {}: {e}", a.id))?;
                    let unpriced = std::cell::Cell::new(false);
                    let read = |f: &Field| match f {
                        Field::Assignment(af) => {
                            let value = assignment_value(doc, &roles, &a.id, &r, *af);
                            if *af == AF::PlannedCost && value.is_none() && price_unresolved(doc, &r) {
                                unpriced.set(true);
                            }
                            value
                        }
                        _ => value_of(doc, found, a, f),
                    };
                    let outcome = evaluate(rule, &read, doc).map_err(|e| format!("Activity {} assignment {}: {e}", a.id, r.resource_id))?;
                    if unpriced.get() {
                        return Err(format!(
                            "Activity {} assignment {}: its resource is priced by dated rates or by a shift whose rates differ, so SAM cannot state its Budgeted Cost from one price; nothing was changed.",
                            a.id, r.resource_id
));
                    }
                    // The standard behaviour swaps the resource of a role-bound assignment (Assign Resources to Roles). SAM keeps one
                    // assignment per resource and activity, so a swap needs a role link and a resource not yet
                    // assigned there; anything else refuses the whole report, nothing written.
                    if let Some((_, changes)) = &outcome {
                        if let Some(swap) = changes.iter().find(|c| c.field == "assignment:resource_id") {
                            let context = |why: String| format!("Activity {} assignment {}: {why}", a.id, r.resource_id);
                            let to = swap.after.as_deref().unwrap_or_default();
                            if to.is_empty() {
                                return Err(context("choose the resource the Then row assigns".into()));
                            }
                            if !roles.iter().any(|(act, res, _)| *act == a.id && *res == r.resource_id) {
                                return Err(context("it has no role; Resource ID changes the resource of a role-bound assignment (add a Role ID condition)".into()));
                            }
                            if !doc.resource_directory.iter().any(|x| x.id == to) {
                                return Err(context(format!("unknown resource {to}")));
                            }
                            if a.resources.iter().any(|v| v["resource_id"] == to) {
                                return Err(context(format!("{to} is already assigned to this activity; the source file can keep a second assignment of the same resource and SAM keeps one, so nothing was changed")));
                            }
                        }
                    }
                    take(a, r.resource_id.clone(), outcome);
                }
            }
        }
        Subject::Expense => {
            for e in sam_domain::expenses::recognized_rows(doc)? {
                let a = doc.input.activities.iter().find(|a| a.id == e.activity_id).ok_or_else(|| format!("Expense {} names unknown activity {}", e.id, e.activity_id))?;
                let read = |f: &Field| match f {
                    Field::Expense(ef) => expense_value(&e, *ef),
                    _ => value_of(doc, found, a, f),
                };
                let outcome = evaluate(rule, &read, doc).map_err(|err| format!("Expense {}: {err}", e.id))?;
                take(a, e.id.clone(), outcome);
            }
        }
        Subject::Activity => {}
    }
    Ok(plan)
}

fn value_of(doc: &ProjectDocument, found: &Lookup, a: &Activity, field: &Field) -> Option<String> {
    value(doc, found, a, field)
}

pub fn plan(doc: &ProjectDocument, rule: &Rule) -> Result<Plan> {
    rule.validate()?;
    references(doc, rule)?;
    let found = lookup(doc, rule)?;
    if rule.subject != Subject::Activity {
        return plan_items(doc, rule, &found);
    }
    let mut plan = Plan { evaluated: 0, then_rows: 0, else_rows: 0, rows: vec![] };
    // New Activity IDs (Modify Activity Id's): a row whose new ID is already an activity's, or an earlier row's in
    // this report, is not selected (listed only A1000 for "OBuser_text8", the other rows would have duplicated it).
    let mut taken: BTreeSet<String> = doc.input.activities.iter().map(|a| a.id.to_ascii_lowercase()).collect();
    for a in &doc.input.activities {
        plan.evaluated += 1;
        let context = |e: String| format!("Activity {}: {e}", a.id);
        let matched = rule.matches(&mut |c| {
            let field = c.validate()?;
            test(doc, &field, value(doc, &found, a, &field).as_deref(), c).map_err(context)
        })?;
        let (branch, statements) = if matched { (Branch::Then, &rule.then) } else { (Branch::Else, &rule.otherwise) };
        if statements.is_empty() {
            continue;
        }
        if matched { plan.then_rows += 1 } else { plan.else_rows += 1 }
        let mut working: BTreeMap<Field, Option<String>> = BTreeMap::new();
        let mut order = vec![];
        for statement in statements {
            let field = statement.validate()?;
            let working_before = working.clone();
            let slot = working.entry(field.clone()).or_insert_with(|| value(doc, &found, a, &field));
            if matches!(field, Field::Date(DateField::ConstraintDate)) && slot.is_none() {
                return Err(context("it has no editable date constraint; Global Change changes the date of an existing constraint".into()));
            }
            let done = working_before.clone();
            assign(slot, &field, statement, &|f| done.get(f).cloned().unwrap_or_else(|| value(doc, &found, a, f))).map_err(context)?;
            order.push((statement.field.clone(), field));
        }
        let mut named = BTreeSet::new();
        let mut changes: Vec<FieldChange> = order
.into_iter()
.filter(|(name, _)| named.insert(name.clone()))
.filter_map(|(name, field)| {
                let before = value(doc, &found, a, &field);
                let after = working[&field].clone();
                (before != after).then_some(FieldChange { field: name, before, after })
            })
.collect();
        if let Some(i) = changes.iter().position(|c| c.field == "activity_id") {
            let new = changes[i].after.clone().unwrap_or_default();
            sam_domain::expenses::identity(&new).map_err(|_| context(format!("{new:?} is not an Activity ID (1-40 ASCII letters, digits, dots, underscores or hyphens)")))?;
            if !taken.insert(new.to_ascii_lowercase()) {
                changes.remove(i);
            }
        }
        if !changes.is_empty() {
            plan.rows.push(report_row(doc, a, None, branch, changes));
        }
    }
    Ok(plan)
}

/// An assignment or expense row (GC-3): the new values go through the ordinary assignment and expense commands.
fn apply_item(doc: &mut ProjectDocument, row: &RowChange, item: &str) -> Result<()> {
    let subject = row.changes.first().map(|c| Field::parse(&c.field)).transpose()?.map(|f| f.subject()).ok_or("A changed row names no field")?;
    match subject {
        Subject::Assignment => {
            let activity = doc.input.activities.iter().find(|a| a.id == row.activity_id).ok_or("Unknown activity")?;
            let value = activity.resources.iter().find(|v| v["resource_id"] == item).ok_or_else(|| format!("Unknown assignment of resource {item}"))?;
            let current = ResourceAssignment::read(value)?;
            let (mut planned, mut remaining) = (current.planned_units_hours.clone(), current.remaining_units_hours.clone());
            let (mut cost, mut swap) = (None, None);
            for change in &row.changes {
                let after = change.after.clone().ok_or("Assignment units cannot be cleared")?;
                match Field::parse(&change.field)? {
                    Field::Assignment(AF::PlannedUnits) => planned = after,
                    Field::Assignment(AF::RemainingUnits) => remaining = after,
                    Field::Assignment(AF::PlannedCost) => cost = Some(after),
                    Field::Assignment(AF::ResourceId) => swap = Some(after),
                    _ => return Err(format!("{} cannot be assigned", change.field)),
                }
            }
            if planned != current.planned_units_hours || remaining != current.remaining_units_hours {
                crate::change(doc, Command::EditResourceAssignment {
                    activity_id: row.activity_id.clone(),
                    resource_id: item.to_owned(),
                    planned_units_hours: planned,
                    remaining_units_hours: remaining,
                })?;
            }
            if let Some(amount) = cost {
                set_planned_cost(doc, &row.activity_id, item, &amount)?;
            }
            if let Some(to) = swap {
                swap_role_resource(doc, &row.activity_id, item, &to)?;
            }
            Ok(())
        }
        Subject::Expense => {
            let mut e = sam_domain::expenses::recognized_rows(doc)?.into_iter().find(|e| e.id == item).ok_or_else(|| format!("Unknown expense {item}"))?;
            // A new amount keeps the expense's currency; an expense with no amount yet takes the currency the
            // project's other expenses use.
            let rows = sam_domain::expenses::recognized_rows(doc)?;
            let currency = std::iter::once(&e)
.chain(rows.iter())
.flat_map(|x| [&x.price_per_unit, &x.actual_cost, &x.remaining_cost])
.flatten()
.map(|m| m.currency.clone())
.next()
.ok_or_else(|| format!("Expense {item} has no amount and the project has no expense currency yet; enter one amount first"))?;
            let money = |v: Option<String>| v.map(|amount| sam_domain::costs::Money { currency: currency.clone(), amount });
            for change in &row.changes {
                let after = change.after.clone();
                match Field::parse(&change.field)? {
                    Field::Expense(EF::Name) => e.name = after.ok_or("An expense name cannot be cleared")?,
                    Field::Expense(EF::Vendor) => e.vendor = after.unwrap_or_default(),
                    Field::Expense(EF::PlannedUnits) => e.planned_units = after,
                    Field::Expense(EF::PricePerUnit) => e.price_per_unit = money(after),
                    Field::Expense(EF::ActualCost) => e.actual_cost = money(after),
                    Field::Expense(EF::RemainingCost) => e.remaining_cost = money(after),
                    Field::Expense(EF::AccrualType) => e.accrual_type = Some(gc::accrual(&after.ok_or("An accrual type cannot be cleared")?)?),
                    _ => return Err(format!("{} cannot be assigned", change.field)),
                }
            }
            crate::change(doc, Command::SaveExpense { expense: e, replace: true })
        }
        Subject::Activity => Err("An activity row names no item".into()),
    }
}

/// The currency an assignment's money is in: its override price, else the resource's flat price.
fn price_currency(doc: &ProjectDocument, r: &ResourceAssignment, resource: &str) -> Option<String> {
    r.pricing.as_ref().and_then(|p| p.override_price_per_hour.as_ref()).map(|m| m.currency.clone())
.or_else(|| r.planned_cost.as_ref().map(|m| m.currency.clone()))
.or_else(|| doc.resource_directory.iter().find(|x| x.id == resource).and_then(|x| x.flat_price_per_hour.as_ref()).map(|m| m.currency.clone()))
        // A resource priced only by dated rates, a shift or a role: the price in effect at the Data Date, else any
        // price of the resource, else the project's own currency (the one helper every export takes it from).
.or_else(|| price_at_data_date(doc, r).map(|m| m.currency))
.or_else(|| doc.resource_directory.iter().find(|x| x.id == resource).and_then(|x| x.dated_prices.iter().find_map(|p| p.price_of_type(1).map(|m| m.currency.clone()))))
.or_else(|| Some(crate::msp_exchange::project_currency_of(doc)))
}

/// Hold an assignment's Planned Cost apart from its units and its price (the standard behaviour: Budgeted Cost x 1.1 left both and set
/// cost_qty_link_flag N). The cost is in the currency its price uses.
fn set_planned_cost(doc: &mut ProjectDocument, activity: &str, resource: &str, amount: &str) -> Result<()> {
    sam_domain::costs::decimal(amount)?;
    let currency = {
        let a = doc.input.activities.iter().find(|a| a.id == activity).ok_or("Unknown activity")?;
        let value = a.resources.iter().find(|v| v["resource_id"] == resource).ok_or("Unknown assignment")?;
        price_currency(doc, &ResourceAssignment::read(value)?, resource)
.ok_or_else(|| format!("Assignment of {resource} has no price currency; price it before changing its Planned Cost"))?
    };
    let a = doc.input.activities.iter_mut().find(|a| a.id == activity).ok_or("Unknown activity")?;
    let value = a.resources.iter_mut().find(|v| v["resource_id"] == resource).ok_or("Unknown assignment")?;
    let mut r = ResourceAssignment::read(value)?;
    r.planned_cost = Some(sam_domain::costs::Money { currency, amount: amount.to_owned() });
    r.validate_units()?;
    *value = serde_json::to_value(r).map_err(|e| e.to_string())?;
    Ok(())
}

/// The standard Assign Resources to Roles: the role-bound assignment goes to another resource (SubstituteRole keeps the role
/// link), and what recomputed for the new resource follows: its default
/// Units/Time (1) over the activity's duration gives the units, the overtime factor is 1, the price is left blank so
/// the costs are 0, and the cost follows the units again.
fn swap_role_resource(doc: &mut ProjectDocument, activity: &str, from: &str, to: &str) -> Result<()> {
    let role = role_links(doc)?.into_iter().find(|(a, r, _)| a == activity && r == from).map(|(_, _, role)| role).ok_or("The assignment has no role")?;
    let currency = {
        let a = doc.input.activities.iter().find(|a| a.id == activity).ok_or("Unknown activity")?;
        let value = a.resources.iter().find(|v| v["resource_id"] == from).ok_or("Unknown assignment")?;
        price_currency(doc, &ResourceAssignment::read(value)?, from)
.or_else(|| doc.resource_directory.iter().find(|x| x.id == to).and_then(|x| x.flat_price_per_hour.as_ref()).map(|m| m.currency.clone()))
    };
    crate::resource_details::apply(doc, sam_domain::resource_details::Edit::SubstituteRole {
        activity_id: activity.to_owned(),
        role_id: role,
        from_resource_id: from.to_owned(),
        to_resource_id: to.to_owned(),
    })?;
    let a = doc.input.activities.iter_mut().find(|a| a.id == activity).ok_or("Unknown activity")?;
    let hours = if a.status == "not_started" { a.duration_hours } else { a.remaining_duration_hours.unwrap_or(a.duration_hours) };
    let value = a.resources.iter_mut().find(|v| v["resource_id"] == to).ok_or("Unknown assignment")?;
    let mut r = ResourceAssignment::read(value)?;
    r.planned_units_hours = hours.to_string();
    r.remaining_units_hours = hours.to_string();
    r.actual_units_hours = None;
    r.fixed_units_per_hour = None;
    r.remaining_units_per_hour = None;
    r.planned_duration_hours = None;
    r.remaining_duration_hours = None;
    r.planned_cost = None;
    r.overtime_factor = Some("1".into());
    r.pricing = currency.map(|currency| sam_domain::assignments::AssignmentPricing {
        price_type: 1,
        override_price_per_hour: Some(sam_domain::costs::Money { currency, amount: "0".into() }),
        rate_role: None,
        role_prices: Vec::new(),
    });
    r.validate_units()?;
    *value = serde_json::to_value(r).map_err(|e| e.to_string())?;
    Ok(())
}

fn apply_row(doc: &mut ProjectDocument, row: &RowChange) -> Result<()> {
    if let Some(item) = &row.item {
        return apply_item(doc, row, item);
    }
    let activity = doc.input.activities.iter().find(|a| a.id == row.activity_id).cloned().ok_or("Unknown activity")?;
    let id = activity.id.clone();
    let (mut name, mut wbs, mut duration, mut remaining, mut new_id) = (None, None, None, None, None);
    for change in &row.changes {
        let after = change.after.clone();
        match Field::parse(&change.field)? {
            Field::ActivityName => name = after,
            Field::WbsId => wbs = after,
            Field::ActivityId => new_id = Some(after.ok_or("An Activity ID cannot be cleared")?),
            Field::OriginalDurationHours => duration = after.as_deref().map(Hours::parse).transpose()?,
            Field::RemainingDurationHours => remaining = after.as_deref().map(Hours::parse).transpose()?,
            Field::Date(DateField::ConstraintDate) => {
                let date = Some(after.ok_or("A constraint date cannot be cleared")?);
                let id = id.clone();
                let kind = activity.constraints.first().and_then(|c| c["kind"].as_str()).unwrap_or_default().to_owned();
                crate::change(doc, match kind.as_str() {
                    "sam_start_on_or_after_v1" => Command::StartOnOrAfter { id, date },
                    "sam_start_on_or_before_v1" => Command::StartOnOrBefore { id, date },
                    "sam_finish_on_or_before_v1" => Command::FinishOnOrBefore { id, date },
                    "sam_finish_on_or_after_v1" => Command::FinishOnOrAfter { id, date },
                    "sam_start_on_v1" => Command::StartOn { id, date },
                    "sam_finish_on_v1" => Command::FinishOn { id, date },
                    "sam_mandatory_start_v1" => Command::MandatoryStart { id, date },
                    "sam_mandatory_finish_v1" => Command::MandatoryFinish { id, date },
                    other => return Err(format!("Constraint {other} has no editable date")),
                })?
            }
            Field::CalendarId => crate::change(doc, Command::AssignActivityCalendar {
                activity_id: id.clone(),
                calendar_id: after.ok_or("Calendar cannot be cleared")?,
            })?,
            Field::ActivityCode(code_id) => crate::change(doc, match after {
                Some(value_id) => Command::AssignActivityCode { activity_id: id.clone(), code_id, value_id, replace: change.before.is_some() },
                None => Command::ClearActivityCode { activity_id: id.clone(), code_id },
            })?,
            Field::TextField(field_id) => crate::change(doc, match after {
                Some(text) => Command::SetActivityFieldText { activity_id: id.clone(), field_id, text, replace: change.before.is_some() },
                None => Command::ClearActivityFieldText { activity_id: id.clone(), field_id },
            })?,
            Field::UdfField(field_id) => {
                let data_type = crate::activity_udf::read(doc)?.0.iter().find(|d| d.id == field_id).map(|d| d.data_type.clone());
                let (activity_id, replace) = (id.clone(), change.before.is_some());
                let command = match (data_type.ok_or_else(|| format!("Unknown activity field {field_id}"))?, after) {
                    (DataType::Indicator, Some(v)) => Command::SetActivityFieldIndicator { activity_id, field_id, color: IndicatorColor::try_from(v)?, replace },
                    (DataType::Indicator, None) => Command::ClearActivityFieldIndicator { activity_id, field_id },
                    (DataType::Integer, Some(v)) => Command::SetActivityFieldInteger { activity_id, field_id, integer: activity_udf::Integer::try_from(v)?, replace },
                    (DataType::Integer, None) => Command::ClearActivityFieldInteger { activity_id, field_id },
                    (DataType::Number, Some(v)) => Command::SetActivityFieldNumber { activity_id, field_id, number: activity_udf::Number::try_from(two_places(&v))?, replace },
                    (DataType::Number, None) => Command::ClearActivityFieldNumber { activity_id, field_id },
                    (DataType::StartDate | DataType::FinishDate, Some(value)) => Command::SetActivityFieldExact { activity_id, field_id, value, replace },
                    (DataType::StartDate | DataType::FinishDate, None) => Command::ClearActivityFieldExact { activity_id, field_id },
                    (DataType::Text | DataType::Cost, _) => return Err(format!("Global Change does not write {field_id}")),
                };
                crate::change(doc, command)?
            }
            _ => return Err("Field cannot be assigned".into()),
        }
    }
    // The standard behaviour keeps a not started activity's remaining duration equal to its original one, so a new Remaining Duration there
    // is a new original duration; a started one takes the remaining duration through its progress; a completed one has
    // none left to change.
    if let Some(remaining) = remaining {
        match activity.status.as_str() {
            "not_started" => {
                if duration.is_some_and(|d| d != remaining) {
                    return Err("Original and Remaining Duration cannot differ on an activity not started".into());
                }
                duration = Some(remaining);
            }
            "in_progress" => crate::change(doc, Command::ActivityProgress {
                id: id.clone(),
                status: activity.status.clone(),
                actual_start: activity.actual_start.clone(),
                actual_finish: activity.actual_finish.clone(),
                remaining_duration_hours: remaining,
            })?,
            _ => return Err("A completed activity has no remaining duration to change".into()),
        }
    }
    if name.is_some() || wbs.is_some() || duration.is_some() || new_id.is_some() {
        let current = doc.activity_names.get(&id).cloned().ok_or("Activity name is unavailable")?;
        crate::change(doc, Command::UpsertActivityPrecise {
            previous_id: Some(id.clone()),
            id: new_id.unwrap_or_else(|| id.clone()),
            name: name.unwrap_or(current),
            wbs: wbs.unwrap_or(activity.wbs),
            duration_hours: duration.unwrap_or(activity.duration_hours),
            activity_type: None,
        })?;
    }
    Ok(())
}

/// An expression's number written as a Number field's canonical two decimals ("3.5" -> "3.50", "4" -> "4.00");
/// any other text is left for the field type to refuse.
fn two_places(v: &str) -> String {
    let (whole, fraction) = v.split_once('.').unwrap_or((v, ""));
    if fraction.len() <= 2 && !whole.is_empty() && whole.trim_start_matches('-').bytes().all(|b| b.is_ascii_digit()) && fraction.bytes().all(|b| b.is_ascii_digit()) {
        format!("{whole}.{fraction:0<2}")
    } else {
        v.to_owned()
    }
}

fn document_value(doc: &ProjectDocument) -> Result<Value> {
    let mut value = serde_json::to_value(doc).map_err(|e| e.to_string())?;
    value.as_object_mut().ok_or("Could not encode project")?.remove("global_changes");
    Ok(value)
}

fn record(path: &[Value], before: Option<&Value>, after: Option<&Value>, index: Option<u64>, out: &mut Vec<PathChange>) {
    out.push(PathChange { path: path.to_vec(), before: before.cloned(), after: after.cloned(), index });
}

/// Row identities of an identity array, or None when any row lacks one or two rows share one.
fn keys(rows: &[Value], fields: &[&str]) -> Option<Vec<Value>> {
    let keys = rows.iter().map(|r| gc::row_key(r, fields)).collect::<Option<Vec<_>>>()?;
    let unique: BTreeSet<String> = keys.iter().map(Value::to_string).collect();
    (unique.len() == keys.len()).then_some(keys)
}

/// Record every document value an application replaced. Activities, activity code rows
/// and activity field rows are matched by identity, so a later delete, add or move can
/// never redirect a restore to another row; any other changed array is recorded whole.
fn diff(path: &mut Vec<Value>, before: Option<&Value>, after: Option<&Value>, out: &mut Vec<PathChange>) {
    match (before, after) {
        _ if before == after => {}
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            let names: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for name in names {
                path.push(Value::String(name.clone()));
                diff(path, a.get(name), b.get(name), out);
                path.pop();
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            let Some((ka, kb)) = gc::identity_fields(path).and_then(|f| Some((keys(a, f)?, keys(b, f)?))) else {
                return record(path, before, after, None, out);
            };
            for (i, (key, row)) in ka.iter().zip(a).enumerate() {
                path.push(key.clone());
                match kb.iter().position(|k| k == key) {
                    Some(j) => diff(path, Some(row), Some(&b[j]), out),
                    None => record(path, Some(row), None, Some(i as u64), out),
                }
                path.pop();
            }
            for (key, row) in kb.iter().zip(b) {
                if !ka.contains(key) {
                    path.push(key.clone());
                    record(path, None, Some(row), None, out);
                    path.pop();
                }
            }
        }
        _ => record(path, before, after, None, out),
    }
}

/// The position of the one row matching a row identity; Err when two rows match.
fn row_index(rows: &[Value], key: &serde_json::Map<String, Value>) -> std::result::Result<Option<usize>, ()> {
    let mut hits = rows.iter().enumerate().filter(|(_, r)| key.iter().all(|(k, v)| r.get(k) == Some(v))).map(|(i, _)| i);
    let first = hits.next();
    if hits.next().is_some() {
        return Err(());
    }
    Ok(first)
}

fn step<'a>(value: &'a Value, item: &Value) -> std::result::Result<Option<&'a Value>, ()> {
    match (item, value) {
        (Value::String(k), Value::Object(o)) => Ok(o.get(k)),
        (Value::Object(key), Value::Array(rows)) => Ok(row_index(rows, key)?.map(|i| &rows[i])),
        _ => Err(()),
    }
}

enum Found<'a> {
    Value(&'a Value),
    /// Every parent exists, but the final key or row does not.
    Absent,
    /// A parent activity, row or key no longer exists, or a row identity is ambiguous.
    Broken,
}

fn find<'a>(value: &'a Value, path: &[Value]) -> Found<'a> {
    let Some((last, parents)) = path.split_last() else { return Found::Broken };
    let mut cursor = value;
    for item in parents {
        match step(cursor, item) {
            Ok(Some(next)) => cursor = next,
            _ => return Found::Broken,
        }
    }
    match step(cursor, last) {
        Ok(Some(found)) => Found::Value(found),
        Ok(None) => Found::Absent,
        Err(()) => Found::Broken,
    }
}

fn put(value: &mut Value, change: &PathChange) -> Result<()> {
    let gone = || "Undo path is no longer present".to_string();
    let (last, parents) = change.path.split_last().ok_or("Empty undo path")?;
    let mut cursor = value;
    for item in parents {
        cursor = match (item, cursor) {
            (Value::String(k), Value::Object(o)) => o.get_mut(k),
            (Value::Object(key), Value::Array(rows)) => match row_index(rows, key) {
                Ok(Some(i)) => rows.get_mut(i),
                _ => None,
            },
            _ => None,
        }
.ok_or_else(gone)?;
    }
    let replacement = change.before.clone();
    match (last, cursor) {
        (Value::String(k), Value::Object(o)) => match replacement {
            Some(v) => {
                o.insert(k.clone(), v);
            }
            None => {
                o.remove(k);
            }
        },
        (Value::Object(key), Value::Array(rows)) => match (row_index(rows, key).map_err(|_| gone())?, replacement) {
            (Some(i), Some(v)) => rows[i] = v,
            (Some(i), None) => {
                rows.remove(i);
            }
            (None, Some(v)) => {
                let at = change.index.and_then(|i| usize::try_from(i).ok()).unwrap_or(rows.len()).min(rows.len());
                rows.insert(at, v);
            }
            (None, None) => {}
        },
        _ => return Err("Malformed undo path".into()),
    }
    Ok(())
}

/// Write back what an application replaced: rows and keys it added are removed first,
/// then changed values are put back, then removed rows return in their original order.
fn restore(value: &mut Value, changes: &[PathChange]) -> Result<()> {
    let mut ordered: Vec<&PathChange> = changes.iter().filter(|c| c.before.is_none()).collect();
    ordered.extend(changes.iter().filter(|c| c.before.is_some() && c.after.is_some()));
    let mut removed: Vec<&PathChange> = changes.iter().filter(|c| c.before.is_some() && c.after.is_none()).collect();
    removed.sort_by_key(|c| c.index);
    ordered.extend(removed);
    for change in ordered {
        put(value, change)?;
    }
    Ok(())
}

fn rule_index(records: &[Record], id: &str) -> Option<usize> {
    records.iter().position(|r| matches!(r, Record::Rule(rule) if rule.id.eq_ignore_ascii_case(id)))
}

pub(crate) fn save_rule(doc: &mut ProjectDocument, rule: Rule, replace: bool) -> Result<()> {
    let mut records = gc::edit_document(doc)?;
    rule.validate()?;
    references(doc, &rule)?;
    match (rule_index(&records, &rule.id), replace) {
        (Some(i), true) => records[i] = Record::Rule(rule),
        (None, false) => records.push(Record::Rule(rule)),
        _ => return Err("Choose a new global change ID or explicitly replace an existing rule".into()),
    }
    gc::write_document(doc, &records)
}

pub(crate) fn remove_rule(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let mut records = gc::edit_document(doc)?;
    let i = rule_index(&records, id).ok_or("Unknown global change")?;
    records.remove(i);
    gc::write_document(doc, &records)
}

pub(crate) fn clear_history(doc: &mut ProjectDocument) -> Result<()> {
    let mut records = gc::edit_document(doc)?;
    let before = records.len();
    records.retain(|r| matches!(r, Record::Rule(_)));
    if records.len() == before {
        return Err("No global change undo records to clear".into());
    }
    gc::write_document(doc, &records)
}

/// Apply every planned row through the existing activity commands as one edit,
/// then record the exact document values it replaced for durable undo.
pub(crate) fn apply(doc: &mut ProjectDocument, id: &str, included_rows: Option<&[RowKey]>) -> Result<()> {
    let records = gc::edit_document(doc)?;
    let rule = match rule_index(&records, id).map(|i| &records[i]) {
        Some(Record::Rule(rule)) => rule.clone(),
        _ => return Err("Unknown global change".into()),
    };
    apply_specification(doc, rule, included_rows)
}

pub(crate) fn apply_specification(
    doc: &mut ProjectDocument, rule: Rule, included_rows: Option<&[RowKey]>,
) -> Result<()> {
    let mut records = gc::edit_document(doc)?;
    let mut plan = plan(doc, &rule)?;
    if let Some(included) = included_rows {
        let keys: BTreeSet<_> = included.iter().cloned().collect();
        let planned: BTreeSet<_> = plan.rows.iter().filter_map(RowChange::key).collect();
        if keys.len() != included.len() || planned.len() != plan.rows.len() {
            return Err("Global Change row identities must be unique".into());
        }
        if !keys.is_subset(&planned) {
            return Err("A selected Global Change row is no longer in the report".into());
        }
        plan.rows.retain(|row| row.key().is_some_and(|key| keys.contains(&key)));
    }
    if plan.rows.is_empty() {
        return Err("No activity would change; nothing was applied".into());
    }
    let before = document_value(doc)?;
    for row in &plan.rows {
        apply_row(doc, row).map_err(|e| format!("Activity {}: {e}", row.activity_id))?;
    }
    crate::validate(doc)?;
    let after = document_value(doc)?;
    let mut changes = vec![];
    diff(&mut vec![], Some(&before), Some(&after), &mut changes);
    // Undo records must follow renumbers, cut moves and deletes, so every recorded value
    // has to name its activity in a way the record can follow.
    if let Some(change) = changes.iter().find(|c| !gc::followable(&c.path)) {
        return Err(format!("Global change would change {} outside the activity data undo can follow; nothing was applied", serde_json::to_string(&change.path).map_err(|e| e.to_string())?));
    }
    // The undo record must reproduce the pre-apply document exactly before it is kept.
    let mut check = after;
    restore(&mut check, &changes)?;
    if check != before {
        return Err("Global change could not record an exact undo; nothing was applied".into());
    }
    let application = records
.iter()
.filter_map(|r| if let Record::Applied(a) = r { Some(a.application) } else { None })
.max()
.unwrap_or(0)
        + 1;
    let rule_sha256 = sam_domain::sha256(&serde_json::to_vec(&rule).map_err(|e| e.to_string())?);
    records.push(Record::Applied(Applied { application, rule_id: rule.id, rule_name: rule.name, rule_sha256, rows: plan.rows, restore: changes, deleted_activity: None }));
    while records.iter().filter(|r| matches!(r, Record::Applied(_))).count() > gc::MAX_UNDO {
        let oldest = records.iter().position(|r| matches!(r, Record::Applied(_))).unwrap();
        records.remove(oldest);
    }
    gc::write_document(doc, &records)
}

fn latest(records: &[Record]) -> Option<(usize, &Applied)> {
    records.iter().enumerate().rev().find_map(|(i, r)| if let Record::Applied(a) = r { Some((i, a)) } else { None })
}

/// Restore the exact pre-apply values of the most recent application by identity,
/// refusing the whole undo when any changed activity or row is gone or any written
/// value changed afterwards. Activities and rows the application did not touch,
/// including ones added later, are left as they are. The record's activity IDs follow
/// renumbers and cut moves; a deleted activity refuses the undo for good.
pub(crate) fn undo(doc: &mut ProjectDocument, application: u64) -> Result<()> {
    let mut records = gc::edit_document(doc)?;
    let (index, last) = latest(&records).ok_or("No global change can be undone")?;
    if last.application != application {
        return Err(format!("Only the most recent global change application ({}) can be undone", last.application));
    }
    if let Some(deleted) = &last.deleted_activity {
        return Err(format!(
            "Activity {deleted} changed by global change application {application} no longer exists: it was deleted after the application, and undo never restores onto another activity given its ID; undo refused and nothing changed"
));
    }
    // A row that renumbered its activity (Modify Activity Id's) is found by the new ID the application wrote.
    let exists = |id: &str| doc.input.activities.iter().any(|a| a.id == id);
    if let Some(row) = last.rows.iter().find(|row| !exists(&row.activity_id)
        && !row.changes.iter().any(|c| c.field == "activity_id" && c.after.as_deref().is_some_and(&exists)))
    {
        return Err(format!(
            "Activity {} changed by global change application {application} no longer exists; undo refused and nothing changed",
            row.activity_id
));
    }
    let mut value = document_value(doc)?;
    for change in &last.restore {
        let unchanged = match (find(&value, &change.path), &change.after) {
            (Found::Value(now), Some(written)) => now == written,
            (Found::Absent, None) => true,
            _ => false,
        };
        if !unchanged {
            return Err(format!("Project values changed after global change application {application}; undo refused and nothing changed"));
        }
    }
    restore(&mut value, &last.restore)?;
    records.remove(index);
    value.as_object_mut().ok_or("Could not encode project")?.insert("global_changes".into(), Value::Array(vec![]));
    let mut restored: ProjectDocument = serde_json::from_value(value).map_err(|e| format!("Undo could not restore the project: {e}"))?;
    gc::write_document(&mut restored, &records)?;
    crate::validate(&restored)?;
    *doc = restored;
    Ok(())
}

pub fn rules(doc: &ProjectDocument) -> Result<Vec<Rule>> {
    Ok(gc::edit_document(doc)?.into_iter().filter_map(|r| if let Record::Rule(rule) = r { Some(rule) } else { None }).collect())
}

pub fn history(doc: &ProjectDocument) -> Result<Vec<Applied>> {
    Ok(gc::edit_document(doc)?.into_iter().filter_map(|r| if let Record::Applied(a) = r { Some(a) } else { None }).collect())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub schedule: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveRule { rule: Rule, replace: bool },
    RemoveRule { id: String },
    ApplyRule {
        id: String,
        /// Omit for every report row. An explicit list must name at least one planned row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        included_rows: Option<Vec<RowKey>>,
    },
    /// Apply a specification to the project as reviewed input.
    ApplySpecification {
        rule: Rule,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        included_rows: Option<Vec<RowKey>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        specification: Option<SpecificationPin>,
    },
    UndoApplication { application: u64 },
    ClearUndoHistory,
}

impl Request {
    pub fn pinned_specifications(&self) -> Vec<(&SpecificationPin, &Rule)> {
        self.changes.iter().filter_map(|change| match change {
            Change::ApplySpecification { rule, specification: Some(pin), .. } => Some((pin, rule)),
            _ => None,
        }).collect()
    }
}

impl Change {
    pub fn with_selected_rows(&self, rows: Vec<RowKey>) -> Option<Self> {
        match self {
            Self::ApplyRule { id, .. } => Some(Self::ApplyRule {
                id: id.clone(), included_rows: Some(rows),
            }),
            Self::ApplySpecification { rule, specification, .. } => Some(Self::ApplySpecification {
                rule: rule.clone(), included_rows: Some(rows), specification: specification.clone(),
            }),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub global_change_report: Value,
    pub preview_sha256: String,
}

fn swapped(rows: &[RowChange]) -> Vec<RowChange> {
    rows.iter()
.map(|r| RowChange {
            activity_id: r.activity_id.clone(),
            project_id: r.project_id.clone(),
            wbs_code: r.changes.iter().find(|c| c.field == "wbs_id")
.and_then(|c| c.after.clone()).or_else(|| r.wbs_code.clone()),
            item: r.item.clone(),
            branch: r.branch,
            changes: r.changes.iter().map(|c| FieldChange { field: c.field.clone(), before: c.after.clone(), after: c.before.clone() }).collect(),
        })
.collect()
}

/// Stage the whole batch on an isolated Session; any failure publishes nothing.
pub fn stage(current: ProjectRevision, r: &Request) -> Result<(Session, Vec<Value>)> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() {
        return Err("Enter at least one global change operation; use global-change-report for a read-only list".into());
    }
    let s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current project state before global change".into());
    }
    stage_changes(s, r)
}

/// The browser keeps a working copy with no saved revision. Review the same operations on
/// an isolated copy and bind the approval to both the starting state and the result.
fn review_in_memory(current: &Session, request: &Request) -> Result<(Session, Preview)> {
    current.require_whole()?;
    if request.expected_revision != current.revision() || request.changes.is_empty() {
        return Err("Preview the changes again on the open project.".into());
    }
    if !request.pinned_specifications().is_empty() {
        return Err("Choose a rule from the open project.".into());
    }
    let (staged, operations) = stage_changes(current.staging_copy(), request)?;
    let mut reviewed = preview(&staged, operations)?;
    let before = crate::desktop_review::hash_state(current)?;
    reviewed.preview_sha256 = sam_domain::sha256(&crate::json(&(before, request, &reviewed.preview_sha256))?);
    Ok((staged, reviewed))
}

pub fn preview_in_memory(current: &Session, request: &Request) -> Result<Preview> {
    review_in_memory(current, request).map(|(_, reviewed)| reviewed)
}

pub fn apply_in_memory(current: &mut Session, request: &Request, approval: &str) -> Result<Value> {
    let (staged, reviewed) = review_in_memory(current, request)?;
    if reviewed.preview_sha256 != approval {
        return Err("The project changed since this Preview. Preview the change again.".into());
    }
    let updated = report(&staged)?;
    current.replace(staged.state);
    current.notices = staged.notices;
    current.pending_leveling_cleanup = staged.pending_leveling_cleanup;
    Ok(updated)
}

fn stage_changes(mut s: Session, r: &Request) -> Result<(Session, Vec<Value>)> {
    gc::edit_document(s.document())?;
    let previous_calculation = s.state().calculation.clone();
    let mut operations = vec![];
    for change in &r.changes {
        let outcome = match change {
            Change::SaveRule { rule, replace } => {
                s.execute_reviewed(Command::SaveGlobalChange { rule: rule.clone(), replace: *replace })?;
                serde_json::json!({"operation":"save_rule","rule_id":rule.id,"replace":replace})
            }
            Change::RemoveRule { id } => {
                s.execute_reviewed(Command::RemoveGlobalChange { id: id.clone() })?;
                serde_json::json!({"operation":"remove_rule","rule_id":id})
            }
            Change::ApplyRule { .. } | Change::ApplySpecification { .. } => {
                let (rule, included_rows, specification, command) = match change {
                    Change::ApplyRule { id, included_rows } => {
                        let rule = rules(s.document())?.into_iter()
.find(|rule| rule.id.eq_ignore_ascii_case(id)).ok_or("Unknown global change")?;
                        let command = Command::ApplyGlobalChange {
                            id: id.clone(), included_rows: included_rows.clone(),
                        };
                        (rule, included_rows, None, command)
                    }
                    Change::ApplySpecification { rule, included_rows, specification } => {
                        let command = Command::ApplyGlobalChangeSpecification {
                            rule: rule.clone(), included_rows: included_rows.clone(),
                        };
                        (rule.clone(), included_rows, specification.as_ref(), command)
                    }
                    _ => unreachable!(),
                };
                let planned = plan(s.document(), &rule)?;
                let kept = history(s.document())?.len();
                s.execute_resource_review(command, false)?;
                let after = history(s.document())?;
                let applied = after.last().ok_or("Global change was not recorded")?;
                let included: BTreeSet<_> = applied.rows.iter().filter_map(RowChange::key).collect();
                let reviewed_rows = planned.rows.iter().map(|row| {
                    let key = row.key();
                    serde_json::json!({"row_id":key,"included":key.is_some_and(|key| included.contains(&key)),"row":row})
                }).collect::<Vec<_>>();
                let mut outcome = serde_json::json!({
                    "operation":"apply","application":applied.application,"rule_id":applied.rule_id,"rule_name":applied.rule_name,
                    "rule_sha256":applied.rule_sha256,"evaluated_activities":planned.evaluated,"then_activities":planned.then_rows,
                    "else_activities":planned.else_rows,"changed_activities":applied.rows.len(),
                    "unchanged_activities":planned.then_rows + planned.else_rows - planned.rows.len(),
                    "excluded_rows":planned.rows.len() - applied.rows.len(),
                    "included_rows":included_rows,"reviewed_rows":reviewed_rows,
                    "schedule_requested":r.schedule,
                    "document_change_paths":applied.restore.iter().map(|change| &change.path).collect::<Vec<_>>(),
                    "rows":applied.rows,"document_values_changed":applied.restore.len(),
                    "undo_records_discarded":kept + 1 - after.len(),
                });
                if let Some(pin) = specification {
                    outcome["specification"] = serde_json::to_value(pin).map_err(|e| e.to_string())?;
                }
                outcome
            }
            Change::UndoApplication { application } => {
                let undone = history(s.document())?.into_iter().last().filter(|a| a.application == *application);
                s.execute_resource_review(Command::UndoGlobalChange { application: *application }, false)?;
                let undone = undone.ok_or("Global change was not undone")?;
                serde_json::json!({
                    "operation":"undo","application":undone.application,"rule_id":undone.rule_id,"rule_name":undone.rule_name,
                    "rows":swapped(&undone.rows),"document_values_restored":undone.restore.len(),
                    "restored_values":undone.restore.iter().map(|c| serde_json::json!({"path":c.path,"from":c.after,"to":c.before})).collect::<Vec<_>>(),
                })
            }
            Change::ClearUndoHistory => {
                let removed = history(s.document())?.len();
                s.execute_reviewed(Command::ClearGlobalChangeHistory)?;
                serde_json::json!({"operation":"clear_undo_history","records_removed":removed})
            }
        };
        operations.push(outcome);
    }
    // Schedule automatically: applying or undoing a rule can change durations, constraints or calendars.
    let affects = r.changes.iter().any(|c| matches!(c, Change::ApplyRule { .. } | Change::ApplySpecification { .. } | Change::UndoApplication { .. }));
    if r.schedule || crate::activity_network::automatic_due(&s, affects) {
        s.schedule()?;
    }
    if let Some(last) = operations.last_mut() {
        let prior = previous_calculation.as_ref();
        let staged = s.state().calculation.as_ref();
        if prior.map(|c| &c.input_sha256) != staged.map(|c| &c.input_sha256) {
            let activity_values = |schedule: Option<&sam_domain::workspace::CalculatedSchedule>| {
                schedule.into_iter().flat_map(|c| c.activities.iter())
.map(|a| (a.key.activity.clone(), a.values.clone())).collect::<BTreeMap<_, _>>()
            };
            let before = activity_values(prior);
            let after = activity_values(staged);
            let ids: BTreeSet<_> = before.keys().chain(after.keys()).collect();
            let rows = ids.into_iter().filter(|id| before.get(*id) != after.get(*id))
.map(|id| serde_json::json!({"activity_id":id,"before":before.get(id),"after":after.get(id)}))
.collect::<Vec<_>>();
            last["schedule_effect"] = serde_json::json!({"calculated":staged.is_some(),"rows":rows});
        }
    }
    Ok((s, operations))
}

/// Read-only rules and durable undo history; Viewer access is enough.
pub fn report(s: &Session) -> Result<Value> {
    Ok(match gc::edit_document(s.document()) {
        Ok(_) => serde_json::json!({
            "scope": gc::SCOPE,
            "rules": rules(s.document())?,
            "undo_history": history(s.document())?.into_iter().map(|a| {
                let mut row = serde_json::json!({
                    "application":a.application,"rule_id":a.rule_id,"rule_name":a.rule_name,"rule_sha256":a.rule_sha256,
                    "rows":a.rows,"document_values":a.restore.len(),
                });
                if let Some(deleted) = a.deleted_activity {
                    row["deleted_activity"] = deleted.into();
                }
                row
            }).collect::<Vec<_>>(),
        }),
        Err(reason) => serde_json::json!({"scope": gc::SCOPE, "rules": Value::Null, "undo_history": Value::Null, "unavailable": reason}),
    })
}

pub fn preview(s: &Session, operations: Vec<Value>) -> Result<Preview> {
    let global_change_report = serde_json::json!({"operations": operations, "result": report(s)?});
    let preview_sha256 = sam_domain::sha256(&serde_json::to_vec(&(s.revision(), s.state(), &global_change_report)).map_err(|e| e.to_string())?);
    Ok(Preview { project: ProjectRevision { revision: s.revision(), state: s.state().clone() }, global_change_report, preview_sha256 })
}

// ---- Specification file (PCF, CONTROLS-016): The standard file form, see sam_exchange::pcf ----

pub use sam_exchange::pcf::Collision as PcfCollision;

/// The project's rules written as a specification file (read-only; Viewer access is enough).
pub fn pcf_export(doc: &ProjectDocument) -> Result<String> {
    gc::edit_document(doc)?;
    sam_exchange::pcf::export(&rules(doc)?)
}

/// Turn a specification file into the ordinary save-rule operations for the given collision
/// policy. Nothing is written: pass the request to `preview-global-change` (which checks every
/// rule against the project's WBS, calendars and codes) and then `commit-global-change`.
pub fn pcf_import_request(current: &ProjectRevision, text: &str, policy: PcfCollision, schedule: bool) -> Result<Request> {
    gc::edit_document(&current.state.document)?;
    let incoming = sam_exchange::pcf::parse(text)?;
    let items = sam_exchange::pcf::plan(&rules(&current.state.document)?, incoming, policy)?;
    let changes = items
.into_iter()
.filter_map(|i| match i.action {
            sam_exchange::pcf::Action::Skip => None,
            sam_exchange::pcf::Action::Replace => Some(Change::SaveRule { rule: i.rule, replace: true }),
            _ => Some(Change::SaveRule { rule: i.rule, replace: false }),
        })
.collect();
    Ok(Request { expected_revision: current.revision, changes, schedule })
}

/// One line per incoming rule describing what an import would do, for review before it runs.
pub fn pcf_import_summary(doc: &ProjectDocument, text: &str, policy: PcfCollision) -> Result<Vec<String>> {
    gc::edit_document(doc)?;
    let items = sam_exchange::pcf::plan(&rules(doc)?, sam_exchange::pcf::parse(text)?, policy)?;
    Ok(items
.into_iter()
.map(|i| match i.action {
            sam_exchange::pcf::Action::Add => format!("{}: added", i.rule.id),
            sam_exchange::pcf::Action::Replace => format!("{}: replaces the project's rule", i.rule.id),
            sam_exchange::pcf::Action::Skip => format!("{}: skipped, the project's rule is kept", i.rule.id),
            sam_exchange::pcf::Action::Renamed(from) => format!("{from}: added as {}", i.rule.id),
        })
.collect())
}

impl Session {
    /// Import a specification file into the open project. Every rule is checked on a copy of
    /// the document first, so a refusal (a missing WBS, calendar or code, a bad rule) leaves the
    /// project untouched. Returns the review lines. In-session Undo reverts the import.
    pub fn import_global_change_file(&mut self, text: &str, policy: PcfCollision) -> Result<Vec<String>> {
        self.require_whole()?;
        let summary = pcf_import_summary(self.document(), text, policy)?;
        let items = sam_exchange::pcf::plan(&rules(self.document())?, sam_exchange::pcf::parse(text)?, policy)?;
        let mut trial = self.document().clone();
        for i in &items {
            match i.action {
                sam_exchange::pcf::Action::Skip => {}
                sam_exchange::pcf::Action::Replace => save_rule(&mut trial, i.rule.clone(), true)?,
                _ => save_rule(&mut trial, i.rule.clone(), false)?,
            }
        }
        for i in items {
            match i.action {
                sam_exchange::pcf::Action::Skip => {}
                sam_exchange::pcf::Action::Replace => self.execute_reviewed(Command::SaveGlobalChange { rule: i.rule, replace: true })?,
                _ => self.execute_reviewed(Command::SaveGlobalChange { rule: i.rule, replace: false })?,
            }
        }
        Ok(summary)
    }
}
