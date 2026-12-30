//! A piece that a company adds to its own version of SAM: it reads the project, its pages come out in every form, its file as it is, and a
//! list that would not work says why.
use sam_commands::own::{Given, Makes, Own, Piece};
use sam_commands::report_page::{Align, Cell, Column, Page, Paper, Row};
use sam_commands::schedule_reports::Output;
use sam_commands::{Session, new_document};
use serde_json::json;

fn monthly(given: &Given) -> Result<Vec<Page>, String> {
    let mut page = Page::new("Monthly Report", &given.state.document.name, &given.printed);
    page.table.columns = ["Activity", "Finish"].map(|title| Column { title: title.into(), share: 1., align: Align::Left, ticks: vec![] }).to_vec();
    page.table.rows = given.activities()?.into_iter().map(|a| Row::Cells { cells: vec![Cell::Text(a.name), Cell::Date(a.finish)] }).collect();
    Ok(vec![page])
}
fn ledger(given: &Given) -> Result<Vec<u8>, String> {
    Ok(given.activities()?.iter().map(|a| format!("{};{};{}\n", a.id, a.start, a.finish)).collect::<String>().into_bytes())
}
const MONTHLY: Piece = Piece { id: "maple-monthly", name: "Monthly Report", about: "For the board", makes: Makes::Report(monthly) };
const LEDGER: Piece = Piece { id: "maple-ledger", name: "Ledger", about: "For accounting", makes: Makes::File { extension: "csv", make: ledger } };
const MAPLE: Own = Own { company: "Maple Ridge Homes", pieces: &[MONTHLY, LEDGER] };

fn project(scheduled: bool) -> Session {
    let mut s = Session::new(new_document("INV", "Invented", "2027-05-03 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 8), ("B", 16)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s.execute(serde_json::from_value(json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0})).unwrap()).unwrap();
    if scheduled { s.schedule().unwrap(); }
    s
}

#[test]
fn a_report_comes_out_in_every_form_and_a_file_as_it_is() {
    let s = project(true);
    let given = Given::new(s.state(), None, None);
    let made = |id: &str, output| MAPLE.find(id).unwrap().bytes(&given, output, Paper::default()).unwrap();
    assert!(made("maple-monthly", Output::Pdf).starts_with(b"%PDF"));
    assert!(made("maple-monthly", Output::Excel).starts_with(b"PK"));
    let page = String::from_utf8(made("maple-monthly", Output::Html)).unwrap();
    assert!(page.contains("Monthly Report") && page.contains("Work B"), "{page}");
    let pages: serde_json::Value = serde_json::from_slice(&made("maple-monthly", Output::Json)).unwrap();
    assert_eq!(pages[0]["table"]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(String::from_utf8(made("maple-ledger", Output::Json)).unwrap(), "A;2027-05-03;2027-05-03\nB;2027-05-04;2027-05-05\n");
}

#[test]
fn a_project_that_is_not_scheduled_says_so() {
    let s = project(false);
    let refused = MAPLE.find("maple-monthly").unwrap().bytes(&Given::new(s.state(), None, None), Output::Pdf, Paper::default()).unwrap_err();
    assert!(refused.contains("Schedule it"), "{refused}");
}

#[test]
fn a_list_that_would_not_work_says_why() {
    assert_eq!(MAPLE.problem(), None);
    assert_eq!(Own { company: "", pieces: &[] }.problem(), None);
    const TWICE: &[Piece] = &[LEDGER, LEDGER];
    const TAKEN: &[Piece] = &[Piece { id: "milestones", ..LEDGER }];
    const SPACED: &[Piece] = &[Piece { id: "Maple Ledger", ..LEDGER }];
    for (own, says) in [(Own { company: "", pieces: MAPLE.pieces }, "no company"), (Own { company: "M", pieces: TWICE }, "twice"), (Own { company: "M", pieces: TAKEN }, "SAM's own"), (Own { company: "M", pieces: SPACED }, "small letters")] {
        assert!(own.problem().is_some_and(|text| text.contains(says)), "{says}: {:?}", own.problem());
    }
}
