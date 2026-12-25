//! Schedule Health and Time Impact Analysis as printed pages (plan 0.4, shared decisions): the reports' own words laid
//! into [`crate::report_page::Page`]s, so their PDFs come from the one report page writer, the same pages the
//! Submission Pack carries. Nothing here reads a project; it only arranges a finished report.
use crate::report_page::{Align, Cell, Column, Figure, Page, Row, Table, Tone};
use crate::schedule_health::{report::{self as health, Contents}, said};
use crate::time_impact::report as tia;
use sam_lang::{told, tr, trs};

/// Today as the footer prints it ("04-May-27").
pub fn printed_today() -> String {
    chrono::Local::now().format("%d-%b-%y").to_string()
}

fn col(title: &str, share: f32) -> Column {
    Column { title: tr(title).into(), share, align: Align::Left, ticks: vec![] }
}

fn text(t: &str) -> Cell {
    if t.is_empty() { Cell::Empty } else { Cell::Text(t.into()) }
}

/// A cell that holds SAM's own words, not a name.
fn sams(t: &str) -> Cell {
    text(&told(t))
}

/// "A1000 to A1010": two names people gave, with SAM's word between them.
fn from_to(from: &str, to: &str) -> String {
    format!("{from} {} {to}", tr("to"))
}

fn mark(t: &str, tone: Tone) -> Cell {
    Cell::Mark { text: t.into(), tone }
}

/// Schedule Health: the summary and the 14 on the first page, then each failed check with its items and how to fix it,
/// then the review items and the deliberate marks, as the contents switches ask.
pub fn health_pages(r: &health::Report, contents: Contents) -> Vec<Page> {
    let printed = printed_today();
    let project_line = format!("{} · {}", r.project.name, r.project.id);
    let mut first = Page::new("Schedule Health", &project_line, &printed);
    first.meta = vec![
        trs(format!("Data date {}", r.project.data_date_text)),
        trs(format!("{} activities, {} relationships", r.project.activities, r.project.relationships)),
        trs(format!("Thresholds and targets from {}", r.settings.source)),
        format!("{} {}", r.calculated.by, r.calculated.sam_version),
    ];
    first.figures = vec![
        Figure { label: tr("Pass").into(), value: r.summary.pass.to_string(), note: None, tone: Tone::Green },
        Figure { label: tr("Fail").into(), value: r.summary.fail.to_string(), note: None, tone: if r.summary.fail > 0 { Tone::Red } else { Tone::Plain } },
        Figure { label: tr("Result").into(), value: trs(r.summary.line.clone()), note: (!r.summary.not_counted_text.is_empty()).then(|| trs(r.summary.not_counted_text.clone())), tone: Tone::Plain },
    ];
    if !r.fix_first.text.is_empty() {
        first.notes.push(said::fix_first(&r.fix_first));
    }
    first.table = Table {
        columns: vec![col("No.", 0.5), col("Check", 2.2), col("What is counted", 4.0), col("Counted", 1.3), col("Result", 0.9), col("Target", 1.3), col("", 1.2)],
        rows: r
.checks
.iter()
.map(|c| {
                let tone = match c.state {
                    health::State::Pass => Tone::Green,
                    health::State::Fail => Tone::Red,
                    health::State::NotCounted => Tone::Plain,
                };
                Row::Cells {
                    cells: vec![
                        Cell::Number(c.number.to_string()),
                        sams(&c.name),
                        text(&said::counted(c)),
                        text(&said::value(&c.counted_text)),
                        text(&said::value(&c.result_text)),
                        text(&said::value(&c.target_text)),
                        mark(tr(&c.state_text), tone),
                    ],
                }
            })
.collect(),
    };
    let mut pages = vec![first];
    for c in r.checks.iter().filter(|c| matches!(c.state, health::State::Fail)) {
        let mut page = Page::new(&said::headline(c), &project_line, &printed);
        page.meta = vec![trs(format!("Data date {}", r.project.data_date_text))];
        match c.number {
            12 => {
                let t = &r.critical_path_test;
                page.notes.push(told(&t.explanation).into());
                if contents.how_to_fix {
                    page.notes.push(trs(format!("How to fix: {}", told(&t.how_to_fix))));
                }
                if contents.items {
                    page.table = Table {
                        columns: vec![col("Activity", 1.0), col("Activity name", 4.0), col("Finish before", 1.4), col("Moved by", 1.2)],
                        rows: t
.rows
.iter()
.map(|row| {
                                let tone = if row.is_break { Tone::Red } else if row.moved_fully { Tone::Green } else { Tone::Plain };
                                let name = match &row.note {
                                    Some(n) => format!("{} ({})", row.name, told(n.as_str())),
                                    None => row.name.clone(),
                                };
                                Row::Cells { cells: vec![text(&row.id), text(&name), Cell::Date(sam_lang::day(row.finish_before_text.clone())), mark(&row.moved_text, tone)] }
                            })
.collect(),
                    };
                }
            }
            13 => {
                let x = &r.critical_path_length_index;
                page.notes.push(told(&x.explanation).into());
                if let Some(index) = &x.index {
                    page.figures = vec![
                        Figure { label: tr("Path length").into(), value: x.path_length_days.map(|d| format!("{d:.0}d")).unwrap_or_default(), note: Some(said::from_to(&x.from_to_text)), tone: Tone::Plain },
                        Figure { label: tr("Float to the target").into(), value: x.float_days.map(|d| format!("{d:+.0}d")).unwrap_or_default(), note: Some(said::item(&x.float_note)), tone: Tone::Plain },
                        Figure { label: tr("Index").into(), value: format!("{index:.2}"), note: Some(trs(x.sum_text.clone())), tone: Tone::Red },
                    ];
                }
                if contents.how_to_fix {
                    page.notes.push(trs(format!("How to fix: {}", told(&x.how_to_fix))));
                }
                page.notes.push(told(&x.footnote).into());
            }
            _ => {
                page.notes.push(told(&c.means).into());
                if contents.how_to_fix {
                    page.notes.push(trs(format!("How to fix: {}", told(&c.how_to_fix))));
                }
                if contents.items {
                    page.table = items_table(&c.activities, &c.relationships, contents.review_and_deliberate);
                    if !c.items_note.is_empty() {
                        page.notes.push(said::items_note(&c.items_note, true));
                    }
                }
            }
        }
        pages.push(page);
    }
    if contents.review_and_deliberate {
        let mut page = Page::new("Review items and items marked deliberate", &project_line, &printed);
        page.notes.push(tr("Review items are not counted in the 14; a reviewer will ask about them.").into());
        if !r.deliberate_line.is_empty() {
            page.notes.push(told(&r.deliberate_line).into());
        }
        let mut rows = Vec::new();
        for item in &r.review_items {
            rows.push(Row::Band { label: format!("{} · {}", told(&item.title), trs(item.count_text.clone())) });
            if let Some(why) = &item.reason {
                rows.push(Row::Cells { cells: vec![Cell::Note(told(why).into()), Cell::Empty, Cell::Empty] });
            }
            for a in &item.activities {
                rows.push(Row::Cells { cells: vec![text(&a.id), text(&a.name), text(&said::item(&a.value))] });
            }
            for x in &item.relationships {
                rows.push(Row::Cells { cells: vec![text(&from_to(&x.predecessor, &x.successor)), text(&from_to(&x.predecessor_name, &x.successor_name)), text(&format!("{} {}", x.relationship_type, x.lag))] });
            }
        }
        if !r.deliberate.is_empty() {
            rows.push(Row::Band { label: tr("Marked deliberate").into() });
            for d in &r.deliberate {
                let subject = match &d.mark.subject {
                    health::MarkSubject::Activity { activity } => activity.clone(),
                    health::MarkSubject::Relationship { predecessor, successor, relationship_type } => format!("{} ({relationship_type})", from_to(predecessor, successor)),
                };
                rows.push(Row::Cells { cells: vec![text(&format!("{} · {} {}", subject, tr("check"), d.mark.check)), text(&d.mark.reason), sams(&d.status_text)] });
            }
        }
        page.table = Table { columns: vec![col("Item", 2.0), col("Detail", 5.0), col("", 2.0)], rows };
        pages.push(page);
    }
    pages
}

fn items_table(activities: &[health::ActivityItem], relationships: &[health::RelationshipItem], deliberate: bool) -> Table {
    if !relationships.is_empty() {
        return Table {
            columns: vec![col("Pred.", 1.0), col("Predecessor name", 3.0), col("Succ.", 1.0), col("Successor name", 3.0), col("Type", 0.6), col("Lag", 0.7), col("Deliberate", 2.4)],
            rows: relationships
.iter()
.map(|x| Row::Cells {
                    cells: vec![
                        text(&x.predecessor),
                        text(&x.predecessor_name),
                        text(&x.successor),
                        text(&x.successor_name),
                        text(&x.relationship_type),
                        Cell::Number(x.lag.clone()),
                        if deliberate { x.deliberate.as_ref().map(|d| Cell::Note(d.reason.clone())).unwrap_or(Cell::Empty) } else { Cell::Empty },
                    ],
                })
.collect(),
        };
    }
    Table {
        columns: vec![col("Activity", 1.0), col("Activity name", 4.0), col("Value", 2.0), col("Deliberate", 3.0)],
        rows: activities
.iter()
.map(|a| Row::Cells {
                cells: vec![
                    text(&a.id),
                    text(&a.name),
                    text(&said::item(&a.value)),
                    if deliberate { a.deliberate.as_ref().map(|d| Cell::Note(d.reason.clone())).unwrap_or(Cell::Empty) } else { Cell::Empty },
                ],
            })
.collect(),
    }
}

/// "+16d", "0d", "−3d".
fn signed_days(a: &Option<crate::window_analysis::report::Amount>) -> String {
    match a {
        Some(a) if a.minutes > 0 => format!("+{}d", trim(a.days)),
        Some(a) if a.minutes < 0 => format!("\u{2212}{}d", trim(a.days.abs())),
        Some(_) => "0d".into(),
        None => String::new(),
    }
}

fn trim(d: f64) -> String {
    if (d - d.round()).abs() < 0.005 { format!("{:.0}", d.round()) } else { format!("{d:.2}") }
}

fn day(stored: &Option<String>) -> String {
    sam_lang::day(stored.as_deref().map(health::date_text).unwrap_or_default())
}

/// Time Impact Analysis: the figures and the milestones, then the fragment and the driving path through the event.
pub fn time_impact_pages(r: &tia::Report) -> Vec<Page> {
    let printed = printed_today();
    let project_line = format!("{} · {}", r.update.name, r.update.project_id);
    let mut first = Page::new(&format!("Time Impact Analysis: {}", r.event), &project_line, &printed);
    first.meta = vec![
        trs(format!("Inserted into {}", r.update.label)),
        trs(format!("Data date {}", health::date_text(&r.update.data_date))),
        trs(format!("Notice given {}", health::date_text(&r.notice_date))),
        tr("Calculated by SAM on a copy; the update was never changed").into(),
    ];
    let late = r.delay.is_some_and(|d| d.minutes > 0);
    first.figures = vec![
        Figure { label: tr("Forecast finish without the event").into(), value: day(&r.finish_without), note: None, tone: Tone::Plain },
        Figure { label: tr("With the event").into(), value: day(&r.finish_with), note: None, tone: if late { Tone::Red } else { Tone::Plain } },
        Figure { label: tr("Delay to the finish").into(), value: trs(format!("{} working days", signed_days(&r.delay).trim_end_matches('d'))), note: None, tone: if late { Tone::Red } else { Tone::Plain } },
        Figure {
            label: tr("Float the fragment used").into(),
            value: r.float_used.map(|s| trs(format!("{} days", trim(s.days)))).unwrap_or_default(),
            note: Some(trs(format!("of {} days added", trim(r.added.days)))),
            tone: Tone::Plain,
        },
    ];
    first.notes = r.refusals.iter().chain(r.notes.iter()).map(|note| told(note).into()).collect();
    first.table = Table {
        columns: vec![col("Milestone", 5.0), col("Without", 1.4), col("With", 1.4), col("Moved", 1.0)],
        rows: r
.milestones
.iter()
.map(|m| {
                let tone = match m.moved.map(|a| a.minutes.signum()) {
                    Some(1) => Tone::Red,
                    Some(-1) => Tone::Green,
                    _ => Tone::Plain,
                };
                Row::Cells { cells: vec![text(&format!("{} {}", m.activity_id, m.name)), Cell::Date(day(&m.without)), Cell::Date(day(&m.with)), mark(&signed_days(&m.moved), tone)] }
            })
.collect(),
    };
    let mut second = Page::new("The fragment and the driving path through the event", &project_line, &printed);
    second.meta = vec![r.event.clone()];
    let mut rows = vec![Row::Band { label: tr("New activities").into() }];
    for a in &r.activities {
        rows.push(Row::Cells { cells: vec![text(&a.id), text(&a.name), text(&format!("{}d", trim(a.duration.days))), text(&a.calendar)] });
    }
    rows.push(Row::Band { label: tr("How they tie in").into() });
    for t in &r.ties {
        rows.push(Row::Cells {
            cells: vec![text(&t.predecessor), text(&from_to(&t.predecessor_name, &format!("{} {}", t.successor, t.successor_name))), text(&t.tie_type), text(&format!("{}d", trim(t.lag.days)))],
        });
    }
    rows.push(Row::Band { label: tr("The driving path through the event").into() });
    for s in &r.path {
        let id = if s.fragment { mark(&s.activity_id, Tone::Red) } else { text(&s.activity_id) };
        rows.push(Row::Cells { cells: vec![id, text(&s.name), Cell::Date(day(&s.start)), Cell::Date(day(&s.finish))] });
    }
    second.table = Table { columns: vec![col("Activity", 1.2), col("Name", 5.0), col("", 1.4), col("", 1.4)], rows };
    vec![first, second]
}

/// Window Analysis (0.3, given its PDF in 0.4): the windows table with the summary figures, then each window's driving
/// path at its end and its revisions on the path.
pub fn window_analysis_pages(r: &crate::window_analysis::report::Report) -> Vec<Page> {
    let printed = printed_today();
    let project_line = format!("{} · {}", r.project_name, r.project_id);
    let mut first = Page::new(&format!("Window Analysis: {}", r.name), &project_line, &printed);
    first.meta = vec![
        format!("{}, {}", trs(crate::window_analysis::counted(r.summary.updates, "update", "updates")), trs(crate::window_analysis::counted(r.summary.windows, "window", "windows"))),
        trs(format!("First finish {}, last finish {}", day(&r.summary.first_finish), day(&r.summary.last_finish))),
    ];
    let tone = |a: &Option<crate::window_analysis::report::Amount>| match a.map(|a| a.minutes.signum()) {
        Some(1) => Tone::Red,
        Some(-1) => Tone::Green,
        _ => Tone::Plain,
    };
    first.figures = vec![
        Figure { label: tr("Total movement").into(), value: signed_days(&r.summary.total_movement), note: None, tone: tone(&r.summary.total_movement) },
        Figure { label: tr("Progress").into(), value: signed_days(&r.summary.total_progress_effect), note: None, tone: tone(&r.summary.total_progress_effect) },
        Figure { label: tr("Revisions").into(), value: signed_days(&r.summary.total_revision_effect), note: None, tone: tone(&r.summary.total_revision_effect) },
    ];
    first.notes = r.notes.iter().map(|note| told(note).into()).collect();
    first.table = Table {
        columns: vec![
            col("Window", 0.8),
            col("From", 1.2),
            col("To", 1.2),
            col("Finish at start", 1.3),
            col("Finish at end", 1.3),
            col("Movement", 1.0),
            col("Cumulative", 1.0),
            col("Progress", 1.0),
            col("Revisions", 1.0),
            col("Driving activity", 3.0),
        ],
        rows: r
.windows
.iter()
.map(|w| Row::Cells {
                cells: vec![
                    text(&w.id),
                    text(&format!("{} {}", w.from_update, sam_lang::day(health::date_text(&w.from_data_date)))),
                    text(&format!("{} {}", w.to_update, sam_lang::day(health::date_text(&w.to_data_date)))),
                    Cell::Date(day(&w.finish_at_start)),
                    Cell::Date(day(&w.finish_at_end)),
                    mark(&signed_days(&w.movement), tone(&w.movement)),
                    text(&signed_days(&w.cumulative)),
                    text(&signed_days(&w.progress_effect)),
                    text(&signed_days(&w.revision_effect)),
                    text(&w.driving_activity.as_ref().map(|d| format!("{} {}", d.id, d.name)).unwrap_or_default()),
                ],
            })
.collect(),
    };
    let mut pages = vec![first];
    for w in &r.windows {
        let mut page = Page::new(&format!("{}: {} to {}", w.id, w.from_update, w.to_update), &project_line, &printed);
        page.meta = vec![trs(format!("Movement {}", signed_days(&w.movement))), tr(if w.path_moved { "The driving path moved" } else { "The driving path stayed" }).into()];
        page.notes = w.problems.iter().map(|problem| told(problem).into()).collect();
        if let Some(note) = &w.note {
            page.notes.push(trs(format!("Analyst's note: {}", note.text)));
        }
        let mut rows = vec![Row::Band { label: tr("The driving path at the end of the window").into() }];
        for p in &w.driving_path_end {
            rows.push(Row::Cells { cells: vec![text(&p.id), text(&p.name), Cell::Date(day(&p.finish_at_start)), Cell::Date(day(&p.finish_at_end)), mark(&signed_days(&p.moved), tone(&p.moved)), sams(&p.why)] });
        }
        page.table = Table { columns: vec![col("Activity", 1.0), col("Name", 3.0), col("Finish at start", 1.3), col("Finish at end", 1.3), col("Moved", 0.9), col("Why", 3.0)], rows };
        pages.push(page);
    }
    pages
}
