//! SDEF exchange (EXCHANGE-009): the reader, its refusals, the writer, the fixed columns and the
//! read-back. Fixtures are built here from the record layout; no conversion
//! utility or SDEF consumer backs them (behaviour is the end-of-build check).
use sam_exchange::msp_xml::{self, Format};
use sam_exchange::project_import::ImportContext;
use sam_exchange::sdef;

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: false }
}

/// One record: the identifier, then the fields, each padded to its width and joined by single spaces.
fn rec(id: &str, fields: &[(usize, &str)]) -> String {
    let body: Vec<String> = fields.iter().map(|(w, v)| format!("{v:<w$}", w = *w)).collect();
    format!("{id:<4} {}\r\n", body.join(" "))
}
fn proj(extra_precedence: &str, contractor: &str) -> String {
    rec("PROJ", &[(7, "04NOV26"), (4, "TWR"), (48, "Tower"), (36, contractor), (1, extra_precedence), (6, ""), (7, "02NOV26"), (7, "")])
}
fn actv(id: &str, name: &str, days: &str, cdate: &str, ctype: &str, hammock: &str, fow: &str) -> String {
    rec("ACTV", &[(10, id), (30, name), (3, days), (7, cdate), (2, ctype), (1, "A"), (1, hammock), (3, ""), (4, ""), (4, ""), (6, ""), (6, ""), (2, ""), (1, ""), (30, fow)])
}
fn pred(succ: &str, before: &str, kind: &str, lag: &str) -> String {
    rec("PRED", &[(10, succ), (10, before), (1, kind), (4, lag)])
}
fn prog(id: &str, start: &str, finish: &str, remaining: &str) -> String {
    rec("PROG", &[(10, id), (7, start), (7, finish), (3, remaining)])
}
fn cldr() -> String {
    rec("CLDR", &[(1, "A"), (7, "NYYYYYN"), (30, "Standard")])
}

fn file(project: &str, extra: &str) -> Vec<u8> {
    let mut s = String::from("VOLM  1\r\n");
    s.push_str(project);
    s.push_str(&cldr());
    s.push_str(&rec("HOLI", &[(1, "A"), (7, "26NOV26")]));
    s.push_str(&actv("A100", "Dig", "5", "", "", "", ""));
    s.push_str(&actv("A200", "Pour", "3", "09NOV26", "ES", "", ""));
    s.push_str(&actv("A300", "Topped out", "0", "", "", "", ""));
    s.push_str(&pred("A200", "A100", "C", "1"));
    s.push_str(&pred("A300", "A200", "S", "0"));
    s.push_str(&prog("A100", "02NOV26", "", "3"));
    s.push_str(extra);
    s.push_str("END\r\n");
    s.into_bytes()
}
fn good() -> Vec<u8> {
    file(&proj("P", ""), "")
}
fn import(bytes: Vec<u8>) -> Result<msp_xml::MspPreview, String> {
    msp_xml::preview(Format::Sdef, bytes, context())
}
fn refused(bytes: Vec<u8>) -> String {
    import(bytes).expect_err("must be refused")
}

#[test]
fn missing_end_and_wrong_file_kinds_are_named() {
    let text = String::from_utf8(good()).unwrap();
    for stop in ["PRED", "END"] {
        let cut = text.split_once(stop).unwrap().0;
        assert!(refused(cut.as_bytes().to_vec()).contains("END record"));
    }
    for (bytes, kind) in [("{}", "JSON"), ("hello", "plain text"), ("SQLite format 3\0", "SQLite")] {
        assert!(refused(bytes.as_bytes().to_vec()).contains(kind));
    }
}

#[test]
fn good_file_imports_as_a_project() {
    let p = import(good()).expect("good SDEF imports");
    assert_eq!(p.report.profile, "sdef-single-project-v1");
    assert_eq!(p.report.format, "sdef");
    assert_eq!((p.report.activities, p.report.relationships, p.report.calendars), (3, 2, 1));
    let input = &p.document.input;
    let by = |id: &str| input.activities.iter().find(|a| a.id == id).unwrap();
    assert_eq!(by("A100").duration_hours.minutes(), 5 * 480);
    assert_eq!(by("A100").status, "in_progress");
    assert_eq!(by("A100").remaining_duration_hours.unwrap().minutes(), 3 * 480);
    assert_eq!(by("A100").actual_start.as_deref(), Some("2026-11-02 08:00"));
    assert_eq!(by("A300").activity_type, "start_milestone");
    assert_eq!(by("A200").constraints.len(), 1);
    assert_eq!(input.calendar.exceptions.len(), 1, "the HOLI date is a dated closure");
    let rel = |s: &str| input.relationships.iter().find(|r| r.successor == s).unwrap();
    assert_eq!((rel("A200").relationship_type.as_str(), rel("A200").lag_hours.minutes()), ("FS", 480));
    assert_eq!(rel("A300").relationship_type, "SS");
    // The project came from a file with no XER: every XER export refuses it, naming SDEF.
    let source = p.document.source_xer.as_ref().unwrap();
    assert!(msp_xml::refuse_xer_export(source).unwrap_err().contains("SDEF"));
    assert_eq!(msp_xml::origin(source).unwrap().unwrap().0, "sdef");
}

#[test]
fn fields_sdef_has_no_place_for_are_counted_not_dropped() {
    let mut extra = String::new();
    extra.push_str(&rec("UNIT", &[(10, "A100"), (13, "10"), (13, "2.5"), (13, "0"), (3, "CY")]));
    let bytes = file(&proj("P", "Acme Builders"), &extra);
    let p = import(bytes).unwrap();
    assert_eq!(p.report.not_imported.get("PROJ.contractor_name"), Some(&1));
    assert_eq!(p.report.not_imported.get("UNIT"), Some(&1));
    let with_code = String::from_utf8(good()).unwrap().replace(&actv("A100", "Dig", "5", "", "", "", ""), &actv("A100", "Dig", "5", "", "", "", "Foundations"));
    assert_eq!(import(with_code.into_bytes()).unwrap().report.not_imported.get("ACTV.feature_of_work"), Some(&1));
}

#[test]
fn refuses_what_sam_cannot_keep() {
    let text = String::from_utf8(good()).unwrap();
    assert!(refused(file(&proj("A", ""), "").into()).contains("arrow"));
    assert!(refused(text.replace(&actv("A300", "Topped out", "0", "", "", "", ""), &actv("A300", "Topped out", "0", "", "", "Y", "")).into_bytes()).contains("hammock"));
    assert!(refused(text.replace("END\r\n", "ZZZZ nonsense\r\nEND\r\n").into_bytes()).contains("ZZZZ"));
    assert!(refused(text.replace(&pred("A300", "A200", "S", "0"), &pred("A300", "A200", "X", "0")).into_bytes()).contains("relationship type"));
    assert!(refused(text.replace(&pred("A300", "A200", "S", "0"), &pred("A300", "A999", "S", "0")).into_bytes()).contains("A999"));
    assert!(refused(text.replace("ES", "XX").into_bytes()).contains("constraint type"));
    assert!(refused(text.replace(&actv("A300", "Topped out", "0", "", "", "", ""), &actv("A100", "Again", "1", "", "", "", "")).into_bytes()).contains("twice"));
    assert!(refused(text.replace("\r\nEND", "\r\nPROJ again\r\nEND").into_bytes()).contains("second PROJ"));
    assert!(refused(text.replace("Dig", "D\tg").into_bytes()).contains("fixed-column"));
    assert!(refused(text.replace("Dig", "D\u{e9}g").into_bytes()).contains("ASCII"));
    assert!(refused(text.replace("26NOV26", "26XXX26").into_bytes()).contains("DDMMMYY"));
    let e = refused(text.replace(&cldr(), "").into_bytes());
    // Without the CLDR record, the first record naming its calendar is refused (HOLI before ACTV).
    assert!(e.contains("CLDR") || e.contains("calendar A is not defined"), "{e}");
    assert!(refused(text.replace(&prog("A100", "02NOV26", "", "3"), &prog("A100", "", "", "2")).into_bytes()).contains("no actual start"));
    assert!(import(b"not an sdef file".to_vec()).is_err());
}

#[test]
fn export_writes_the_fixed_columns() {
    let p = import(good()).unwrap();
    let out = sdef::export(&p.document, None, None).expect("export");
    let text = String::from_utf8(out.bytes.clone()).unwrap();
    assert!(text.is_ascii());
    assert!(text.lines().all(|l| l.len() == sdef::LINE), "every line is 132 characters");
    assert!(text.starts_with("VOLM  1"));
    assert!(text.lines().last().unwrap().starts_with("END"));
    let find = |id: &str, key: &str| text.lines().find(|l| l.starts_with(id) && l[5..].starts_with(key)).unwrap_or_else(|| panic!("{id} {key}")).to_owned();
    let dig = find("ACTV", "A100");
    assert_eq!(&dig[5..15], "A100      ");
    assert_eq!(&dig[16..19], "Dig");
    assert_eq!(&dig[47..50], "  5", "duration is three columns of whole days");
    let pour = find("ACTV", "A200");
    assert_eq!((&pour[51..58], &pour[59..61]), ("09NOV26", "ES"));
    let link = find("PRED", "A300");
    assert_eq!(&link[5..9], "A300");
    assert_eq!(&link[16..20], "A200");
    assert_eq!(&link[27..28], "S");
    assert_eq!(&find("CLDR", "A")[7..14], "NYYYYYN");
    assert_eq!(&find("HOLI", "A")[7..14], "26NOV26");
    let progress = find("PROG", "A100");
    assert_eq!((&progress[16..23], &progress[32..35]), ("02NOV26", "  3"));
    assert_eq!((out.report.activities, out.report.relationships, out.report.holidays, out.report.progress_records), (3, 2, 1, 3), "one progress record for every activity");
    let waiting = find("PROG", "A200");
    assert_eq!((&waiting[16..31], &waiting[32..35], &waiting[36..48]), ("               ", "  3", "        0.00"));
    assert_eq!(out.report.codes_missing.len(), 8);
    assert_eq!(out.report.rounded_values, 0);
}

#[test]
fn export_reads_back_as_the_same_project() {
    let p = import(good()).unwrap();
    let out = sdef::export(&p.document, None, None).unwrap();
    let again = import(out.bytes.clone()).expect("read back");
    let key = |x: &sam_domain::schedule::ProjectSnapshot| {
        let mut v: Vec<_> = x.activities.iter().map(|a| (a.id.clone(), a.activity_type.clone(), a.duration_hours.minutes(), a.status.clone(), a.actual_start.clone(), a.constraints.clone())).collect();
        v.sort_by(|l, r| l.0.cmp(&r.0));
        v
    };
    assert_eq!(key(&p.document.input), key(&again.document.input));
    let rel = |x: &sam_domain::schedule::ProjectSnapshot| {
        let mut v: Vec<_> = x.relationships.iter().map(|r| (r.predecessor.clone(), r.successor.clone(), r.relationship_type.clone(), r.lag_hours.minutes())).collect();
        v.sort();
        v
    };
    assert_eq!(rel(&p.document.input), rel(&again.document.input));
    assert_eq!(p.document.input.calendar.exceptions.len(), again.document.input.calendar.exceptions.len());
    assert_eq!(p.document.activity_names, again.document.activity_names);
    assert_eq!(out.bytes, sdef::export(&p.document, None, None).unwrap().bytes, "writing twice gives the same bytes");
}

#[test]
fn export_refuses_what_sdef_cannot_carry() {
    let base = import(good()).unwrap().document;
    let refuse = |edit: &dyn Fn(&mut sam_domain::workspace::ProjectDocument), word: &str| {
        let mut doc = base.clone();
        edit(&mut doc);
        let err = sdef::export(&doc, None, None).expect_err(word);
        assert!(err.contains(word), "{err}");
        assert!(err.contains("Nothing was written"), "{err}");
    };
    refuse(&|d| d.input.activities[0].id = "ABCDEFGHIJK".into(), "ten characters");
    refuse(&|d| d.input.relationships[0].relationship_type = "SF".into(), "SF");
    refuse(&|d| d.input.activities[0].duration_hours = sam_domain::work_time::Hours::from_minutes(1000 * 480), "999");
    refuse(&|d| { d.activity_names.insert("A100".into(), "D\u{e9}g".into()); }, "ASCII");
}

#[test]
fn what_sdef_has_no_place_for_is_counted_and_never_stated_wrongly() {
    let mut doc = import(good()).unwrap().document;
    let at = |kind: &str| serde_json::json!({"kind": kind, "date": "2026-11-02 08:00"});
    doc.input.activities[0].constraints = vec![at("sam_start_on_v1"), at("sam_finish_on_or_before_v1")];
    doc.input.activities[1].constraints = vec![at("sam_start_on_or_before_v1")];
    doc.input.activities[2].activity_type = "level_of_effort".into();
    doc.input.calendar.exceptions = vec![serde_json::json!({"kind": "sam_dated_override_v1", "date": "2026-12-24", "work_intervals": [["08:00", "12:00"]]})];
    let out = sdef::export(&doc, None, None).expect("export");
    let text = String::from_utf8(out.bytes).unwrap();
    let find = |key: &str| text.lines().find(|l| l.starts_with("ACTV") && l[5..].starts_with(key)).unwrap().to_owned();
    assert_eq!((&find("A100")[51..58], &find("A100")[59..61]), ("02NOV26", "ES"), "Start On is start no earlier than");
    assert_eq!(&find("A200")[51..61], "          ", "no code says start no later than");
    assert_eq!(&find("A300")[64..65], "Y", "Level of Effort is a hammock");
    assert!(!text.contains("HOLI"), "a shorter day is no holiday");
    let r = out.report;
    assert_eq!((r.constraints_simplified, r.constraints_left_out, r.calendar_days_left_out), (1, 2, 1));
}
