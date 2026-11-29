//! LEV-3B (SCHEDULE-020): the group Level settings carry a minimum preserved float. The request's
//! value is saved on every member with the other settings, validated like the single-project
//! field, and the saved value reaches the group request. Written to be run at the end of the whole
//! build.
use sam_commands::{
    Session, leveling_group::{self, OptionsRequest}, new_document, project_group::ExpectedProject,
};
use sam_domain::{leveling::{MAX_MINIMUM_PRESERVED_FLOAT_HOURS, SavedLevelingOptions}, workspace::ProjectState};

fn member(id: &str, within_total_float: bool) -> ProjectState {
    let mut state = Session::new(new_document(id, id, "2026-11-09 08:00").unwrap()).unwrap().state().clone();
    if within_total_float {
        state.leveling_options = Some(SavedLevelingOptions {
            within_total_float: true,
            overallocation_percent: "0".into(),
            open_group: None,
            minimum_preserved_float_hours: None,
            preserve_scheduled_dates: None,
        });
    }
    state
}

fn request(minimum: Option<u32>) -> OptionsRequest {
    OptionsRequest {
        projects: ["P1", "P2"].iter().map(|id| ExpectedProject { id: (*id).into(), revision: 1 }).collect(),
        options_from: "P1".into(),
        minimum_preserved_float_hours: minimum,
    }
}

fn stage(a: &ProjectState, b: &ProjectState, minimum: Option<u32>) -> Result<SavedLevelingOptions, String> {
    let heads = [(1, a), (1, b)];
    leveling_group::stage_options(&request(minimum), &heads).map(|(options, states)| {
        for state in &states {
            assert_eq!(state.leveling_options.as_ref(), Some(&options), "every member holds the same settings");
        }
        options
    })
}

#[test]
fn a_minimum_float_is_saved_on_every_member_when_the_settings_are_within_total_float() {
    let (a, b) = (member("P1", true), member("P2", true));
    let options = stage(&a, &b, Some(16)).unwrap();
    assert_eq!(options.minimum_preserved_float_hours, Some(16));
    assert_eq!(options.open_group.as_ref().unwrap().member_ids, ["P1", "P2"]);
}

#[test]
fn omitting_the_field_keeps_the_sources_value_and_zero_clears_it() {
    let (mut a, b) = (member("P1", true), member("P2", true));
    a.leveling_options.as_mut().unwrap().minimum_preserved_float_hours = Some(8);
    assert_eq!(stage(&a, &b, None).unwrap().minimum_preserved_float_hours, Some(8));
    assert_eq!(stage(&a, &b, Some(0)).unwrap().minimum_preserved_float_hours, None);
}

#[test]
fn a_minimum_float_without_within_total_float_is_refused_in_plain_words() {
    let (a, b) = (member("P1", false), member("P2", false));
    let error = stage(&a, &b, Some(8)).unwrap_err();
    assert!(error.contains("within total float"), "{error}");
    assert!(stage(&a, &b, Some(0)).is_ok(), "no reserve needs no float limit");
}

#[test]
fn a_minimum_float_above_the_limit_is_refused() {
    let (a, b) = (member("P1", true), member("P2", true));
    let error = stage(&a, &b, Some(MAX_MINIMUM_PRESERVED_FLOAT_HOURS + 1)).unwrap_err();
    assert!(error.contains("at most"), "{error}");
}

#[test]
fn the_request_json_leaves_the_field_out_when_unset_and_round_trips_a_value() {
    let none = serde_json::to_string(&request(None)).unwrap();
    assert!(!none.contains("minimum_preserved_float_hours"), "{none}");
    let some: OptionsRequest = serde_json::from_str(&serde_json::to_string(&request(Some(24))).unwrap()).unwrap();
    assert_eq!(some.minimum_preserved_float_hours, Some(24));
}
