//! Microsoft Project XML and MPX exchange (EXCHANGE-005, EXCHANGE-006): readers, refusals, the
//! MSPDI writer and its read-back. Fixtures are built here in the shape of Microsoft Project's
//! own files; no Microsoft Project or run backs them.
use sam_exchange::msp_xml::{self, Format};
use sam_exchange::project_import::ImportContext;

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: false }
}

fn week() -> String {
    let mut x = String::from("<WeekDays>");
    for day in 1..=7 {
        if (2..=6).contains(&day) {
            x.push_str(&format!("<WeekDay><DayType>{day}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>"));
        } else {
            x.push_str(&format!("<WeekDay><DayType>{day}</DayType><DayWorking>0</DayWorking></WeekDay>"));
        }
    }
    x.push_str("</WeekDays>");
    x
}

fn mspdi(extra_project: &str, calendar_extra: &str, tasks: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Project xmlns=\"http://schemas.microsoft.com/project\"><SaveVersion>14</SaveVersion><Name>Tower</Name><ScheduleFromStart>1</ScheduleFromStart><StartDate>2026-11-02T08:00:00</StartDate><MinutesPerDay>480</MinutesPerDay><MinutesPerWeek>2400</MinutesPerWeek><DaysPerMonth>20</DaysPerMonth><CalendarUID>1</CalendarUID>{extra_project}<Calendars><Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><BaseCalendarUID>-1</BaseCalendarUID>{}{calendar_extra}</Calendar></Calendars><Tasks>{tasks}</Tasks></Project>",
        week()
)
.into_bytes()
}

const GOOD_TASKS: &str = "<Task><UID>0</UID><ID>0</ID><Name>Tower</Name><OutlineLevel>0</OutlineLevel><Summary>1</Summary></Task>\
<Task><UID>1</UID><ID>1</ID><Name>Structure</Name><WBS>1</WBS><OutlineLevel>1</OutlineLevel><Summary>1</Summary></Task>\
<Task><UID>2</UID><ID>2</ID><Name>Dig</Name><WBS>1.1</WBS><OutlineLevel>2</OutlineLevel><Duration>PT40H0M0S</Duration><RemainingDuration>PT40H0M0S</RemainingDuration><Type>1</Type></Task>\
<Task><UID>3</UID><ID>3</ID><Name>Pour</Name><WBS>1.2</WBS><OutlineLevel>2</OutlineLevel><Duration>PT24H0M0S</Duration><RemainingDuration>PT24H0M0S</RemainingDuration><ConstraintType>4</ConstraintType><ConstraintDate>2026-11-09T08:00:00</ConstraintDate><PredecessorLink><PredecessorUID>2</PredecessorUID><Type>1</Type><LinkLag>4800</LinkLag><LagFormat>5</LagFormat></PredecessorLink></Task>\
<Task><UID>4</UID><ID>4</ID><Name>Topped out</Name><WBS>2</WBS><OutlineLevel>1</OutlineLevel><Milestone>1</Milestone><Duration>PT0H0M0S</Duration><PredecessorLink><PredecessorUID>3</PredecessorUID><Type>3</Type><LinkLag>0</LinkLag><LagFormat>7</LagFormat></PredecessorLink></Task>";

fn import_good() -> msp_xml::MspPreview {
    msp_xml::preview(Format::Xml, mspdi("", "", GOOD_TASKS).into_iter().collect(), context()).expect("good MSPDI imports")
}

#[test]
fn mspdi_imports_wbs_activities_links_constraints_and_milestones() {
    let p = import_good();
    let input = &p.document.input;
    assert_eq!(p.report.activities, 3);
    assert_eq!(p.report.summary_tasks_as_wbs, 1);
    assert_eq!(p.report.relationships, 2);
    let ids: Vec<&str> = input.activities.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["2", "3", "4"]);
    let dig = &input.activities[0];
    assert_eq!(dig.duration_hours.minutes(), 2400);
    assert_eq!(dig.duration_type, "fixed_duration");
    assert_eq!(input.activities[2].activity_type, "start_milestone");
    assert_eq!(input.activities[2].duration_hours.minutes(), 0);
    let pour = &input.activities[1];
    assert_eq!(pour.constraints[0]["kind"], "sam_start_on_or_after_v1");
    assert_eq!(pour.constraints[0]["date"], "2026-11-09 08:00");
    // LinkLag is tenths of a minute: 4800 is 480 minutes, 8 hours.
    let lag = input.relationships.iter().find(|r| r.successor == "3").unwrap();
    assert_eq!((lag.relationship_type.as_str(), lag.lag_hours.minutes()), ("FS", 480));
    let ss = input.relationships.iter().find(|r| r.successor == "4").unwrap();
    assert_eq!(ss.relationship_type, "SS");
    // The two leaves sit under the summary's WBS node; the milestone under the root.
    assert_eq!(input.wbs.len(), 2);
    assert_ne!(input.activities[0].wbs, input.activities[2].wbs);
}

#[test]
fn assignment_records_match_resource_uids_and_bad_fixed_rates_use_work_instead() {
    let declarations = "<ExtendedAttributes><ExtendedAttribute><FieldID>188743740</FieldID><FieldName>Text4</FieldName><Alias>SAM Assignment</Alias></ExtendedAttribute></ExtendedAttributes>";
    let task = r#"<Task><UID>2</UID><Name>Dig</Name><Type>1</Type><Duration>PT8H0M0S</Duration>
        <ExtendedAttribute><FieldID>188743740</FieldID><Value>{
          "7":{"kind":"sam_resource_assignment_v1","planned_units_hours":"4","remaining_units_hours":"13.5","fixed_units_per_hour":"0.5"},
          "9":{"kind":"sam_resource_assignment_v1","planned_units_hours":"8","remaining_units_hours":"8","fixed_units_per_hour":"1","primary":true},
          "10":false
        }</Value></ExtendedAttribute></Task>"#;
    let rows = "<Resources><Resource><UID>7</UID><Name>Team</Name></Resource><Resource><UID>9</UID><Name>Lead</Name></Resource></Resources>
        <Assignments>
        <Assignment><TaskUID>2</TaskUID><ResourceUID>9</ResourceUID><Work>PT8H0M0S</Work></Assignment>
        <Assignment><TaskUID>2</TaskUID><ResourceUID>7</ResourceUID><RemainingWork>PT13H30M0S</RemainingWork><Units>0.5</Units><Work>PT4H0M0S</Work></Assignment>
        </Assignments></Project>";
    let xml = String::from_utf8(mspdi(declarations, "", task)).unwrap().replace("</Project>", rows);
    for file in [xml.clone(), xml.replace(r#""7":{"kind":"sam_resource_assignment_v1","planned_units_hours":"4","remaining_units_hours":"13.5","fixed_units_per_hour":"0.5"}"#, r#""7":false"#)] {
        let read = msp_xml::preview(Format::Xml, file.into_bytes(), context()).unwrap();
        let task = &read.document.input.activities[0];
        assert_eq!(task.resources.len(), 2);
        let lead = sam_domain::assignments::ResourceAssignment::read(&task.resources[0]).unwrap();
        assert!(lead.primary);
        assert_eq!(lead.resource_id, "Lead");
        let team = sam_domain::assignments::ResourceAssignment::read(&task.resources[1]).unwrap();
        assert_eq!(team.resource_id, "Team");
        assert_eq!(team.remaining_units_per_hour.as_deref(), Some("1.6875"));
        sam_engine::validate_fixed_duration_assignment(task, &team).unwrap();
        assert!(read.report.notes.iter().any(|n| n.contains("Team") && n.contains("saved assignment")));
    }
}

#[test]
fn mspdi_project_has_no_original_xer() {
    let p = import_good();
    let source = p.document.source_xer.as_ref().expect("retained slot");
    assert!(msp_xml::refuse_xer_export(source).is_err());
    assert!(sam_exchange::xml_import::refuse_xer_export(source).is_err());
    let (format, _, _) = msp_xml::origin(source).unwrap().expect("origin");
    assert_eq!(format, "mspdi-xml");
}

fn refused(project_extra: &str, calendar_extra: &str, tasks: &str, needle: &str) {
    let err = match msp_xml::preview(Format::Xml, mspdi(project_extra, calendar_extra, tasks), context()) {
        Ok(_) => panic!("expected a refusal naming {needle:?}"),
        Err(e) => e,
    };
    assert!(err.contains(needle), "{err:?} lacks {needle:?}");
}

#[test]
fn mspdi_refuses_what_it_cannot_keep() {
    // Resources, assignments and calendar exceptions are imported since C09 MSP-XML-2.
    refused("", "", &GOOD_TASKS.replace("<ID>3</ID>", "<ID>2</ID>"),
        "Task 3 (Pour): the activity ID \"2\" is already used by an earlier task");
}

/// A project planned backwards from its finish: each task stands as late as its followers allow. SAM plans forwards and keeps the dates.
#[test]
fn a_project_planned_from_its_finish_keeps_its_dates() {
    let task = |uid: u32, name: &str, hours: u32, start: &str, finish: &str, more: &str| format!("<Task><UID>{uid}</UID><ID>{uid}</ID><Name>{name}</Name><OutlineLevel>1</OutlineLevel><Type>1</Type><Start>{start}</Start><Finish>{finish}</Finish><Duration>PT{hours}H0M0S</Duration><RemainingDuration>PT{hours}H0M0S</RemainingDuration><ConstraintType>1</ConstraintType>{more}</Task>");
    let tasks = [task(1, "Dig", 40, "2026-11-09T08:00:00", "2026-11-13T17:00:00", ""),
        task(2, "Pour", 24, "2026-11-16T08:00:00", "2026-11-18T17:00:00", "<PredecessorLink><PredecessorUID>1</PredecessorUID><Type>1</Type></PredecessorLink>")].concat();
    let file = String::from_utf8(mspdi("", "", &tasks)).unwrap().replace("<ScheduleFromStart>1", "<ScheduleFromStart>0");
    let p = msp_xml::preview(Format::Xml, file.into_bytes(), context()).unwrap();
    let [dig, pour] = p.document.input.activities.as_slice() else { panic!("two activities") };
    assert_eq!((dig.constraints[0]["kind"].as_str(), dig.constraints[0]["date"].as_str()), (Some("sam_start_on_or_after_v1"), Some("2026-11-09 08:00")));
    assert!(pour.constraints.is_empty(), "its link gives its date: {:?}", pour.constraints);
    noted(&p, "planned backwards from its finish date");
    noted(&p, "as Start On or After: 1.");
}

fn read(calendar_extra: &str, tasks: &str) -> msp_xml::MspPreview {
    msp_xml::preview(Format::Xml, mspdi("", calendar_extra, tasks), context()).unwrap()
}
fn noted(p: &msp_xml::MspPreview, words: &str) {
    assert!(p.report.notes.iter().any(|n| n.contains(words)), "no note says {words:?}: {:#?}", p.report.notes);
}
fn lag_into(p: &msp_xml::MspPreview, successor: &str) -> Vec<(String, String, i64)> {
    p.document.input.relationships.iter().filter(|r| r.successor == successor)
.map(|r| (r.predecessor.clone(), r.relationship_type.clone(), i64::from(r.lag_hours.minutes()))).collect()
}

/// What real Microsoft Project files hold and SAM keeps another way: none of it refuses the file any more. On 22 Dec 2026, 4 of 11
/// files written by Microsoft Project 2007 and 2010 were refused, only for seconds in a duration; all 11 are read now.
#[test]
fn elapsed_and_percent_lags_become_the_working_time_to_the_same_date() {
    // Dig finishes on Wednesday at 17:00; two elapsed days later is Friday 17:00, two working days on.
    let dated = GOOD_TASKS.replace("<Name>Dig</Name>", "<Name>Dig</Name><Start>2026-10-29T08:00:00</Start><Finish>2026-11-04T17:00:00</Finish>");
    for format in [8, 40] {
        let p = read("", &dated.replace("<LagFormat>5</LagFormat>", &format!("<LagFormat>{format}</LagFormat>")).replace("<LinkLag>4800</LinkLag>", "<LinkLag>28800</LinkLag>"));
        assert_eq!(lag_into(&p, "3"), [("2".into(), "FS".into(), 960)], "LagFormat {format}");
        noted(&p, "a lag in elapsed time (calendar days): the links into 3 Pour");
    }
    // Over a weekend an elapsed lag holds no working time at all.
    let friday = dated.replace("2026-11-04T17:00:00", "2026-11-06T17:00:00");
    let p = read("", &friday.replace("<LagFormat>5</LagFormat>", "<LagFormat>8</LagFormat>").replace("<LinkLag>4800</LinkLag>", "<LinkLag>28800</LinkLag>"));
    assert_eq!(lag_into(&p, "3"), [("2".into(), "FS".into(), 0)]);
    // Half of Dig's 40 hours; LinkLag is the percent itself.
    let p = read("", &GOOD_TASKS.replace("<LagFormat>5</LagFormat>", "<LagFormat>19</LagFormat>").replace("<LinkLag>4800</LinkLag>", "<LinkLag>50</LinkLag>"));
    assert_eq!(lag_into(&p, "3"), [("2".into(), "FS".into(), 1200)]);
    noted(&p, "a lag in percent of the task before");
}

#[test]
fn an_elapsed_duration_runs_around_the_clock() {
    // One elapsed week is 168 hours: seven calendar days on a 24-hour calendar, not 21 working days.
    let p = read("", &GOOD_TASKS.replace("<Duration>PT40H0M0S</Duration><RemainingDuration>PT40H0M0S</RemainingDuration>", "<Duration>PT168H0M0S</Duration><DurationFormat>10</DurationFormat>"));
    let dig = &p.document.input.activities[0];
    assert_eq!(dig.duration_hours.minutes(), 168 * 60);
    let calendar = p.document.input.calendar_by_id(&dig.calendar).unwrap();
    assert_eq!(calendar.working_weekdays.len(), 7);
    assert_ne!(p.document.input.activities[1].calendar, dig.calendar);
    noted(&p, "a duration in elapsed time (calendar days) and use a 24-hour calendar: 2 Dig");
}

#[test]
fn inactive_tasks_seconds_blank_names_and_undated_constraints_do_not_refuse_the_file() {
    let p = read("", &GOOD_TASKS.replace("<Name>Dig</Name>", "<Name>Dig</Name><Active>0</Active>"));
    assert_eq!(p.document.input.activities.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["3", "4"]);
    assert!(lag_into(&p, "3").is_empty());
    noted(&p, "1 inactive task was left out with its links: 2 Dig. Check the start of what followed: 3 Pour.");
    let p = read("", &GOOD_TASKS.replace("PT24H0M0S</Duration>", "PT57H8M24S</Duration>"));
    assert_eq!(p.document.input.activities[1].duration_hours.minutes(), 57 * 60 + 8);
    noted(&p, "rounded to the nearest minute");
    let p = read("", &GOOD_TASKS.replace("<Name>Pour</Name>", "<Name>Po\tur</Name>").replace("<Name>Dig</Name>", "<Name></Name>"));
    assert_eq!((p.document.activity_names["2"].as_str(), p.document.activity_names["3"].as_str()), ("Task 2", "Po ur"));
    noted(&p, "had no name");
    let p = read("", &GOOD_TASKS.replace("<ConstraintDate>2026-11-09T08:00:00</ConstraintDate>", ""));
    assert!(p.document.input.activities[1].constraints.is_empty());
    noted(&p, "1 constraint had no usable date and left out: 3 Pour");
}

#[test]
fn a_link_on_a_summary_task_goes_to_the_tasks_inside_it() {
    // Topped out follows the summary Structure: it follows Pour, which ends it (Dig is followed by Pour inside).
    let p = read("", &GOOD_TASKS.replace("<PredecessorUID>3</PredecessorUID><Type>3</Type>", "<PredecessorUID>1</PredecessorUID><Type>1</Type>"));
    assert_eq!(lag_into(&p, "4").iter().map(|(p, k, _)| (p.as_str(), k.as_str())).collect::<Vec<_>>(), [("3", "FS")]);
    noted(&p, "1 link was on a summary task and moved to the tasks inside it");
    // Structure follows a task before it: only Dig starts it.
    let before = "<Task><UID>9</UID><ID>9</ID><Name>Permit</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration></Task><Task><UID>1</UID>";
    let p = read("", &GOOD_TASKS.replace("<Task><UID>1</UID>", before).replace("<Name>Structure</Name>", "<Name>Structure</Name><PredecessorLink><PredecessorUID>9</PredecessorUID><Type>1</Type></PredecessorLink>"));
    assert_eq!(p.document.input.relationships.iter().filter(|r| r.predecessor == "9").map(|r| r.successor.as_str()).collect::<Vec<_>>(), ["2"]);
}

#[test]
fn alternate_work_weeks_and_a_newer_files_base_calendar_are_read() {
    // The week works Monday mornings only and not on Tuesday; the other days stay as they are.
    let weeks = "<WorkWeeks><WorkWeek><TimePeriod><FromDate>2026-11-09T00:00:00</FromDate><ToDate>2026-11-15T23:59:00</ToDate></TimePeriod><Name>Shutdown</Name><WeekDays>\
<WeekDay><DayType>2</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>\
<WeekDay><DayType>3</DayType><DayWorking>0</DayWorking></WeekDay></WeekDays></WorkWeek></WorkWeeks>";
    let p = read(weeks, GOOD_TASKS);
    let calendar = &p.document.input.calendar;
    let work = |from: &str, to: &str| sam_engine::compat::working_minutes_between(calendar, from, to).unwrap();
    assert_eq!(work("2026-11-09 00:00", "2026-11-10 00:00"), 240);
    assert_eq!(work("2026-11-10 00:00", "2026-11-11 00:00"), 0);
    assert_eq!(work("2026-11-11 00:00", "2026-11-12 00:00"), 480);
    assert_eq!(work("2026-11-16 00:00", "2026-11-17 00:00"), 480);
    noted(&p, "work weeks of its own");
    // Newer files write BaseCalendarUID 0, a calendar that is not there, on the base calendars themselves.
    let newer = String::from_utf8(mspdi("", "", GOOD_TASKS)).unwrap().replace("<BaseCalendarUID>-1<", "<BaseCalendarUID>0<");
    msp_xml::preview(Format::Xml, newer.into_bytes(), context()).unwrap();
}

#[test]
fn a_task_takes_its_crews_shift_and_work_under_way_resumes_where_the_file_says() {
    let night = "<Calendar><UID>5</UID><Name>Night Shift</Name><IsBaseCalendar>1</IsBaseCalendar><WeekDays>".to_owned()
        + &(1..=7).map(|d| format!("<WeekDay><DayType>{d}</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>23:00:00</FromTime><ToTime>00:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>")).collect::<String>()
        + "</WeekDays></Calendar><Calendar><UID>6</UID><Name>Crew</Name><IsBaseCalendar>0</IsBaseCalendar><BaseCalendarUID>5</BaseCalendarUID></Calendar></Calendars>";
    let rows = "<Resources><Resource><UID>7</UID><Name>Crew</Name><Type>1</Type><CalendarUID>6</CalendarUID></Resource><Resource><UID>8</UID><Name>Concrete</Name><Type>0</Type><CalendarUID>6</CalendarUID></Resource></Resources>\
<Assignments><Assignment><TaskUID>2</TaskUID><ResourceUID>7</ResourceUID><Work>PT40H0M0S</Work><Units>1</Units></Assignment>\
<Assignment><TaskUID>1</TaskUID><ResourceUID>7</ResourceUID><Work>PT8H0M0S</Work></Assignment></Assignments></Project>";
    let tasks = GOOD_TASKS.replace("<Name>Pour</Name>", "<Name>Pour</Name><PercentComplete>50</PercentComplete><ActualStart>2026-11-09T08:00:00</ActualStart><Resume>2026-11-10T13:00:00</Resume>");
    let xml = String::from_utf8(mspdi("", "", &tasks)).unwrap().replace("</Calendars>", &night).replace("</Project>", rows);
    let p = msp_xml::preview(Format::Xml, xml.into_bytes(), context()).unwrap();
    let input = &p.document.input;
    let dig = input.calendar_by_id(&input.activities[0].calendar).unwrap();
    assert_eq!(sam_engine::compat::working_minutes_between(dig, "2026-11-09 00:00", "2026-11-10 00:00").unwrap(), 60);
    noted(&p, "took that calendar: 2 Dig");
    assert_eq!(input.activities[1].resume_date.as_deref(), Some("2026-11-10 13:00"));
    // The assignment on the summary task is named, and the material's calendar does not refuse the file.
    noted(&p, "1 assignment is on a summary task and left out");
    assert_eq!(p.document.resource_directory.len(), 2);
}

#[test]
fn a_split_task_is_named() {
    // Dig's 40 hours over two weeks.
    let p = read("", &GOOD_TASKS.replace("<Name>Dig</Name>", "<Name>Dig</Name><Start>2026-11-02T08:00:00</Start><Finish>2026-11-13T17:00:00</Finish>"));
    noted(&p, "Tasks split in the file, where work stops and starts again: 1.");
    noted(&p, "so these finish earlier: 2 Dig.");
}

#[test]
fn mspdi_reports_what_it_does_not_import_and_refuses_a_foreign_root() {
    let p = msp_xml::preview(Format::Xml, mspdi("<Author>x</Author>", "", &GOOD_TASKS.replace("<Type>1</Type>", "<Type>1</Type><HideBar>0</HideBar>")), context()).unwrap();
    assert_eq!(p.report.not_imported.get("Project/Author"), Some(&1));
    assert_eq!(p.report.not_imported.get("Tasks/Task/HideBar"), Some(&1));
    assert!(msp_xml::preview(Format::Xml, b"<APIBusinessObjects/>".to_vec(), context()).is_err());
}

#[test]
fn started_and_completed_tasks_keep_their_actual_dates() {
    let tasks = GOOD_TASKS.replace(
        "<Duration>PT40H0M0S</Duration><RemainingDuration>PT40H0M0S</RemainingDuration>",
        "<Duration>PT40H0M0S</Duration><RemainingDuration>PT16H0M0S</RemainingDuration><PercentComplete>60</PercentComplete><ActualStart>2026-11-02T08:00:00</ActualStart>",
);
    let p = msp_xml::preview(Format::Xml, mspdi("", "", &tasks), context()).unwrap();
    let dig = &p.document.input.activities[0];
    assert_eq!(dig.status, "in_progress");
    assert_eq!(dig.actual_start.as_deref(), Some("2026-11-02 08:00"));
    assert_eq!(dig.remaining_duration_hours.unwrap().minutes(), 960);
    let no_start = GOOD_TASKS.replace("<Type>1</Type>", "<Type>1</Type><PercentComplete>50</PercentComplete>");
    assert!(msp_xml::preview(Format::Xml, mspdi("", "", &no_start), context()).unwrap_err().contains("actual start"));
}




const MPX: &str = "MPX,Microsoft Project for Windows,4.0,ANSI\r\n\
10,Tower\r\n\
20,Standard,0,1,1,1,1,1,0\r\n\
60,ID,Unique_ID,Outline_Level,Name,Duration,Start,Predecessors,Milestone\r\n\
70,1,1,1,Structure,,11/02/2026 08:00,,No\r\n\
70,2,2,2,Dig,5d,11/02/2026 08:00,,No\r\n\
70,3,3,2,Pour,3d,11/09/2026 08:00,\"2FS+1d\",No\r\n\
70,4,4,1,Topped out,0d,11/12/2026 17:00,\"3SS\",Yes\r\n";

#[test]
fn mpx_reads_tasks_outline_durations_and_links() {
    let p = msp_xml::preview(Format::Mpx, MPX.as_bytes().to_vec(), context()).expect("MPX imports");
    let input = &p.document.input;
    assert_eq!(p.report.format, "mpx");
    assert_eq!((p.report.activities, p.report.summary_tasks_as_wbs), (3, 1));
    assert_eq!(input.activities[0].duration_hours.minutes(), 5 * 480);
    assert_eq!(input.activities[2].activity_type, "start_milestone");
    let pour = input.relationships.iter().find(|r| r.successor == "3").unwrap();
    assert_eq!((pour.relationship_type.as_str(), pour.lag_hours.minutes()), ("FS", 480));
    assert_eq!(input.project.planned_start, "2026-11-02 08:00");
    assert!(p.report.notes.iter().any(|n| n.contains("month first")));
    // Record 20 (base calendar) is read since C10 MPX: Monday to Friday working.
    assert_eq!(p.report.not_imported.get("record 20"), None);
    assert!(msp_xml::refuse_xer_export(p.document.source_xer.as_ref().unwrap()).is_err());
}

#[test]
fn mpx_follows_the_files_own_date_order_separators_and_day_length() {
    // Day first (record 12), ten-hour days (record 11): 02/11/2026 is and 5d is 50 hours.
    let text = MPX.replace("10,Tower\r\n", "10,$,1,2,\",\",.\r\n11,2,0,1,10.00,50.00\r\n12,1,1,480,/,:,,,2\r\n")
.replace("11/02/2026 08:00", "02/11/2026 08:00").replace("11/09/2026 08:00", "Mon 09/11/26 08:00").replace("11/12/2026 17:00", "12 November 2026 5:00 PM")
.replace("2FS+1d", "2FS+50%");
    let p = msp_xml::preview(Format::Mpx, text.into_bytes(), context()).unwrap();
    assert_eq!(p.document.input.project.planned_start, "2026-11-02 08:00");
    assert_eq!(p.document.input.activities[0].duration_hours.minutes(), 3000);
    assert_eq!(lag_into(&p, "3"), [("2".into(), "FS".into(), 1500)]);
    assert!(!p.report.notes.iter().any(|n| n.contains("read month first")), "the file says its order");
    // A decimal comma, and an elapsed duration.
    let text = MPX.replace("10,Tower\r\n", "10,$,1,2,.,\",\"\r\n11,2,0,1,\"7,50\",\"37,50\"\r\n").replace(",5d,", ",\"1,5ed\",").replace(",3d,", ",2d,");
    let p = msp_xml::preview(Format::Mpx, text.into_bytes(), context()).unwrap();
    assert_eq!((p.document.input.activities[0].duration_hours.minutes(), p.document.input.activities[1].duration_hours.minutes()), (2160, 900));
    noted(&p, "use a 24-hour calendar: 2 Dig");
}

#[test]
fn mpx_refuses_rows_without_their_model_and_unknown_links() {
    let with = |extra: &str| format!("{MPX}{extra}\r\n");
    assert!(msp_xml::preview(Format::Mpx, with("50,Crane").into_bytes(), context()).unwrap_err().contains("resources"));
    assert!(msp_xml::preview(Format::Mpx, with("75,1,1").into_bytes(), context()).unwrap_err().contains("assignments"));
    assert!(msp_xml::preview(Format::Mpx, MPX.replace("\"2FS+1d\"", "\"9\"").into_bytes(), context()).unwrap_err().contains("predecessor 9"));
    assert!(msp_xml::preview(Format::Mpx, b"not mpx\r\n".to_vec(), context()).is_err());
    assert!(msp_xml::preview(Format::Mpx, MPX.replace("60,ID,Unique_ID", "60,1,2").into_bytes(), context()).unwrap_err().contains("numeric"));
}



// X11: numeric field models (records 61 and 41) and notes (71 and 51), in the record order of the retained
// its 51, 60 then 61, 70 then its 71 then its 75 and 76). The codes are the ones those samples pair with the
// named columns. Dates are ISO so the fixture tests the models and notes, not the date order.
const X11_HEAD: &str = "MPX,Microsoft Project for Windows,4.0,ANSI\r\n\
20,Standard,0,1,1,1,1,1,0\r\n\
30,Plant,,,Standard,2026-11-02 08:00,,0,2026-11-02 08:00\r\n";
const X11_RESOURCE_NAMES: &str = "40,Name,Initials,ID,Max Units,Standard Rate,Unique ID\r\n";
const X11_RESOURCE_CODES: &str = "41,1,2,40,41,42,49\r\n";
const X11_RESOURCES: &str = "50,Crew,CR,1,100%,10.00/h,1\r\n51,Crew notes\r\n";
const X11_TASK_NAMES: &str = "60,Name,WBS,Outline Level,Duration,% Complete,Start,Predecessors,Milestone,ID,Unique ID,Summary\r\n";
const X11_TASK_CODES: &str = "61,1,2,3,40,44,50,70,81,90,98,120\r\n";
const X11_TASKS: &str = "70,Plant,1,1,,0%,2026-11-02 08:00,,No,1,1,Yes\r\n\
71,Summary note\r\n\
70,Dig,1.1,2,5d,0%,2026-11-02 08:00,,No,2,2,No\r\n\
71,\"Dig carefully, slowly\"\r\n\
75,1,1,40h,0h,0h,0h,,,,,,0d,1\r\n\
76,0,0,0,NA,NA\r\n\
70,Pour,1.2,2,3d,0%,2026-11-09 08:00,\"2FS+1d\",No,3,3,No\r\n";

fn x11_mpx(names: bool, codes: bool) -> String {
    let mut s = String::from(X11_HEAD);
    if names { s.push_str(X11_RESOURCE_NAMES); }
    if codes { s.push_str(X11_RESOURCE_CODES); }
    s.push_str(X11_RESOURCES);
    if names { s.push_str(X11_TASK_NAMES); }
    if codes { s.push_str(X11_TASK_CODES); }
    s.push_str(X11_TASKS);
    s
}
fn x11_read(text: String) -> Result<msp_xml::MspPreview, String> {
    msp_xml::preview(Format::Mpx, text.into_bytes(), context())
}
fn json<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn mpx_numeric_field_models_read_as_their_named_columns() {
    let named = x11_read(x11_mpx(true, false)).expect("named models import");
    for (what, other) in [("numeric only", x11_mpx(false, true)), ("named and numeric", x11_mpx(true, true))] {
        let other = x11_read(other).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(json(&other.document.input.activities), json(&named.document.input.activities), "{what}");
        assert_eq!(json(&other.document.input.relationships), json(&named.document.input.relationships), "{what}");
        assert_eq!(json(&other.document.resource_directory), json(&named.document.resource_directory), "{what}");
        assert_eq!(other.document.activity_notes, named.document.activity_notes, "{what}");
        assert_eq!(other.report.not_imported, named.report.not_imported, "{what}");
    }
    let p = x11_read(x11_mpx(false, true)).unwrap();
    assert_eq!((p.report.activities, p.report.summary_tasks_as_wbs), (2, 1));
    let pour = p.document.input.relationships.iter().find(|r| r.successor == "3").unwrap();
    assert_eq!((pour.predecessor.as_str(), pour.relationship_type.as_str(), pour.lag_hours.minutes()), ("2", "FS", 480));
    assert_eq!(p.document.input.activities.iter().find(|a| a.id == "2").unwrap().resources.len(), 1);
    // Columns the reader does not use are listed, under the same name whichever model named them.
    assert_eq!(p.report.not_imported.get("resource field initials"), Some(&1));
}

#[test]
fn mpx_task_and_resource_notes_are_kept_on_their_owners() {
    let p = x11_read(x11_mpx(true, true)).unwrap();
    assert_eq!((p.report.activity_notes, p.report.resource_notes), (2, 1));
    assert!(!p.document.has_compat_source(), "an MPX import keeps SAM's typed projection, not a source schedule");
    let notes = sam_domain::activity_notebook::edit_document(&p.document).expect("an MPX project's notebook is editable");
    assert_eq!(notes.len(), 1);
    let n = &notes[0];
    assert_eq!((n.activity_id.as_str(), n.topic_id.as_str(), n.topic.as_str(), n.text.as_str(), n.html.is_none()),
        ("2", msp_xml::MSP_NOTES_TOPIC_ID, msp_xml::MSP_NOTES_TOPIC, "Dig carefully, slowly", true));
    assert_eq!(p.document.resource_directory[0].notes.as_deref(), Some("Crew notes"));
    // The summary task becomes a WBS element, and its note stands in that element's notebook.
    assert_eq!(p.document.project_record.as_ref().unwrap().options.wbs_notebook.len(), 1);
    assert!(p.report.notes.iter().any(|n| n.contains("1 resource notes (record 51)")));
}

#[test]
fn mpx_notes_keep_their_line_breaks() {
    let text = x11_mpx(true, true)
.replace("71,\"Dig carefully, slowly\"", "71,\"Dig carefully,\r\nthen slowly\"")
.replace("51,Crew notes", "51,Crew\u{7f}notes");
    let p = x11_read(text).expect("a quoted note over two lines imports");
    let notes = sam_domain::activity_notebook::edit_document(&p.document).unwrap();
    assert_eq!(notes[0].text, "Dig carefully,\r\nthen slowly", "a quoted line break is kept as written");
    assert_eq!(p.document.resource_directory[0].notes.as_deref(), Some("Crew\nnotes"), "0x7F reads as a line break (unverified)");
}

#[test]
fn an_unknown_field_code_keeps_its_column_and_is_reported() {
    let text = x11_mpx(false, true).replace("61,1,2,3,40,44,", "61,1,2,3,40,999,");
    let p = x11_read(text).expect("an unknown code is reported, not refused");
    assert_eq!(p.report.not_imported.get("task field code 999 (not a code SAM knows)"), Some(&3));
    assert!(p.report.notes.iter().any(|n| n.contains("field codes SAM does not know (999)")));
    // The columns after it still line up: Pour keeps its link from Dig.
    assert!(p.document.input.relationships.iter().any(|r| r.successor == "3" && r.predecessor == "2"));
}

#[test]
fn mpx_models_and_notes_refuse_what_they_cannot_place() {
    let base = x11_mpx(true, true);
    let refused = |text: String, needle: &str| {
        let e = x11_read(text).err().unwrap_or_else(|| panic!("expected a refusal containing {needle:?}"));
        assert!(e.contains(needle), "{needle:?} not in {e:?}");
    };
    // Two models that disagree, or cannot be lined up, or a model given twice.
    refused(base.replace("61,1,2,3,40,44,", "61,1,2,3,40,41,"), "disagree");
    refused(base.replace(X11_TASK_CODES, "61,1,2,3,40,44,50,70,81,90,98\r\n"), "cannot be lined up");
    refused(base.replace("61,1,2,", "61,one,2,"), "not a field number");
    refused(base.replace(X11_TASK_CODES, &format!("{X11_TASK_CODES}{X11_TASK_CODES}")), "second");
    refused(base.replace(X11_TASK_NAMES, "60,1,2,3\r\n"), "numeric field codes belong in record 61");
    // A note with no owner, or a second note for the same row.
    refused(base.replace(X11_TASK_CODES, &format!("{X11_TASK_CODES}71,Orphan\r\n")), "does not follow a task");
    refused(base.replace(X11_RESOURCE_CODES, &format!("{X11_RESOURCE_CODES}51,Orphan\r\n")), "does not follow a resource");
    refused(base.replace("71,Summary note\r\n", "71,Summary note\r\n71,Again\r\n"), "two notes");
    refused(base.replace("51,Crew notes\r\n", "51,Crew notes\r\n51,Again\r\n"), "two notes");
    // A quoted field that never closes.
    refused(format!("{base}71,\"never closed\r\n"), "not closed");
}

#[test]
fn mpx_export_writes_notes_after_their_rows_and_reads_back() {
    let first = x11_read(x11_mpx(true, true).replace("51,Crew notes", "51,Crew\u{7f}notes")).unwrap();
    let written = msp_xml::export_mpx(&first.document, false).expect("MPX export");
    let out = String::from_utf8(written.bytes.clone()).unwrap();
    assert!(out.contains("51,Crew\u{7f}notes\r\n"), "{out}");
    assert!(out.contains("71,\"Dig carefully, slowly\"\r\n"), "{out}");
    // 51 directly after its resource row; 71 directly after its task row and before the task's assignments.
    let lines: Vec<&str> = out.lines().collect();
    let at = |prefix: &str| lines.iter().position(|l| l.starts_with(prefix)).unwrap();
    assert_eq!(at("51,"), at("50,") + 1);
    assert!(lines[at("71,") - 1].starts_with("70,") && lines[at("71,") + 1].starts_with("75,"), "{out}");
    assert_eq!((written.report.notes_written, written.report.notes_left_out), (2, 0));
    let again = x11_read(String::from_utf8(written.bytes).unwrap()).expect("SAM reads its own MPX back");
    let notes = sam_domain::activity_notebook::edit_document(&again.document).unwrap();
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["Dig carefully, slowly"]);
    assert_eq!(again.document.resource_directory[0].notes.as_deref(), Some("Crew\nnotes"));
    // A second notebook topic on the same activity has no MPX field: it is counted, not written.
    let mut doc = first.document.clone();
    let extra = sam_domain::activity_notebook::ActivityNote { activity_id: "2".into(), topic_id: "site".into(), topic: "Site".into(), text: "Gate code".into(), html: None };
    doc.activity_notes.push(sam_domain::activity_notebook::write_record(&extra).unwrap());
    let report = msp_xml::export_mpx(&doc, false).unwrap().report;
    assert_eq!((report.notes_written, report.notes_left_out), (2, 1));
}

#[test]
fn a_file_says_itself_which_of_the_programs_kinds_it_is() {
    let mpp = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
    assert_eq!(Format::of_file(&mpp, Format::Xml), Format::Mpp);
    assert_eq!(Format::of_file("\u{feff}<?xml version=\"1.0\"?>".as_bytes(), Format::Mpp), Format::Xml);
    assert_eq!(Format::of_file(b"MPX,Microsoft Project,4.0", Format::Mpp), Format::Mpx);
    assert_eq!((Format::of_file(b"what is this", Format::Mpx), Format::of_file(&mpp, Format::Sdef)), (Format::Mpx, Format::Sdef));
}

#[test]
fn a_price_that_ends_a_minute_before_the_next_one_leaves_no_gap() {
    let price = |from: &str, to: &str, amount: u32| format!("<Rate><RatesFrom>{from}</RatesFrom><RatesTo>{to}</RatesTo><RateTable>0</RateTable><StandardRate>{amount}</StandardRate><StandardRateFormat>2</StandardRateFormat></Rate>");
    let resources = |ends: &str| format!("<Resources><Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><Rates>{}{}</Rates></Resource></Resources>", price("1984-01-01T00:00:00", ends, 5), price("2009-06-15T08:00:00", "2049-12-31T23:59:00", 12));
    let prices = |ends: &str| {
        let read = msp_xml::preview(Format::Xml, mspdi(&resources(ends), "", ""), context()).unwrap();
        read.document.resource_directory[0].dated_prices.iter().map(|p| p.effective.clone()).collect::<Vec<_>>()
    };
    assert_eq!(prices("2009-06-15T08:00:00"), ["1984-01-01 00:00", "2009-06-15 08:00"]);
    assert_eq!(prices("2009-06-15T07:59:00"), ["1984-01-01 00:00", "2009-06-15 08:00"]);
    // An hour without a price is one: SAM takes no price list with a hole.
    assert!(prices("2009-06-15T07:00:00").is_empty());
}
