//! Round 4, J-B: one rule for every saved name and ID (no hidden direction, zero-width or control character), and a name
//! that becomes a file name is refused, not silently changed.
use sam_commands::{project_rename::check_project_id, time_impact, window_analysis};

#[test]
fn a_project_id_with_hidden_or_control_characters_is_refused_in_plain_words() {
    for bad in ["PRJ\u{202E}A", "PRJ\u{200B}A", "PRJ\u{FEFF}", "PRJ\u{200F}", "PRJ\tA", "PRJ\u{2066}A"] {
        let error = check_project_id(bad).expect_err(bad);
        assert!(error.contains("Nothing was changed"), "{error}");
    }
    assert!(check_project_id("PRJ-A/1 (north)").is_ok());
    assert!(check_project_id("Caf\u{e9}-1").is_ok());
}

#[test]
fn the_domain_id_rule_refuses_hidden_text_for_every_kind_of_id() {
    use sam_domain::workspace::{check_compat_id, check_compat_resource_id};
    for bad in ["A\u{202E}1", "A\u{200B}1"] {
        assert!(check_compat_id(bad).is_err(), "{bad:?}");
        assert!(check_compat_resource_id(bad).is_err(), "{bad:?}");
    }
    assert!(check_compat_id("A1010").is_ok());
}

#[test]
fn an_analysis_name_is_refused_when_a_character_would_be_changed() {
    for clean_name in [time_impact::saved::clean_name as fn(&str) -> Result<String, String>, window_analysis::saved::clean_name] {
        let error = clean_name("a:b").unwrap_err();
        assert!(error.contains("':'") && error.contains("Nothing was changed"), "{error}");
        assert!(clean_name("a\u{202E}b").is_err());
        assert_eq!(clean_name("Event 12-b").unwrap(), "Event 12-b");
    }
}
