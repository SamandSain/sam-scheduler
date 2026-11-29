//! UI-04: Edit Column titles and alignment, Table Font and Row,
//! Gantt text and curtain attachments and report groups are saved with the layout or report and
//! reach every place that shows them. Shared layouts carry them through the existing reviewed
//! Preview and Commit, with zero writes on a stale revision or for a Viewer. These are SAM's own
//! choices from help, to be confirmed by the interface inventory.
use sam_commands::shared_layouts::{Action, Actor, Record, Refusal, Request, Scope, Standing, apply, plan, preview};
use sam_commands::{new_document, Session};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, ColumnAlign, DateBand, TextAttachment, VisualizerCurtain,
};
use sam_domain::reports::ReportDefinition;
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new(new_document("UI4", "Layout look", "2116-01-06 08:00").unwrap()).unwrap();
    for (id, name, h) in [("A", "Alpha", 8), ("B", "Bravo", 16)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":h})).unwrap())
.unwrap();
    }
    s.schedule().unwrap();
    s
}
fn looked() -> ActivityLayout {
    let mut l = ActivityLayout { columns: vec![C::Id, C::Name, C::OriginalDurationHours], grouping: G::None, ..Default::default() };
    l.table.titles.insert(C::Name, "Task".into());
    l.table.align.insert(C::OriginalDurationHours, ColumnAlign::Right);
    l.table.row_height = Some(36);
    l.table.font_size = Some(14);
    l.migrated()
}

#[test]
fn a_saved_layout_keeps_its_table_look_and_attachments_through_the_state_round_trip() {
    let mut s = session();
    let mut l = looked();
    l.gantt.texts.push(TextAttachment { text: "Shutdown".into(), date: "2116-01-07".into(), activity: Some("B".into()), ..Default::default() });
    l.gantt.curtains.push(VisualizerCurtain { dates: DateBand { from: "2116-01-07".into(), to: None }, ..Default::default() });
    let l = l.migrated();
    s.save_activity_layout("Look", l.clone(), false).unwrap();
    let text = serde_json::to_string(s.state()).unwrap();
    let back: sam_domain::workspace::ProjectState = serde_json::from_str(&text).unwrap();
    assert_eq!(back.activity_layouts.saved["Look"], l);
    assert_eq!(back.activity_layouts.saved["Look"].version, sam_domain::layouts::LAYOUT_VERSION);
    // The view reads the same layout, so the table draws its titles, alignment, height and font.
    let report = s.activity_report_for_layout(Some(&l)).unwrap();
    assert_eq!(report.layout.column_title(C::Name), "Task");
    assert_eq!(report.layout.table.align_of(C::OriginalDurationHours), ColumnAlign::Right);
    assert_eq!(report.layout.table.row_height_points(), 36.);
    assert_eq!(report.layout.gantt.texts.len(), 1);
    // A broken attachment is refused and the saved layout stays as it was.
    let mut bad = l.clone();
    bad.gantt.texts[0].date = "next week".into();
    assert!(s.save_activity_layout("Look", bad, true).is_err());
    assert_eq!(s.state().activity_layouts.saved["Look"], l);
}

#[test]
fn column_titles_head_the_csv_and_the_report_sheet() {
    let mut s = session();
    let l = looked();
    let tmp = std::env::temp_dir().join(format!("sam-ui04-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    s.export_activity_layout_csv_for_view(&tmp, Some(&l), "").unwrap();
    let csv = std::fs::read_to_string(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!(csv.starts_with(&format!("\"Activity ID\",\"Task\",\"{}\"", C::OriginalDurationHours.label())), "{csv}");
    let mut def = ReportDefinition::new("Grouped", l);
    def.group = "Schedule / Weekly".into();
    s.save_report_definition("Weekly look", def, false).unwrap();
    let sheet = s.run_report("Weekly look").unwrap();
    assert_eq!(sheet.headings[1], "Task");
    let text = serde_json::to_string(s.state()).unwrap();
    let back: sam_domain::workspace::ProjectState = serde_json::from_str(&text).unwrap();
    assert_eq!(back.activity_layouts.reports["Weekly look"].group, "Schedule / Weekly");
    let listed = sam_domain::reports::grouped(s.report_definitions());
    assert_eq!(listed, vec![("Schedule / Weekly".to_string(), vec!["Weekly look".to_string()])]);
    let mut wrong = s.report_definitions()["Weekly look"].clone();
    wrong.group = "Schedule/Weekly".into();
    assert!(s.save_report_definition("Weekly look", wrong, true).is_err());
    assert_eq!(s.report_definitions()["Weekly look"].group, "Schedule / Weekly");
}

#[test]
fn a_shared_layout_shows_its_look_in_preview_and_writes_nothing_when_stale_or_read_only() {
    let doc = new_document("UI4", "Layout look", "2116-01-06 08:00").unwrap();
    let ed = Actor { account: "ed".into(), standing: Standing::Editor };
    let viewer = Actor { account: "vw".into(), standing: Standing::Viewer };
    let mut book: Vec<Record> = Vec::new();
    let first = Request { scope: Scope::Project, name: "Look".into(), expected_revision: 0, action: Action::Save { layout: ActivityLayout::default() } };
    let p = plan(&book, &ed, &doc, &first).unwrap();
    apply(&mut book, &p.writes);
    let request = Request { scope: Scope::Project, name: "Look".into(), expected_revision: 1, action: Action::Save { layout: looked() } };
    let p = plan(&book, &ed, &doc, &request).unwrap();
    let shown = preview("UI4", &ed, &request, &p).unwrap();
    assert!(shown.settings.iter().any(|l| l == "Column titles: Activity Name as \"Task\""), "{:?}", shown.settings);
    assert!(shown.settings.iter().any(|l| l.starts_with("Column alignment:") && l.contains("right")));
    assert!(shown.settings.iter().any(|l| l == "Row height: 36 points") && shown.settings.iter().any(|l| l == "Table font size: 14 points"));
    let before = book.clone();
    assert!(matches!(plan(&book, &viewer, &doc, &request), Err(Refusal::NotAllowed(_))));
    let stale = Request { expected_revision: 3, ..request.clone() };
    assert!(matches!(plan(&book, &ed, &doc, &stale), Err(Refusal::Stale { .. })));
    assert_eq!(book, before, "refused requests write nothing");
    // Commit plans again and must reach the identity Preview showed, then writes the look.
    let again = plan(&book, &ed, &doc, &request).unwrap();
    assert_eq!(preview("UI4", &ed, &request, &again).unwrap().preview_sha256, shown.preview_sha256);
    apply(&mut book, &again.writes);
    assert_eq!(book[0].layout, looked());
}
