//! SAM global-change rules and durable undo records for local activities.
//! A rule is SAM's own bounded specification; it is not a specification format.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const RULE_KIND: &str = "sam_global_change_rule_v1";
/// Version 2 restores rows by identity. Version 1 records (positional, from an unreleased
/// build) are not recognized, so they stay retained and make editing unavailable.
pub const APPLIED_KIND: &str = "sam_global_change_applied_v2";
pub const MAX_RULES: usize = 200;
pub const MAX_STATEMENTS: usize = 20;
/// How deep the standard If tree may nest groups under the rule's own (All / Any of the following) row (gapsF2c).
pub const MAX_GROUP_DEPTH: usize = 3;
/// Durable undo keeps the most recent applications only; the oldest is discarded first.
pub const MAX_UNDO: usize = 10;
pub const STATUSES: [&str; 3] = ["not_started", "in_progress", "completed"];
pub const ACTIVITY_TYPES: [&str; 6] = [
    "task_dependent", "resource_dependent", "level_of_effort", "wbs_summary", "start_milestone", "finish_milestone",
];
pub const SCOPE: &str = "SAM global change: named project rules over local activities only. Conditions on ID, name, WBS, status, type, calendar, original duration, constraint, actual and expected dates, activity codes, Text fields and Indicator, Integer, Number, Start date and Finish date fields; assignments to name, WBS, calendar, original duration, constraint date, activity codes, Text fields and those other activity fields, including expressions (numeric and date arithmetic, text concatenation, SubString, LeftString, RightString, DayOfWeek). Exact preview, explicit apply, durable undo of recent applications. compatibility unverified.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode { All, Any }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionOperator {
    Equals, NotEquals, Contains, StartsWith, EndsWith, IsEmpty, IsNotEmpty, GreaterThan, AtLeast, LessThan, AtMost, Within,
    /// The standard "does not contain", "is within range of" and "is not within range of" (gapsF2c): the range is `value` to
    /// `high_value`, both ends included (the standard Value and High Value columns).
    NotContains, Between, NotBetween,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentOperator { Set, Clear, Append, Prepend, Add, Subtract, Multiply, Divide, Expression }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: String,
    pub operator: ConditionOperator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The standard High Value: the top of a Between / NotBetween range (gapsF2c). Older rules omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_value: Option<String>,
}

/// A nested group of the standard If tree (gapsF2c): its own "(All of the following)" or "(Any of the following)" row over
/// conditions and further groups. A rule's own conditions and groups are its top row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionGroup {
    pub match_mode: MatchMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ConditionGroup>,
}

impl ConditionGroup {
    fn collect<'a>(&'a self, out: &mut Vec<&'a Condition>) {
        out.extend(self.conditions.iter());
        for g in &self.groups {
            g.collect(out);
        }
    }
    fn depth(&self) -> usize {
        1 + self.groups.iter().map(ConditionGroup::depth).max().unwrap_or(0)
    }
    fn holds_something(&self) -> bool {
        (!self.conditions.is_empty() || !self.groups.is_empty()) && self.groups.iter().all(ConditionGroup::holds_something)
    }
}

/// The standard If tree evaluated over `test` (gapsF2c): each group's conditions and nested groups combined by its All / Any.
/// An empty top level matches every row.
pub fn tree_matches<E>(
    mode: MatchMode,
    conditions: &[Condition],
    groups: &[ConditionGroup],
    test: &mut dyn FnMut(&Condition) -> Result<bool, E>,
) -> Result<bool, E> {
    let mut results = Vec::with_capacity(conditions.len() + groups.len());
    for c in conditions {
        results.push(test(c)?);
    }
    for g in groups {
        results.push(tree_matches(g.match_mode, &g.conditions, &g.groups, test)?);
    }
    Ok(results.is_empty() || match mode {
        MatchMode::All => results.iter().all(|r| *r),
        MatchMode::Any => results.iter().any(|r| *r),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub field: String,
    pub operator: AssignmentOperator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    /// What the rule's rows are (GC-3): activities (the default), resource assignments or expenses.
    #[serde(default, skip_serializing_if = "Subject::is_activity")]
    pub subject: Subject,
    pub match_mode: MatchMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    /// The standard nested If groups under the rule's own All / Any row (gapsF2c). Older rules omit it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ConditionGroup>,
    pub then: Vec<Assignment>,
    #[serde(default, rename = "else", skip_serializing_if = "Vec::is_empty")]
    pub otherwise: Vec<Assignment>,
}

/// The rows a rule evaluates (GC-3, the standard Global Change subject areas): each activity, each resource
/// assignment, or each expense. Assignment and expense rules may test their parent activity's fields
/// and write only their own subject's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    #[default]
    Activity,
    Assignment,
    Expense,
}

impl Subject {
    pub fn is_activity(&self) -> bool {
        *self == Self::Activity
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Assignment => "assignment",
            Self::Expense => "expense",
        }
    }
}

/// Resource assignment fields (GC-3). Units are hours; actual units and the resource are read-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssignmentField {
    ResourceId,
    PlannedUnits,
    RemainingUnits,
    ActualUnits,
    /// The role an assignment fills (read only; the role link of a role-bound assignment, blank otherwise).
    RoleId,
    /// The assignment's start as the project holds it (the planned start, or the actual start once it has begun);
    /// read only, blank when the project holds neither.
    Start,
    /// The standard Planned Cost (target_cost, Budgeted Cost): units times price while the cost follows the units; writing it
    /// holds the new cost apart from the units (cost_qty_link_flag N).
    PlannedCost,
}

/// Expense fields (GC-3). Costs are amounts in the expense's currency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExpenseField { Name, Vendor, PlannedUnits, PricePerUnit, ActualCost, RemainingCost, AccrualType }

impl ExpenseField {
    /// A cost value: reading or writing it needs the see-costs access item on a shared project.
    pub fn is_cost(self) -> bool {
        matches!(self, Self::PricePerUnit | Self::ActualCost | Self::RemainingCost)
    }
}

/// The fields a rule may read or write. Parsed from the rule text so records stay compact.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    ActivityId,
    ActivityName,
    WbsId,
    Status,
    ActivityType,
    CalendarId,
    OriginalDurationHours,
    /// The standard Remaining Duration: held for a started activity, the original duration for one not started, zero once
    /// completed.
    RemainingDurationHours,
    /// The standard Actual Duration (act_drtn_hr_cnt): working hours from the Actual Start to the Actual Finish, or to the Data
    /// Date while the activity is in progress, zero before it starts. Read by tests and expressions, never assigned.
    ActualDurationHours,
    ActivityCode(String),
    TextField(String),
    /// A non-Text activity field (Indicator, Integer, Number, Start date or Finish date); the field's type is
    /// checked against the project's definitions when a rule is saved and applied.
    UdfField(String),
    Date(DateField),
    /// `assignment:...` (GC-3).
    Assignment(AssignmentField),
    /// `expense:...` (GC-3).
    Expense(ExpenseField),
}

/// Activity date fields a rule may read. Only the constraint date can be assigned: the others
/// are progress or calculated dates that Global Change never writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateField { ConstraintDate, ActualStart, ActualFinish, ExpectedFinish }

impl DateField {
    pub fn name(self) -> &'static str {
        match self {
            Self::ConstraintDate => "constraint_date",
            Self::ActualStart => "actual_start",
            Self::ActualFinish => "actual_finish",
            Self::ExpectedFinish => "expected_finish",
        }
    }
}

impl Field {
    pub fn parse(text: &str) -> Result<Self, String> {
        let unknown = || format!("Unsupported global change field {:?}; use activity_id, activity_name, wbs_id, status, activity_type, calendar_id, original_duration_hours, remaining_duration_hours, constraint_date, actual_start, actual_finish, expected_finish, activity_code:CODE_ID, text_field:FIELD_ID, udf_field:FIELD_ID, assignment:resource_id|planned_units_hours|remaining_units_hours|actual_units_hours|role_id|start|planned_cost or expense:name|vendor|planned_units|price_per_unit|actual_cost|remaining_cost|accrual_type", text.chars().take(64).collect::<String>());
        Ok(match text {
            "activity_id" => Self::ActivityId,
            "activity_name" => Self::ActivityName,
            "wbs_id" => Self::WbsId,
            "status" => Self::Status,
            "activity_type" => Self::ActivityType,
            "calendar_id" => Self::CalendarId,
            "original_duration_hours" => Self::OriginalDurationHours,
            "remaining_duration_hours" => Self::RemainingDurationHours,
            "actual_duration_hours" => Self::ActualDurationHours,
            "constraint_date" => Self::Date(DateField::ConstraintDate),
            "actual_start" => Self::Date(DateField::ActualStart),
            "actual_finish" => Self::Date(DateField::ActualFinish),
            "expected_finish" => Self::Date(DateField::ExpectedFinish),
            _ => match text.split_once(':') {
                Some(("activity_code", id)) => {
                    crate::expenses::identity(id).map_err(|_| unknown())?;
                    Self::ActivityCode(id.into())
                }
                Some(("text_field", id)) => {
                    crate::expenses::identity(id).map_err(|_| unknown())?;
                    Self::TextField(id.into())
                }
                Some(("udf_field", id)) => {
                    crate::expenses::identity(id).map_err(|_| unknown())?;
                    Self::UdfField(id.into())
                }
                Some(("assignment", f)) => Self::Assignment(match f {
                    "resource_id" => AssignmentField::ResourceId,
                    "planned_units_hours" => AssignmentField::PlannedUnits,
                    "remaining_units_hours" => AssignmentField::RemainingUnits,
                    "actual_units_hours" => AssignmentField::ActualUnits,
                    "role_id" => AssignmentField::RoleId,
                    "start" => AssignmentField::Start,
                    "planned_cost" => AssignmentField::PlannedCost,
                    _ => return Err(unknown()),
                }),
                Some(("expense", f)) => Self::Expense(match f {
                    "name" => ExpenseField::Name,
                    "vendor" => ExpenseField::Vendor,
                    "planned_units" => ExpenseField::PlannedUnits,
                    "price_per_unit" => ExpenseField::PricePerUnit,
                    "actual_cost" => ExpenseField::ActualCost,
                    "remaining_cost" => ExpenseField::RemainingCost,
                    "accrual_type" => ExpenseField::AccrualType,
                    _ => return Err(unknown()),
                }),
                _ => return Err(unknown()),
            },
        })
    }
    /// Original or Remaining Duration: whole-minute hours that take the duration operators.
    pub fn duration(&self) -> bool {
        matches!(self, Self::OriginalDurationHours | Self::RemainingDurationHours | Self::ActualDurationHours)
    }
    /// A date the rule compares as text (YYYY-MM-DD HH:MM): an activity date or an assignment's start.
    pub fn dated(&self) -> bool {
        matches!(self, Self::Date(_) | Self::Assignment(AssignmentField::Start))
    }
    /// An ID that names a record: a blank value in a test selects nothing (the standard unresolved delivered filter value).
    pub fn reference(&self) -> bool {
        matches!(self, Self::Assignment(AssignmentField::ResourceId | AssignmentField::RoleId))
    }
    pub fn assignable(&self) -> bool {
        !matches!(self, Self::Status | Self::ActivityType | Self::ActualDurationHours | Self::Date(DateField::ActualStart | DateField::ActualFinish | DateField::ExpectedFinish)
            | Self::Assignment(AssignmentField::ActualUnits | AssignmentField::RoleId | AssignmentField::Start))
    }
    pub fn textual(&self) -> bool {
        matches!(self, Self::ActivityId | Self::ActivityName | Self::TextField(_) | Self::Expense(ExpenseField::Name | ExpenseField::Vendor)
            | Self::Assignment(AssignmentField::ResourceId | AssignmentField::RoleId))
    }
    fn optional(&self) -> bool {
        matches!(self, Self::ActivityCode(_) | Self::TextField(_) | Self::UdfField(_) | Self::Date(_)
            | Self::Assignment(AssignmentField::ActualUnits | AssignmentField::RoleId | AssignmentField::Start)
            | Self::Expense(ExpenseField::Vendor | ExpenseField::PlannedUnits | ExpenseField::PricePerUnit | ExpenseField::ActualCost | ExpenseField::RemainingCost))
    }
    /// The subject whose rows own this field; activity fields belong to every subject's parent activity.
    pub fn subject(&self) -> Subject {
        match self {
            Self::Assignment(_) => Subject::Assignment,
            Self::Expense(_) => Subject::Expense,
            _ => Subject::Activity,
        }
    }
    /// A non-negative exact decimal (GC-3): assignment units and expense units, prices and costs.
    pub fn decimal(&self) -> bool {
        matches!(self, Self::Assignment(AssignmentField::PlannedUnits | AssignmentField::RemainingUnits | AssignmentField::ActualUnits | AssignmentField::PlannedCost)
            | Self::Expense(ExpenseField::PlannedUnits | ExpenseField::PricePerUnit | ExpenseField::ActualCost | ExpenseField::RemainingCost))
    }
    /// A cost value (see `ExpenseField::is_cost`).
    pub fn is_cost(&self) -> bool {
        matches!(self, Self::Assignment(AssignmentField::PlannedCost)) || matches!(self, Self::Expense(f) if f.is_cost())
    }
}

/// An expense accrual type in its snake_case spelling (GC-3).
pub fn accrual(text: &str) -> Result<crate::expenses::AccrualType, String> {
    serde_json::from_value(serde_json::Value::String(text.into()))
.map_err(|_| format!("Accrual type {text:?} must be unspecified, start_of_activity, end_of_activity or uniform_over_activity"))
}

fn text_value(value: &str, what: &str) -> Result<(), String> {
    if value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(format!("{what} values require at most 1024 bytes without control characters"));
    }
    Ok(())
}

/// Exact positive decimal factor with at most six decimals, as numerator/denominator.
pub fn factor(text: &str) -> Result<(u128, u128), String> {
    let bad = || format!("Factor {:?} must be a positive decimal with at most six decimals and at most 1000000", text.chars().take(32).collect::<String>());
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || whole.len() > 7 || fraction.len() > 6 || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let scale = 10u128.pow(fraction.len() as u32);
    let numerator = whole.parse::<u128>().map_err(|_| bad())? * scale + if fraction.is_empty() { 0 } else { fraction.parse::<u128>().map_err(|_| bad())? };
    if numerator == 0 || numerator > 1_000_000 * scale {
        return Err(bad());
    }
    Ok((numerator, scale))
}

impl Condition {
    pub fn validate(&self) -> Result<Field, String> {
        use ConditionOperator::*;
        let field = Field::parse(&self.field)?;
        let admitted = match (&field, self.operator) {
            (_, Equals | NotEquals) => true,
            (f, Contains | StartsWith | EndsWith | NotContains) => f.textual(),
            (f, IsEmpty | IsNotEmpty) => f.optional() || matches!(f, Field::ActivityName),
            (f, GreaterThan | AtLeast | LessThan | AtMost | Between | NotBetween) if f.duration() || f.dated() || matches!(f, Field::UdfField(_)) => true,
            (f, GreaterThan | AtLeast | LessThan | AtMost | Between | NotBetween) if f.decimal() => true,
            (Field::WbsId, Within) => true,
            _ => false,
        };
        if !admitted {
            return Err(format!("Condition operator {:?} is not supported for {}", self.operator, self.field));
        }
        // The standard High Value belongs to a range only, and a range needs both ends.
        match (self.operator, &self.high_value) {
            (Between | NotBetween, None) => return Err(format!("A range on {} needs a High Value", self.field)),
            (Between | NotBetween, Some(high)) => {
                let top = Condition { field: self.field.clone(), operator: AtMost, value: Some(high.clone()), high_value: None };
                top.validate().map_err(|e| format!("High Value: {e}"))?;
            }
            (_, Some(_)) => return Err("Only a range (is within range of) takes a High Value".into()),
            (_, None) => {}
        }
        match (self.operator, &self.value) {
            (IsEmpty | IsNotEmpty, None) => return Ok(field),
            (IsEmpty | IsNotEmpty, Some(_)) => return Err("Empty tests take no value".into()),
            (_, None) => return Err(format!("Condition on {} requires a value", self.field)),
            (_, Some(v)) => {
                text_value(v, "Condition")?;
                if v.is_empty() && matches!(self.operator, Contains | StartsWith | EndsWith | NotContains) {
                    return Err("Contains, starts-with and ends-with tests require text".into());
                }
                match &field {
                    f if f.duration() => { crate::schedule::Hours::parse(v)?; }
                    f if f.dated() => { crate::global_change_expr::parse_date(v)?; }
                    Field::Status if !STATUSES.contains(&v.as_str()) => return Err("Status conditions use not_started, in_progress or completed".into()),
                    Field::ActivityType if !ACTIVITY_TYPES.contains(&v.as_str()) => return Err("Unknown activity type in condition".into()),
                    f if f.decimal() => { crate::costs::decimal(v)?; }
                    Field::Expense(ExpenseField::AccrualType) => { accrual(v)?; }
                    _ => {}
                }
            }
        }
        Ok(field)
    }
}

impl Assignment {
    pub fn validate(&self) -> Result<Field, String> {
        use AssignmentOperator::*;
        let field = Field::parse(&self.field)?;
        if !field.assignable() {
            return Err(format!("{} can be tested but not assigned", self.field));
        }
        let admitted = match (&field, self.operator) {
            (_, Set) => true,
            (Field::ActivityCode(_) | Field::TextField(_) | Field::UdfField(_), Clear) => true,
            (Field::ActivityName | Field::TextField(_), Append | Prepend) => true,
            (Field::ActivityId | Field::ActivityName | Field::TextField(_) | Field::OriginalDurationHours | Field::RemainingDurationHours | Field::Date(DateField::ConstraintDate), Expression) => true,
            (f, Add | Subtract | Multiply | Divide) if f.duration() => true,
            (Field::UdfField(_), Add | Subtract | Expression) => true,
            (f, Clear) if f.decimal() && f.optional() => true,
            (f, Add | Subtract | Multiply | Divide | Expression) if f.decimal() => true,
            (Field::Expense(ExpenseField::Vendor), Clear) => true,
            (Field::Expense(ExpenseField::Name | ExpenseField::Vendor), Append | Prepend | Expression) => true,
            _ => false,
        };
        if !admitted {
            return Err(format!("Assignment operator {:?} is not supported for {}", self.operator, self.field));
        }
        let value = match (self.operator, &self.value) {
            (Clear, None) => return Ok(field),
            (Clear, Some(_)) => return Err("Clear takes no value".into()),
            (_, None) => return Err(format!("Assignment to {} requires a value", self.field)),
            (_, Some(v)) => v,
        };
        text_value(value, "Assignment")?;
        // A delivered global change (the 25.12 release's Assign Resources to Roles) holds a Resource ID it has not chosen yet;
        // applying it to a row refuses until one is chosen.
        if value.is_empty() && !field.reference() {
            return Err("Assignments require a nonempty value; use clear for optional fields".into());
        }
        match (&field, self.operator) {
            (f, Multiply | Divide) if f.duration() => { factor(value)?; }
            (f, Add | Subtract) if f.duration() => {
                if crate::schedule::Hours::parse(value)? == crate::schedule::Hours::ZERO {
                    return Err("Add or subtract a nonzero duration".into());
                }
            }
            (_, Expression) => { crate::global_change_expr::parse(value)?; }
            (Field::Date(_), Set) => { crate::global_change_expr::parse_date(value)?; }
            (f, _) if f.duration() => { crate::schedule::Hours::parse(value)?; }
            (f, Multiply | Divide) if f.decimal() => { factor(value)?; }
            (f, Set | Add | Subtract) if f.decimal() => {
                let (n, _) = crate::costs::decimal(value)?;
                if n == 0 && self.operator != Set {
                    return Err("Add or subtract a nonzero value".into());
                }
            }
            (Field::Expense(ExpenseField::AccrualType), Set) => { accrual(value)?; }
            (Field::ActivityId, Set) => {
                crate::expenses::identity(value).map_err(|_| "Activity IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens".to_string())?;
            }
            (Field::WbsId | Field::CalendarId | Field::ActivityCode(_), _) => {
                if value.trim() != value { return Err("Identity values cannot have outer whitespace".into()); }
            }
            _ => {}
        }
        Ok(field)
    }
}

impl Assignment {
    /// The fields an expression assignment reads (empty for every other operator).
    pub fn reads(&self) -> Result<Vec<Field>, String> {
        let mut out = vec![];
        if self.operator == AssignmentOperator::Expression {
            let text = self.value.as_deref().ok_or("Expression assignments require an expression")?;
            crate::global_change_expr::reads(&crate::global_change_expr::parse(text)?, &mut out);
        }
        Ok(out)
    }
}

fn branch(rows: &[Assignment], label: &str) -> Result<(), String> {
    if rows.len() > MAX_STATEMENTS {
        return Err(format!("{label} accepts at most {MAX_STATEMENTS} statements"));
    }
    // A field may be assigned on several rows: they apply in order, each on the result of the one before (the standard Modify
    // window takes any number of rows on one field; its capops7 file holds four on Original Duration).
    for row in rows {
        row.validate()?;
    }
    Ok(())
}

impl Rule {
    /// Every condition of the rule's If tree: its own, then each nested group's (gapsF2c).
    pub fn all_conditions(&self) -> Vec<&Condition> {
        let mut out: Vec<&Condition> = self.conditions.iter().collect();
        for g in &self.groups {
            g.collect(&mut out);
        }
        out
    }

    /// Whether a row takes Then: the If tree over `test`, an empty tree matching every row.
    pub fn matches<E>(&self, test: &mut dyn FnMut(&Condition) -> Result<bool, E>) -> Result<bool, E> {
        tree_matches(self.match_mode, &self.conditions, &self.groups, test)
    }

    pub fn validate(&self) -> Result<(), String> {
        crate::expenses::identity(&self.id).map_err(|_| "Global change IDs require 1-40 ASCII letters, digits, dots, underscores or hyphens".to_string())?;
        let count = self.name.chars().count();
        if count == 0 || count > 40 || self.name.trim() != self.name || self.name.chars().any(char::is_control) {
            return Err("Global change names require 1-40 characters without outer whitespace or control characters".into());
        }
        let conditions = self.all_conditions();
        if conditions.len() > MAX_STATEMENTS {
            return Err(format!("A rule accepts at most {MAX_STATEMENTS} conditions"));
        }
        if self.groups.iter().any(|g| g.depth() > MAX_GROUP_DEPTH) {
            return Err(format!("The If tree nests at most {MAX_GROUP_DEPTH} groups deep"));
        }
        if !self.groups.iter().all(ConditionGroup::holds_something) {
            return Err("Every If group needs at least one condition".into());
        }
        for c in &conditions {
            c.validate()?;
        }
        // The 25.12 release writes and accepts a global change whose Then is empty (capops4_tests_two.pcf, with conditions), as it does one
        // with nothing in it at all (Store Day of Week for Activities): such a rule saves, and applying it changes nothing, so
        // Apply reports that no activity would change.
        branch(&self.then, "Then")?;
        branch(&self.otherwise, "Else")?;
        if conditions.is_empty() && !self.otherwise.is_empty() {
            return Err("Else needs at least one condition; without conditions every activity takes Then".into());
        }
        // GC-3: a rule writes only its own subject's fields; it may test and read its parent activity's.
        for c in &conditions {
            let field = c.validate()?;
            if field.subject() != Subject::Activity && field.subject() != self.subject {
                return Err(format!("{} rule cannot test {}", self.subject.name(), c.field));
            }
        }
        for a in self.then.iter().chain(&self.otherwise) {
            let field = a.validate()?;
            if field.subject() != self.subject {
                return Err(format!("{} rule cannot assign {}; it assigns {} fields", self.subject.name(), a.field, self.subject.name()));
            }
            for read in a.reads()? {
                if read.subject() != Subject::Activity && read.subject() != self.subject {
                    return Err(format!("{} rule cannot read {} fields in an expression", self.subject.name(), read.subject().name()));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Branch { Then, Else }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldChange {
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The project-scoped identity of one report row, independent of its position and values.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowKey {
    pub project_id: String,
    pub activity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowChange {
    pub activity_id: String,
    /// Historical rows may predate these report columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_code: Option<String>,
    /// The assignment's resource or the expense's ID for an assignment or expense rule (GC-3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    pub branch: Branch,
    pub changes: Vec<FieldChange>,
}

impl RowChange {
    pub fn key(&self) -> Option<RowKey> {
        Some(RowKey {
            project_id: self.project_id.clone()?,
            activity_id: self.activity_id.clone(),
            item: self.item.clone(),
        })
    }
}

/// Arrays whose rows are recorded and restored by identity, never by position. Any other
/// array an application changes is recorded and restored whole.
pub fn identity_fields(path: &[Value]) -> Option<&'static [&'static str]> {
    let names = path.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    match names.as_slice() {
        ["input", "activities"] => Some(&["id"]),
        ["activity_code_assignments"] => Some(&["activity_id", "code_id"]),
        ["activity_udf_values"] => Some(&["activity_id", "field_id"]),
        ["activity_expenses"] => Some(&["id"]),
        // An Activity ID change rewrites the relationships that name the activity (gcspecs).
        ["input", "relationships"] => Some(&["predecessor", "successor"]),
        _ => None,
    }
}

/// The identity of one row of an identity array, as a path item.
pub fn row_key(row: &Value, fields: &[&str]) -> Option<Value> {
    let row = row.as_object()?;
    let mut key = serde_json::Map::new();
    for field in fields {
        key.insert((*field).to_owned(), Value::String(row.get(*field)?.as_str()?.to_owned()));
    }
    Some(Value::Object(key))
}

/// One exact document value replaced by an application. Path items are object keys
/// (strings) or row identities (objects naming the identity fields of an identity array);
/// None means the key or row was absent. `index` is the position of a row the
/// application removed, used to put it back where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathChange {
    pub path: Vec<Value>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl PathChange {
    pub fn validate(&self) -> Result<(), String> {
        let bad = || "Malformed global change undo path".to_string();
        if self.path.is_empty() || self.before == self.after {
            return Err(bad());
        }
        for (i, item) in self.path.iter().enumerate() {
            match item {
                Value::String(_) => {}
                Value::Object(key) => {
                    let fields = identity_fields(&self.path[..i]).ok_or_else(bad)?;
                    if key.len() != fields.len() || !fields.iter().all(|f| key.get(*f).and_then(Value::as_str).is_some_and(|v| !v.is_empty())) {
                        return Err(bad());
                    }
                }
                _ => return Err(bad()),
            }
        }
        let removed_row = self.path.last().is_some_and(Value::is_object) && self.before.is_some() && self.after.is_none();
        if self.index.is_some() != removed_row {
            return Err(bad());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Applied {
    pub application: u64,
    pub rule_id: String,
    pub rule_name: String,
    pub rule_sha256: String,
    pub rows: Vec<RowChange>,
    pub restore: Vec<PathChange>,
    /// Set when an activity this application changed is deleted. Undo then refuses for
    /// good, even after another activity is given the same ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_activity: Option<String>,
}

/// Document maps keyed by Activity ID that an undo path may name.
const ACTIVITY_MAPS: [&str; 4] = ["activity_names", "activity_planned_finishes", "activity_source_codes", "activity_guids"];

/// The fields that name an activity in rows of an identity array.
fn activity_field(path: &[Value]) -> Option<&'static [&'static str]> {
    let names = path.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    match names.as_slice() {
        ["input", "activities"] => Some(&["id"]),
        ["activity_code_assignments"] | ["activity_udf_values"] | ["activity_expenses"] => Some(&["activity_id"]),
        ["input", "relationships"] => Some(&["predecessor", "successor"]),
        // Role assignments and demands (Assign Resources to Roles): mixed record kinds, recorded whole; the rows that
        // name an activity are followed through renumbers, the others have no activity field.
        ["resource_details"] => Some(&["activity_id"]),
        _ => None,
    }
}

fn activity_map(path: &[Value]) -> bool {
    matches!(path, [Value::String(name)] if ACTIVITY_MAPS.contains(&name.as_str()))
}

/// Paths an application may record. Each one names its activity in a way
/// `Applied::each_activity_id` can follow; anything else is refused at apply.
pub fn followable(path: &[Value]) -> bool {
    match path {
        [Value::String(input), Value::String(activities), Value::Object(_), ..] => input == "input" && matches!(activities.as_str(), "activities" | "relationships"),
        [Value::String(_), Value::String(_)] => activity_map(&path[..1]),
        [Value::String(_), Value::Object(_), ..] | [Value::String(_)] => activity_field(&path[..1]).is_some(),
        _ => false,
    }
}

fn stored_ids(path: &[Value], value: &mut Value, f: &mut impl FnMut(&mut Value)) {
    if let Some((Value::Object(_), parents)) = path.split_last() {
        for field in activity_field(parents).unwrap_or_default() {
            if let Some(id) = value.get_mut(*field) {
                f(id);
            }
        }
    }
    if let (Some(fields), Value::Array(rows)) = (activity_field(path), &mut *value) {
        for row in rows {
            for field in fields {
                if let Some(id) = row.get_mut(*field) {
                    f(id);
                }
            }
        }
    }
}

impl Applied {
    /// Visit every place this record names an activity: changed rows, row identities and
    /// map keys in undo paths, and the activity field of stored rows.
    fn each_activity_id(&mut self, f: &mut impl FnMut(&mut Value)) {
        for row in &mut self.rows {
            let mut id = Value::String(std::mem::take(&mut row.activity_id));
            f(&mut id);
            row.activity_id = id.as_str().unwrap_or_default().to_owned();
        }
        for change in &mut self.restore {
            for i in 0..change.path.len() {
                let (parents, rest) = change.path.split_at_mut(i);
                match &mut rest[0] {
                    Value::Object(key) => {
                        for field in activity_field(parents).unwrap_or_default() {
                            if let Some(id) = key.get_mut(*field) {
                                f(id);
                            }
                        }
                    }
                    item @ Value::String(_) if activity_map(parents) => f(item),
                    _ => {}
                }
            }
            let path = change.path.clone();
            for value in [&mut change.before, &mut change.after].into_iter().flatten() {
                stored_ids(&path, value, f);
            }
        }
    }

    pub fn names_activity(&self, activity: &str) -> bool {
        let mut found = false;
        self.clone().each_activity_id(&mut |id| found |= id.as_str() == Some(activity));
        found
    }

    /// Rename the activities this record names, all at once, so swaps never collide.
    pub fn remap(&mut self, moved: &BTreeMap<String, String>) {
        self.each_activity_id(&mut |id| {
            if let Some(new) = id.as_str().and_then(|old| moved.get(old)) {
                *id = Value::String(new.clone());
            }
        });
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.application == 0 || self.rows.is_empty() || self.restore.is_empty()
            || self.deleted_activity.as_deref().is_some_and(str::is_empty)
        {
            return Err("Malformed global change undo record".into());
        }
        crate::expenses::identity(&self.rule_id)?;
        if self.rule_sha256.len() != 64 || !self.rule_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Malformed global change undo record".into());
        }
        for change in &self.restore {
            change.validate()?;
        }
        if self.rows.iter().any(|row| row.activity_id.is_empty() || row.changes.is_empty()) {
            return Err("Malformed global change undo record".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Record { Rule(Rule), Applied(Applied) }

fn kind(value: &Value) -> Option<&str> {
    value.get("kind").and_then(Value::as_str)
}

pub fn recognized(value: &Value) -> bool {
    matches!(kind(value), Some(RULE_KIND | APPLIED_KIND))
}

pub fn read_record(value: &Value) -> Result<Record, String> {
    let mut object = value.as_object().cloned().ok_or("Unrecognized global change record; original retained")?;
    let kind = object.remove("kind").and_then(|v| v.as_str().map(str::to_owned));
    let body = Value::Object(object);
    match kind.as_deref() {
        Some(RULE_KIND) => serde_json::from_value(body).map(Record::Rule).map_err(|_| "Malformed global change rule; original retained".into()),
        Some(APPLIED_KIND) => serde_json::from_value(body).map(Record::Applied).map_err(|_| "Malformed global change undo record; original retained".into()),
        _ => Err("Unrecognized global change record; original retained".into()),
    }
}

pub fn write_record(record: &Record) -> Result<Value, String> {
    let (mut value, kind) = match record {
        Record::Rule(rule) => { rule.validate()?; (serde_json::to_value(rule).map_err(|e| e.to_string())?, RULE_KIND) }
        Record::Applied(applied) => { applied.validate()?; (serde_json::to_value(applied).map_err(|e| e.to_string())?, APPLIED_KIND) }
    };
    value.as_object_mut().ok_or("Could not encode global change record")?.insert("kind".into(), kind.into());
    Ok(value)
}

fn validate_records(records: &[Record]) -> Result<(), String> {
    let (mut rules, mut applications) = (BTreeSet::new(), Vec::new());
    for record in records {
        match record {
            Record::Rule(rule) => {
                rule.validate()?;
                if !rules.insert(rule.id.to_ascii_lowercase()) {
                    return Err("Duplicate global change ID (ignoring case)".into());
                }
            }
            Record::Applied(applied) => {
                applied.validate()?;
                applications.push(applied.application);
            }
        }
    }
    if rules.len() > MAX_RULES {
        return Err(format!("A project keeps at most {MAX_RULES} global changes"));
    }
    if applications.len() > MAX_UNDO || applications.windows(2).any(|w| w[0] >= w[1]) {
        return Err("Global change undo records must be unique, ordered and at most 10".into());
    }
    Ok(())
}

/// Known records must be valid; unknown records stay as retained opaque input.
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    if doc.global_changes.is_empty() {
        return Ok(());
    }
    // imported project stay SAM-local (the retained XER export reports them as gaps) and the edits they apply write back.
    let known = doc.global_changes.iter().filter(|v| recognized(v)).map(read_record).collect::<Result<Vec<_>, _>>()?;
    validate_records(&known)
}

/// Editing requires every record to be understood by this build.
pub fn edit_document(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    validate_document(doc)?;
    doc.global_changes.iter().map(read_record).collect()
}

pub fn write_document(doc: &mut ProjectDocument, records: &[Record]) -> Result<(), String> {
    validate_records(records)?;
    doc.global_changes = records.iter().map(write_record).collect::<Result<_, _>>()?;
    Ok(())
}

/// Rewrite each undo record with `edit`; only records it changes are re-encoded, so every
/// other stored value stays byte-identical. Unrecognized records refuse, because the
/// activities they name cannot be followed.
fn edit_undo_records(doc: &mut ProjectDocument, refusal: &str, mut edit: impl FnMut(&mut Applied)) -> Result<(), String> {
    for value in &mut doc.global_changes {
        let Ok(mut record) = read_record(value) else { return Err(refusal.into()) };
        if let Record::Applied(applied) = &mut record {
            let before = applied.clone();
            edit(applied);
            if *applied != before {
                *value = write_record(&record)?;
            }
        }
    }
    Ok(())
}

/// Carry undo records with activities whose IDs change (renumber, cut moves and single ID
/// edits), the same way issue links move, so Undo restores onto the same activity.
pub fn remap_activity_ids(doc: &mut ProjectDocument, moved: &BTreeMap<String, String>) -> Result<(), String> {
    edit_undo_records(doc, "Activity IDs cannot change while unrecognized global change records exist; global change data remains unchanged", |applied| applied.remap(moved))
}

/// A deleted activity is never restored by Undo, even onto a later activity given its ID:
/// each undo record that names it is marked, and its undo then refuses.
pub fn forget_deleted_activity(doc: &mut ProjectDocument, activity: &str) -> Result<(), String> {
    edit_undo_records(doc, "Activities cannot be deleted while unrecognized global change records exist; global change data remains unchanged", |applied| {
        if applied.deleted_activity.is_none() && applied.names_activity(activity) {
            applied.deleted_activity = Some(activity.to_owned());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rule() -> Rule {
        Rule {
            id: "R1".into(), name: "Rename pours".into(), match_mode: MatchMode::All,
            subject: Subject::Activity,
            conditions: vec![Condition { field: "activity_name".into(), operator: ConditionOperator::Contains, value: Some("Pour".into()), high_value: None }],
            groups: vec![],
            then: vec![Assignment { field: "original_duration_hours".into(), operator: AssignmentOperator::Multiply, value: Some("1.5".into()) }],
            otherwise: vec![],
        }
    }

    /// gapsF2c: The standard If tree (nested All / Any groups), ranges and "does not contain".
    #[test]
    fn reference_if_tree_ranges_and_does_not_contain() {
        let range = |low: &str, high: Option<&str>| Condition {
            field: "original_duration_hours".into(), operator: ConditionOperator::Between, value: Some(low.into()), high_value: high.map(Into::into),
        };
        let mut r = rule();
        r.groups = vec![ConditionGroup { match_mode: MatchMode::Any, conditions: vec![range("8", Some("40")), Condition {
            field: "activity_name".into(), operator: ConditionOperator::NotContains, value: Some("Test".into()), high_value: None }], groups: vec![] }];
        r.validate().unwrap();
        assert_eq!(r.all_conditions().len(), 3);
        // All of (contains Pour, Any of (range, not contains)): evaluated by the tree.
        let truth = |c: &Condition| Ok::<bool, String>(match c.operator { ConditionOperator::Contains => true, ConditionOperator::Between => false, _ => true });
        assert_eq!(r.matches(&mut |c| truth(c)), Ok(true));
        let none = |c: &Condition| Ok::<bool, String>(c.operator == ConditionOperator::Contains);
        assert_eq!(r.matches(&mut |c| none(c)), Ok(false));
        let mut bad = r.clone(); bad.groups[0].conditions[0] = range("8", None); assert!(bad.validate().is_err(), "a range needs its High Value");
        let mut bad = r.clone(); bad.conditions[0].high_value = Some("1".into()); assert!(bad.validate().is_err(), "only a range takes a High Value");
        let mut bad = r.clone(); bad.groups.push(ConditionGroup { match_mode: MatchMode::All, conditions: vec![], groups: vec![] }); assert!(bad.validate().is_err(), "an empty group");
        let deep = |inner: ConditionGroup| ConditionGroup { match_mode: MatchMode::All, conditions: vec![range("1", Some("2"))], groups: vec![inner] };
        let mut bad = r.clone(); bad.groups = vec![deep(deep(deep(deep(ConditionGroup { match_mode: MatchMode::All, conditions: vec![range("1", Some("2"))], groups: vec![] }))))];
        assert!(bad.validate().is_err(), "nests too deep");
        // An older rule (no groups, no high values) reads and writes back unchanged.
        let old = serde_json::json!({"id":"R2","name":"Old","match_mode":"all","conditions":[{"field":"activity_name","operator":"contains","value":"x"}],"then":[{"field":"activity_name","operator":"append","value":"!"}]});
        let read: Rule = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), old);
    }
    #[test]
    fn strict_rules_and_factors() {
        rule().validate().unwrap();
        assert_eq!(factor("1.5"), Ok((15, 10)));
        assert!(factor("0").is_err() && factor("1.1234567").is_err() && factor("-1").is_err() && factor("1e3").is_err());
        let mut bad = rule(); bad.then[0].field = "duration".into(); assert!(bad.validate().is_err());
        let mut twice = rule(); twice.then.push(twice.then[0].clone()); assert!(twice.validate().is_ok(), "rows on one field apply in order");
        let mut bad = rule(); bad.then[0].field = "status".into(); bad.then[0].operator = AssignmentOperator::Set; assert!(bad.validate().is_err());
        let mut bad = rule(); bad.conditions[0].operator = ConditionOperator::GreaterThan; assert!(bad.validate().is_err());
        let mut bad = rule(); bad.name = "x".repeat(41); assert!(bad.validate().is_err());
        let mut bad = rule(); bad.conditions.clear(); bad.otherwise = bad.then.clone(); assert!(bad.validate().is_err());
        let encoded = write_record(&Record::Rule(rule())).unwrap();
        assert_eq!(read_record(&encoded).unwrap(), Record::Rule(rule()));
        assert!(serde_json::from_value::<Rule>(serde_json::json!({"id":"R","name":"N","match_mode":"all","then":[],"extra":1})).is_err());
    }
    #[test]
    fn undo_paths_name_rows_by_identity_only() {
        use serde_json::json;
        let change = |path: Value, before: Option<Value>, after: Option<Value>, index: Option<u64>| PathChange { path: path.as_array().unwrap().clone(), before, after, index };
        let activity = json!(["input", "activities", {"id": "A"}, "duration_hours"]);
        assert!(change(activity, Some(json!(8)), Some(json!(12)), None).validate().is_ok());
        // Positions are never accepted; identities only inside the identity arrays.
        assert!(change(json!(["input", "activities", 0, "duration_hours"]), Some(json!(8)), Some(json!(12)), None).validate().is_err());
        assert!(change(json!(["input", "relationships", {"id": "A"}]), Some(json!(1)), None, Some(0)).validate().is_err());
        assert!(change(json!(["activity_udf_values", {"activity_id": "A"}]), Some(json!(1)), None, Some(0)).validate().is_err());
        let row = json!(["activity_udf_values", {"activity_id": "A", "field_id": "NOTE"}]);
        assert!(change(row.clone(), Some(json!({"text": "x"})), None, Some(3)).validate().is_ok());
        assert!(change(row.clone(), Some(json!({"text": "x"})), None, None).validate().is_err(), "a removed row keeps its position");
        assert!(change(row, None, Some(json!({"text": "x"})), Some(1)).validate().is_err());
        assert_eq!(identity_fields(&[json!("activity_code_assignments")]), Some(&["activity_id", "code_id"][..]));
        assert_eq!(row_key(&json!({"id": "A", "x": 1}), &["id"]), Some(json!({"id": "A"})));
        assert_eq!(row_key(&json!({"x": 1}), &["id"]), None);
    }
    #[test]
    fn undo_records_follow_swapped_ids_everywhere_they_name_an_activity() {
        use serde_json::json;
        let change = |path: Value, before: Option<Value>, after: Option<Value>, index: Option<u64>| PathChange { path: path.as_array().unwrap().clone(), before, after, index };
        let mut applied = Applied {
            application: 1, rule_id: "R".into(), rule_name: "R".into(), rule_sha256: "0".repeat(64), deleted_activity: None,
            rows: vec![RowChange { activity_id: "X1".into(), project_id: None, wbs_code: None, item: None, branch: Branch::Then, changes: vec![FieldChange { field: "activity_name".into(), before: Some("a".into()), after: Some("b".into()) }] }],
            restore: vec![
                change(json!(["input", "activities", {"id": "X1"}, "duration_hours"]), Some(json!(8)), Some(json!(40)), None),
                change(json!(["activity_names", "X2"]), Some(json!("n")), Some(json!("m")), None),
                change(json!(["activity_code_assignments", {"activity_id": "X1", "code_id": "TRADE"}]), Some(json!({"activity_id": "X1", "code_id": "TRADE", "value_id": "CIV"})), None, Some(0)),
                change(json!(["activity_udf_values"]), None, Some(json!([{"activity_id": "X2", "field_id": "NOTE", "text": "t"}])), None),
                change(json!(["activity_udf_values", {"activity_id": "X2", "field_id": "NOTE"}, "text"]), Some(json!("x2")), Some(json!("same")), None),
            ],
        };
        for c in &applied.restore {
            assert!(followable(&c.path), "{:?}", c.path);
        }
        assert!(!followable(&[json!("input"), json!("relationships")]) && !followable(&[json!("wbs_names"), json!("X1")]));
        assert!(applied.names_activity("X1") && applied.names_activity("X2") && !applied.names_activity("X3"));
        let before = serde_json::to_string(&applied).unwrap();
        assert!(!before.contains("deleted_activity"), "an unset marker is not stored");
        applied.remap(&BTreeMap::from([("X1".to_string(), "X2".to_string()), ("X2".to_string(), "X1".to_string())]));
        let swapped = before.replace("X1", "#").replace("X2", "X1").replace('#', "X2");
        assert_eq!(serde_json::to_string(&applied).unwrap(), swapped, "every activity name in the record is swapped at once");
    }
}
