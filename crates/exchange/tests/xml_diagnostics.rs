use sam_exchange::xml::{COMPAT_NAMESPACE, CompatXmlDocument};
fn doc(body: &str) -> String {
    format!(
        "\u{feff}<p:APIBusinessObjects xmlns:p=\"{COMPAT_NAMESPACE}\" xmlns=\"{COMPAT_NAMESPACE}\">\r\n{body}</p:APIBusinessObjects>"
)
}
fn error(s: &str) -> String {
    CompatXmlDocument::parse(s.as_bytes().to_vec())
.unwrap()
.activity_results(b"i", b"s", "build")
.err()
.unwrap()
}
fn at(error: &str, offset: usize) {
    assert!(error.contains(&format!("[byte {offset}]")), "{error}");
}
#[test]
fn scalar_locations_and_escaped_context() {
    let s = doc(
        "<Project><Id>P&amp;é</Id><ObjectId>1</ObjectId><Activity><Id>A&amp;\"</Id><ObjectId>2</ObjectId><ProjectObjectId>1</ProjectObjectId><RemainingEarlyStartDate/><RemainingEarlyStartDate>x</RemainingEarlyStartDate></Activity></Project>",
);
    let e = error(&s);
    at(&e, s.find("<RemainingEarlyStartDate>x").unwrap());
    assert!(e.contains("Project Id=\"P&é\""), "{e}");
    assert!(e.contains("Activity Id=\"A&\\\"\""), "{e}");
    let s = s.replace(
        "<RemainingEarlyStartDate/><RemainingEarlyStartDate>x</RemainingEarlyStartDate>",
        "",
);
    at(&error(&s), s.find("<Activity>").unwrap());
    let s = s.replace("</Activity>", "<RemainingEarlyStartDate/></Activity>");
    at(&error(&s), s.find("<RemainingEarlyStartDate/>").unwrap());
}
#[test]
fn preflight_and_reader_offsets_are_original_bytes() {
    let mut bytes = doc("é").into_bytes();
    let i = bytes.iter().position(|b| *b == 0xc3).unwrap();
    bytes[i] = 0xff;
    at(&CompatXmlDocument::parse(bytes).unwrap_err(), i);
    let s = doc("é\u{1}");
    at(
        &CompatXmlDocument::parse(s.as_bytes().to_vec()).unwrap_err(),
        s.find('\u{1}').unwrap(),
);
    let s = doc("<Project><bad></Project>");
    let e = CompatXmlDocument::parse(s.as_bytes().to_vec()).unwrap_err();
    assert!(e.contains("[byte ") && e.contains("line 2") && e.contains("closing tags"), "{e}");
    assert!(!sam_domain::file_messages::library_words(&e).contains("[byte "));
}
#[test]
fn parent_mismatch_and_ambiguous_ids() {
    let s = doc("<Project><Id>P</Id><Id>Q</Id><ObjectId>1</ObjectId></Project>");
    let e = error(&s);
    at(&e, s.find("<Id>Q").unwrap());
    assert!(!e.contains("Project Id="));
    let s = doc(
        "<Project><Id>P</Id><ObjectId>1</ObjectId><Activity><Id>A</Id><ProjectObjectId>2</ProjectObjectId></Activity></Project>",
);
    at(&error(&s), s.find("<Activity>").unwrap());
}
