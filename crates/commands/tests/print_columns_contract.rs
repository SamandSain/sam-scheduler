//! The Predecessors and Successors columns, and the dates an activity does not have (28 Dec 2026, Ontario GC 7.01.07.03).
use sam_commands::{Session, new_document};
use sam_domain::layouts::{ActivityColumn as C, ActivityLayout, ActivitySort};
use serde_json::json;

fn run(s: &mut Session, v: serde_json::Value) { s.execute(serde_json::from_value(v).unwrap()).unwrap(); }

#[test]
fn ids_of_the_neighbours_and_no_dates_an_activity_does_not_have() {
    let mut s = Session::new(new_document("P", "Culvert", "2027-02-01 08:00").unwrap()).unwrap();
    for (id, hours, kind) in [("START", 0, "start_milestone"), ("A", 40, "task_dependent"), ("B", 40, "task_dependent"), ("DONE", 0, "finish_milestone")] {
        run(&mut s, json!({"command": "upsert_activity_precise", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours, "activity_type": kind}));
    }
    for (a, b, kind) in [("START", "A", "FS"), ("A", "B", "SS"), ("B", "DONE", "FS"), ("A", "DONE", "FS")] {
        run(&mut s, json!({"command": "add_relationship", "predecessor": a, "successor": b, "relationship_type": kind, "lag_hours": 0}));
    }
    s.schedule().unwrap();
    let columns = vec![C::Id, C::Predecessors, C::Successors, C::Start, C::Finish, C::LateStart, C::LateFinish];
    let show = |s: &Session, sort: Option<C>| {
        let layout = ActivityLayout { columns: columns.clone(), sort: sort.map(|field| ActivitySort { field, descending: false, custom: None }), ..ActivityLayout::default() };
        let report = s.activity_report_for_view(Some(&layout), "").unwrap();
        report.rows.iter().map(|r| r.cells.iter().map(|c| c.value.clone().unwrap_or_default().chars().take(10).collect::<String>()).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    let rows = show(&s, None);
    let row = |rows: &[Vec<String>], id: &str| rows.iter().find(|r| r[0] == id).unwrap()[1..].to_vec();
    assert_eq!(row(&rows, "B")[..2], ["A SS", "DONE"]);
    assert_eq!(row(&rows, "DONE")[..2], ["A, B", ""]);
    assert_eq!(row(&rows, "START")[2..], ["2027-02-01", "", "2027-02-01", ""]);
    assert_eq!(row(&rows, "DONE")[2..], ["", "2027-02-05", "", "2027-02-05"]);
    // Sorting by Start still knows when the finish milestone falls.
    assert_eq!(show(&s, Some(C::Start)).last().unwrap()[0], "DONE");
    // Finished work keeps its actual dates and has no late ones.
    run(&mut s, json!({"command": "activity_progress", "id": "START", "status": "completed", "actual_start": "2027-02-01 08:00", "actual_finish": "2027-02-01 08:00", "remaining_duration_hours": 0}));
    s.schedule().unwrap();
    assert_eq!(row(&show(&s, None), "START")[2..], ["2027-02-01", "", "", ""]);
}
