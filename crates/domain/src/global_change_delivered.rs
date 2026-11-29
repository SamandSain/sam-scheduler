//! The global changes the 25.12 release delivers with a new database (screensleft; capture CAPTURE-QUEUE row 30, Tools >
//! Cost for Activities, Store Budget Cost for Resource Assgnmnt, Store Dates for Resource Assignments, Store Day of Week
//! for Activities, Store Planned Dates for Activities and Enter Approved Changes blank). The other four hold rows (gcspecs,:
//! Assign Resources to Roles, Increase Cost by 10% for Resource, Increase Durations and Modify Activity Id's) and are
//! seeded as delivers them; `content` says how each reads in SAM's vocabulary.
use crate::global_change::{Assignment, AssignmentOperator, Condition, ConditionOperator, MatchMode, Rule, Subject};

/// The standard name, its ID in SAM (IDs take no spaces) and the subject area, in the order lists them.
const BLANK: [(&str, &str, Subject); 7] = [
    ("Enter Approved Changes", "Enter-Approved-Changes", Subject::Activity),
    ("Store Baseline Dates on Activities", "Store-Baseline-Dates-on-Activities", Subject::Activity),
    ("Store Budget Cost for Activities", "Store-Budget-Cost-for-Activities", Subject::Activity),
    ("Store Budget Cost for Resource Assgnmnt", "Store-Budget-Cost-for-Resource-Assgnmnt", Subject::Assignment),
    ("Store Dates for Resource Assignments", "Store-Dates-for-Resource-Assignments", Subject::Assignment),
    ("Store Day of Week for Activities", "Store-Day-of-Week-for-Activities", Subject::Activity),
    ("Store Planned Dates for Activities", "Store-Planned-Dates-for-Activities", Subject::Activity),
];

fn condition(field: &str, operator: ConditionOperator, value: &str) -> Condition {
    Condition { field: field.into(), operator, value: Some(value.into()), high_value: None }
}

fn assignment(field: &str, operator: AssignmentOperator, value: &str) -> Assignment {
    Assignment { field: field.into(), operator, value: Some(value.into()) }
}

/// The four delivered global changes that hold rows.
/// Their filter and Then values name records the delivered database does not hold (the standard behaviour shows them blank), so a
/// blank ID in a test selects nothing and applied as delivered Assign Resources to Roles and Increase Cost by 10%
/// for Resource list no rows as expected. Modify Activity Id's gives the literal text the standard behaviour gives, "OBuser_text8".
fn content() -> Vec<Rule> {
    use AssignmentOperator as Op;
    use ConditionOperator as Test;
    let rule = |id: &str, name: &str, subject, match_mode, conditions, then, otherwise| Rule {
        id: id.into(), name: name.into(), subject, match_mode, conditions, groups: vec![], then, otherwise,
    };
    vec![
        rule(
            "Assign-Resources-to-Roles", "Assign Resources to Roles", Subject::Assignment, MatchMode::All,
            vec![
                condition("assignment:role_id", Test::Equals, ""),
                // The standard behaviour stores the number 37564 here, a date serial for 2002.
                condition("assignment:start", Test::GreaterThan, "2002-11-04 00:00"),
            ],
            vec![assignment("assignment:resource_id", Op::Set, "")],
            vec![],
),
        rule(
            "Increase-Cost-by-10pct-for-Resource", "Increase Cost by 10% for Resource", Subject::Assignment, MatchMode::All,
            vec![
                condition("assignment:resource_id", Test::Equals, ""),
                condition("remaining_duration_hours", Test::GreaterThan, "0"),
            ],
            vec![assignment("assignment:planned_cost", Op::Multiply, "1.1")],
            vec![],
),
        rule(
            "Increase-Durations", "Increase Durations", Subject::Activity, MatchMode::Any,
            vec![condition("status", Test::Equals, "not_started")],
            vec![assignment("original_duration_hours", Op::Multiply, "2")],
            vec![assignment("remaining_duration_hours", Op::Multiply, "2")],
),
        rule(
            "Modify-Activity-Ids", "Modify Activity Id's", Subject::Activity, MatchMode::All,
            vec![],
            vec![assignment("activity_id", Op::Expression, "\"OB\" || \"user_text8\"")],
            vec![],
),
    ]
}

/// The delivered global changes SAM can hold, as saved specifications for All Users, in the standard list order.
pub fn delivered_rules() -> Vec<Rule> {
    let mut all: Vec<Rule> = BLANK
.iter()
.map(|(name, id, subject)| Rule {
            id: (*id).into(),
            name: (*name).into(),
            subject: *subject,
            match_mode: MatchMode::All,
            conditions: vec![],
            groups: vec![],
            then: vec![],
            otherwise: vec![],
        })
.collect();
    all.extend(content());
    all.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivered_rules_are_valid_seven_blank_four_with_rows() {
        let rules = delivered_rules();
        assert_eq!(rules.len(), 11);
        for rule in &rules {
            rule.validate().unwrap();
        }
        assert_eq!(rules.iter().filter(|r| r.conditions.is_empty() && r.then.is_empty() && r.otherwise.is_empty()).count(), 7);
    }
}
