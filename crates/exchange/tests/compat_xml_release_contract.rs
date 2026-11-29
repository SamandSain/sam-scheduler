//! XML written for the release the project came from: the schema namespace follows the release,
//! reads back as that release, and a release whose namespace is not known stays the 25.12 release's with a note.
use sam_domain::compat_version::{P22_12, P25_12, Release};
use sam_exchange::{compat_xml::{self, Written}, xml::CompatXmlDocument};

fn written() -> Written {
    let ns = compat_xml::NAMESPACE;
    let xsd = sam_exchange::xml_namespace::schema_url("25.12");
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<APIBusinessObjects xmlns=\"{ns}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"{ns} {xsd}\">\r\n  <ProjectList>\r\n    <Project ObjectId=\"1\"><Id>P</Id></Project>\r\n  </ProjectList>\r\n</APIBusinessObjects>\r\n"
);
    Written { bytes: text.into_bytes(), not_written: vec![] }
}

#[test]
fn the_namespace_follows_the_release_and_reads_back_as_it() {
    let (same, note) = compat_xml::for_release(written(), Some(P25_12));
    assert!(note.is_none());
    assert_eq!(CompatXmlDocument::parse(same.bytes).unwrap().schema_release(), Some(P25_12));
    let (none, note) = compat_xml::for_release(written(), None);
    assert!(note.is_none());
    assert_eq!(CompatXmlDocument::parse(none.bytes).unwrap().schema_release(), Some(P25_12));
    for release in [P22_12, Release::new(23, 4), Release::new(26, 4)] {
        let (out, note) = compat_xml::for_release(written(), Some(release));
        assert!(note.unwrap().contains("unproven"));
        let text = String::from_utf8(out.bytes.clone()).unwrap();
        assert_eq!(text.matches(&format!("/V{}/API/", release.label())).count(), 3, "{text}");
        assert_eq!(CompatXmlDocument::parse(out.bytes).unwrap().schema_release(), Some(release));
    }
}

#[test]
fn a_release_before_22_1_stays_25_12() {
    let (out, note) = compat_xml::for_release(written(), Some(Release::new(8, 2)));
    assert!(note.unwrap().contains("not known"));
    assert_eq!(CompatXmlDocument::parse(out.bytes).unwrap().schema_release(), Some(P25_12));
}
