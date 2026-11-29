//! Float Path and Float Path Order of an activity (FP-3, SCHEDULE-017 and SCHEDULE-018 part 3), shown on the
//! Status tab beside Total Float and Free Float. The 22.12 release shows both as Activity table columns with the path
//! scope-map/multiple-float-paths/71-activity-path-columns). SAM's Activities table does not offer these two
//! columns yet: its column catalog belongs to the table columns bundle.

/// What the Status tab shows: (Float Path, Float Path Order) for an activity.
/// `value` reads a calculated value of the activity by key; blank when Schedule wrote none.
pub(crate) fn cells<'a>(value: impl Fn(&str) -> &'a str) -> (String, String) {
    (value("float_path").to_owned(), value("float_path_order").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn an_activity_on_a_path_shows_both_values_and_one_on_no_path_is_blank() {
        let on: BTreeMap<&str, &str> = BTreeMap::from([("float_path", "2"), ("float_path_order", "1")]);
        assert_eq!(cells(|k| on.get(k).copied().unwrap_or("")), ("2".to_string(), "1".to_string()));
        assert_eq!(cells(|_| ""), (String::new(), String::new()));
    }
}
