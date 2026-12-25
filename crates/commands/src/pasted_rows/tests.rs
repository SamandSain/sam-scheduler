use super::*;
use crate::{Session, activity_network, lan::ProjectRevision, new_document};

fn doc() -> ProjectDocument { new_document("PASTE", "Paste", "2027-01-04 08:00").unwrap() }
fn read(text: &str) -> Pasted { Pasted::read(text).expect("rows") }
fn plan(text: &str) -> Plan { let rows = read(text); rows.plan(&doc(), &rows.guess(false)).unwrap() }
fn said(plan: &Plan) -> Vec<String> {
    plan.rows.iter().map(|row| {
        let links: Vec<String> = row.links.iter().map(|link| format!("{}{}{}", link.from, link.kind, if link.lag.minutes() == 0 { String::new() } else { format!("{:+}", link.lag.minutes() / 60) })).collect();
        format!("{} {} {}h{}{}", row.id, row.name, row.duration.minutes() as f64 / 60., if links.is_empty() { String::new() } else { format!(" < {}", links.join(", ")) }, row.start.as_ref().map(|start| format!(" from {start}")).unwrap_or_default())
    }).collect()
}

#[test]
fn names_days_and_row_numbers_without_headings() {
    let rows = read("Excavate\t5\t\r\nPour footings\t3\t1\r\nBlock walls\t8\t2\r\nRoof trusses\t4\t3\r\n");
    let reading = rows.guess(false);
    assert_eq!((reading.kinds.as_slice(), reading.headings), ([Kind::Name, Kind::Duration, Kind::Predecessors].as_slice(), false));
    assert_eq!(said(&rows.plan(&doc(), &reading).unwrap()), ["A1000 Excavate 40h", "A1010 Pour footings 24h < A1000FS", "A1020 Block walls 64h < A1010FS", "A1030 Roof trusses 32h < A1020FS"]);
}

/// What a server or an AI app could send that the window never does.
#[test]
fn rows_that_do_not_fit_are_refused_whole() {
    let mut session = Session::new(doc()).unwrap();
    session.schedule().unwrap();
    let wbs = session.document().wbs_names.keys().next().unwrap().clone();
    let good = plan("Excavate\t5\t\nPour\t3\t1").change(&wbs);
    let Change::AddActivities { rows, .. } = &good else { unreachable!() };
    let try_with = |edit: &dyn Fn(&mut Vec<NewActivity>)| { let mut rows = rows.clone(); edit(&mut rows); session.review_pasted_rows(Change::AddActivities { wbs: wbs.clone(), rows }, false).map(|_| ()) };
    assert!(try_with(&|_| {}).is_ok());
    type Edit = fn(&mut Vec<NewActivity>);
    let edits: [(&str, Edit); 10] = [
        ("already exists", |rows| rows[1].id = "a1000".into()), ("linked to itself", |rows| rows[1].predecessors[0].id = "A1010".into()),
        ("Unknown activity", |rows| rows[1].predecessors[0].id = "NONE".into()), ("already a predecessor", |rows| { let again = rows[1].predecessors[0].clone(); rows[1].predecessors.push(again); }),
        ("", |rows| rows[0].id = "A 10".into()), ("", |rows| rows[0].name = "x".repeat(4000)), ("", |rows| rows[0].start = Some("soon".into())), ("", |rows| rows[0].activity_type = Some("nothing".into())),
        ("", |rows| rows[1].predecessors[0].relationship_type = "XX".into()), ("Enter at least one", |rows| rows.clear()),
    ];
    for (n, (what, edit)) in edits.into_iter().enumerate() {
        let error = try_with(&edit).err().unwrap_or_else(|| panic!("edit {n} {what} was taken"));
        assert!(error.contains(what), "{what}: {error}");
    }
    assert!(session.review_pasted_rows(Change::AddActivities { wbs: "NOWHERE".into(), rows: rows.clone() }, false).is_err());
}

/// The copied rows, saved and scheduled as one change, on this computer and on a server alike.
#[test]
fn the_changes_make_a_schedule_in_one_step() {
    let mut session = Session::new(doc()).unwrap();
    let plan = plan("Excavate\t5\t\nPour footings\t3\t1\nBlock walls\t8\t2\nHand over\t0\t3");
    let wbs = session.document().wbs_names.keys().next().unwrap().clone();
    let state = { session.schedule().unwrap(); session.state().clone() };
    let staged = activity_network::stage(ProjectRevision { revision: 1, state }, &activity_network::Request { expected_revision: 1, changes: vec![plan.change(&wbs)], schedule: true }).unwrap();
    let calculated = &staged.state().calculation.as_ref().unwrap().activities;
    let of = |id: &str, field: &str| calculated.iter().find(|a| a.key.activity == id).unwrap().values.get(field).cloned().unwrap_or_default();
    assert_eq!((of("A1000", "early_start_date").as_str(), of("A1020", "early_end_date").as_str()), ("2027-01-04 08:00", "2027-01-25 17:00"));
    assert_eq!(staged.document().input.activities.iter().find(|a| a.id == "A1030").unwrap().activity_type, "finish_milestone");
}

#[test]
fn a_planning_programs_table_with_headings() {
    let plan = plan("ID\tTask Name\tDuration\tStart\tFinish\tPredecessors\n1\tSite setup\t1 wk\tMon 1/4/27\tFri 1/8/27\t\n2\tExcavate\t10 days\tMon 1/11/27\tFri 1/22/27\t1\n3\tFootings\t5 days?\tMon 1/18/27\tFri 1/22/27\t2SS+5 days,1FF-1d\n4\tCure\t2 edays\t\t\t3FS+50%");
    assert_eq!(said(&plan), ["A1000 Site setup 40h", "A1010 Excavate 80h < A1000FS", "A1020 Footings 40h < A1010SS+40, A1000FF-8", "A1030 Cure 16h"]);
    assert_eq!(plan.rows[3].problems, [(5, "The lag in 3FS+50% could not be read.".to_owned())]);
}

#[test]
fn row_numbers_as_the_sheet_shows_them() {
    // Copied with its headings from the top of the sheet: the first activity stands in row 2.
    assert_eq!(said(&plan("Activity\tDays\tAfter\nA\t1\t\nB\t1\t2\nC\t1\t3")), ["A1000 A 8h", "A1010 B 8h < A1000FS", "A1020 C 8h < A1010FS"]);
    // The headings were not counted, or were left out of the copy, or the rows stood further down.
    assert_eq!(plan("Activity\tDays\tAfter\nA\t1\t\nB\t1\t1\nC\t1\t2").rows[2].links[0].from, "A1010");
    assert_eq!(plan("Clear\t1\t\nStrip\t1\t12\nGrade\t1\t13").rows[2].links[0].from, "A1010");
    // An empty row between is counted, because the sheet counts it.
    assert_eq!(plan("Clear\t1\t\n\t\t\nStrip\t1\t1\nGrade\t1\t3").rows[2].links[0].from, "A1010");
}

#[test]
fn ids_are_kept_and_taken_ones_get_a_new_one() {
    let mut project = doc();
    project.activity_names.insert("A1000".into(), "Already here".into());
    let rows = read("Activity ID\tActivity Name\tOriginal Duration\tPredecessors\nA1000\tPour\t3\t\nS-20\tStrip\t2\ta1000FS+1d\nX1\tJoin\t1\tS-20 SS, NONE");
    let plan = rows.plan(&project, &rows.guess(false)).unwrap();
    assert_eq!(said(&plan), ["A1010 Pour 24h", "S-20 Strip 16h < A1010FS+8", "X1 Join 8h < S-20SS"]);
    assert_eq!((plan.rows[0].renumbered.as_deref(), plan.renumbered()), (Some("Activity ID A1000 is taken, so this row gets a new one."), 1));
    assert_eq!(plan.rows[2].problems, [(3, "NONE is no row here and no activity of the project.".to_owned())]);
    // A row can follow an activity that is in the project already.
    let rows = read("Paint\t2\tA1000");
    assert_eq!(rows.plan(&project, &rows.guess(false)).unwrap().rows[0].links[0].from, "A1000");
}

#[test]
fn other_languages_and_their_numbers() {
    assert_eq!(said(&plan("Nr.\tVorgangsname\tDauer\tVorgänger\n1\tAushub\t2,5 Tage\t\n2\tFundament\t1 Woche\t1EA+1 Tag\n3\tWände\t16 Std.\t2AA")), ["A1000 Aushub 20h", "A1010 Fundament 40h < A1000FS+8", "A1020 Wände 16h < A1010SS"]);
    assert_eq!(said(&plan("Название\tДлительность\tПредшественники\nКотлован\t5 дней\t\nФундамент\t1 нед.\t2ОН")), ["A1000 Котлован 40h", "A1010 Фундамент 40h < A1000FS"]);
    assert_eq!(said(&plan("作業名\t期間\t先行作業\n掘削\t5日\t\n基礎\t3日\t2")), ["A1000 掘削 40h", "A1010 基礎 24h < A1000FS"]);
    assert_eq!(said(&plan("Görev Adı\tSüre\tÖncüller\nKazı\t5 gün\t\nTemel\t1 hafta\t2")), ["A1000 Kazı 40h", "A1010 Temel 40h < A1000FS"]);
}

#[test]
fn dates_stand_in_where_there_are_no_durations() {
    // 4 to 8 January is a working week; without links the start holds the activity.
    assert_eq!(said(&plan("Task\tStart\tFinish\nSurvey\t4-Jan-27\t8-Jan-27\nDesign\t11-Jan-27\t12-Jan-27")), ["A1000 Survey 40h", "A1010 Design 16h from 2027-01-11 08:00"]);
    let day_first = read("Task\tStart\tFinish\nSurvey\t04/01/2027\t08/01/2027\nDesign\t11/01/2027\t22/01/2027");
    assert!(day_first.guess(false).day_first, "22 is no month");
    assert_eq!(said(&day_first.plan(&doc(), &day_first.guess(false)).unwrap())[1], "A1010 Design 80h from 2027-01-11 08:00");
    for (text, day_first) in [("2027-01-04", false), ("4-Jan-27", false), ("Mon 1/4/27", false), ("04.01.2027 08:00", true), ("January 4, 2027", false), ("4 janv. 2027", true), ("2027年1月4日", false), ("4 ene 2027", true), ("1/4/2027 8:00 AM", false)] {
        assert_eq!(day(text, day_first), NaiveDate::from_ymd_opt(2027, 1, 4), "{text}");
    }
    assert_eq!((day("5", false), day("Pour", false), day("1.5", true), day("2/30/2027", false)), (None, None, None, None));
}

#[test]
fn only_names_take_the_usual_duration() {
    let plan = plan("Excavate\nPour footings\nBlock walls");
    assert_eq!(said(&plan), ["A1000 Excavate 40h", "A1010 Pour footings 40h", "A1020 Block walls 40h"]);
    assert!(plan.rows.iter().all(|row| row.usual));
}

#[test]
fn lengths_of_time_as_people_write_them() {
    let calendar = &doc().input.calendar;
    for (text, minutes) in [("5", 2400), ("5d", 2400), ("5 days", 2400), ("0.5", 240), ("1,5", 720), ("1w 2d", 3360), ("40h", 2400), ("40 hrs", 2400), ("90 min", 90), ("1 mo", 9600), ("2 semaines", 4800), ("3 jours", 1440), ("3 giorni", 1440), ("2 minggu", 4800), ("3 hari", 1440), ("8 jam", 480), ("3 dni", 1440), ("0", 0), ("3 eds", -1), ("soon", -1), ("", -1), ("-2", -1), ("A1000", -1)] {
        assert_eq!(Unit::Days.minutes(text, calendar).unwrap_or(-1), minutes, "{text}");
    }
    assert_eq!((Unit::Hours.minutes("1,000", calendar), Unit::Weeks.minutes("2", calendar)), (Some(60_000), Some(4800)));
    let heads = |text: &str| heading(text);
    assert_eq!((heads("Duration (hours)"), heads("Days"), heads("Duration"), heads("Excavate")), (Some((Kind::Duration, Some(Unit::Hours))), Some((Kind::Duration, Some(Unit::Days))), Some((Kind::Duration, None)), None));
}

#[test]
fn cells_with_tabs_breaks_and_quotation_marks() {
    let rows = read("\"Pour \"\"A\"\" wall\r\nand slab\"\t3\r\n6\" pipe\t2\r\n");
    assert_eq!(rows.lines.iter().map(|line| line.cells[0].as_str()).collect::<Vec<_>>(), ["Pour \"A\" wall and slab", "6\" pipe"]);
    assert_eq!(Pasted::read("one cell"), None);
    assert_eq!(Pasted::read(" \t \r\n"), None);
    assert!(Pasted::read("a\tb").is_some());
}

#[test]
fn what_cannot_be_added_says_so() {
    let rows = read("5\t3\n2\t1");
    assert_eq!(rows.plan(&doc(), &rows.guess(false)).unwrap_err(), "Say which column holds the activity names.");
    let many: String = (0..=MOST_ROWS).map(|n| format!("Work {n}\t1\n")).collect();
    assert!(read(&many).plan(&doc(), &read(&many).guess(false)).unwrap_err().starts_with("These are 2001 rows."));
    let rows = read("Excavate\t5\t2\nPour\tfive\t1\n\t3\t");
    let plan = rows.plan(&doc(), &Reading { kinds: vec![Kind::Name, Kind::Duration, Kind::Predecessors], headings: false, unit: Unit::Days, day_first: false }).unwrap();
    assert_eq!((plan.nameless, plan.unread(), plan.links()), (1, 1, 2));
    assert_eq!(plan.rows[1].problems, [(1, "five is not a duration.".to_owned())]);
}

/// How long a long sheet takes, printed by `--ignored --nocapture`; the size of the project it goes into counts as well.
#[test]
#[ignore = "a measurement"]
fn how_long_a_long_sheet_takes() {
    let mut session = Session::new(doc()).unwrap();
    session.schedule().unwrap();
    let wbs = session.document().wbs_names.keys().next().unwrap().clone();
    for rows in [250, 500, 1000, 2000] {
        let text: String = (1..=rows).map(|n| format!("Work {n}\t{}\t{}\n", n % 9 + 1, if n > 1 { (n - 1).to_string() } else { String::new() })).collect();
        let start = std::time::Instant::now();
        let plan = plan(&text);
        let read = start.elapsed();
        let preview = session.review_pasted_rows(plan.change(&wbs), true).unwrap();
        println!("{rows} rows (read {read:.2?}, added and scheduled {:.2?})", start.elapsed() - read);
        assert!(preview.lines().len() > rows);
    }
}
