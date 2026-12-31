//! SAM's own dates against the ones Microsoft Project saved in its.mpp files: SAM_MPP_SAMPLES names a folder of samples (the ones of
//! crates/exchange/tests/mpp_samples.rs). It reports; without the folder it passes without running.
use sam_exchange::{msp_xml::Format, project_import::ImportContext};
use std::collections::BTreeMap;

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
/// The text of `tag` in one element of the kept XML.
fn text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let from = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    Some(&xml[from..from + xml[from..].find('<')?])
}

/// The project's own XML, as the preview keeps it.
fn kept_xml(preview: &sam_exchange::msp_xml::MspPreview) -> String {
    let kept = String::from_utf8_lossy(&preview.document.source_xer.as_ref().unwrap().bytes).into_owned();
    String::from_utf8(base64(kept.split("xml_base64").nth(1).unwrap().split("%R\t").nth(1).unwrap().split_whitespace().next().unwrap())).unwrap()
}

#[test]
fn sams_dates_beside_the_files_own() {
    let Some(folder) = std::env::var_os("SAM_MPP_SAMPLES") else { return };
    let (mut files, mut whole, mut tasks, mut same, mut day, mut missing, mut by_hand, mut by_hand_same, mut refused) = (0, 0, 0, 0, 0, 0, 0, 0, BTreeMap::<String, usize>::new());
    let mut different = Vec::new();
    let mut paths: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "mpp")).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap();
        let (preview, mut session) = match sam_commands::msp_exchange::import_check(Format::Mpp, bytes, context()) { Ok(x) => x, Err(e) => {
            // Its XML, to see what stopped it.
            if let (Ok(preview), Some(to)) = (sam_exchange::msp_xml::preview(Format::Mpp, std::fs::read(&path).unwrap(), context()), std::env::var_os("SAM_MPP_DUMP")) {
                std::fs::write(std::path::PathBuf::from(to).join(format!("{name}.xml")), kept_xml(&preview)).unwrap();
            }
            println!("REFUSE {name}\t{e}"); *refused.entry(e.chars().take(60).collect()).or_default() += 1; continue } };
        if let Err(e) = session.schedule() { *refused.entry(format!("schedule: {}", e.chars().take(80).collect::<String>())).or_default() += 1; continue }
        let xml = kept_xml(&preview);
        let head = xml.split("<Tasks>").next().unwrap();
        println!("FILE {name}\t{}\t{}\t{}", text(head, "StartDate").unwrap_or(""), text(head, "StatusDate").unwrap_or(""), text(head, "CurrentDate").unwrap_or(""));
        let mut own = BTreeMap::new();
        for task in xml.split("<Task>").skip(1) {
            let task = task.split("</Task>").next().unwrap();
            if text(task, "Summary") == Some("1") || text(task, "Active") == Some("0") { continue }
            if let (Some(id), Some(start), Some(finish)) = (text(task, "ID"), text(task, "Start"), text(task, "Finish")) {
                own.insert(id.to_owned(), (start[..16].replace('T', " "), finish[..16].replace('T', " "), task.contains("<Manual>1")));
            }
        }
        files += 1;
        let Some(calc) = session.state().calculation.as_ref() else { println!("no results in {name}"); continue };
        let doc: BTreeMap<String, serde_json::Value> = session.document().input.activities.iter().map(|a| (a.id.clone(), serde_json::to_value(a).unwrap())).collect();
        if files == 1 { println!("KEYS {:?}", doc.values().next().unwrap().as_object().unwrap().keys().collect::<Vec<_>>()); }
        let mut all = true;
        for a in &calc.activities {
            let id = a.key.activity.as_str();
            let Some((start, finish, manual)) = own.get(id) else { missing += 1; continue };
            let done = doc[id].clone();
            let got = |keys: [&str; 2]| done.get(keys[0]).and_then(|v| v.as_str()).or_else(|| a.values.get(keys[1]).map(String::as_str)).unwrap_or_default().replace('T', " ").chars().take(16).collect::<String>();
            let (s, f) = (got(["actual_start", "early_start_date"]), got(["actual_finish", "early_end_date"]));
            tasks += 1;
            if *manual { by_hand += 1 }
            if s == *start && f == *finish { same += 1; if *manual { by_hand_same += 1 } } else {
                all = false;
                if s.get(..10) == start.get(..10) && f.get(..10) == finish.get(..10) { day += 1 }
                let raw = xml.split("<Task>").skip(1).map(|t| t.split("</Task>").next().unwrap()).find(|t| text(t, "ID") == Some(id)).unwrap_or("");
                let facts = ["Duration", "RemainingDuration", "PercentComplete", "ConstraintType", "ConstraintDate", "ActualStart", "ActualFinish", "Milestone", "Type", "EffortDriven", "LevelingDelay", "Stop", "Resume", "Estimated"].iter().filter_map(|k| text(raw, k).map(|v| format!("{k}={v}"))).collect::<Vec<_>>().join(" ");
                let links = raw.matches("<PredecessorLink>").count();
                different.push(format!("{name}\t{id}\t{facts} links={links}{}\tSAM {s} - {f}\tfile {start} - {finish}", if *manual { " (placed by hand)" } else { "" }));
            }
        }
        if let (false, Some(to)) = (all, std::env::var_os("SAM_MPP_DUMP")) { std::fs::write(std::path::PathBuf::from(to).join(format!("{name}.xml")), &xml).unwrap(); }
        whole += usize::from(all);
    }
    println!("RESULT files {files}, whole files the same {whole}; tasks {tasks}, same to the minute {same}, another time on the same day {day}, other days {}; placed by hand {by_hand}, of them the same {by_hand_same}; not found in the file {missing}", tasks - same - day);
    println!("REFUSED {refused:#?}");
    for d in &different { println!("DIFF {d}"); }
}

fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, _ => 63 };
    let mut out = Vec::new();
    for chunk in text.trim_end_matches('=').as_bytes().chunks(4) {
        let n = chunk.iter().fold(0u32, |n, c| n << 6 | u32::from(value(*c))) << (6 * (4 - chunk.len()));
        out.extend(&n.to_be_bytes()[1..chunk.len()]);
    }
    out
}

/// One small project as Microsoft Project writes it: Monday to Friday, 8 to 12 and 13 to 17, from Monday.
fn small(name: &str, head: &str, tasks: &str, rest: &str) -> Vec<u8> {
    let days: String = (1..=7).map(|day| if (2..=6).contains(&day) {
        format!("<WeekDay><DayType>{day}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>")
    } else { format!("<WeekDay><DayType>{day}</DayType><DayWorking>0</DayWorking></WeekDay>") }).collect();
    format!("<Project xmlns=\"http://schemas.microsoft.com/project\"><Name>{name}</Name><ScheduleFromStart>1</ScheduleFromStart><StartDate>2026-11-02T08:00:00</StartDate>{head}<MinutesPerDay>480</MinutesPerDay><MinutesPerWeek>2400</MinutesPerWeek><DaysPerMonth>20</DaysPerMonth><CalendarUID>1</CalendarUID><Calendars><Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><WeekDays>{days}</WeekDays></Calendar></Calendars><Tasks>{tasks}</Tasks>{rest}</Project>").into_bytes()
}
/// A task of `hours` from `start` to `finish` (month-day and hour), with `more` of its fields and the task it follows.
fn task(id: u32, hours: u32, start: &str, finish: &str, more: &str, after: Option<u32>) -> String {
    let link = after.map(|p| format!("<PredecessorLink><PredecessorUID>{p}</PredecessorUID><Type>1</Type><LinkLag>0</LinkLag><LagFormat>7</LagFormat></PredecessorLink>")).unwrap_or_default();
    format!("<Task><UID>{id}</UID><ID>{id}</ID><Name>Work {id}</Name><OutlineLevel>1</OutlineLevel><Start>2026-{start}:00:00</Start><Finish>2026-{finish}:00:00</Finish><Duration>PT{hours}H0M0S</Duration>{more}{link}</Task>")
}
/// The dates SAM shows, `MM-DD HH`, and the report's notes.
fn dates(bytes: Vec<u8>) -> (BTreeMap<String, (String, String)>, Vec<String>, sam_commands::Session) {
    let (preview, mut session) = sam_commands::msp_exchange::import_check(Format::Xml, bytes, context()).unwrap();
    session.schedule().unwrap();
    let doc: BTreeMap<String, (Option<String>, Option<String>)> = session.document().input.activities.iter().map(|a| (a.id.clone(), (a.actual_start.clone(), a.actual_finish.clone()))).collect();
    let short = |t: &str| t[5..13].to_owned();
    let shown = session.state().calculation.as_ref().unwrap().activities.iter().map(|a| {
        let (start, finish) = &doc[&a.key.activity];
        (a.key.activity.clone(), (short(start.as_ref().unwrap_or(&a.values["early_start_date"])), short(finish.as_ref().unwrap_or(&a.values["early_end_date"]))))
    }).collect();
    (shown, preview.report.notes, session)
}
fn has(notes: &[String], words: &str) {
    assert!(notes.iter().any(|n| n.contains(words)), "no note says {words:?}: {notes:#?}");
}
fn is(shown: &BTreeMap<String, (String, String)>, id: &str, start: &str, finish: &str) {
    assert_eq!(shown[id], (start.to_owned(), finish.to_owned()), "activity {id}");
}

#[test]
fn a_task_placed_by_hand_or_moved_by_leveling_keeps_its_dates() {
    let tasks = task(1, 16, "11-02T08", "11-03T17", "", None) + &task(2, 8, "11-10T08", "11-10T17", "<Manual>1</Manual>", None)
        + &task(3, 8, "11-04T08", "11-04T17", "", Some(1)) + &task(4, 8, "11-12T08", "11-12T17", "", Some(1)) + &task(5, 8, "11-04T08", "11-04T17", "<Manual>1</Manual>", Some(1));
    let (shown, notes, session) = dates(small("Tower", "", &tasks, ""));
    is(&shown, "2", "11-10 08", "11-10 17");
    is(&shown, "4", "11-12 08", "11-12 17");
    // What a link gives its date needs no constraint, by hand or not.
    let held: Vec<&str> = session.document().input.activities.iter().filter(|a| !a.constraints.is_empty()).map(|a| a.id.as_str()).collect();
    assert_eq!(held, ["2", "4"]);
    has(&notes, "Tasks placed by hand in Microsoft Project: 1.");
    has(&notes, "for example after leveling: 1.");
    has(&notes, "the same as in the file for all 5 tasks");
}

#[test]
fn progress_without_a_status_date_does_not_throw_the_rest_back_to_the_start() {
    let done = "<PercentComplete>100</PercentComplete><RemainingDuration>PT0H0M0S</RemainingDuration><ActualStart>2026-11-02T08:00:00</ActualStart><ActualFinish>2026-11-06T17:00:00</ActualFinish>";
    let tasks = task(1, 40, "11-02T08", "11-06T17", done, None) + &task(2, 16, "11-09T08", "11-10T17", "", Some(1)) + &task(3, 8, "11-11T08", "11-11T17", "", Some(2));
    let (shown, notes, session) = dates(small("Tower", "", &tasks, ""));
    is(&shown, "2", "11-09 08", "11-10 17");
    is(&shown, "3", "11-11 08", "11-11 17");
    assert_eq!(session.document().input.project.data_date, "2026-11-09 08:00");
    assert!(session.document().input.activities.iter().all(|a| a.constraints.is_empty()));
    has(&notes, "The file has progress but no status date.");
    // With a status date the file decides.
    let (_, _, session) = dates(small("Tower", "<StatusDate>2026-11-12T08:00:00</StatusDate>", &tasks, ""));
    assert_eq!(session.document().input.project.data_date, "2026-11-12 08:00");
}

#[test]
fn work_before_the_projects_own_start_stays_there() {
    let early = "<ConstraintType>4</ConstraintType><ConstraintDate>2026-10-26T08:00:00</ConstraintDate>";
    let (shown, notes, _) = dates(small("Tower", "", &(task(1, 8, "10-26T08", "10-26T17", early, None) + &task(2, 8, "11-02T08", "11-02T17", "", None)), ""));
    is(&shown, "1", "10-26 08", "10-26 17");
    is(&shown, "2", "11-02 08", "11-02 17");
    has(&notes, "before the project's own start of 2026-11-02 08:00");
}

#[test]
fn a_milestone_stands_where_the_file_has_it_and_one_that_takes_time_is_a_task() {
    let mark = "<Milestone>1</Milestone>";
    let tasks = task(1, 8, "11-02T08", "11-02T17", "", None) + &task(2, 0, "11-02T17", "11-02T17", mark, Some(1)) + &task(3, 0, "11-02T08", "11-02T08", mark, None) + &task(4, 16, "11-03T08", "11-04T17", mark, Some(2));
    let (shown, notes, session) = dates(small("Tower", "", &tasks, ""));
    let kind = |id: &str| session.document().input.activities.iter().find(|a| a.id == id).unwrap().activity_type.clone();
    assert_eq!([kind("2"), kind("3"), kind("4")], ["finish_milestone", "start_milestone", "task_dependent"]);
    is(&shown, "2", "11-02 17", "11-02 17");
    is(&shown, "4", "11-03 08", "11-04 17");
    has(&notes, "Tasks marked as milestones that take time: 1.");
}

#[test]
fn long_names_materials_and_early_costs_refuse_no_file() {
    let rest = "<Resources><Resource><UID>1</UID><ID>1</ID><Name>Concrete</Name><Type>0</Type><MaterialLabel>m³</MaterialLabel><MaxUnits>1</MaxUnits><StandardRate>210</StandardRate></Resource><Resource><UID>2</UID><ID>2</ID><Name>Crew</Name><Type>1</Type><MaxUnits>1</MaxUnits></Resource></Resources>\
        <Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>45</Units><Work>PT45H0M0S</Work></Assignment>\
        <Assignment><UID>2</UID><TaskUID>1</TaskUID><ResourceUID>2</ResourceUID><Units>1</Units><Work>PT8H0M0S</Work><ActualCost>3000</ActualCost></Assignment></Assignments>";
    let name = "Highway 5 Bridge Replacement and Approach Works Phase 2";
    let (_, notes, session) = dates(small(name, "", &task(1, 8, "11-02T08", "11-02T17", "", None), rest));
    let document = session.document();
    assert_eq!((document.input.project.id.as_str(), document.name.as_str()), ("Highway 5 Bridge Replacement and", name));
    assert_eq!(document.resource_directory.len(), 2);
    assert!(document.resource_directory[0].capacity_units_per_hour.is_none());
    assert_eq!(document.input.activities[0].resources.len(), 1);
    let details = sam_domain::resource_details::read(document).unwrap();
    use sam_domain::resource_details::Record::{Material, MaterialAssignment};
    assert!(details.iter().any(|r| matches!(r, Material { base_unit, price_per_base_unit: Some(price), .. } if base_unit == "m³" && price.amount == "210")));
    assert!(details.iter().any(|r| matches!(r, MaterialAssignment { activity_id, planned, remaining, .. } if activity_id == "1" && planned == "45" && remaining == "45")));
    session.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap();
    has(&notes, "Costs already paid on tasks that have not started: 1.");
}

#[test]
fn the_report_names_what_sam_dates_differently() {
    // Five days of work in the file's own dates over eight: a split task, which SAM keeps in one piece.
    let (_, notes, _) = dates(small("Tower", "", &(task(1, 8, "11-02T08", "11-02T17", "", None) + &task(2, 40, "11-03T08", "11-12T17", "", Some(1))), ""));
    has(&notes, "the same as in the file for 1 of 2 tasks. Check the others before you rely on them: 2 Work 2. The last task finishes on 2026-11-12 in the file and on 2026-11-09 in SAM.");
}

#[test]
fn every_task_with_other_dates_is_there_however_many_they_are() {
    // The sentence names five of them; the window lists them all.
    let tasks: String = (1..=9).map(|n| task(n, 40, "11-03T08", "11-12T17", "", None)).collect();
    let (preview, _) = sam_commands::msp_exchange::import_check(Format::Xml, small("Tower", "", &tasks, ""), context()).unwrap();
    has(&preview.report.notes, "for 0 of 9 tasks.");
    has(&preview.report.notes, "and 4 more.");
    assert_eq!(preview.apart.iter().map(|one| one.task.clone()).collect::<Vec<_>>(), (1..=9).map(|n| format!("{n} Work {n}")).collect::<Vec<_>>());
    assert_eq!(preview.apart[8].file, ["2026-11-03 08:00".to_owned(), "2026-11-12 17:00".into()]);
}

#[test]
fn a_crew_on_a_milestone_is_left_out_and_a_crews_week_counts_beside_the_tasks_calendar() {
    // Work 2 has a calendar of all seven days; its crew works Monday to Friday, so the weekend stays free unless the file says otherwise.
    let mut bytes = String::from_utf8(small("Tower", "", &(task(1, 0, "11-02T08", "11-02T08", "<Milestone>1</Milestone>", None)
        + &task(2, 16, "11-06T08", "11-09T17", "<ConstraintType>4</ConstraintType><ConstraintDate>2026-11-06T08:00:00</ConstraintDate><CalendarUID>2</CalendarUID><IgnoreResourceCalendar>0</IgnoreResourceCalendar>", None)),
        "<Resources><Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><CalendarUID>1</CalendarUID></Resource></Resources><Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Work>PT0H0M0S</Work></Assignment><Assignment><UID>2</UID><TaskUID>2</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Work>PT16H0M0S</Work></Assignment></Assignments>")).unwrap();
    let days: String = (1..=7).map(|day| format!("<WeekDay><DayType>{day}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>")).collect();
    bytes = bytes.replace("</Calendars>", &format!("<Calendar><UID>2</UID><Name>Every day</Name><IsBaseCalendar>1</IsBaseCalendar><WeekDays>{days}</WeekDays></Calendar></Calendars>"));
    let (shown, notes, _) = dates(bytes.clone().into_bytes());
    is(&shown, "2", "11-06 08", "11-09 17");
    has(&notes, "Resources on milestones: 1.");
    let (shown, _, _) = dates(bytes.replace("<IgnoreResourceCalendar>0<", "<IgnoreResourceCalendar>1<").into_bytes());
    is(&shown, "2", "11-06 08", "11-07 17");
}

/// Files for Microsoft Project itself: SAM_MSP_KIT names a folder that gets each project of SAM_MSP_FROM (.xer and.mpp) as SAM's XML,
/// NAME.xml, with SAM's own dates beside it, NAME.tsv. Without it, it does not run.
#[test]
fn files_for_microsoft_project() {
    let (Some(from), Some(to)) = (std::env::var_os("SAM_MSP_FROM"), std::env::var_os("SAM_MSP_KIT")) else { return };
    let to = std::path::PathBuf::from(to);
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let mut session = match path.extension().and_then(|e| e.to_str()) {
            Some(kind @ ("mpp" | "xml")) => match sam_commands::msp_exchange::import_check(if kind == "mpp" { Format::Mpp } else { Format::Xml }, std::fs::read(&path).unwrap(), context()) { Ok(x) => x.1, Err(e) => { println!("KIT {name}: {e}"); continue } },
            _ => match sam_commands::preview_workspace_xer(&path, sam_exchange::TextEncoding::Windows1252, context()) {
                Ok(list) => sam_commands::Session::new(list.into_iter().next().unwrap().document).unwrap(),
                Err(e) => { println!("KIT {name}: {e}"); continue }
            },
        };
        if let Err(e) = session.schedule() { println!("KIT {name}: {e}"); continue }
        let (xml, dates) = (to.join(format!("{name}.xml")), to.join(format!("{name}.tsv")));
        std::fs::remove_file(&xml).ok();
        if let Err(e) = session.export_msp(&xml) { println!("KIT {name}: {e}"); continue }
        let mpp = to.join(format!("{name}.mpp"));
        std::fs::remove_file(&mpp).ok();
        if let Err(e) = session.export_mpp(&mpp) { println!("KIT {name}: no .mpp: {e}"); } else {
            // SAM reads its own.mpp back with the same dates.
            let (_, mut again) = sam_commands::msp_exchange::import_check(Format::Mpp, std::fs::read(&mpp).unwrap(), context()).unwrap_or_else(|e| panic!("{name}: {e}"));
            let read = again.schedule().map(|_| shown(&again));
            let other = read.map(|read| shown(&session).iter().filter(|(id, d)| read.get(*id) != Some(d)).map(|(id, d)| format!("{id} {d:?} is {:?}", read.get(id))).collect::<Vec<_>>());
            println!("KIT {name}: own .mpp read back, other dates: {:?}", other.map(|o| (o.len(), o.into_iter().take(3).collect::<Vec<_>>())));
        }
        let actual: BTreeMap<&str, _> = session.document().input.activities.iter().map(|a| (a.id.as_str(), (a.actual_start.clone(), a.actual_finish.clone()))).collect();
        let rows: String = session.state().calculation.as_ref().unwrap().activities.iter().map(|a| {
            let id = a.key.activity.as_str();
            let (start, finish) = actual[id].clone();
            let shown = |actual: Option<String>, key: &str| actual.or_else(|| a.values.get(key).cloned()).unwrap_or_default().replace('T', " ").chars().take(16).collect::<String>();
            format!("{id}\t{}\t{}\n", shown(start, "early_start_date"), shown(finish, "early_end_date"))
        }).collect();
        std::fs::write(dates, &rows).unwrap();
        // What SAM says about the same project, by its other writer.
        let xer = to.join(format!("{name}.xer"));
        std::fs::remove_file(&xer).ok();
        let currency = session.project_currency();
        if let Err(e) = session.export_xer(&xer, "2026-12-28", &currency) { println!("KIT {name}: no XER: {e}"); }
        println!("KIT {name}: {} activities", rows.lines().count());
        // And the same project after an hour of a planner's work, NAME.edit.xml.
        if path.extension().is_some_and(|e| e == "xer") { continue }
        match edited(&session) {
            Err(e) => println!("KIT {name}: not edited: {e}"),
            Ok((later, what)) => {
                let xml = to.join(format!("{name}.edit.xml"));
                std::fs::remove_file(&xml).ok();
                if let Err(e) = later.export_msp(&xml) { println!("KIT {name}: edited: {e}"); continue }
                std::fs::remove_file(to.join(format!("{name}.edit.mpp"))).ok();
                if let Err(e) = later.export_mpp(&to.join(format!("{name}.edit.mpp"))) { println!("KIT {name}: edited: no .mpp: {e}"); }
                let dates = shown(&later);
                let rows: String = later.document().input.activities.iter().map(|a| { let (start, finish) = &dates[&a.id]; format!("{}\t{start}\t{finish}\t{}\n", a.id, later.document().activity_names[&a.id]) }).collect();
                std::fs::write(to.join(format!("{name}.edit.tsv")), rows).unwrap();
                // The file reads back as the same schedule.
                let (_, mut again) = sam_commands::msp_exchange::import_check(Format::Xml, std::fs::read(&xml).unwrap(), context()).unwrap();
                let read = again.schedule().map(|_| shown(&again));
                let other = read.map(|read| dates.iter().filter(|(id, d)| read.get(*id) != Some(d)).map(|(id, d)| format!("{id} {d:?} is {:?}", read.get(id))).collect::<Vec<_>>());
                println!("KIT {name}: edited: {what}; read back, other dates: {:?}", other.map(|o| (o.len(), o.into_iter().take(3).collect::<Vec<_>>())));
            }
        }
    }
}
/// Each activity's start and finish as SAM shows them.
fn shown(session: &sam_commands::Session) -> BTreeMap<String, (String, String)> {
    let actual: BTreeMap<&str, _> = session.document().input.activities.iter().map(|a| (a.id.as_str(), (a.actual_start.clone(), a.actual_finish.clone()))).collect();
    session.state().calculation.as_ref().unwrap().activities.iter().map(|a| {
        let id = a.key.activity.as_str();
        let (start, finish) = actual[id].clone();
        let shown = |actual: Option<String>, key: &str| actual.or_else(|| a.values.get(key).cloned()).unwrap_or_default().replace('T', " ").chars().take(16).collect::<String>();
        (id.to_owned(), (shown(start, "early_start_date"), shown(finish, "early_end_date")))
    }).collect()
}
/// One link longer, one task longer, one renamed, one new and one gone.
fn edited(session: &sam_commands::Session) -> Result<(sam_commands::Session, String), String> {
    use sam_commands::Command;
    let mut s = sam_commands::Session::new(session.document().clone())?;
    let open: Vec<_> = s.document().input.activities.iter().filter(|a| a.status == "not_started").cloned().collect();
    let mut what = Vec::new();
    if let Some(r) = s.document().input.relationships.iter().find(|r| open.iter().any(|a| a.id == r.successor)).cloned() {
        s.execute(Command::SetRelationshipPrecise { predecessor: r.predecessor.clone(), successor: r.successor.clone(), relationship_type: r.relationship_type.clone(), lag_hours: sam_domain::schedule::SignedHours::from_minutes(r.lag_hours.minutes() + 480) })?;
        what.push(format!("lag {} to {}", r.predecessor, r.successor));
    }
    if let Some(gone) = open.last() {
        s.execute(Command::DeleteActivity { id: gone.id.clone() })?;
        what.push(format!("without {}", gone.id));
    }
    let mut doc = s.document().clone();
    if let Some(at) = doc.input.activities.iter().position(|a| a.status == "not_started" && a.activity_type == "task_dependent" && a.resources.is_empty() && a.duration_hours.minutes() > 0) {
        let a = &mut doc.input.activities[at];
        a.duration_hours = sam_domain::schedule::Hours::from_minutes(a.duration_hours.minutes() + 960);
        a.remaining_duration_hours = a.remaining_duration_hours.map(|_| a.duration_hours);
        what.push(format!("{} two days longer", a.id));
        let mut new = a.clone();
        new.id = "NEW1".into();
        new.constraints.clear();
        new.duration_hours = sam_domain::schedule::Hours::from_minutes(1_440);
        new.remaining_duration_hours = new.remaining_duration_hours.map(|_| new.duration_hours);
        let before = doc.input.activities[at].id.clone();
        doc.input.activities.insert(at + 1, new);
        doc.activity_names.insert("NEW1".into(), "Added in SAM".into());
        doc.input.relationships.push(sam_domain::schedule::Relationship { predecessor: before, successor: "NEW1".into(), relationship_type: "FS".into(), lag_hours: sam_domain::schedule::SignedHours::from_minutes(0) });
    }
    if let Some(name) = open.get(1).and_then(|a| doc.activity_names.get_mut(&a.id)) { name.push_str(" (renamed)"); }
    let mut s = sam_commands::Session::new(doc)?;
    s.schedule()?;
    Ok((s, what.join(", ")))
}

/// Tried in Microsoft Project 2024 on 28 Dec 2026: what these fields say is what it needs to show SAM's progress.
#[test]
fn progress_and_a_pause_are_written_as_microsoft_project_reads_them() {
    let half = "<PercentComplete>50</PercentComplete><ActualStart>2026-11-09T08:00:00</ActualStart><RemainingDuration>PT40H0M0S</RemainingDuration><Stop>2026-11-13T17:00:00</Stop><Resume>2026-11-23T08:00:00</Resume>";
    let tasks = task(1, 40, "11-02T08", "11-10T17", "<PercentComplete>100</PercentComplete><ActualStart>2026-11-02T08:00:00</ActualStart><ActualFinish>2026-11-10T17:00:00</ActualFinish>", None)
        + &task(2, 80, "11-09T08", "11-27T17", half, None) + &task(3, 80, "11-09T08", "11-27T17", half, None) + &task(4, 16, "11-30T08", "12-01T17", "", Some(2));
    let rest = "<Resources><Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type></Resource></Resources><Assignments>\
        <Assignment><UID>1</UID><TaskUID>3</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Work>PT80H0M0S</Work><ActualWork>PT40H0M0S</ActualWork><RemainingWork>PT40H0M0S</RemainingWork></Assignment></Assignments>";
    let (shown, _, session) = dates(small("Tower", "<StatusDate>2026-11-23T08:00:00</StatusDate>", &tasks, rest));
    is(&shown, "2", "11-09 08", "11-27 17");
    is(&shown, "3", "11-09 08", "11-27 17");
    is(&shown, "4", "11-30 08", "12-01 17");
    // As a project that did not come from that program: by an XER.
    let xer = std::env::temp_dir().join(format!("sam-pause-{}.xer", std::process::id()));
    std::fs::remove_file(&xer).ok();
    session.export_xer(&xer, "2026-12-28", "USD").unwrap();
    let mut session = sam_commands::Session::new(sam_commands::preview_workspace_xer(&xer, sam_exchange::TextEncoding::Windows1252, context()).unwrap().remove(0).document).unwrap();
    std::fs::remove_file(&xer).ok();
    session.schedule().unwrap();
    let (bytes, _) = session.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap();
    let xml = String::from_utf8(bytes.clone()).unwrap();
    let part = |tag: &str, inside: &str| xml.split(&format!("<{tag}>")).skip(1).map(|t| t.split(&format!("</{tag}>")).next().unwrap().to_owned()).find(|t| t.contains(inside)).unwrap_or_else(|| panic!("no {tag} with {inside}"));
    let all = |piece: &str, want: &[(&str, &str)]| for (tag, value) in want { assert_eq!(text(piece, tag), Some(*value), "{tag} in {piece}") };
    // Without this line Project counts every task with a resource as not begun.
    all(&xml, &[("ProjectExternallyEdited", "0"), ("HonorConstraints", "1")]);
    // A finished task lasted as long as it took. No baseline was given, so none is written.
    let done = part("Task", "Work 1");
    all(&done, &[("Duration", "PT56H0M0S"), ("ActualDuration", "PT56H0M0S"), ("RemainingDuration", "PT0H0M0S"), ("PercentComplete", "100")]);
    assert!(!xml.contains("<Baseline>"));
    let stopped = [("Stop", "2026-11-13T17:00:00"), ("Resume", "2026-11-23T08:00:00")];
    for name in ["Work 2", "Work 3"] {
        let paused = part("Task", name);
        all(&paused, &stopped);
        all(&paused, &[("Type", "0"), ("ResumeValid", "1"), ("Duration", "PT80H0M0S"), ("ActualDuration", "PT40H0M0S"), ("PercentComplete", "50"), ("Finish", "2026-11-27T17:00:00")]);
    }
    // The pause is in the crew's assignment, and for a task without a crew in one of nobody. Work begins when it began.
    let nobody = xml.split("<Assignment>").skip(1).find(|a| a.contains("-65535") && a.contains("<ActualStart>")).unwrap().to_owned();
    let crew = xml.split("<Assignment>").skip(1).find(|a| !a.contains("-65535")).unwrap();
    for one in [nobody.as_str(), crew] {
        all(one, &stopped);
        all(one, &[("Start", "2026-11-09T08:00:00"), ("ActualStart", "2026-11-09T08:00:00"), ("ActualWork", "PT40H0M0S"), ("RemainingWork", "PT40H0M0S"), ("Work", "PT80H0M0S")]);
    }
    assert_eq!(xml.matches("<ResourceUID>-65535<").count(), 1);
    // SAM reads its own file back as it was: planned durations, types and dates, and no word about the line of nobody.
    let (again, notes, back) = dates(bytes);
    assert_eq!(again, shown);
    assert!(!notes.iter().any(|n| n.contains("unassigned")), "{notes:#?}");
    let facts = |s: &sam_commands::Session| s.document().input.activities.iter().map(|a| { let v = serde_json::to_value(a).unwrap(); ["id", "duration_hours", "remaining_duration_hours", "duration_type", "status", "actual_start", "actual_finish", "resume_date"].map(|k| v.get(k).cloned()) }).collect::<Vec<_>>();
    assert_eq!(facts(&back), facts(&session));
}

#[test]
fn a_project_priced_in_canadian_dollars_is_written_in_them() {
    let rest = "<Resources><Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><StandardRate>85</StandardRate><StandardRateFormat>2</StandardRateFormat><Rates><Rate><RatesFrom>1984-01-01T00:00:00</RatesFrom><RatesTo>2049-12-31T23:59:00</RatesTo><RateTable>0</RateTable><StandardRate>85</StandardRate><StandardRateFormat>2</StandardRateFormat></Rate></Rates></Resource></Resources>\
        <Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Work>PT8H0M0S</Work></Assignment></Assignments>";
    let (_, _, session) = dates(small("Tower", "<CurrencyCode>CAD</CurrencyCode>", &task(1, 8, "11-02T08", "11-02T17", "", None), rest));
    assert_eq!(session.project_currency(), "CAD");
    let (xml, _) = session.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap();
    assert!(String::from_utf8(xml.clone()).unwrap().contains("<CurrencyCode>CAD</CurrencyCode>"));
    // And back again: still Canadian dollars.
    let (_, again) = sam_commands::msp_exchange::import_check(Format::Xml, xml, context()).unwrap();
    assert_eq!(again.project_currency(), "CAD");
}

/// Open work waits for the data date in SAM. In Project it would begin with the project, so the file says "start no earlier than" for it, as
/// that program's own "Reschedule uncompleted work" does, and SAM takes that out again when it reads the file.
#[test]
fn open_work_waits_for_the_data_date_in_project_too() {
    let tasks = [task(2, 16, "11-02T08", "11-03T17", "", None), task(3, 4, "11-04T08", "11-04T12", "", Some(2))].concat();
    let (shown, _, session) = dates(small("Wait", "<StatusDate>2026-11-16T08:00:00</StatusDate>", &tasks, ""));
    is(&shown, "2", "11-16 08", "11-17 17");
    let xer = std::env::temp_dir().join(format!("sam-wait-{}.xer", std::process::id()));
    std::fs::remove_file(&xer).ok();
    session.export_xer(&xer, "2026-12-28", "USD").unwrap();
    let mut session = sam_commands::Session::new(sam_commands::preview_workspace_xer(&xer, sam_exchange::TextEncoding::Windows1252, context()).unwrap().remove(0).document).unwrap();
    std::fs::remove_file(&xer).ok();
    session.schedule().unwrap();
    let (bytes, _) = session.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap();
    let xml = String::from_utf8(bytes.clone()).unwrap();
    let of = |name: &str| xml.split("<Task>").find(|t| t.contains(name)).unwrap().to_owned();
    assert_eq!((text(&of("Work 2"), "ConstraintType"), text(&of("Work 2"), "ConstraintDate")), (Some("4"), Some("2026-11-16T08:00:00")));
    assert_eq!(text(&of("Work 3"), "ConstraintType"), Some("0"));
    // Less than a day and nobody on it: without a row for its hours Project makes a day of it.
    let rows: Vec<&str> = xml.split("<Assignment>").skip(1).collect();
    assert_eq!((rows.len(), text(rows[0], "ResourceUID"), text(rows[0], "Work"), text(rows[0], "Start")), (1, Some("-65535"), Some("PT4H0M0S"), Some("2026-11-18T08:00:00")));
    let limits = |s: &sam_commands::Session| s.document().input.activities.iter().map(|a| serde_json::to_value(a).unwrap().as_object().unwrap().iter().filter(|(k, _)| k.contains("constraint")).map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>()).collect::<Vec<_>>();
    let (again, _, back) = dates(bytes.clone());
    assert_eq!((again, limits(&back)), (shown.clone(), limits(&session)));
    // Somebody gave the task another date in Project: that one counts.
    let (_, _, moved) = dates(xml.replace("<ConstraintDate>2026-11-16T08:00:00<", "<ConstraintDate>2026-11-18T08:00:00<").into_bytes());
    assert!(limits(&moved)[0].iter().any(|l| l.contains("2026-11-18")), "{:?}", limits(&moved));
}
