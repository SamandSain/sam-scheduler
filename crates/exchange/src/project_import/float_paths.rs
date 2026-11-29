//! The multiple float path settings of SCHEDOPTIONS (FP-3, SCHEDULE-017 and SCHEDULE-018 part 3).
//!
//! The 22.12 release writes `limit_multiple_longest_path_calc`, `max_multiple_longest_path`,
//! `use_total_float_multiple_longest_paths` and `key_activity_for_multiple_longest_paths` in every export, also
//! with the option off (324 of the 400 retained files carry the defaults Y, 10, Y and a blank key). SAM keeps
//! the settings when the option is on or when they differ from those defaults. TASK `float_path`,
//! `float_path_order` and TASKPRED `float_path` are calculated values: they stay in the retained source and
//! Schedule writes them again.
use sam_domain::schedule::{FloatPathSettings, FLOAT_PATH_FREE_FLOAT, FLOAT_PATH_TOTAL_FLOAT};
use std::collections::BTreeMap;

/// The four columns as read, each None when the file has no such column.
pub(super) struct Raw<'a> {
    pub enabled: bool,
    pub limit: Option<&'a str>,
    pub max: Option<&'a str>,
    pub total_float: Option<&'a str>,
    pub key: Option<&'a str>,
}

/// The standard defaults when the option is off.
const DEFAULT_LIMIT: bool = true;
const DEFAULT_MAX: u32 = 10;

fn yn(value: &str, what: &str) -> Result<bool, String> {
    match value {
        "Y" => Ok(true),
        "N" => Ok(false),
        other => Err(format!("SCHEDOPTIONS.{what}: expected Y or N, got {other:?}")),
    }
}

/// The saved settings for these columns; `task_codes` maps a task_id to its Activity ID.
pub(super) fn settings(
    raw: &Raw<'_>, task_codes: &BTreeMap<String, String>, notes: &mut Vec<String>,
) -> Result<Option<FloatPathSettings>, String> {
    if raw.limit.is_none() && raw.max.is_none() && raw.total_float.is_none() && raw.key.is_none() {
        return Ok(None);
    }
    let limit = match raw.limit {
        Some(v) if !v.is_empty() => yn(v, "limit_multiple_longest_path_calc")?,
        _ => DEFAULT_LIMIT,
    };
    let total = match raw.total_float {
        Some(v) if !v.is_empty() => yn(v, "use_total_float_multiple_longest_paths")?,
        _ => true,
    };
    let max = match raw.max.filter(|v| !v.is_empty()) {
        None => DEFAULT_MAX,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if n >= 1 => n,
            _ if limit && raw.enabled => {
                return Err(format!("SCHEDOPTIONS.max_multiple_longest_path: {v:?} is not a whole number of at least 1"));
            }
            _ => DEFAULT_MAX,
        },
    };
    let endpoint = match raw.key.filter(|v| !v.is_empty()) {
        None => None,
        Some(key) => match task_codes.get(key) {
            Some(code) => Some(code.clone()),
            None => {
                // The standard behaviour keeps the old key and shows an empty ending activity picker (FPF2-pre, retained).
                notes.push(format!(
                    "SCHEDOPTIONS.key_activity_for_multiple_longest_paths {key:?} is not an activity of this project; the ending activity is automatic"
));
                None
            }
        },
    };
    let settings = FloatPathSettings {
        method: if total { FLOAT_PATH_TOTAL_FLOAT } else { FLOAT_PATH_FREE_FLOAT }.into(),
        limit_paths: limit,
        max_paths: max,
        endpoint,
    };
    let default = FloatPathSettings { method: FLOAT_PATH_TOTAL_FLOAT.into(), limit_paths: DEFAULT_LIMIT, max_paths: DEFAULT_MAX, endpoint: None };
    Ok((raw.enabled || settings != default).then_some(settings))
}

/// The standard import of an XER file renumbers its activities and keeps the ending activity's number as written, which then
/// The 25.12 release did so in 5 of 5 development cases that name one (a reference case and -02, a reference case
/// and -02: key 1014 = A1140, the standard path 1 the Total Float 0 chain to the project finish; pub-compat-mcp-flt-paths-end:
/// key 416257 = B2-2), and wrote the number back unchanged in its export. The imported settings keep every other
/// choice with an automatic ending activity; the retained source keeps the number for the export. An ending activity
/// chosen in SAM's Schedule Options, and SAM's own saved documents, keep theirs.
pub(super) fn as_compat_imports(settings: Option<FloatPathSettings>, enabled: bool, notes: &mut Vec<String>) -> Option<FloatPathSettings> {
    let mut settings = settings?;
    if let Some(id) = settings.endpoint.take() {
        notes.push(format!(
            "SCHEDOPTIONS.key_activity_for_multiple_longest_paths names {id}; activities are renumbered on import and the ending activity is then automatic"
));
    }
    let default = FloatPathSettings { method: FLOAT_PATH_TOTAL_FLOAT.into(), limit_paths: DEFAULT_LIMIT, max_paths: DEFAULT_MAX, endpoint: None };
    (enabled || settings != default).then_some(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw<'a>(enabled: bool, limit: &'a str, max: &'a str, total: &'a str, key: &'a str) -> Raw<'a> {
        Raw { enabled, limit: Some(limit), max: Some(max), total_float: Some(total), key: Some(key) }
    }
    fn codes() -> BTreeMap<String, String> {
        BTreeMap::from([("35950".to_string(), "B2010".to_string())])
    }

    #[test]
    fn compat_defaults_with_the_option_off_save_nothing() {
        let mut notes = vec![];
        assert_eq!(settings(&raw(false, "Y", "10", "Y", ""), &codes(), &mut notes).unwrap(), None);
        assert_eq!(settings(&raw(false, "", "", "", ""), &codes(), &mut notes).unwrap(), None);
        assert!(notes.is_empty());
    }

    #[test]
    fn retained_fpf2_settings_are_free_float_two_paths_ending_b2010() {
        let mut notes = vec![];
        let got = settings(&raw(true, "Y", "2", "N", "35950"), &codes(), &mut notes).unwrap().unwrap();
        assert_eq!(got, FloatPathSettings { method: FLOAT_PATH_FREE_FLOAT.into(), limit_paths: true, max_paths: 2, endpoint: Some("B2010".into()) });
    }

    #[test]
    fn automatic_ending_and_unlimited_paths() {
        let mut notes = vec![];
        let got = settings(&raw(true, "N", "10", "Y", ""), &codes(), &mut notes).unwrap().unwrap();
        assert!(!got.limit_paths);
        assert_eq!(got.endpoint, None);
        assert_eq!(got.method, FLOAT_PATH_TOTAL_FLOAT);
    }

    #[test]
    fn settings_kept_while_off_when_they_differ_from_the_defaults() {
        let mut notes = vec![];
        let got = settings(&raw(false, "Y", "4", "Y", ""), &codes(), &mut notes).unwrap().unwrap();
        assert_eq!(got.max_paths, 4);
    }

    #[test]
    fn a_key_outside_the_project_is_automatic_and_noted() {
        let mut notes = vec![];
        let got = settings(&raw(true, "Y", "2", "Y", "35847"), &codes(), &mut notes).unwrap().unwrap();
        assert_eq!(got.endpoint, None);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_bad_count_with_the_option_on_refuses_and_a_bad_flag_always_refuses() {
        let mut notes = vec![];
        assert!(settings(&raw(true, "Y", "0", "Y", ""), &codes(), &mut notes).is_err());
        assert!(settings(&raw(false, "maybe", "2", "Y", ""), &codes(), &mut notes).is_err());
        assert!(settings(&raw(false, "Y", "0", "Y", ""), &codes(), &mut notes).unwrap().is_none());
    }

    #[test]
    fn an_imported_ending_activity_is_automatic_as_compat_imports_it() {
        let mut notes = vec![];
        let read = settings(&raw(true, "Y", "2", "N", "35950"), &codes(), &mut notes).unwrap();
        let got = as_compat_imports(read, true, &mut notes).unwrap();
        assert_eq!(got, FloatPathSettings { method: FLOAT_PATH_FREE_FLOAT.into(), limit_paths: true, max_paths: 2, endpoint: None });
        assert_eq!(notes.len(), 1);
        // With the option off, an ending activity was the only saved choice: nothing is saved.
        let off = settings(&raw(false, "Y", "10", "Y", "35950"), &codes(), &mut notes).unwrap();
        assert!(off.is_some());
        assert_eq!(as_compat_imports(off, false, &mut notes), None);
    }

    #[test]
    fn no_columns_means_no_settings() {
        let mut notes = vec![];
        let none = Raw { enabled: true, limit: None, max: None, total_float: None, key: None };
        assert_eq!(settings(&none, &codes(), &mut notes).unwrap(), None);
    }
}
