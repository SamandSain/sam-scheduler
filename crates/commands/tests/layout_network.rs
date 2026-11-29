//! INTERFACE-009: the Activity Network view's saved settings ride in the layout as version 5.
use sam_domain::layouts::{
    ActivityLayout, NetworkField, NetworkSettings, NetworkSpacing, LAYOUT_VERSION, MAX_NETWORK_FIELDS,
};

fn parse(network: &str, version: u32) -> Result<ActivityLayout, String> {
    let text = format!(
        r#"{{"version":{version},"columns":["id","name"],"grouping":"none","filter":"","network":{network}}}"#
);
    serde_json::from_str::<ActivityLayout>(&text).map_err(|e| e.to_string())
}

#[test]
fn network_settings_round_trip_and_force_version_5() {
    let layout = parse(r#"{"fields":["id","duration","total_float"],"spacing":"wide","link_labels":true}"#, 5).unwrap();
    assert_eq!(layout.network.fields, vec![NetworkField::Id, NetworkField::Duration, NetworkField::TotalFloat]);
    assert_eq!(layout.network.spacing, NetworkSpacing::Wide);
    assert!(layout.network.link_labels);
    layout.validate().unwrap();
    assert_eq!(layout.migrated().version, LAYOUT_VERSION);
    let again: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
    assert_eq!(again, layout);
}

#[test]
fn an_older_layout_cannot_carry_network_settings() {
    let err = parse(r#"{"spacing":"compact"}"#, 4).unwrap_err();
    assert!(err.contains("Activity Network"), "{err}");
}

#[test]
fn default_network_settings_are_not_written() {
    let layout = ActivityLayout::default();
    assert!(layout.network.is_default());
    assert!(!serde_json::to_string(&layout).unwrap().contains("network"));
    assert_eq!(layout.network.shown_fields().len(), 4);
}

#[test]
fn network_fields_are_unique_and_limited() {
    let duplicate = NetworkSettings { fields: vec![NetworkField::Id, NetworkField::Id], ..Default::default() };
    assert!(duplicate.validate().is_err());
    assert!(NetworkSettings { fields: NetworkField::ALL.to_vec(), ..Default::default() }.validate().is_ok());
    assert_eq!(NetworkField::ALL.len(), MAX_NETWORK_FIELDS);
    assert!(parse(r#"{"unknown":1}"#, 5).is_err());
}
