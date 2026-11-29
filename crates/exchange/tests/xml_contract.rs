use sam_domain::{Calculation, Producer, sha256};
use sam_exchange::xml::{COMPAT_NAMESPACE, CompatXmlDocument, XML_RESULT_FIELDS};

fn activity(id: &str, object: &str, project: &str) -> String {
    format!(
        "<Activity><Id>{id}</Id><ObjectId>{object}</ObjectId><ProjectObjectId>{project}</ProjectObjectId><RemainingEarlyStartDate>2026-01-05T08:00:00</RemainingEarlyStartDate><RemainingEarlyFinishDate>2026-01-05T17:00:00</RemainingEarlyFinishDate><RemainingLateStartDate>2026-01-05T08:00:00</RemainingLateStartDate><RemainingLateFinishDate>2026-01-05T17:00:00</RemainingLateFinishDate><RemainingDuration>08.00</RemainingDuration></Activity>"
)
}
fn project(id: &str, object: &str, content: &str) -> String {
    format!("<Project><Id>{id}</Id><ObjectId>{object}</ObjectId>{content}</Project>")
}
fn document(content: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<APIBusinessObjects xmlns=\"{COMPAT_NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{content}</APIBusinessObjects>\r\n"
)
}
fn sample() -> String {
    document(&project("P", "1", &activity("A", "10", "1")))
}
fn parse(s: &str) -> CompatXmlDocument {
    CompatXmlDocument::parse(s.as_bytes().to_vec()).unwrap()
}
fn project_result(s: &str) -> Result<sam_domain::RunOutput, String> {
    parse(s).activity_results(b"inputs", b"settings", "22.12.0.45756")
}

#[test]
fn retains_bytes_unknowns_and_exact_native_result_values() {
    let s = document(&format!(
        "<Future xmlns=\"urn:extension\"><Payload><![CDATA[untouched]]></Payload></Future>{}",
        project("P&amp;Q", "1", &activity("A&#49;", "10", "1"))
));
    let doc = parse(&s);
    assert_eq!(doc.original_bytes(), s.as_bytes());
    let inspection = doc.inspect();
    assert_eq!((inspection.projects, inspection.activities), (1, 1));
    assert!(
        inspection
.unprojected_elements
.contains(&"{urn:extension}Future".into())
);
    let output = doc
.activity_results(b"inputs", b"settings", "22.12.0.45756")
.unwrap();
    assert_eq!(output.producer, Producer::CompatExport);
    assert_eq!(output.calculation, Calculation::ExternalExport);
    assert_eq!(output.source_sha256, Some(sha256(s.as_bytes())));
    assert_eq!(output.activities[0].key.project, "P&Q");
    assert_eq!(output.activities[0].key.activity, "A1");
    assert_eq!(output.activities[0].values["RemainingDuration"], "08.00");
    assert_eq!(
        output.activities[0].values["RemainingEarlyStartDate"],
        "2026-01-05T08:00:00"
);
    assert_eq!(output.activities[0].values.len(), XML_RESULT_FIELDS.len());
    assert!(!output.activities[0].values.contains_key("early_start_date"));
}
#[test]
fn multiple_projects_keep_activity_ids_scoped_to_project() {
    let s = document(
        &(project("P", "1", &activity("A", "10", "1"))
            + &project("Q", "2", &activity("A", "20", "2"))),
);
    let output = project_result(&s).unwrap();
    assert_eq!(output.activities.len(), 2);
    assert_ne!(output.activities[0].key, output.activities[1].key);
}
#[test]
fn prefixed_namespace_and_bom_preserve_the_same_projection() {
    let s = sample()
.replace("xmlns=", "xmlns:p=")
.replace("<APIBusinessObjects", "<p:APIBusinessObjects")
.replace("</APIBusinessObjects", "</p:APIBusinessObjects");
    // Descendants inherit the default namespace declared on Project; root prefix differs only lexically.
    let s = format!(
        "\u{feff}{}",
        s.replace("<Project>", &format!("<Project xmlns=\"{COMPAT_NAMESPACE}\">"))
);
    assert_eq!(project_result(&s).unwrap().activities.len(), 1);
    assert_eq!(parse(&s).original_bytes(), s.as_bytes());
}
#[test]
fn rejects_missing_nil_empty_duplicate_and_nested_results() {
    let original = "<RemainingDuration>08.00</RemainingDuration>";
    for replacement in [
        "",
        "<RemainingDuration/>",
        "<RemainingDuration xsi:nil=\"true\"/>",
        "<RemainingDuration>08.00</RemainingDuration><RemainingDuration>9</RemainingDuration>",
        "<RemainingDuration><Value>8</Value></RemainingDuration>",
    ] {
        assert!(
            project_result(&sample().replace(original, replacement)).is_err(),
            "{replacement}"
);
    }
    assert!(parse(&sample()).activity_results(b"i", b"s", " ").is_err());
}
#[test]
fn rejects_duplicate_or_cross_project_identity() {
    for s in [
        document(
            &(project("P", "1", &activity("A", "10", "1"))
                + &project("P", "2", &activity("B", "20", "2"))),
),
        document(&project(
            "P",
            "1",
            &(activity("A", "10", "1") + &activity("A", "11", "1")),
)),
        document(&project(
            "P",
            "1",
            &(activity("A", "10", "1") + &activity("B", "10", "1")),
)),
        sample().replace("<ProjectObjectId>1", "<ProjectObjectId>2"),
    ] {
        assert!(project_result(&s).is_err());
    }
}
#[test]
fn rejects_malformed_unsafe_or_wrong_format_documents() {
    for s in [
        String::new(),
        "<x/>".into(),
        sample().replace(COMPAT_NAMESPACE, "urn:wrong"),
        sample().replace("</Project>", "</Bogus>"),
        sample().replace("</APIBusinessObjects>", ""),
        format!("{}<extra/>", sample()),
        format!("{}unexpected", sample()),
        sample().replace("utf-8", "utf-16"),
        sample().replace("version=\"1.0\"", "version=\"1.1\""),
        sample().replace(
            "<Project>",
            "<!DOCTYPE Project [<!ENTITY x SYSTEM 'file:///private'>]><Project>",
),
        sample().replace("<Id>P", "<Id>&unknown;"),
        sample().replace("<Id>P", "<Id>&#0;"),
        sample().replace("<Project>", "<Project a=\"1\" a=\"2\">"),
        sample().replace("<Id>P", "<unknown:Id>P"),
        sample().replace("<Project>", "<Project a=\"<\">"),
        sample().replace("<Project>", "<Project><1invalid/></Project><Project>"),
        sample().replace("<Id>P", "<Id>]]>"),
        sample().replace("version=\"1.0\"", "version=\"1.0\" version=\"1.0\""),
        format!(" {}", sample()),
    ] {
        assert!(CompatXmlDocument::parse(s.as_bytes().to_vec()).is_err(), "{s}");
    }
    assert!(CompatXmlDocument::parse(vec![0xff, 0xfe, 0]).is_err());
}
#[test]
fn foreign_same_name_fields_do_not_supply_results_or_activity_records() {
    let s = sample().replace(
        "<RemainingDuration>",
        "<RemainingDuration xmlns=\"urn:foreign\">",
);
    assert!(project_result(&s).is_err());
    let s = sample().replace("<Activity>", "<Activity xmlns=\"urn:foreign\">");
    assert_eq!(parse(&s).inspect().activities, 0);
    assert!(project_result(&s).is_err());
}
