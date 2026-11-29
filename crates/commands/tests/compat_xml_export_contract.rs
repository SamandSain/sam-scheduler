//! APIBusinessObjects, the V25.12 namespace), checked against the 25.12 release's own XML.
//!
//! The 25.12.0.54843 release's XER and XML exports of the same scheduled project (one database, so the
//! ObjectIds agree) for f-lp1-noloe-compat-questions5-q5-gfs-inside (XER 74AD548E..., XML 8E44380C...),
//! f-lp1-nomand-compat-a reference case-a reference case (8904B1AF..., BCAD625C...: part-hour durations),
//! compat-questions8.q8-alap-lag-zero (908F1BD4..., 71272302...: an activity started at the Data Date)
//! and x12-del-separators-03 (4875FEEE..., 291B27AC...: Global calendars), and the input of
//! compat-questions8.q8-alap-lag-zero (6CB4489D...). The input of q5-gfs-inside is in fixtures/xer-compat-layout.
use sam_commands::Session;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use std::collections::BTreeMap;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("fixtures/compat-xml-25.12/", $name))
    };
}

const CASES: &[(&str, &[u8], &[u8])] = &[
    ("f-lp1-noloe-compat-questions5-q5-gfs-inside", fixture!("f-lp1-noloe-compat-questions5-q5-gfs-inside.compat-25.12.xer"), fixture!("f-lp1-noloe-compat-questions5-q5-gfs-inside.compat-25.12.xml")),
    ("f-lp1-nomand-compat-gen2-20261110-gen2-03", fixture!("f-lp1-nomand-compat-gen2-20261110-gen2-03.compat-25.12.xer"), fixture!("f-lp1-nomand-compat-gen2-20261110-gen2-03.compat-25.12.xml")),
    ("compat-questions8.q8-alap-lag-zero", fixture!("compat-questions8.q8-alap-lag-zero.compat-25.12.xer"), fixture!("compat-questions8.q8-alap-lag-zero.compat-25.12.xml")),
    ("x12-del-separators-03", fixture!("x12-del-separators-03.compat-25.12.xer"), fixture!("x12-del-separators-03.compat-25.12.xml")),
];

/// One element with child elements: its path, its own fields in file order and its position.
#[derive(Debug, Clone)]
struct Object {
    path: String,
    attr: String,
    fields: Vec<(String, String)>,
}

impl Object {
    fn get(&self, field: &str) -> &str {
        self.fields.iter().find(|(f, _)| f == field).map_or("", |(_, v)| v.as_str())
    }
}

/// A reader for the standard one-element-per-line XML: every element with children is an Object, every
/// other element a field (`<nil>` for xsi:nil, CDATA and entities read as text).
fn objects(bytes: &[u8]) -> Vec<Object> {
    let text = std::str::from_utf8(bytes).unwrap();
    let mut stack: Vec<Object> = vec![];
    let mut done = vec![];
    for line in text.split('\n').map(|l| l.trim_end_matches('\r').trim()) {
        if line.is_empty() || line.starts_with("<?xml") {
            continue;
        }
        if let Some(name) = line.strip_prefix("</") {
            let name = name.trim_end_matches('>');
            let object = stack.pop().unwrap_or_else(|| panic!("unbalanced {name}"));
            assert!(object.path.ends_with(&format!("/{name}")), "unbalanced {name}");
            done.push(object);
            continue;
        }
        let inner = line.strip_prefix('<').unwrap();
        let name: String = inner.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let value = if inner.ends_with(" xsi:nil=\"true\" />") {
            Some("<nil>".to_owned())
        } else if inner.ends_with(" />") || inner.ends_with("/>") {
            Some(String::new())
        } else if let Some(open) = inner.find('>').filter(|i| inner[i + 1..].contains("</")) {
            let body = &inner[open + 1..inner.rfind("</").unwrap()];
            let body = body.strip_prefix("<![CDATA[").and_then(|b| b.strip_suffix("]]>")).map(str::to_owned)
.unwrap_or_else(|| body.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
            Some(body)
        } else {
            None
        };
        match value {
            Some(v) => stack.last_mut().unwrap().fields.push((name, v)),
            None => {
                let parent = stack.last().map_or(String::new(), |o| o.path.clone());
                let attr = inner[name.len()..].trim_end_matches('>').trim().to_owned();
                stack.push(Object { path: format!("{parent}/{name}"), attr, fields: vec![] });
            }
        }
    }
    assert!(stack.is_empty());
    done
}

/// Objects keyed by path and identity: ObjectId where there is one, else the attribute and the
/// position among same-path objects (work weeks, exceptions and work times come in a fixed order).
fn keyed(objects: &[Object]) -> BTreeMap<(String, String), Object> {
    let mut count = BTreeMap::<String, usize>::new();
    let mut out = BTreeMap::new();
    for o in objects {
        let id = o.get("ObjectId");
        let key = if id.is_empty() {
            let n = count.entry(o.path.clone()).or_default();
            *n += 1;
            format!("{}#{n}", o.attr)
        } else {
            id.to_owned()
        };
        out.insert((o.path.clone(), key), o.clone());
    }
    out
}

fn parse_xer(bytes: &[u8]) -> XerDocument {
    XerDocument::parse_as_compat_loads(bytes.to_vec(), TextEncoding::Windows1252).unwrap_or_else(|e| panic!("{e}")).0
}

fn project_code(xer: &XerDocument) -> String {
    let p = xer.table("PROJECT").unwrap();
    p.rows[0][p.field("proj_short_name").unwrap()].clone()
}

/// The standard XML rules: The standard XER of each case, written by SAM's XML writer, is the standard XML object for
/// object and field for field (names, order and text). The only allowed differences are what the standard
/// database makes (the Project GUID it issues on import, the seconds of DateAdded) and the last of
/// 15 digits of Duration % Complete where the standard floating-point path differs (17 of 5,474 activities
/// in the 204 development pairs, in Duration % and Percent Complete; none in these four).
#[test]
fn reference_own_xer_gives_reference_xml() {
    for (case, xer, xml) in CASES {
        let xml_buf = sam_exchange::xml_namespace::expand_bytes(xml);
        let xml: &[u8] = &xml_buf;
        let (differences, last_digit) = rule_differences(case, xer, xml);
        assert!(differences.is_empty() && last_digit == 0, "{last_digit} last-digit values; {}", differences.join("\n"));
    }
}

/// The comparison of `reference_own_xer_gives_reference_xml`: differences, and the count of Duration % and
/// Percent Complete values that differ only in the 15th significant digit.
fn rule_differences(case: &str, xer: &[u8], xml: &[u8]) -> (Vec<String>, usize) {
    let document = parse_xer(xer);
    let written = sam_exchange::compat_xml::from_xer(&document, &project_code(&document)).unwrap_or_else(|e| panic!("{case}: {e}"));
    let ours = objects(&written.bytes);
    let theirs = objects(xml);
    let order = |o: &[Object]| o.iter().filter(|x| x.path.matches('/').count() == 2).map(|x| x.path.clone()).collect::<Vec<_>>();
    assert_eq!(order(&ours), order(&theirs), "{case}: top-level elements");
    let (ours, theirs) = (keyed(&ours), keyed(&theirs));
    assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{case}: objects");
    let mut differences = vec![];
    let mut last_digit = 0;
    for (key, compat) in &theirs {
        let sam = &ours[key];
        let names = |o: &Object| o.fields.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>();
        assert_eq!(names(sam), names(compat), "{case} {key:?}: field order");
        for ((field, mine), (_, want)) in sam.fields.iter().zip(&compat.fields) {
            let allowed = match (key.0.as_str(), field.as_str()) {
                ("/APIBusinessObjects/Project", "GUID") => true,
                ("/APIBusinessObjects/Project", "DateAdded") => mine.get(..16) == want.get(..16),
                _ => false,
            };
            if mine == want || allowed {
                continue;
            }
            let close = |a: &str, b: &str| a.parse::<f64>().ok().zip(b.parse::<f64>().ok()).is_some_and(|(x, y)| (x - y).abs() <= 1.1e-14 * x.abs().max(1e-300));
            if matches!(field.as_str(), "DurationPercentComplete" | "PercentComplete") && close(mine, want) {
                last_digit += 1;
            } else {
                differences.push(format!("{case} {key:?} {field}: The standard behaviour {want:?}, SAM {mine:?}"));
            }
        }
    }
    let text = std::str::from_utf8(&written.bytes).unwrap();
    assert!(text.starts_with(&format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<APIBusinessObjects xmlns=\"{}\"", sam_exchange::xml_namespace::namespace("25.12"))));
    assert!(text.ends_with("</APIBusinessObjects>") && !text.contains("\r\r") && text.matches('\n').count() == text.matches("\r\n").count());
    (differences, last_digit)
}

/// The same check over every development pair a list names (opt-in: `SAM_COMPAT_XML_PAIRS` is a JSON
#[test]
fn reference_own_xer_gives_reference_xml_on_a_listed_corpus() {
    let Ok(list) = std::env::var("SAM_COMPAT_XML_PAIRS") else { return };
    let rows: Vec<Vec<String>> = serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
    let mut all = vec![];
    let mut last_digit = 0;
    for row in &rows {
        let xml = if row[3].starts_with("D:") { row[3].clone() } else { format!("D:/REA/Source Rust/evidence/{}", row[3]) };
        let (differences, digits) = rule_differences(&row[0], &std::fs::read(&row[2]).unwrap(), &std::fs::read(&xml).unwrap());
        all.extend(differences);
        last_digit += digits;
    }
    eprintln!("{} pairs; {} differences; {last_digit} values differ in the 15th digit only", rows.len(), all.len());
    assert!(all.is_empty(), "{}", all.join("\n"));
}

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// The S3 route: a project imported from XER (not from XML), scheduled, then exported as XML.
/// SAM wrote nothing before (it refused every project that did not come from XML). The input's
/// own IDs stand where renumbered on import, so objects are keyed by Activity ID, WBS code path,
/// the two Activity IDs and type of a relationship, and calendar name, and ObjectId references,
/// GUIDs, who and when the project was added and the currency's name (the standard database record) are
/// not compared; every other field must be the standard.
#[test]
fn a_scheduled_xer_project_exports_reference_xml() {
    // Compared with the 25.12 release's own XML: the run behaves as the 25.12 release whatever the files' stamps say.
    sam_domain::compat_version::set_release_override(Some(sam_domain::compat_version::P25_12));
    let inputs: &[(&str, &[u8], &[u8])] = &[
        ("f-lp1-noloe-compat-questions5-q5-gfs-inside", include_bytes!("fixtures/xer-compat-layout/f-lp1-noloe-compat-questions5-q5-gfs-inside.input.xer"), CASES[0].2),
        ("compat-questions8.q8-alap-lag-zero", fixture!("compat-questions8.q8-alap-lag-zero.input.xer"), CASES[2].2),
    ];
    for (case, input, compat) in inputs {
        let preview = project_import::preview_source(input.to_vec(), TextEncoding::Windows1252, context()).unwrap();
        let mut session = Session::new(preview.document).unwrap();
        assert!(!session.came_from_xml());
        session.schedule().unwrap_or_else(|e| panic!("{case}: {e}"));
        let export = session.export_xml_bytes().unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(export.report.profile, sam_exchange::compat_xml::PROFILE);
        let business = |objects: Vec<Object>| -> BTreeMap<(String, String), Object> {
            let ids: BTreeMap<String, String> = objects.iter().filter(|o| o.path.ends_with("/Activity")).map(|o| (o.get("ObjectId").to_owned(), o.get("Id").to_owned())).collect();
            let wbs: BTreeMap<String, (String, String)> = objects.iter().filter(|o| o.path.ends_with("/WBS"))
.map(|o| (o.get("ObjectId").to_owned(), (o.get("ParentObjectId").to_owned(), o.get("Code").to_owned()))).collect();
            let path = |mut id: String| {
                let mut parts = vec![];
                while let Some((parent, code)) = wbs.get(&id) {
                    parts.push(code.clone());
                    id = parent.clone();
                }
                parts.reverse();
                parts.join(".")
            };
            let mut count = BTreeMap::<String, usize>::new();
            let mut out = BTreeMap::new();
            for o in objects {
                let key = match o.path.rsplit('/').next().unwrap() {
                    "Activity" => o.get("Id").to_owned(),
                    "WBS" => path(o.get("ObjectId").to_owned()),
                    "Relationship" => format!("{}>{}|{}", ids[o.get("PredecessorActivityObjectId")], ids[o.get("SuccessorActivityObjectId")], o.get("Type")),
                    "Calendar" => o.get("Name").to_owned(),
                    _ => {
                        let n = count.entry(o.path.clone()).or_default();
                        *n += 1;
                        n.to_string()
                    }
                };
                out.insert((o.path.clone(), key), o);
            }
            out
        };
        let (ours, theirs) = (business(objects(&export.bytes)), business(objects(compat)));
        assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{case}: objects");
        let mut differences = vec![];
        for (key, compat) in &theirs {
            let sam = &ours[key];
            let names = |o: &Object| o.fields.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>();
            assert_eq!(names(sam), names(compat), "{case} {key:?}: field order");
            for ((field, mine), (_, want)) in sam.fields.iter().zip(&compat.fields) {
                // matches the file's currency to its database's record by Id and writes that record's
                // name ("Dollar" where the q5-gfs-inside input says "US Dollar"; the standard XER export too).
                let database = key.0.ends_with("/Currency") && field == "Name";
                let identity = database || field.ends_with("ObjectId") || matches!(field.as_str(), "GUID" | "DateAdded" | "AddedBy");
                if mine != want && !identity {
                    differences.push(format!("{case} {key:?} {field}: The standard behaviour {want:?}, SAM {mine:?}"));
                }
            }
        }
        assert!(differences.is_empty(), "{} differences from the 25.12 release:\n{}", differences.len(), differences.join("\n"));
    }
}

/// Tables no captured XML carries (here RLF1.xer's resources and assignments) are named, not guessed.
#[test]
fn the_xml_writer_names_what_it_leaves_out() {
    let document = parse_xer(include_bytes!("fixtures/check-schedule/RLF1.xer"));
    let written = sam_exchange::compat_xml::from_xer(&document, &project_code(&document)).unwrap();
    assert!(written.not_written.iter().any(|n| n.starts_with("TASKRSRC: ")), "{:?}", written.not_written);
    assert!(written.not_written.iter().any(|n| n.starts_with("RSRC: ")), "{:?}", written.not_written);
}
