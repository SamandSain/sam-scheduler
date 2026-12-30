//! The reports in the language SAM speaks: every kind of report file is made from an invented project in every language of
//! this build. What people typed (all their names begin with "Zz") stays as typed, and no English sentence of SAM's is left:
//! in the languages with letters of their own any Latin word counts, in the others any sentence that is still the English one.
//! SAM_REPORT_LANG_OUT names a folder that keeps the files, to look at them; SAM_REPORT_LANG=de makes only that language.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod case { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs")); }
use sam_commands::report_page::{self, Cell, Page, Paper, Row};
use sam_commands::schedule_comparison::{self as comparison, SideRef};
use sam_commands::schedule_health::{self, report::Contents};
use sam_commands::schedule_reports::{self, Options, Period, ReportKind};
use sam_commands::submission_pack::{self, Choices};
use sam_commands::time_impact::{self, report as tia};
use sam_commands::window_analysis::{self, UpdateRequest, report::Source};
use sam_commands::{Session, WebsiteOptions, driving_path, new_document, printed_pages};
use sam_domain::baselines::BaselineSlot;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

fn exec(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

fn activity(s: &mut Session, id: &str, hours: u32) {
    let old = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
    exec(s, json!({"command":"upsert_activity","previous_id":old,"id":id,"name":format!("Zzwork {id}"),"wbs":"ROOT","duration_hours":hours}));
}

/// Six activities and a milestone; a baseline is taken, then work is late, under way and finished, one link has a long lag,
/// one date is held and one activity has no logic.
fn project(db: &Path) -> Session {
    let mut s = Session::new(new_document("ZZP", "Zzstation", "2027-05-03 08:00").unwrap()).unwrap();
    for (id, hours) in [("A1", 8), ("B1", 16), ("C1", 8), ("D1", 24), ("E1", 400)] { activity(&mut s, id, hours); }
    exec(&mut s, json!({"command":"upsert_activity_precise","previous_id":null,"id":"M1","name":"Zzhandover","wbs":"ROOT","duration_hours":0,"activity_type":"finish_milestone"}));
    for (a, b, kind, lag) in [("A1", "B1", "FS", 80), ("B1", "C1", "FS", 0), ("A1", "D1", "SS", 8), ("C1", "M1", "FS", 0)] {
        exec(&mut s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":kind,"lag_hours":lag}));
    }
    s.schedule().unwrap();
    let mut w = sam_storage::Workspace::create(db).unwrap();
    s.save(&mut w).unwrap();
    let id = s.capture_baseline("Zzfirst").unwrap();
    s.assign_baseline(BaselineSlot::Project, Some(&id)).unwrap();
    s.save(&mut w).unwrap();
    s
}

/// The change a month later: A1 done, D1 under way, B1 longer, M1 held by a date.
fn moved_on(s: &mut Session, db: &Path) {
    exec(s, json!({"command":"project_details","name":"Zzstation","planned_start":"2027-05-03 08:00","data_date":"2027-05-17 08:00"}));
    exec(s, json!({"command":"activity_progress","id":"A1","status":"completed","actual_start":"2027-05-03 08:00","actual_finish":"2027-05-04 16:00","remaining_duration_hours":0}));
    exec(s, json!({"command":"activity_progress","id":"D1","status":"in_progress","actual_start":"2027-05-05 08:00","actual_finish":null,"remaining_duration_hours":16}));
    activity(s, "B1", 56);
    let end = "2027-05-28 17:00".to_owned();
    s.execute(sam_commands::Command::MandatoryFinish { id: "C1".into(), date: Some(end) }).unwrap();
    s.schedule().unwrap();
    s.save(&mut sam_storage::Workspace::open(db).unwrap()).unwrap();
}

/// The texts of one file, with the file's name.
type Texts = Vec<(String, String)>;

fn of_page(name: &str, page: &Page, out: &mut Texts) {
    let mut add = |t: &str| out.push((format!("{name} page"), t.to_owned()));
    [&page.title, &page.project_line, &page.footer].into_iter().chain(&page.meta).chain(&page.notes).for_each(|t| add(t));
    for f in &page.figures { [&f.label, &f.value].into_iter().chain(&f.note).for_each(|t| add(t)); }
    for c in &page.table.columns { add(&c.title); }
    for row in &page.table.rows {
        match row {
            Row::Band { label } => add(label),
            Row::Cells { cells } => cells.iter().for_each(|c| match c {
                Cell::Text(t) | Cell::Date(t) | Cell::Number(t) | Cell::Note(t) | Cell::Mark { text: t, .. } => add(t),
                Cell::Empty | Cell::Bar(_) => {}
            }),
        }
    }
}

/// The words between the tags of an HTML page or a Word document.
fn between_tags(name: &str, text: &str, out: &mut Texts) {
    let mut rest = text;
    if let Some(at) = rest.find("</style>") { rest = &rest[at..]; }
    while let Some(open) = rest.find('>') {
        let end = rest[open..].find('<').map_or(rest.len(), |n| open + n);
        let words = rest[open + 1..end].trim().replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&middot;", "\u{b7}").replace("&nbsp;", " ");
        if !words.is_empty() { out.push((name.to_owned(), words)); }
        rest = &rest[end..];
    }
}

fn workbook(name: &str, bytes: &[u8], out: &mut Texts) {
    use calamine::{Reader, Xlsx};
    let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    for sheet in book.sheet_names().to_vec() {
        for row in book.worksheet_range(&sheet).unwrap().rows() {
            out.extend(row.iter().map(|c| (format!("{name} {sheet}"), c.to_string())).filter(|(_, t)| !t.is_empty()));
        }
        out.push((format!("{name}, sheet name"), sheet));
    }
}

/// Every report file, made now in the language SAM speaks.
fn all_reports(dir: &Path, keep: Option<&Path>) -> Texts {
    let mut out = Texts::new();
    let db = dir.join("work.db");
    let mut s = project(&db);
    let mut file = |name: &str, bytes: &[u8]| {
        if let Some(folder) = keep { std::fs::create_dir_all(folder).unwrap(); std::fs::write(folder.join(name), bytes).unwrap(); }
    };
    let mut paged = |name: &str, pages: &[Page], out: &mut Texts| {
        for page in pages { of_page(name, page, out); }
        file(&format!("{name}.pdf"), &report_page::pdf(&report_page::lay_out(pages, Paper::default()), name));
        let html = report_page::html_document(pages);
        file(&format!("{name}.html"), html.as_bytes());
        between_tags(&format!("{name}.html"), &html, out);
        workbook(&format!("{name}.xlsx"), &report_page::xlsx(pages).unwrap(), out);
        for mark in report_page::lay_out(pages, Paper::default()).into_iter().flat_map(|p| p.marks) {
            // A cut text ends in dots; it was seen whole above.
            if let report_page::Mark::Text { text, .. } = mark && !text.contains('\u{2026}') && !text.ends_with("...") { out.push((format!("{name}.pdf"), text)); }
        }
    };
    // The first submission, then the second one with what changed.
    let pack = |s: &Session, name: &str, out: &mut Texts| {
        let request = submission_pack::resolve(s, &db, &Choices { name: Some(name.into()), folder: Some(dir.join(name).display().to_string()), ..Choices::default() }).unwrap();
        let built = submission_pack::build(s, &db, &request).unwrap();
        for f in &built.files {
            let bytes = std::fs::read(Path::new(&built.folder).join(&f.name)).unwrap();
            if f.name.ends_with(".docx") {
                let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
                let mut xml = String::new();
                zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
                between_tags(&f.name, &xml, out);
            } else if f.name.ends_with(".xlsx") {
                workbook(&f.name, &bytes, out);
            } else if f.name.ends_with(".txt") {
                // The names of the files in the list are file names, not words.
                out.extend(String::from_utf8(bytes).unwrap().lines().filter(|l| l.matches('\t').count() < 2 || l.contains("SHA-256")).map(|l| (f.name.clone(), l.rsplit('\t').next().unwrap().to_owned())));
            }
        }
    };
    pack(&s, "Zz01", &mut out);
    let before = Session::from_persisted_state(s.state().clone(), 1).unwrap();
    moved_on(&mut s, &db);
    pack(&s, "Zz02", &mut out);

    for kind in ReportKind::ALL {
        for grouped in [true, false] {
            let options = Options { group_by_wbs: grouped, only_unfinished: grouped, baseline_bars: kind == ReportKind::LookAhead, period: (kind == ReportKind::ProgressThisPeriod && !grouped).then(|| Period::FromTo { from: Some("2027-05-03".into()), to: Some("2027-05-20".into()) }), ..Options::new(kind) };
            let report = schedule_reports::run(&s, &options, Some(&db)).unwrap_or_else(|e| panic!("{}: {e}", kind.word()));
            paged(&format!("{} {}", kind.word(), if grouped { 1 } else { 2 }), &schedule_reports::pages(&report, &options), &mut out);
        }
    }
    let health = schedule_health::run(&s, &Default::default(), Some(&db)).unwrap();
    paged("health", &printed_pages::health_pages(&health, Contents::default()), &mut out);
    let html = schedule_health::export::to_html(&health, &Contents::default());
    between_tags("health-page.html", &html, &mut out);
    workbook("health-page.xlsx", &schedule_health::export::to_xlsx(&health, &Contents::default()).unwrap(), &mut out);
    let trace = driving_path::trace(s.state(), &driving_path::Request { activity_id: "B1".into(), back: true, forward: true, near_minutes: 4800 }).unwrap();
    paged("driving", &[driving_path::page(&trace, "Zzstation", "2027-05-03", "03-May-27", &|minutes| format!("{}d", minutes / 480), &|date| sam_lang::stored(date.get(..10).unwrap_or(date)).into_owned())], &mut out);

    // The window analysis and the time impact of the invented updates.
    let updates = dir.join("updates");
    std::fs::create_dir_all(&updates).unwrap();
    let paths = case::write_updates(&updates);
    let mut request = window_analysis::Request::new(paths.iter().map(|p| UpdateRequest::file(p)).collect());
    request.name = Some("Zzanalysis".into());
    let windows = window_analysis::run_plain(&request, None).unwrap();
    paged("windows", &printed_pages::window_analysis_pages(&windows), &mut out);
    let windows_html = window_analysis::export::to_html(&windows);
    between_tags("windows-page.html", &windows_html, &mut out);
    workbook("windows-page.xlsx", &window_analysis::export::to_xlsx(&windows).unwrap(), &mut out);
    let fragment = tia::Fragment {
        activities: vec![tia::FragmentActivity { id: "G1".into(), name: "Zzextra".into(), duration_days: 3.0, calendar: None }],
        ties: [("Q1", "G1"), ("G1", "F")].map(|(p, s)| tia::FragmentTie { predecessor: p.into(), successor: s.into(), tie_type: "FS".into(), lag_days: 0.0 }).to_vec(),
    };
    let impact = time_impact::run(&tia::Request { name: None, update: Source::File { path: paths[0].clone() }, event: "Zzevent".into(), notice_date: "2027-01-06".into(), fragment, milestones: vec![], calendar: None, import_context: None }, None).unwrap();
    paged("impact", &printed_pages::time_impact_pages(&impact), &mut out);
    let impact_html = time_impact::export::to_html(&impact);
    between_tags("impact-page.html", &impact_html, &mut out);
    workbook("impact-page.xlsx", &time_impact::export::to_xlsx(&impact).unwrap(), &mut out);

    let mut asked = comparison::Request::all(SideRef::Baseline { project_id: "ZZP".into(), baseline_id: "none".into() }, SideRef::Project { project_id: "ZZP".into() });
    asked.original = SideRef::Project { project_id: "ZZP".into() };
    asked.revised = SideRef::Submission { project_id: "ZZP".into(), name: "Zz02".into() };
    let sides = [&before, &s].map(|session| comparison::side(session, &SideRef::Project { project_id: "ZZP".into() }).unwrap());
    let mut pages = String::new();
    for by_activity in [true, false] {
        asked.group_by_activity = by_activity;
        let report = comparison::compare(&sides[0], &sides[1], &asked).unwrap();
        pages = String::from_utf8(comparison::render(&report, &comparison::Output::Html).unwrap()).unwrap();
        between_tags("comparison.html", &pages, &mut out);
    }
    let site = s.build_website(&WebsiteOptions { wbs: true, documents: true, ..WebsiteOptions::new("Zzsite") }).unwrap();
    for f in site.files.iter().filter(|f| f.path.ends_with(".html")) { between_tags(&format!("site {}", f.path), &f.html, &mut out); }
    for (name, html) in [("health-page.html", &html), ("windows-page.html", &windows_html), ("impact-page.html", &impact_html), ("comparison.html", &pages)] { file(name, html.as_bytes()); }
    out
}

/// Words that are the same in every language: SAM's name, abbreviations, and the invented updates' own names.
const SAME: &[&str] = &["SAM", "Scheduler", "SHA", "WBS", "PDF", "XER", "UTC", "SPI", "MGCC", "ROOT", "CAL", "STANDARD", "LOE", "ZZP", "ID", "zip", "txt"];

fn latin_words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_alphabetic()) && !w.starts_with("Zz") && !SAME.contains(w)).collect()
}

#[test]
fn every_report_speaks_the_language_and_keeps_the_names() {
    let keep = std::env::var_os("SAM_REPORT_LANG_OUT").map(std::path::PathBuf::from);
    let only = std::env::var("SAM_REPORT_LANG").ok();
    let made = |code: &str| {
        sam_lang::speak(code);
        assert_eq!(sam_lang::spoken(), code);
        let dir = test_temp::TempDir::new();
        let texts = all_reports(dir.path(), keep.as_ref().map(|k| k.join(code)).as_deref());
        sam_lang::speak("en");
        texts
    };
    let english = made("en");
    let own_words: BTreeSet<&str> = case_names();
    // English sentences: two words or more, so "Status" and "Name" may be the same elsewhere.
    let sentences: BTreeSet<&str> = english.iter().map(|(_, t)| t.as_str()).filter(|t| latin_words(t).iter().filter(|w| !own_words.contains(*w)).count() >= 2).collect();
    // Whole texts only: on a printed page and in a sheet's name a longer word may cut the text at another place.
    let names = |texts: &Texts| texts.iter().filter(|(file, t)| !file.ends_with(".pdf") && !file.ends_with("sheet name") && t.contains("Zz")).count();
    let mut left = Vec::new();
    // Small English words that no other language of this build writes the same way: one of them left beside translated words is a
    // sentence only half said. Dutch has its own "of"; Italian and Indonesian keep
    // terms of the trade ("Level of effort").
    let small = |code: &str, text: &str| text.split(|c: char| !c.is_alphabetic()).any(|w| ["the", "and", "from", "are", "with", "than"].contains(&w) || w == "of" && !["nl", "it", "id"].contains(&code));
    for language in sam_lang::LANGUAGES.iter().filter(|l| l.code != "en" && only.as_ref().is_none_or(|o| o == l.code)) {
        let texts = made(language.code);
        if names(&texts) != names(&english) { left.push(format!("{} | names people typed: {} texts instead of {}", language.code, names(&texts), names(&english))); }
        if let Some(folder) = &keep {
            let all: Vec<String> = texts.iter().map(|(file, t)| format!("{file}\t{t}")).collect();
            std::fs::write(folder.join(format!("{}.txt", language.code)), all.join("\n")).unwrap();
        }
        let own_letters = ["ru", "ja", "ko", "zh-CN", "fa"].contains(&language.code);
        let mut seen = BTreeSet::new();
        sam_lang::speak(language.code);
        for (file, text) in &texts {
            let still = if own_letters { latin_words(text).iter().any(|w| !own_words.contains(w)) } else { small(language.code, text) || sentences.contains(text.as_str()) && !sam_lang::has(text) };
            // A path, a record of the file ("Id: W1, Name:...") and a calendar's name from the file are data, not SAM's words.
            let data = text.contains(['/', '\\']) || text.starts_with("Id: ") || text.contains("Calendar 1935");
            if still && !data && !file.ends_with("sheet name") && seen.insert(text) { left.push(format!("{} | {file} | {text}", language.code)); }
        }
        sam_lang::speak("en");
    }
    if let Some(folder) = &keep { std::fs::write(folder.join("left.txt"), left.join("\n")).unwrap(); }
    assert!(left.is_empty(), "{} texts are still English:\n{}", left.len(), left.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}

/// The Persian calendar (User Preferences > Dates): no Gregorian date with a month's name is left in any report, in English and in another
/// language, and what people typed stays. SAM_REPORT_LANG_OUT keeps the files in "fa-dates-en" and "fa-dates-de".
#[test]
fn every_report_has_its_dates_in_the_calendar_chosen() {
    fn persian(year: i32, month: u32, day: u32) -> Option<String> {
        sam_domain::persian::of(chrono::NaiveDate::from_ymd_opt(year, month, day)?).map(|(y, m, d)| format!("{y}/{m:02}/{d:02}"))
    }
    let keep = std::env::var_os("SAM_REPORT_LANG_OUT").map(std::path::PathBuf::from);
    let (mut left, mut iso) = (BTreeSet::new(), BTreeSet::new());
    for code in ["en", "de"] {
        sam_lang::speak(code);
        sam_lang::show_days_in(Some(persian));
        let months: Vec<String> = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().flat_map(|m| [(*m).to_owned(), sam_lang::tr(m).to_owned()]).collect();
        let folder = keep.as_ref().map(|k| k.join(format!("fa-dates-{code}")));
        let dir = test_temp::TempDir::new();
        let texts = all_reports(dir.path(), folder.as_deref());
        sam_lang::show_days_in(None);
        sam_lang::speak("en");
        let mut persian_dates = 0;
        for (file, text) in &texts {
            persian_dates += usize::from(text.contains("1406/") || text.contains("1405/"));
            // "03-May-27", "3 May 2027", "May 2027": a month's name between numbers, or before a year.
            let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '.').collect();
            let gregorian = words.windows(2).any(|w| months.iter().any(|m| m == w[0].trim_end_matches('.')) && w[1].len() >= 2 && w[1].len() <= 4 && w[1].bytes().all(|b| b.is_ascii_digit()));
            if gregorian && !text.contains("Zz") { left.insert(format!("{code} | {file} | {text}")); }
            if text.contains("2027-0") && !text.contains(['\\']) { iso.insert(format!("{code} | {file} | {text}")); }
        }
        assert!(persian_dates > 200, "{code}: only {persian_dates} texts with a Persian date");
    }
    if let Some(folder) = &keep { std::fs::write(folder.join("fa-dates-left.txt"), left.iter().chain(&iso).cloned().collect::<Vec<_>>().join("\n")).unwrap(); }
    left.append(&mut iso);
    assert!(left.is_empty(), "{} texts still have a Gregorian date:\n{}", left.len(), left.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}

/// The names inside the invented updates (test-support/window_analysis_case.rs), which are names and stay.
fn case_names() -> BTreeSet<&'static str> {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/window_analysis_case.rs"));
    source.split('"').skip(1).step_by(2).flat_map(|s| s.split(|c: char| !c.is_ascii_alphanumeric())).filter(|w| w.len() >= 3).collect()
}

/// Pictures for the eye, not a check: SAM_EYE_XER's look-ahead, health and variance reports as PDFs in each language of
/// SAM_EYE_LANGS ("de,pl"), in SAM_REPORT_LANG_OUT.
#[test]
#[ignore = "writes files to look at"]
fn reports_to_look_at() {
    let (Ok(xer), Ok(languages), Some(out)) = (std::env::var("SAM_EYE_XER"), std::env::var("SAM_EYE_LANGS"), std::env::var_os("SAM_REPORT_LANG_OUT")) else { return };
    let context = sam_exchange::project_import::ImportContext::from_settings(&new_document("X", "X", "2027-01-04 08:00").unwrap().settings);
    let read = sam_exchange::project_import::preview_source(std::fs::read(&xer).unwrap(), sam_exchange::TextEncoding::Utf8, context).unwrap();
    let mut s = Session::new(read.document).unwrap();
    s.schedule().unwrap();
    for code in languages.split(',') {
        sam_lang::speak(code);
        let folder = Path::new(&out).join(code);
        std::fs::create_dir_all(&folder).unwrap();
        for kind in [ReportKind::LookAhead, ReportKind::CriticalActivities, ReportKind::Milestones] {
            let options = Options::new(kind);
            let report = schedule_reports::run(&s, &options, None).unwrap();
            let pages = schedule_reports::pages(&report, &options);
            std::fs::write(folder.join(format!("{}.pdf", kind.word())), report_page::pdf(&report_page::lay_out(&pages, Paper::default()), "report")).unwrap();
        }
        let health = schedule_health::run(&s, &Default::default(), None).unwrap();
        std::fs::write(folder.join("health.pdf"), schedule_health::export::to_bytes(&health, schedule_health::report::ExportFormat::Pdf, &Contents::default()).unwrap()).unwrap();
        sam_lang::speak("en");
    }
}
