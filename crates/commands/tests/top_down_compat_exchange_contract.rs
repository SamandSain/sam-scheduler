//! Estimation History through XER PROJEST both ways (the 22.12 release / 25.12 column order from ppmSchema.xml, the same in both;
//! no real file in the corpus carries PROJEST rows, so the rows here are SAM's own export and hand-edited copies of it).
//! Written for the end-of-build test run (not run when written).
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::layouts::ActivityColumn;
use sam_domain::top_down::{self, EstimateInput, FunctionPoints, Method, SavedEstimate, UnitKind};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn run(s: &mut Session, v: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, v)
}

fn op(s: &mut Session, operation: Value) -> Result<(), String> {
    run(s, json!({"command":"top_down","op":operation}))
}

/// ROOT > W1 (A1, A2), W2 (A3); resources CREW (labor) and PUMP (nonlabor), each assigned.
fn setup() -> Session {
    let mut s = Session::new(new_document("TD-X", "Top down exchange", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, parent) in [("W1", "ROOT"), ("W2", "ROOT")] {
        run(&mut s, json!({"command":"add_wbs","id":id,"name":id,"parent":parent})).unwrap();
    }
    for (id, wbs) in [("A1", "W1"), ("A2", "W1"), ("A3", "W2")] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":8})).unwrap();
    }
    run(&mut s, json!({"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"})).unwrap();
    run(&mut s, json!({"command":"add_resource","id":"PUMP","name":"Pump","resource_type":"nonlabor"})).unwrap();
    // tfR2: a resource the XML export writes needs a price (the XML import refuses a Resource without a ResourceRate, X-E2).
    for (id, amount) in [("CREW", "5"), ("PUMP", "7")] {
        run(&mut s, json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"CAD","amount":amount}})).unwrap();
    }
    for (activity, resource) in [("A1", "CREW"), ("A2", "CREW"), ("A3", "PUMP")] {
        run(&mut s, json!({"command":"add_resource_assignment","activity_id":activity,"resource_id":resource,"planned_units_hours":"8.00","remaining_units_hours":"8.00"})).unwrap();
    }
    s
}

fn prior() -> EstimateInput {
    EstimateInput { scope_wbs: "ROOT".into(), estimated_units: "400".into(), adjustment_percent: Some("50".into()), ..EstimateInput::default() }
}

fn function_point() -> EstimateInput {
    EstimateInput {
        scope_wbs: "W2".into(),
        kind: UnitKind::Nonlabor,
        resource_id: Some("PUMP".into()),
        method: Method::FunctionPoint,
        function_points: Some(FunctionPoints {
            unadjusted_count: "120".into(),
            total_degree_of_influence: "42".into(),
            average_productivity: "10".into(),
..FunctionPoints::default()
        }),
..EstimateInput::default()
    }
}

/// Two saved estimates (the first applied) and an Est Weight on W1 and A2.
fn with_history() -> Session {
    let mut s = setup();
    op(&mut s, json!({"operation":"save_estimate_as","name":"PE-400","notes":"two lines\nsecond line","input":prior(),"date":"2026-11-23 19:30"})).unwrap();
    op(&mut s, json!({"operation":"save_estimate_as","name":"FP-1","input":function_point(),"date":"2026-11-23 19:45"})).unwrap();
    op(&mut s, json!({"operation":"apply_history","id":"1","date":"2026-11-24 08:00"})).unwrap();
    op(&mut s, json!({"operation":"set_wbs_weight","id":"W1","weight":"2.5"})).unwrap();
    op(&mut s, json!({"operation":"set_activity_weight","id":"A2","weight":"3"})).unwrap();
    s
}

/// One XER table's field names and rows.
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().unwrap_or_else(|| panic!("{name} present"));
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

fn by_name(fields: &[String], row: &[String]) -> BTreeMap<String, String> {
    fields.iter().cloned().zip(row.iter().cloned()).collect()
}

fn export(s: &Session) -> String {
    String::from_utf8(sam_exchange::project_export::export(s.document(), "2026-11-24", "CAD").unwrap().bytes).unwrap()
}

fn import(text: &str, s: &Session) -> project_import::Preview {
    project_import::preview_source(text.as_bytes().to_vec(), TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap()
}

fn history(doc: &sam_domain::workspace::ProjectDocument) -> Vec<SavedEstimate> {
    top_down::read(doc).unwrap().history
}

#[test]
fn est_weight_is_a_column_of_the_activities_table_and_the_wbs_window() {
    assert_eq!(ActivityColumn::EstWeight.label(), "Est Weight");
    assert!(ActivityColumn::ALL.contains(&ActivityColumn::EstWeight));
    assert_eq!(sam_domain::compat_layout::field_of(ActivityColumn::EstWeight), Some("est_wt"));
    use sam_domain::planner_profiles::{Column, View};
    assert!(View::Wbs.columns().contains(&Column::EstWeight));
    assert_eq!(Column::EstWeight.label(), "Est Weight");
    assert!(Column::EstWeight.is_number());
    // The cell: the saved weight, 1 where none was set.
    let s = with_history();
    let mut layout = sam_domain::layouts::ActivityLayout::default();
    layout.version = sam_domain::layouts::BASE_VERSION;
    layout.columns = vec![ActivityColumn::Id, ActivityColumn::EstWeight];
    let report = s.activity_report_for_layout(Some(&layout)).unwrap();
    let weight = |id: &str| report.rows.iter().find(|r| r.activity_id == id).unwrap().cells[1].value.clone();
    assert_eq!(weight("A2").as_deref(), Some("3"));
    assert_eq!(weight("A1").as_deref(), Some("1"));
    // Top Down spreads by them: W1 takes all 350 labor units (W2 has no labor assignment), then A1 (1) and A2 (3).
    let plan = top_down::plan_estimate(s.document(), &EstimateInput { estimated_units: "350".into(), adjustment_percent: None, ..prior() }).unwrap();
    let units = |id: &str| plan.rows.iter().find(|r| r.activity_id == id).map(|r| r.units_hours.clone());
    assert_eq!(units("A1").as_deref(), Some("87.50"));
    assert_eq!(units("A2").as_deref(), Some("262.50"));
}

#[test]
fn compat_xml_carries_the_activity_est_weight_both_ways() {
    let s = with_history();
    let text = export(&s);
    let xer = sam_exchange::XerDocument::parse_as_compat_loads(text.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap().0;
    let xml = sam_exchange::compat_xml::from_xer(&xer, "TD-X").unwrap();
    let xml_text = String::from_utf8(xml.bytes.clone()).unwrap();
    assert!(xml_text.contains("<EstimatedWeight>3</EstimatedWeight>"), "A2's weight");
    let back = sam_exchange::xml_import::preview(xml.bytes, ImportContext::from_settings(&s.document().settings)).unwrap();
    let store = top_down::read(&back.document).unwrap();
    assert_eq!(store.activity_weights.get("A2").map(String::as_str), Some("3"));
    assert!(store.wbs_weights.is_empty(), "XML carries no WBS weight");
}

#[test]
fn native_xer_writes_projest_in_reference_column_order() {
    let s = with_history();
    let text = export(&s);
    let (fields, rows) = table(&text, "PROJEST");
    assert_eq!(fields, top_down::PROJEST_COLUMNS.map(str::to_owned).to_vec());
    assert_eq!(rows.len(), 2);
    let (wf, wr) = table(&text, "PROJWBS");
    let wbs_id = |code: &str| {
        let r = wr.iter().map(|r| by_name(&wf, r)).find(|r| r["wbs_short_name"] == code || (code == "ROOT" && r["proj_node_flag"] == "Y")).unwrap();
        r["wbs_id"].clone()
    };
    let (rf, rr) = table(&text, "RSRC");
    let pump = rr.iter().map(|r| by_name(&rf, r)).find(|r| r["rsrc_short_name"] == "PUMP").unwrap()["rsrc_id"].clone();
    let pe = by_name(&fields, &rows[0]);
    assert_eq!(pe["wbs_id"], wbs_id("ROOT"));
    assert_eq!((pe["applied_flag"].as_str(), pe["rsrc_type"].as_str(), pe["est_type"].as_str()), ("Y", "RT_Labor", top_down::EST_TYPE_PRIOR_EXPERIENCE));
    assert_eq!((pe["est_name"].as_str(), pe["rsrc_id"].as_str(), pe["adj_mult_pct"].as_str(), pe["est_qty"].as_str()), ("PE-400", "", "50", "400"));
    assert_eq!((pe["fp_cnt"].as_str(), pe["fp_unadj_cnt"].as_str()), ("", ""));
    assert_eq!(pe["est_date"], "2026-11-24 08:00", "the date of its last Apply");
    assert_eq!(pe["est_notes"], "two lines second line", "an XER cell holds no line break");
    let fp = by_name(&fields, &rows[1]);
    assert_eq!(fp["wbs_id"], wbs_id("W2"));
    assert_eq!((fp["applied_flag"].as_str(), fp["rsrc_type"].as_str(), fp["est_type"].as_str()), ("N", "RT_Equip", top_down::EST_TYPE_FUNCTION_POINT));
    assert_eq!(fp["rsrc_id"], pump);
    // 120 x (0.65 + 0.42) = 128.4 adjusted function points (the standard behaviour keeps 128); 128.4 / 10 = 12.84 person months x 172 h.
    assert_eq!((fp["fp_unadj_cnt"].as_str(), fp["fp_cmplx_value"].as_str(), fp["fp_cnt"].as_str()), ("120", "42", "128"));
    assert_eq!((fp["fp_prod_avg_value"].as_str(), fp["est_qty"].as_str()), ("10", "2208.48"));
    // Est Weight in both tables.
    let w1 = wr.iter().map(|r| by_name(&wf, r)).find(|r| r["wbs_short_name"] == "W1").unwrap();
    assert_eq!(w1["est_wt"], "2.5");
}

#[test]
fn projest_reads_back_into_the_estimation_history() {
    let s = with_history();
    let back = import(&export(&s), &s);
    let read = history(&back.document);
    let want = history(s.document());
    assert_eq!(read.len(), 2);
    // tfR2: a file names the root WBS after the Project ID, so an estimate on the root reads back on it.
    let root_of = |d: &sam_domain::workspace::ProjectDocument| d.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    let (read_root, want_root) = (root_of(&back.document), root_of(s.document()));
    for (r, w) in read.iter().zip(&want) {
        assert_eq!((r.name.as_str(), r.applied, r.date.as_str(), r.total_activities), (w.name.as_str(), w.applied, w.date.as_str(), w.total_activities));
        let mut input = r.input.clone();
        if input.scope_wbs == read_root { input.scope_wbs = want_root.clone(); }
        assert_eq!(input, w.input, "{}", w.name);
    }
    assert_eq!(read[0].notes, "two lines second line");
    assert_eq!(read.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["8001", "8002"], "The standard proj_est_id");
    let store = top_down::read(&back.document).unwrap();
    assert_eq!(store.wbs_weights.get("W1").map(String::as_str), Some("2.5"));
    assert_eq!(store.activity_weights.get("A2").map(String::as_str), Some("3"));
}

#[test]
fn every_release_stamp_reads_the_same_history() {
    let s = with_history();
    let text = export(&s);
    let stamp = text.lines().next().unwrap().split('\t').nth(1).unwrap().to_owned();
    let want = history(&import(&text, &s).document);
    for release in ["25.12", "22.12", "15.2", "8.2"] {
        let restamped = text.replacen(&format!("ERMHDR\t{stamp}"), &format!("ERMHDR\t{release}"), 1);
        assert_eq!(history(&import(&restamped, &s).document), want, "release {release}");
    }
}

#[test]
fn a_row_sam_cannot_hold_is_named_and_stays_in_the_source() {
    let s = with_history();
    // Edit the two PROJEST rows only (RSRC rows carry RT_ codes too).
    let text: String = export(&s)
.lines()
.map(|l| {
            if l.starts_with("%R\t8001\t") {
                l.replacen("\tRT_Labor\t", "\tRT_Mat\t", 1)
            } else if l.starts_with("%R\t8002\t") {
                l.replacen(top_down::EST_TYPE_FUNCTION_POINT, "ET_BottomUp", 1)
            } else {
                l.to_owned()
            }
        })
.collect::<Vec<_>>()
.join("\r\n");
    let back = import(&text, &s);
    assert!(history(&back.document).is_empty());
    let notes = &back.report.notes;
    assert!(notes.iter().any(|n| n.contains("PROJEST record 8001") && n.contains("RT_Mat")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("PROJEST record 8002") && n.contains("bottom-up")), "{notes:?}");
    // Any other top-down code reads by what it names.
    assert_eq!(Method::from_compat("TD_FunctionPoint"), Ok(Method::FunctionPoint));
    assert_eq!(Method::from_compat("TD_UserDefined"), Ok(Method::PriorExperience));
    assert_eq!(top_down::number_from_compat("2208.485", 2, "x"), Ok("2208.49".into()));
    assert_eq!(top_down::number_from_compat("400.0", 2, "x"), Ok("400".into()));
    assert!(top_down::number_from_compat("1E3", 2, "x").is_err());
}

#[test]
fn a_project_that_keeps_its_compat_file_leaves_its_projest_rows_and_an_older_import_keeps_them_too() {
    let s = with_history();
    let text = export(&s);
    let preview = project_import::preview(text.as_bytes().to_vec(), TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    let imported = preview.document.clone();
    assert_eq!(history(&imported).len(), 2);
    let rows = |doc: &sam_domain::workspace::ProjectDocument| {
        let out = String::from_utf8(sam_exchange::source_schedule::export(doc, None).unwrap().bytes).unwrap();
        table(&out, "PROJEST").1
    };
    let (_, file_rows) = table(&text, "PROJEST");
    assert_eq!(rows(&imported), file_rows);
    let mut older = imported.clone();
    let mut store = top_down::read(&older).unwrap();
    store.history.clear();
    top_down::write(&mut older, &store).unwrap();
    assert_eq!(rows(&older), file_rows);
}
