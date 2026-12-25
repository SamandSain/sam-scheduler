//! Schedule Health's engine report (`sam_commands::schedule_health::report::Report`) as the window's [`View`], and the
//! window's calls into the engine: run, mark, unmark, export. The report already carries the screens' exact words; this
//! only lays them out the way the frames do (design\0.4 Main, HS-CPT, HS-CPLI, HS-NOBASE).
use crate::app::App;
use crate::schedule_health_ui::{CheckLine, Detail, Figure, HealthExport, Item, ReviewLine, State, Tone, View};
use sam_commands::schedule_health::{report::{self as r, Report}, said};
use std::path::Path;

/// "NYPS-U04" -> a name Windows takes for a file.
pub(crate) fn file_safe(text: &str) -> String {
    text.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect::<String>().trim().to_owned()
}

/// The project's saved Check Schedule settings, as the Check Schedule window reads them (a shared project's are its
/// defaults: a shared project keeps none).
fn settings(app: &App) -> Result<sam_domain::check_schedule::Settings, String> {
    let s = app.session.as_ref().ok_or("Open a project to check its schedule.")?;
    let project = s.document().input.project.id.clone();
    let fallback = s.state().check_schedule.clone().unwrap_or_default();
    let saved = if app.lan.active() || crate::app::in_tryout() { None } else { app.store.as_ref().ok_or("No workspace is open")?.check_schedule_settings(&project)? };
    Ok(saved.map(|(s, _)| s).unwrap_or(fallback))
}

/// The report of the open project now.
pub(crate) fn report(app: &App) -> Result<Report, String> {
    let session = app.session.as_ref().ok_or("Open a project to check its schedule.")?;
    let settings = settings(app)?;
    // The deliberate marks are the team's on a shared project (the server's records), the workspace's files otherwise.
    let records = app.record_store()?;
    sam_commands::schedule_health::run_with(session, &settings, Some(&records))
}

/// Runs the checks and builds what the window shows.
pub(crate) fn build(app: &App) -> Result<View, String> {
    report(app).map(|r| view(&r))
}

/// The frame's layout of a report.
pub(crate) fn view(rep: &Report) -> View {
    let p = &rep.project;
    let not_counted_words = rep.summary.not_counted_text.split_once(' ').map(|(_, w)| w.to_owned()).unwrap_or_default();
    let checks = rep
.checks
.iter()
.map(|c| CheckLine {
            number: c.number as u8,
            name: c.name.clone(),
            what: c.what_counted.clone(),
            counted: said::value(&c.counted_text),
            result: c.result_text.clone(),
            target: said::value(&c.target_text),
            state: Some(match c.state {
                r::State::Pass => State::Pass,
                r::State::Fail => State::Fail,
                r::State::NotCounted => State::NotCounted(c.state_text.clone()),
            }),
        })
.collect();
    let details = rep.checks.iter().map(|c| detail(rep, c)).collect();
    let review = rep.review_items.iter().map(|i| ReviewLine { text: i.title.clone(), count: i.count_text.clone() }).collect();
    let mut deliberate = Vec::new();
    if !rep.deliberate_line.is_empty() {
        deliberate.push(rep.deliberate_line.clone());
    }
    for d in rep.deliberate.iter().filter(|d| matches!(d.status, r::MarkStatus::NoLongerFailing)) {
        deliberate.push(format!("No longer failing, still marked: {} ({}). Remove Mark takes it back.", subject_words(&d.mark.subject), d.mark.reason));
    }
    View {
        project_id: p.id.clone(),
        title: format!("{} {}", p.id, p.name).trim().to_owned(),
        line: format!(
            "Data date {} · {} activities, {} relationships · calculated by SAM now · thresholds and targets from {}",
            p.data_date_text, p.activities, p.relationships, rep.settings.source
),
        pass: rep.summary.pass,
        fail: rep.summary.fail,
        not_counted: rep.summary.not_counted,
        not_counted_words,
        summary: rep.summary.line.clone(),
        fix_first: said::fix_first(&rep.fix_first),
        checks,
        details,
        review,
        deliberate,
    }
}

fn subject_words(s: &r::MarkSubject) -> String {
    match s {
        r::MarkSubject::Activity { activity } => activity.clone(),
        r::MarkSubject::Relationship { predecessor, successor, relationship_type } => format!("{predecessor} to {successor} ({relationship_type})"),
    }
}

fn reason(d: &Option<r::DeliberateNote>) -> Option<String> {
    d.as_ref().map(|d| d.reason.clone())
}

fn detail(rep: &Report, c: &r::Check) -> Detail {
    let not_counted = c.not_counted_reason.as_ref().map(|why| format!(" Not counted: {why}.")).unwrap_or_default();
    match c.number {
        12 => {
            let t = &rep.critical_path_test;
            let items = t
.rows
.iter()
.map(|row| {
                    let bad = row.is_break;
                    let name = match &row.note {
                        Some(note) => format!("{} ({note})", row.name),
                        None => row.name.clone(),
                    };
                    let moved_tone = if bad { Tone::Bad } else if row.moved_fully { Tone::Good } else { Tone::Plain };
                    Item {
                        cells: vec![
                            (row.id.clone(), if bad { Tone::Bad } else { Tone::Plain }),
                            (name, if bad { Tone::Bad } else { Tone::Plain }),
                            (row.finish_before_text.clone(), Tone::Plain),
                            (row.moved_text.clone(), moved_tone),
                        ],
                        go_to: Some(row.id.clone()),
                        label: format!("{} {}", row.id, row.name),
                        subject: String::new(),
                        deliberate: None,
                    }
                })
.collect();
            Detail {
                heading: said::detail_headline(12, &t.headline),
                meaning: format!("{}{not_counted}", t.explanation),
                fix_heading: "How to fix".into(),
                fix: t.how_to_fix.clone(),
                heads: vec!["Activity".into(), "Activity name".into(), "Finish before".into(), "Moved by".into()],
                shares: vec![72., 260., 96., 80.],
                items,
                caption: t.rows_note.clone(),
                figures: vec![],
                figures_note: String::new(),
            }
        }
        13 => {
            let x = &rep.critical_path_length_index;
            let mut figures = vec![];
            if x.not_counted_reason.is_none() {
                let days = |d: Option<f64>, signed: bool| d.map(|d| if signed && d > 0. { format!("+{}d", trim(d)) } else { format!("{}d", trim(d)) }).unwrap_or_default();
                figures = vec![
                    Figure { label: "Path length".into(), value: days(x.path_length_days, false), note: said::from_to(&x.from_to_text), tone: Tone::Plain },
                    Figure { label: "Float to the target".into(), value: days(x.float_days, true), note: said::item(&x.float_note), tone: Tone::Plain },
                    Figure {
                        label: "Index".into(),
                        value: x.index_text.clone(),
                        note: x.sum_text.clone(),
                        tone: match x.passed {
                            Some(true) => Tone::Good,
                            Some(false) => Tone::Bad,
                            None => Tone::Plain,
                        },
                    },
                ];
            }
            Detail {
                heading: said::detail_headline(13, &x.headline),
                meaning: format!("{}{not_counted}", x.explanation),
                fix_heading: "How to fix (when it fails)".into(),
                fix: x.how_to_fix.clone(),
                figures,
                figures_note: x.footnote.clone(),
..Default::default()
            }
        }
        _ if c.item_unit == "relationships" => Detail {
            heading: said::headline(c),
            meaning: format!("{}{not_counted}", c.means),
            fix_heading: "How to fix".into(),
            fix: c.how_to_fix.clone(),
            heads: ["Pred.", "Predecessor name", "Succ.", "Successor name", "Type", "Lag"].map(String::from).to_vec(),
            shares: vec![72., 170., 72., 170., 40., 52.],
            items: c
.relationships
.iter()
.map(|x| Item {
                    cells: vec![
                        (x.predecessor.clone(), Tone::Plain),
                        (x.predecessor_name.clone(), Tone::Plain),
                        (x.successor.clone(), Tone::Plain),
                        (x.successor_name.clone(), Tone::Plain),
                        (x.relationship_type.clone(), Tone::Plain),
                        (x.lag.clone(), if x.deliberate.is_some() { Tone::Quiet } else { Tone::Plain }),
                    ],
                    go_to: Some(x.successor.clone()),
                    label: format!("{} {} to {} {}, {} {}", x.predecessor, x.predecessor_name, x.successor, x.successor_name, x.relationship_type, x.lag),
                    subject: format!("{}>{}:{}", x.predecessor, x.successor, x.relationship_type),
                    deliberate: reason(&x.deliberate),
                })
.collect(),
            caption: said::items_note(&c.items_note, false),
..Default::default()
        },
        _ => Detail {
            heading: said::headline(c),
            meaning: format!("{}{not_counted}", c.means),
            fix_heading: "How to fix".into(),
            fix: c.how_to_fix.clone(),
            heads: if c.activities.is_empty() { vec![] } else { ["Activity", "Activity name", "Value"].map(String::from).to_vec() },
            shares: vec![72., 280., 150.],
            items: c
.activities
.iter()
.map(|a| Item {
                    cells: vec![(a.id.clone(), Tone::Plain), (a.name.clone(), Tone::Plain), (a.value.clone(), if a.deliberate.is_some() { Tone::Quiet } else { Tone::Plain })],
                    go_to: Some(a.id.clone()),
                    label: format!("{} {} · {}", a.id, a.name, a.value),
                    subject: a.id.clone(),
                    deliberate: reason(&a.deliberate),
                })
.collect(),
            caption: said::items_note(&c.items_note, false),
..Default::default()
        },
    }
}

/// "212", "2.5".
fn trim(d: f64) -> String {
    if (d - d.round()).abs() < 0.005 { format!("{:.0}", d.round()) } else { format!("{d:.2}") }
}

/// The mark's subject from the window's key: an activity ID, or "PRED>SUCC:TYPE".
fn subject(key: &str) -> r::MarkSubject {
    match key.split_once('>') {
        Some((pred, rest)) => {
            let (succ, kind) = rest.rsplit_once(':').unwrap_or((rest, "FS"));
            r::MarkSubject::Relationship { predecessor: pred.to_owned(), successor: succ.to_owned(), relationship_type: kind.to_owned() }
        }
        None => r::MarkSubject::Activity { activity: key.to_owned() },
    }
}

pub(crate) fn mark(app: &App, project: &str, check: u8, key: &str, why: &str) -> Result<(), String> {
    sam_commands::schedule_health::marks::mark_in(&app.record_store()?, project, check as u32, subject(key), why)
}

pub(crate) fn unmark(app: &App, project: &str, check: u8, key: &str) -> Result<(), String> {
    sam_commands::schedule_health::marks::unmark_in(&app.record_store()?, project, check as u32, &subject(key))
}

/// Export Schedule Health's Save: the report run now, written in the chosen format with the chosen contents.
pub(crate) fn export(app: &App, window: &HealthExport, path: &Path) -> Result<(), String> {
    use crate::schedule_health_ui::Format;
    let rep = report(app)?;
    let contents = r::Contents { items: window.items, how_to_fix: window.fixes, review_and_deliberate: window.review };
    let format = match window.format {
        Format::Html => r::ExportFormat::Html,
        Format::Xlsx => r::ExportFormat::Xlsx,
        Format::Pdf => r::ExportFormat::Pdf,
        Format::Json => r::ExportFormat::Json,
    };
    let bytes = sam_commands::schedule_health::export::to_bytes(&rep, format, &contents)?;
    crate::files::write_new(path, &bytes)
}
