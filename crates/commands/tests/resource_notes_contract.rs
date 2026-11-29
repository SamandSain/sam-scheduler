//! X11: resource notes and Microsoft Project MPX notes on a SAM project. An MPX import keeps record 51 on its
//! resource and record 71 as an activity notebook note; the resource route's set_resource_notes edits a
//! resource's notes through the reviewed Preview -> Commit staging every resource edit uses; the revision-bound
//! detail read returns them; the new-project XER writer carries them as RSRC.rsrc_notes only when a resource has
//! notes. Fixtures are built here; no Microsoft Project or run backs them.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{lan::ProjectRevision, msp_exchange, new_document, project_payload, resource_network, Session};
use sam_exchange::{msp_xml::Format, project_import::ImportContext};
use serde_json::{json, Value};

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: false }
}

fn crew() -> Session {
    let mut s = Session::new(new_document("NOTES", "Notes", "2026-11-09 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}));
    s
}

/// The reviewed resource route at `revision`, asked for `expected`.
fn stage(s: &Session, revision: i64, expected: i64, changes: Value) -> Result<Session, String> {
    let request: resource_network::Request =
        serde_json::from_value(json!({"expected_revision": expected, "changes": changes})).unwrap();
    resource_network::stage(ProjectRevision { revision, state: s.state().clone() }, &request)
}

fn notes_of(s: &Session) -> Option<String> {
    s.document().resource_directory.iter().find(|r| r.id == "CREW").unwrap().notes.clone()
}

fn set(notes: Value) -> Value {
    json!([{"command": "set_resource_notes", "resource_id": "CREW", "notes": notes}])
}

#[test]
fn resource_notes_save_through_the_reviewed_resource_route() {
    let base = crew();
    let staged = stage(&base, 3, 3, set(json!("Line one\nLine two"))).unwrap();
    assert_eq!(notes_of(&staged).as_deref(), Some("Line one\nLine two"));
    // The Preview binds them: its resource report carries the directory row the Commit must match.
    let preview = resource_network::preview(&staged).unwrap();
    assert_eq!(preview.resource_report.directory[0].notes.as_deref(), Some("Line one\nLine two"));
    // The revision-bound detail read returns them (it used to refuse resource notes).
    let request: project_payload::Request = serde_json::from_value(
        json!({"version": 1, "expected_revision": 3, "object": {"kind": "resource_notes", "resource_id": "CREW"}}),
)
.unwrap();
    let read = project_payload::materialized(staged.document(), 3, &request).unwrap();
    assert!(matches!(&read.content, project_payload::Content::ResourceNotes(notes)
        if notes.text == "Line one\nLine two" && notes.format == project_payload::NotesFormat::Text));
    // The read states its format for API clients: plain text for SAM's own notes.
    assert_eq!(serde_json::to_value(&read).unwrap()["content"], json!({"kind": "resource_notes", "value": {"format": "text", "text": "Line one\nLine two"}}));
    assert!(project_payload::materialized(staged.document(), 4, &request).is_err(), "a stale read is refused");
    // Clearing leaves no note; the reader shows an empty text.
    let cleared = stage(&staged, 4, 4, set(Value::Null)).unwrap();
    assert_eq!(notes_of(&cleared), None);
    // Refusals stage nothing: a stale revision, an unknown resource, a control character, text over the limit,
    // and a change that changes nothing (blank text on a resource with no notes).
    let before = json!(base.state());
    for (expected, changes) in [
        (2, set(json!("x"))),
        (3, json!([{"command": "set_resource_notes", "resource_id": "ABSENT", "notes": "x"}])),
        (3, set(json!("bell\u{7}"))),
        (3, set(json!("x".repeat(65_537)))),
        (3, set(json!("   "))),
    ] {
        assert!(stage(&base, 3, expected, changes.clone()).is_err(), "{changes}");
        assert_eq!(json!(base.state()), before);
    }
}

#[test]
fn new_project_xer_carries_resource_notes_only_when_a_resource_has_them() {
    let rsrc = |s: &Session| -> (String, String) {
        let written = sam_exchange::project_export::export(s.document(), "2026-11-08", "CAD").unwrap();
        let text = String::from_utf8_lossy(&written.bytes).into_owned();
        let mut lines = text.lines().skip_while(|l| *l != "%T\tRSRC").skip(1);
        (lines.next().unwrap().to_owned(), lines.next().unwrap().to_owned())
    };
    let mut base = crew();
    base.schedule().unwrap();
    let (fields, _) = rsrc(&base);
    assert!(!fields.split('\t').any(|f| f == "rsrc_notes"), "no notes, no column: {fields}");
    let mut staged = stage(&base, 3, 3, set(json!("Bring <boots> & gloves\nand a hat"))).unwrap();
    staged.schedule().unwrap();
    let (fields, row) = rsrc(&staged);
    let column = fields.split('\t').position(|f| f == "rsrc_notes").expect("rsrc_notes column");
    // Encoded as the notebook writer encodes a plain note (unverified against an import).
    assert_eq!(row.split('\t').nth(column), Some("<HTML><BODY><p>Bring &lt;boots&gt; &amp; gloves<br>and a hat</p></BODY></HTML>"));
}

/// Coordinator's item (c),: a source that retains no resource records reads the resource's own notes
/// (plain text) instead of refusing with "The retained source has no resources". Not run yet.
#[test]
fn a_compat_source_without_resource_records_reads_the_resources_own_notes() {
    let staged = stage(&crew(), 3, 3, set(json!("Kept in SAM"))).unwrap();
    let mut doc = staged.document().clone();
    let bytes = b"ERMHDR\t22.12\r\n%T\tPROJECT\r\n%F\tproj_id\tproj_short_name\r\n%R\t7\tNOTES\r\n%E\r\n".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    assert!(doc.has_compat_source());
    let request: project_payload::Request = serde_json::from_value(
        json!({"version": 1, "expected_revision": 3, "object": {"kind": "resource_notes", "resource_id": "CREW"}}),
)
.unwrap();
    let read = project_payload::materialized(&doc, 3, &request).unwrap();
    assert!(matches!(&read.content, project_payload::Content::ResourceNotes(notes)
        if notes.text == "Kept in SAM" && notes.format == project_payload::NotesFormat::Text), "{:?}", read.content);
    // With resource records retained, the notes come from the file as HTML (resource_performance_contract covers the text).
    let bytes = b"ERMHDR\t22.12\r\n%T\tRSRC\r\n%F\trsrc_id\trsrc_short_name\trsrc_notes\r\n%R\t1\tCREW\tFrom the file\r\n%E\r\n".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    let read = project_payload::materialized(&doc, 3, &request).unwrap();
    assert!(matches!(&read.content, project_payload::Content::ResourceNotes(notes)
        if notes.format == project_payload::NotesFormat::Html && notes.text.contains("From the file")), "{:?}", read.content);
}

#[test]
fn has_compat_source_tells_a_compat_source_from_a_microsoft_project_projection() {
    let mut doc = new_document("SRC", "Source", "2026-11-09 08:00").unwrap();
    assert!(!doc.has_compat_source());
    let bytes = b"ERMHDR\t22.12\r\n%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%E\r\n".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    assert!(doc.has_compat_source());
    let bytes = b"ERMHDR\t22.12\r\n%T\tSAMMSP\r\n%F\tmsp_format\r\n%R\tmpx\r\n%E\r\n".to_vec();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    assert!(!doc.has_compat_source());
}

// An MPX file in the record order of the retained Microsoft Project samples, with a numeric model only.
const MPX: &str = "MPX,Microsoft Project for Windows,4.0,ANSI\r\n\
20,Standard,0,1,1,1,1,1,0\r\n\
30,Plant,,,Standard,2026-11-02 08:00,,0,2026-11-02 08:00\r\n\
41,1,2,40,41,42,49\r\n\
50,Crew,CR,1,100%,10.00/h,1\r\n\
51,Crew notes\r\n\
61,1,2,3,40,44,50,70,81,90,98,120\r\n\
70,Plant,1,1,,0%,2026-11-02 08:00,,No,1,1,Yes\r\n\
70,Dig,1.1,2,5d,0%,2026-11-02 08:00,,No,2,2,No\r\n\
71,Dig carefully\r\n\
75,1,1,40h,0h,0h,0h,,,,,,0d,1\r\n\
70,Pour,1.2,2,3d,0%,2026-11-09 08:00,\"2FS+1d\",No,3,3,No\r\n";

#[test]
fn an_mpx_project_with_notes_and_priced_resources_opens_and_its_notebook_is_editable() {
    // import_check builds a Session, so the whole document validation accepts the projection: resource capacity
    // (Max Units), price (Standard Rate) and notes on a Microsoft Project import (X11).
    let (imported, session) = msp_exchange::import_check(Format::Mpx, MPX.as_bytes().to_vec(), context()).expect("MPX imports");
    assert_eq!((imported.report.activity_notes, imported.report.resource_notes), (1, 1));
    let crew = &session.document().resource_directory[0];
    assert_eq!((crew.capacity_units_per_hour.as_deref(), crew.notes.as_deref()), (Some("1"), Some("Crew notes")));
    assert!(crew.flat_price_per_hour.is_some());
    assert!(!session.document().has_compat_source());
    // Later notebook edits use the activity notebook's own route.
    let mut s = session;
    reviewed_seed::run(&mut s, json!({"command": "save_note", "replace": false,
        "note": {"activity_id": "2", "topic_id": "site", "topic": "Site", "text": "Gate code"}}));
    let notes = sam_domain::activity_notebook::edit_document(s.document()).unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes.iter().any(|n| n.topic_id == "notes" && n.text == "Dig carefully"));
}
