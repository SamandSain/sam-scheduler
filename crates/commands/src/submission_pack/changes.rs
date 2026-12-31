//! Changes since the compared-with submission: the recorded submission's XER copy is read into a document in memory (read
//! only, nothing is written) and compared with the open project through `sam_compare::project_changes`, the stored-input
//! comparison Window Analysis's Revisions tab uses. Every added, deleted and changed activity, relationship, duration,
//! constraint, calendar and progress value is listed, as a printed page (PDF) and as an Excel workbook.
use super::record::Record;
use crate::report_page::{Align, Cell, Column, Figure, Page, Row, Tone};
use crate::schedule_health::report::date_text;
#[cfg(feature = "local-store")]
use crate::window_analysis::report::Source;
use crate::window_analysis::revisions::{as_earlier, code_words, field_words, words};
use crate::{Result, Session};
use sam_compare::project_changes::{ChangeKind, compare_documents};
use sam_domain::workspace::{CalculatedSchedule, ProjectDocument};
use sam_lang::{told, tr, trs};

/// Entities that differ between any two files and say nothing about the plan.
const SKIPPED_ENTITIES: &[&str] = &["source_xer", "activity_provenance", "document"];

/// The recorded submission as read for the comparison.
pub(super) struct Compared {
    pub name: String,
    /// `YYYY-MM-DD`.
    pub data_date: String,
    pub document: ProjectDocument,
    /// The dates the recorded file itself holds.
    pub dates: Option<CalculatedSchedule>,
}

/// Reads the recorded submission's XER copy (read only). The copy is the record's attached file; it is written to a
/// temporary file for the read and removed again.
#[cfg(feature = "local-store")]
pub(super) fn load_compared(record: &Record, session: &Session, records: &crate::shared_records::RecordStore) -> Result<Compared> {
    // One folder per read: a folder per process was removed by one read while another wrote into it.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = std::env::temp_dir().join(format!("sam-submission-copy-{}-{n}", std::process::id()));
    let file = super::record::xer_copy_file_in(records, record, &temp)
.map_err(|e| format!("{e} The changes since it cannot be listed. Choose another submission to compare with, or none."))?;
    let context = sam_exchange::project_import::ImportContext::from_settings(&session.document().settings);
    let loaded = crate::window_analysis::updates::load(&Source::File { path: file.display().to_string() }, None, &context);
    let _ = std::fs::remove_dir_all(&temp);
    let loaded = loaded?;
    Ok(Compared { name: record.name.clone(), data_date: record.data_date.clone(), document: loaded.document, dates: loaded.own_dates })
}

/// The same read without the local store (the browser, which has no files): the recorded copy's bytes come straight from
/// the record store and go through the same import into a document in memory. Nothing is written.
#[cfg(not(feature = "local-store"))]
pub(super) fn load_compared(record: &Record, session: &Session, records: &crate::shared_records::RecordStore) -> Result<Compared> {
    use sam_exchange::TextEncoding;
    let raw = super::record::xer_copy_in(records, record).map_err(|e| format!("{e} Choose another submission to compare with, or none."))?;
    let shown = format!("{}.xer", record.name);
    if raw.is_empty() {
        return Err(format!("{shown} is empty."));
    }
    let context = sam_exchange::project_import::ImportContext::from_settings(&session.document().settings);
    let unpacked = if raw.starts_with(b"PK") {
        // A ZIP of an XML, else a ZIP of an XER.
        sam_exchange::xml_zip::unpack_if_zip(raw.clone()).or_else(|_| sam_exchange::xer_zip::unpack_if_zip(raw)).map_err(|e| format!("{shown}: {e}"))?
    } else {
        raw
    };
    let head = unpacked.iter().copied().find(|b| !(b.is_ascii_whitespace() || *b == 0xEF || *b == 0xBB || *b == 0xBF));
    let document = if head == Some(b'<') {
        sam_exchange::xml_import::preview(unpacked, context.clone()).map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?.document
    } else {
        let unpacked = sam_exchange::code_page::unicode(unpacked);
        match sam_exchange::project_import::preview_source(unpacked.clone(), TextEncoding::Utf8, context.clone()) {
            Ok(preview) => preview.document,
            // An XER written in Windows-1252 is not valid UTF-8; read it that way before refusing it.
            Err(_) => sam_exchange::project_import::preview_source(unpacked, TextEncoding::Windows1252, context.clone())
.map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?
.document,
        }
    };
    crate::validate(&document).map_err(|e| format!("{shown}: {e}"))?;
    // Session::new reads the dates the file itself holds (the XER's TASK dates) before any calculation of ours.
    let read = Session::new(document.clone()).map_err(|e| format!("{shown}: {e}"))?;
    let dates = read.state().file_dates_v1.as_ref().map(|dates| (**dates).clone());
    Ok(Compared { name: record.name.clone(), data_date: record.data_date.clone(), document, dates })
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Change {
    /// "Added", "Deleted" or "Changed".
    pub what: String,
    /// "Activity", "Relationship", "Calendar"...
    pub area: String,
    pub id: String,
    pub name: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

fn area_words(kind: &str) -> String {
    match kind {
        "additional_calendar" => "Calendar".into(),
        "wbs" => "WBS".into(),
        "settings" => "Schedule options".into(),
        other => code_words(other),
    }
}

/// Every difference between the compared submission and the open project (the project is read as the submission names
/// things, in memory only, as Window Analysis does).
pub(super) fn list(compared: &ProjectDocument, current: &ProjectDocument) -> Result<Vec<Change>> {
    let renamed = as_earlier(compared, current);
    let report = compare_documents(compared, &renamed)?;
    let name = |id: &str| renamed.activity_names.get(id).or_else(|| compared.activity_names.get(id)).cloned().unwrap_or_default();
    let mut out = vec![];
    for change in report.changes {
        let kind_name = change.entity.kind.as_str();
        if SKIPPED_ENTITIES.contains(&kind_name) {
            continue;
        }
        // Where a project came from and which rules read it: SAM's own notes, not a change of the plan.
        if kind_name == "settings" && matches!(change.field.as_deref(), Some("origin" | "rules_release")) {
            continue;
        }
        let ids = &change.entity.ids;
        let (id, name_text) = match kind_name {
            "activity" => {
                let id = ids.get(1).cloned().unwrap_or_default();
                let n = name(&id);
                (id, n)
            }
            "relationship" => {
                let pred = ids.get(1).cloned().unwrap_or_default();
                let succ = ids.get(2).cloned().unwrap_or_default();
                let n = format!("{} to {}", name(&pred), name(&succ));
                (format!("{pred} to {succ}"), n)
            }
            "project" => ("Project".to_owned(), String::new()),
            "settings" => (String::new(), "Schedule options".to_owned()),
            _ => (ids.iter().skip(usize::from(ids.len() > 1)).cloned().collect::<Vec<_>>().join(" "), String::new()),
        };
        let what = match (&change.kind, &change.field) {
            (ChangeKind::Added, None) => "Added",
            (ChangeKind::Removed, None) => "Deleted",
            _ => "Changed",
        };
        let field = change.field.clone();
        let show = |v: &Option<serde_json::Value>| v.as_ref().map(|v| words(field.as_deref(), v)).unwrap_or_default();
        out.push(Change {
            what: what.into(),
            area: area_words(kind_name),
            id,
            name: name_text,
            field: field.as_deref().map(field_words).unwrap_or_default(),
            before: show(&change.before),
            after: show(&change.after),
        });
    }
    let rank = |c: &Change| match c.what.as_str() {
        "Added" => 0,
        "Deleted" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| (a.area != "Activity", a.area.as_str(), rank(a), a.id.as_str(), a.field.as_str()).cmp(&(b.area != "Activity", b.area.as_str(), rank(b), b.id.as_str(), b.field.as_str())));
    Ok(out)
}

/// The counts the page's figures show.
pub(super) fn counts(changes: &[Change]) -> (usize, usize, usize, usize) {
    let activities = |what: &str| changes.iter().filter(|c| c.area == "Activity" && c.field.is_empty() && c.what == what).count();
    let changed_activities = changes.iter().filter(|c| c.area == "Activity" && c.what == "Changed").map(|c| c.id.as_str()).collect::<std::collections::BTreeSet<_>>().len();
    let relationships = changes.iter().filter(|c| c.area == "Relationship").count();
    (activities("Added"), activities("Deleted"), changed_activities, relationships)
}

fn col(title: &str, share: f32) -> Column {
    Column { title: tr(title).into(), share, align: Align::Left, ticks: vec![] }
}

/// The printed page: figures, then every change.
pub(super) fn pages(project_line: &str, now_name: &str, data_date: &str, compared: &Compared, changes: &[Change], printed: &str) -> Vec<Page> {
    let mut page = Page::new(&format!("Changes since {}", short(&compared.name)), project_line, printed);
    page.meta = vec![
        trs(format!("{now_name}, data date {}", date_text(data_date))),
        trs(format!("Compared with {}, data date {}", compared.name, date_text(&compared.data_date))),
        tr("Every added, deleted and changed activity, relationship, duration, constraint, calendar and progress value").into(),
    ];
    let (added, deleted, changed, relationships) = counts(changes);
    let figure = |label: &str, value: usize| Figure { label: tr(label).into(), value: value.to_string(), note: None, tone: Tone::Plain };
    page.figures = vec![figure("Activities added", added), figure("Activities deleted", deleted), figure("Activities changed", changed), figure("Relationship changes", relationships), figure("All changes", changes.len())];
    page.table.columns = vec![col("Change", 4.0), col("Item", 4.0), col("ID", 7.0), col("Name", 14.0), col("What", 8.0), col("Before", 9.0), col("After", 9.0)];
    if changes.is_empty() {
        page.notes.push(trs(format!("Nothing changed since {}.", compared.name)));
    }
    for c in changes {
        page.table.rows.push(Row::Cells {
            // The kind of change, the item and the field are SAM's words; so is what the project and its options are called.
            cells: vec![text(tr(&c.what)), text(&told(&c.area)), text(if c.area == "Project" { tr(&c.id) } else { &c.id }), text(if c.area == "Schedule options" { tr(&c.name) } else { &c.name }), text(&told(&c.field)), text(&value_said(c, &c.before)), text(&value_said(c, &c.after))],
        });
    }
    vec![page]
}

/// A value in the language SAM speaks when it is one of SAM's own: a choice, a constraint with its date. A name stays as typed.
fn value_said(change: &Change, value: &str) -> String {
    let own = matches!(change.field.as_str(), "Status" | "Constraint" | "Activity type" | "Duration type" | "Percent complete type" | "Relationship type" | "Calendar type") || change.area == "Schedule options" || matches!(value, "None" | "Yes" | "No");
    if own { value.split("; ").map(sam_lang::with_date).collect::<Vec<_>>().join("; ") } else { sam_lang::stored(value).into_owned() }
}

fn text(t: &str) -> Cell {
    if t.is_empty() { Cell::Empty } else { Cell::Text(t.into()) }
}

/// "UP03" from "UP03, March 2027".
pub(super) fn short(name: &str) -> String {
    name.split(',').next().unwrap_or(name).trim().to_owned()
}

/// The project's finish in the file's or the calculation's own dates, `YYYY-MM-DD`: the saved scheduled finish, else the
/// latest early finish of the activities that are not level of effort or WBS summaries.
pub(super) fn finish_of(calc: Option<&CalculatedSchedule>, doc: &ProjectDocument) -> Option<String> {
    let calc = calc?;
    if let Some(f) = calc.project_finish_v1.as_deref().filter(|f| f.len() >= 10) {
        return Some(f[..10].to_owned());
    }
    let values: std::collections::BTreeMap<&str, &std::collections::BTreeMap<String, String>> = calc.activities.iter().map(|a| (a.key.activity.as_str(), &a.values)).collect();
    doc.input
.activities
.iter()
.filter(|a| !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))
.filter_map(|a| a.actual_finish.clone().or_else(|| values.get(a.id.as_str()).and_then(|v| v.get("early_end_date")).cloned()))
.filter(|d| d.len() >= 10)
.map(|d| d[..10].to_owned())
.max()
}

/// Working days between two finishes on the project's default calendar (negative when the later argument is earlier),
/// else calendar days.
pub(super) fn moved_days(doc: &ProjectDocument, from: &str, to: &str) -> Option<(i64, &'static str)> {
    let at = |d: &str| format!("{} 00:00", &d[..10.min(d.len())]);
    let minutes = i64::from(doc.input.calendar.hours_per_day.minutes());
    let day = if minutes > 0 { minutes } else { 480 };
    if let Ok(m) = sam_exchange::near::working_minutes_between(&doc.input.calendar, &at(from), &at(to)) {
        return Some(((m as f64 / day as f64).round() as i64, "working days"));
    }
    let parse = |d: &str| chrono::NaiveDate::parse_from_str(&d[..10.min(d.len())], "%Y-%m-%d").ok();
    Some(((parse(to)? - parse(from)?).num_days(), "calendar days"))
}
