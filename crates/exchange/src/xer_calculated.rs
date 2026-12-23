//! Shared projection of reviewed Schedule output into the database XER columns.
use crate::{RESULT_FIELDS, Table};
use sam_domain::{
    ActivityResult,
    assignments::ResourceCalculation,
    schedule::Calendar,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;
pub(crate) use crate::cells::Cells;

pub(crate) fn cells(table: &Table, row: &[String]) -> Cells {
    table
.fields
.iter()
.cloned()
.zip(row.iter().cloned())
.collect()
}

pub(crate) fn get<'a, C: crate::cells::CellLookup + ?Sized>(cells: &'a C, field: &str) -> &'a str {
    cells.cell(field).map(String::as_str).unwrap_or_default()
}

pub(crate) fn set(cells: &mut Cells, field: &str, value: &str) {
    cells.insert(field.into(), value.into());
}

pub(crate) struct Calculated<'a> {
    results: BTreeMap<&'a str, &'a ActivityResult>,
    finish: String,
    longest: bool,
    /// Each activity's calendar, for the Planned dates of started activities (one shared copy per
    calendars: BTreeMap<String, std::rc::Rc<Calendar>>,
    /// The calendar a file's own CALENDAR row gives an activity whose calendar merged with an earlier global one of the same name
    /// (the import keeps the first one's data): the Planned dates the standard behaviour fills at import use the file's own data.
    file_calendars: BTreeMap<String, std::rc::Rc<Calendar>>,
    /// The project's Link Budget and At Completion for not started activities (PROJECT rem_target_link_flag;
    /// SAM's own documents: on). Off, a not-started activity keeps a Planned Duration unlike its Remaining Duration.
    pub(crate) link_planned: bool,
    /// The project's Link Percent Complete and Actual Units (PROJECT act_pct_link_flag; SAM's own documents: on). It decides whether a
    /// started Level of Effort / WBS Summary's blank Actual Quantity is 0 (`blank_quantities`).
    pub(crate) link_actuals: bool,
    /// The project's Allow negative actual units (PROJECT allow_neg_act_flag; SAM's own default: off). Off, clamps an In Progress
    /// Level of Effort assignment's negative actual units to 0 on import.
    pub(crate) allow_negative_actuals: bool,
    /// Each activity's remaining start and finish as its input row holds them (`task`), for `zero_unit_span`.
    input_spans: std::cell::RefCell<BTreeMap<String, (String, String)>>,
    /// Updprog: the remaining start and finish the input row of an assignment holds where they are not its activity's (an
    /// assignment with its own remaining duration), by taskrsrc_id, for the curve spread of `source_schedule::curve_progress`.
    pub(crate) own_assignment_spans: std::cell::RefCell<BTreeMap<String, (String, String)>>,
    /// The Remaining Duration (hours) an In Progress Task Dependent Fixed Units or Fixed Units/Time activity held before Schedule gave it its
    /// own (`source_schedule::scheduled_remaining_durations`), by activity: the span its curve was spread over.
    pub(crate) before_schedule_remaining: BTreeMap<String, f64>,
    input_planned_finish: std::cell::RefCell<BTreeMap<String, String>>,
    /// The file's Planned Duration (hours text) by activity, before `project_import` re-spans it from the driving assignments.
    input_duration: std::cell::RefCell<BTreeMap<String, String>>,
    /// Run8-lev: each activity's Remaining Duration as the file holds it (the base of a remaining Units/Time, `planned_assignment_dates`).
    input_remaining: std::cell::RefCell<BTreeMap<String, String>>,
    /// Run8-lev: the project's data date, where a Link-off Not Started Resource Dependent assignment's import window starts
    /// (`assignment`).
    data_date: String,
    /// The file's own Data Date (PROJECT last_recalc_date) before Schedule moved it to the Forecast Start; the import window of a
    /// Resource Dependent activity is counted from it (`assignment`). Empty: the Data Date above.
    pub(crate) import_data_date: String,
    /// Run8-lev: each Link-off Not Started Resource Dependent activity's latest planned assignment finish from those import windows,
    /// and whether every driving assignment had one (`assignment`, `rd_planned_reach`).
    rd_import_finish: std::cell::RefCell<BTreeMap<String, (String, bool)>>,
    /// Each activity's status_code as its input row holds it (`task`), for the assignment of a completed Resource Dependent
    /// activity the import reopened (`assignment`).
    input_status: std::cell::RefCell<BTreeMap<String, String>>,
    /// Each activity's act_start_date as its input row holds it (`task`), for a Level of Effort's Planned Start (`started_planned`).
    input_actual_start: std::cell::RefCell<BTreeMap<String, String>>,
    /// The source file's version rewrites an 8-place Units/Time at 15 digits.
    pub(crate) rewrites_eight_places: bool,
    /// The release whose calculation rules and file layout apply: the source file's or database's, else the
    /// newest the standard. The caller sets it when the project came from a file.
    pub(crate) profile: sam_domain::compat_version::Profile,
    /// The source file's first Level of Effort row (its TASK task_id, across every project of the file). The first one completes by
    /// a Schedule gets the Planned Finish target start plus Planned Duration in elapsed hours; the others the working-time one
    /// gentrial1-02, with a reference case and the second twin LOEs on the working-time side).
    pub(crate) first_loe_task_id: Option<String>,
    /// The activities with a driving assignment (the standard Drive Activity Dates, TASKRSRC rollup_dates_flag Y), for a started
    /// Task Dependent activity's Planned dates (`task`).
    pub(crate) driven: BTreeSet<String>,
    /// The activities with a driving assignment whose planned units (hours) equal the activity's own Planned Duration: the file's
    /// duration is then the assignment's, not a leftover of its Planned dates, so `task` keeps it (a completed activity's original
    /// duration must survive an export; MG29 A3030, 32 h over a two-day span).
    pub(crate) duration_agrees: BTreeSet<String>,
    /// The started Task Dependent activities whose Planned Duration `task` re-spanned between their kept Planned dates; their
    /// assignments take their planned Units/Time over that span (`planned_assignment_dates`).
    respanned: std::cell::RefCell<BTreeSet<String>>,
    /// The double behind an assignment quantity this writes from the standard arithmetic (taskrsrc_id, field), before its 15-digit
    /// print: The standard behaviour sums those doubles into the activity's work quantities (`source_schedule::roll_up_work`; nightcov:
    /// a reference case 134.5454545454545 + 456 printed 590.545454545454, the printed parts sum to...455).
    pub(crate) unprinted: std::cell::RefCell<BTreeMap<(String, String), f64>>,
    /// Each activity's target_start_date as its input row holds it (`task`), for a started Resource Dependent assignment's rate.
    input_planned_start: std::cell::RefCell<BTreeMap<String, String>>,
    /// Each resource's own calendar, base calendar applied (`assignment`); one without works its activity's. Filled from the
    /// document's resource directory, or, where the document carries none, from the file's RSRC rows (`crews_from_file`).
    pub(crate) resource_calendars: BTreeMap<String, std::rc::Rc<Calendar>>,
    /// Run10 rdunits5: (activity, resource) -> the crew calendar of the file's own RSRC record where the standard same-name merge changed it.
    own_crews: BTreeMap<(String, String), std::rc::Rc<Calendar>>,
    /// Run8-lev2: the calculation is the schedule after Level Resources (`CalculatedSchedule::leveled_v1`).
    pub(crate) leveled: bool,
    /// Run10 rdunits3: the project's Use Expected Finish Dates (`assignment`, units of a Resource Dependent crew placed by one).
    use_expected_finish: bool,
}

impl<'a> Calculated<'a> {
    pub(crate) fn new(doc: &ProjectDocument, calc: &'a CalculatedSchedule) -> Result<Self> {
        let results: BTreeMap<_, _> = calc
.activities
.iter()
.map(|r| (r.key.activity.as_str(), r))
.collect();
        if results.len() != calc.activities.len()
            || results.len() != doc.input.activities.len()
            || doc
.input
.activities
.iter()
.any(|a| !results.contains_key(a.id.as_str()))
            || calc.activities.iter().any(|r| {
                r.key.project != doc.input.project.id
                    || !RESULT_FIELDS.iter().all(|f| r.values.contains_key(*f))
            })
        {
            return Err(
                "Calculation does not cover this project's activities and result fields exactly"
.into(),
);
        }
        let finish = calc.scheduled_finish().map(str::to_owned).unwrap_or_else(|| {
            results
.values()
.map(|r| get(&r.values, "early_end_date"))
.chain(
                    doc.input
.activities
.iter()
.filter_map(|a| a.actual_finish.as_deref()),
)
.max()
.unwrap_or_default()
.into()
        });
        // Each activity calendar with its base calendar applied, resolved once per calendar;
        // one that does not resolve leaves its activities' retained Planned dates alone.
        let mut resolved = BTreeMap::<&str, Option<std::rc::Rc<Calendar>>>::new();
        let calendars: BTreeMap<String, std::rc::Rc<Calendar>> = doc
.input
.activities
.iter()
.filter_map(|a| {
                let calendar = resolved.entry(a.calendar.as_str()).or_insert_with(|| {
                    doc.input.calendar_by_id(&a.calendar).and_then(|c| doc.input.resolved(c).ok()).map(std::rc::Rc::new)
                });
                Some((a.id.clone(), calendar.clone()?))
            })
.collect();
        // An activity whose file calendar was merged into an earlier global calendar of the same name (two global "5 days, 8 hours"
        // calendars, ids 100 and 40100, different holidays: The 25.12 release a reference case) keeps the file's own data for the Planned
        // dates the standard behaviour fills from the actual start: fz-s2955969 A1020 40 h from Fri 12 Mar over the file's own 15-16 Mar holidays ended
        // Mon 22 Mar 17:00 where the merged calendar gave Thu 18 Mar; fz-s1590897 A1020 8 h to 16:00, fz-s7793574 000004 16 h to
        // 00:00, fz-s2494391 A1010 24 h to Thu 11 Mar 17:00 (SAM: 17:00, 17:00 the next day, 12 Mar).
        let mut file_calendars = BTreeMap::<String, std::rc::Rc<Calendar>>::new();
        let packet = doc.source_xer.as_ref().and_then(|source| crate::retained_packet(source).ok());
        if let Some(packet) = &packet
            && let (Ok(task), Ok(calendar_table)) = (packet.table("TASK"), packet.table("CALENDAR"))
            && let (Ok(code), Ok(calendar_of), Ok(calendar_id), Ok(data)) =
                (task.field("task_code"), task.field("clndr_id"), calendar_table.field("clndr_id"), calendar_table.field("clndr_data"))
        {
            // Bisect2: a calendar with a base calendar (Project calendar over a Global one) holds only its own overrides; its raw data is
            // not the calendar the standard behaviour uses, so it is left to the resolved one (fz-s3226553 A1010 Project 5x8 over Global 5x8: the raw data
            // dropped the base's days and ended Completed Planned dates a day early in 9 fuzz files).
            let base_id = calendar_table.field("base_clndr_id").ok();
            let file_data: BTreeMap<&str, &str> = calendar_table.rows.iter()
.filter(|row| base_id.is_none_or(|b| row[b].trim().is_empty()))
.map(|row| (row[calendar_id].as_str(), row[data].as_str())).collect();
            let file_calendar_of: BTreeMap<&str, &str> = task.rows.iter().map(|row| (row[code].as_str(), row[calendar_of].as_str())).collect();
            for a in &doc.input.activities {
                let source_code = doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str);
                let Some(text) = file_calendar_of.get(source_code).and_then(|id| file_data.get(id)) else { continue };
                let Some(merged) = calendars.get(&a.id) else { continue };
                let Ok(parsed) = crate::project_import::calendar::weekly(text) else { continue };
                if parsed.weekdays == merged.working_weekdays
                    && parsed.intervals == merged.work_intervals
                    && parsed.weekday_intervals == merged.weekday_intervals
                    && parsed.exceptions == merged.exceptions
                {
                    continue;
                }
                let mut own = (**merged).clone();
                own.working_weekdays = parsed.weekdays;
                own.work_intervals = parsed.intervals;
                own.weekday_intervals = parsed.weekday_intervals;
                own.exceptions = parsed.exceptions;
                file_calendars.insert(a.id.clone(), std::rc::Rc::new(own));
            }
        }
        let resource_calendars: BTreeMap<String, std::rc::Rc<Calendar>> = doc
.resource_directory
.iter()
.filter_map(|r| {
                let id = r.calendar_id.as_deref()?;
                let calendar = resolved.entry(id).or_insert_with(|| {
                    doc.input.calendar_by_id(id).and_then(|c| doc.input.resolved(c).ok()).map(std::rc::Rc::new)
                });
                Some((r.id.clone(), calendar.clone()?))
            })
.collect();
        // Run10 rdunits5: a crew's calendar as the file's own RSRC record of the project gives it, before the standard merge of same-named
        // resources of a multi-project file (`project_import::global_merge`). The 25.12 release counts a STARTED or COMPLETED assignment's
        // planned Units/Time (and its Planned span) on that pre-merge calendar, where a Not Started one is placed on the kept
        // record's: rule-eval (units / crew hours in the planned dates, lists cx25 + fuzzin + lev-all, crews by the file's own
        // record): Completed 839 of 843 rows right against 815 with the merged calendar (25 fixes, 0 new breaks), In Progress 997
        // of 997 against 992 (5 fixes); e.g. fz-s4113271 A1050 20 units over the project's 6x9 crew 80 h, 0.25, where the kept
        // 5x8 record gave 55 h and 0.3636; fz-s8220203 A1060 16 / 16, 1, where the kept 6x9 gave 17 h.
        let own_crews = own_crew_calendars(doc, packet.as_ref(), &resource_calendars);
        let driven = doc
.input
.activities
.iter()
.filter(|a| {
                a.resources.iter().any(|v| sam_domain::assignments::ResourceAssignment::read(v).is_ok_and(|r| r.drives_activity))
            })
.map(|a| a.id.clone())
.collect();
        let duration_agrees = doc
.input
.activities
.iter()
.filter(|a| {
                a.resources.iter().any(|v| {
                    sam_domain::assignments::ResourceAssignment::read(v).is_ok_and(|r| {
                        r.drives_activity
                            && r.planned_units_hours.trim().parse::<f64>().is_ok_and(|u| {
                                u > 0.0 && ((u * 60.0).round() - a.duration_hours.minutes() as f64).abs() < 0.5
                            })
                    })
                })
            })
.map(|a| a.id.clone())
.collect();
        Ok(Self {
            results,
            finish,
            longest: doc.settings.critical_method == "longest_path",
            calendars,
            file_calendars,
            link_planned: true,
            link_actuals: true,
            allow_negative_actuals: false,
            input_spans: Default::default(),
            own_assignment_spans: Default::default(),
            before_schedule_remaining: crate::source_schedule::before_schedule_remaining(doc, calc),
            input_planned_finish: Default::default(),
            input_duration: Default::default(),
            input_remaining: Default::default(),
            data_date: doc.input.project.data_date.trim().to_owned(),
            import_data_date: String::new(),
            rd_import_finish: Default::default(),
            input_status: Default::default(),
            input_actual_start: Default::default(),
            rewrites_eight_places: false,
            profile: sam_domain::compat_version::Profile::standalone(),
            first_loe_task_id: None,
            driven,
            duration_agrees,
            respanned: Default::default(),
            unprinted: Default::default(),
            input_planned_start: Default::default(),
            resource_calendars,
            own_crews,
            leveled: calc.leveled_v1,
            use_expected_finish: doc.settings.use_expected_finish,
        })
    }

    /// The crew's calendar for one assignment: for a STARTED or COMPLETED activity the file's own RSRC record of the project
    /// (`own_crews`, before the standard same-name merge), otherwise the kept record's (`resource_calendars`).
    fn crew(&self, activity: &str, resource: &str) -> Option<&std::rc::Rc<Calendar>> {
        let started = self.input_status.borrow().get(activity).is_some_and(|s| s != "TK_NotStart");
        if started && let Some(own) = self.own_crews.get(&(activity.to_owned(), resource.to_owned())) {
            return Some(own);
        }
        self.resource_calendars.get(resource)
    }

    /// A started activity's Planned Start on the next working time and, with `with_finish`,
    /// its Planned Finish from Planned Duration (`sam_engine::compat::started_planned_dates`).
    /// Without a Planned Start the standard behaviour fills both from the actual start: Planned Start = actual
    /// start on the next working time, Planned Finish = that plus Planned Duration, in progress
    /// tasks in the 25.12 release development exports whose inputs carry no Planned dates). A started
    /// coverage development cases, A1180 in progress from 2027-03-01 08:00 with Planned Duration
    /// 0, Planned Start and Finish 2027-03-01 08:00); a started milestone without Planned
    /// dates is unverified and keeps them blank.
    /// The retained values stay when the row has neither date or the dates do not read.
    fn started_planned(&self, id: &str, row: &mut Cells, with_finish: bool) {
        let (planned, hours) = (get(row, "target_start_date"), get(row, "target_drtn_hr_cnt"));
        // A Level of Effort this Schedule starts (Not Started in the file) without a Planned Start takes its remaining start:
        // 2027-03-01 08:00, Planned Start 03-08 08:00 (its early start at the data date) and Planned Finish 200 h on, 04-09
        let started_now = get(row, "task_type") == "TT_LOE"
            && self.input_status.borrow().get(id).is_some_and(|s| s == "TK_NotStart");
        let early_start = self.results.get(id).map(|r| get(&r.values, "early_start_date")).unwrap_or_default();
        // A started Level of Effort whose actual start the Schedule re-derives from its predecessors keeps the file's actual
        // 08:00 in the file, actual start re-derived 03-11 10:30 from its completed FS 2.5 h predecessor, Planned Start 03-01
        let file_start = self.input_actual_start.borrow().get(id).cloned().unwrap_or_default();
        let file_start = (get(row, "task_type") == "TT_LOE" && !file_start.is_empty()).then_some(file_start);
        let (start, with_finish) = if let (true, Some(file_start)) = (planned.is_empty(), file_start.as_deref()) {
            (file_start, true)
        } else if planned.is_empty() && started_now && !early_start.is_empty() {
            // r12 taskdates: a zero Planned Duration LOE the Schedule starts at the (moved) Data Date takes the file's own Data Date
            // (fz-s5511811 A1800: early start 14 Jul 06:00 = Forecast Start, Planned 9 Jul 06:00 = the file's Data Date).
            let zero = hours.parse::<f64>().is_ok_and(|h| h.abs() < 1e-9);
            if zero && early_start == self.data_date && !self.import_data_date.is_empty() && self.import_data_date != self.data_date {
                (self.import_data_date.as_str(), true)
            } else {
                (early_start, true)
            }
        } else if planned.is_empty() && matches!(get(row, "task_type"), "TT_Task" | "TT_Rsrc" | "TT_LOE") {
            (get(row, "act_start_date"), true)
        } else {
            (planned, with_finish)
        };
        let Some(calendar) = self.file_calendars.get(id).or_else(|| self.calendars.get(id)) else { return };
        let Ok(hours) = hours.parse::<f64>() else { return };
        if start.is_empty() || !hours.is_finite() || hours < 0.0 {
            return;
        }
        let minutes = (hours * 60.0).round() as i64;
        if let Ok((start, finish)) = sam_engine::compat::started_planned_dates(calendar, start, minutes, with_finish) {
            set(row, "target_start_date", &start);
            if let Some(finish) = finish {
                set(row, "target_end_date", &finish);
            }
        }
    }

    pub(crate) fn project(&self, row: &mut Cells) {
        // A project without activities has no Scheduled Finish to write (Hotel Project's DS and OP: The 25.12 release leaves
        if !self.finish.is_empty() {
            set(row, "scd_end_date", &self.finish);
        }
        // a reference case, usdaeco-plan datacentre inputs: plan_start_date 2027-03-01 read, 2027-03-01 00:00 exported).
        for field in ["plan_start_date", "plan_end_date"] {
            let value = get(row, field).to_owned();
            if value.len() == 10 && value.as_bytes().get(4) == Some(&b'-') && value.as_bytes().get(7) == Some(&b'-') {
                set(row, field, &format!("{value} 00:00"));
            }
        }
    }

    pub(crate) fn task(
        &self,
        id: &str,
        row: &mut Cells,
        source: Option<&Cells>,
        planned_finish: Option<&str>,
) {
        let values = &self.results[id].values;
        // The input's Planned and Remaining Duration, before the calculated values replace the remaining one.
        let input = source.unwrap_or(row);
        // pub-xer-splitter-rehab-2 activities with one), whatever else this export rewrites on the row.
        self.input_spans.borrow_mut().insert(id.to_owned(), (get(input, "restart_date").to_owned(), get(input, "reend_date").to_owned()));
        self.input_planned_finish.borrow_mut().insert(id.to_owned(), get(input, "target_end_date").to_owned());
        self.input_duration.borrow_mut().insert(id.to_owned(), get(input, "target_drtn_hr_cnt").to_owned());
        self.input_remaining.borrow_mut().insert(id.to_owned(), get(input, "remain_drtn_hr_cnt").to_owned());
        self.input_planned_start.borrow_mut().insert(id.to_owned(), get(input, "target_start_date").to_owned());
        self.input_status.borrow_mut().insert(id.to_owned(), get(input, "status_code").to_owned());
        self.input_actual_start.borrow_mut().insert(id.to_owned(), get(input, "act_start_date").to_owned());
        let kept_resume = source.map(|s| get(s, "resume_date").to_owned()).filter(|r| !r.is_empty());
        let input_planned_blank = get(input, "target_start_date").is_empty() && get(input, "target_end_date").is_empty();
        let planned_unlike_remaining = !self.link_planned && {
            let hours = |field: &str| get(input, field).parse::<f64>().ok();
            matches!((hours("target_drtn_hr_cnt"), hours("remain_drtn_hr_cnt")), (Some(t), Some(r)) if (t - r).abs() > 1e-9)
        };
        // Only a zero Planned Duration keeps them: the 9 kept rows (the 5 rx files, the standard export read back) all have target_drtn 0, the 7 rows
        // of the 475 list that blanks carry a planned duration of 186-359 h (run10 harnessfix).
        let kept_early: Vec<(&str, String)> = if get(input, "task_type") == "TT_LOE" && get(input, "status_code") == "TK_Complete"
            && get(input, "target_drtn_hr_cnt").parse::<f64>().is_ok_and(|h| h.abs() < 1e-9)
        {
            ["early_start_date", "early_end_date"].into_iter().map(|f| (f, get(input, f).to_owned())).filter(|(_, v)| !v.is_empty()).collect()
        } else {
            Vec::new()
        };
        for &field in RESULT_FIELDS {
            set(row, field, get(values, field));
        }
        // A1240 and fz-s5810578 A1070 carried them, where SAM blanked them; 141 completed ones whose file held none stay blank.
        if get(row, "status_code") == "TK_Complete" {
            for (field, value) in &kept_early {
                set(row, field, value);
            }
        }
        if self.longest
            && let Some(member) = values.get("sam_longest_path_v1")
        {
            set(row, "driving_path_flag", member);
        }
        // sam_engine::compat::DRIVING_PATH_FLAG_KEY); without a traced flag the file's stays.
        if !self.longest
            && let Some(member) = values.get(sam_engine::compat::DRIVING_PATH_FLAG_KEY)
        {
            set(row, "driving_path_flag", member);
        }
        // The 25.12 release keeps no estimated weight on a milestone: it wrote est_wt 0 on 1,335 of 1,335
        // development milestone rows (start and finish milestones) whose input said 1; the 22.12 release kept
        // the input's value. The release's rule is
        // in the version profile.
        // pub-xernative-wk2, 197 tasks and 1 milestone), which `xer_layout::conform` fills.
        if self.profile.rules.milestone_est_wt == sam_domain::compat_version::MilestoneEstWt::Zero
            && matches!(get(row, "task_type"), "TT_Mile" | "TT_FinMile")
            && row.contains_key("est_wt")
        {
            set(row, "est_wt", "0");
        }
        for (result, xer) in [
            ("float_path", "float_path"),
            ("float_path_order", "float_path_order"),
        ] {
            if let Some(value) = values.get(result) {
                set(row, xer, value);
            }
        }
        let unstarted = get(row, "status_code") == "TK_NotStart";
        let completed = get(row, "status_code") == "TK_Complete";
        if completed && let Some(resume) = &kept_resume && get(row, "resume_date").is_empty() {
            set(row, "resume_date", resume);
        }
        // The 22.12 release resets an unlocked, not-started activity's Planned dates to its Early
        // dates and its Planned Duration to its Remaining Duration whatever the input Planned
        // receipt has a locked plan).
        // Run8-lev: a locked activity (lock_plan_flag Y) whose file holds no Planned dates gets them as an unlocked one does:
        // The 25.12 release lev-all and fuzz: 9 of 11 Not Started at
        // their early dates (the other 2 Resource Dependent ones at their crews' dates), 8 of 8 Active and 12 of 13 Complete
        // from their actual start (fz-s3031120 A1050 15 Feb - 12 Mar; fz-s4646823 A1070 5 Feb 08:00 + 160 h; fz-s5511811 A1250
        // 23 Jun 06:00 + 40 h), where SAM left them blank; with Planned dates in the file the lock keeps them (132, 16, 56 of
        // as many).
        let unlocked = get(source.unwrap_or(row), "lock_plan_flag") != "Y" || input_planned_blank;
        // A finish milestone keeps its Planned dates (109 of 109 completed ones unchanged).
        let task_like = matches!(get(row, "task_type"), "TT_Task" | "TT_Mile");
        // An in-progress one takes Planned Start plus Planned Duration as its Planned Finish
        // it in the 25.12 release development exports, e.g. f-lp1-noloe a reference case 2026-09-01
        // 11:00 + 104 h = 2026-09-24 11:00 for an input 2026-09-19 08:00; none kept the input's;
        // the 741 in-progress tasks of 22.12 release development receipts already agree).
        if !unstarted && unlocked && task_like {
            self.started_planned(id, row, true);
        }
        // A started Task Dependent activity with a driving assignment (TASKRSRC rollup_dates_flag Y, the standard Drive Activity Dates)
        // keeps the file's Planned Finish, which its assignments end at, and its Planned Duration becomes the working time
        // 07:00 to 06-12 17:00 with 50 h in the 19.12 release file, 60 h in the 25.12 release and the assignment's 60 units over 60 h; 8 of 8 such
        // the Planned Duration and moves the finish (pub-xer-splitter-rehab-2, every assignment rollup_dates_flag N: 27 of 27
        if !unstarted && unlocked && get(row, "task_type") == "TT_Task" && self.driven.contains(id) {
            let held = self.input_planned_finish.borrow().get(id).cloned().unwrap_or_default();
            let start = get(row, "target_start_date").to_owned();
            // A finish before the start is no span (a file's Planned Finish ahead of its Planned Start gave a 0 h duration), and a
            // completed activity whose driving assignment holds the file's own Planned Duration keeps that original duration where the
            // file's Planned dates miss it by a working day or more: such dates were not planned from it (a file no scheduling program
            // wrote, MG29 A3030, 32 h over a two-day span). A smaller gap is a finish at the edge of a shift, and the span wins
            //.
            let original = get(row, "target_drtn_hr_cnt").parse::<f64>().ok().map(|h| (h * 60.0).round() as i64);
            let span = self.calendars.get(id).filter(|_| !held.is_empty() && !start.is_empty() && held.as_str() >= start.as_str())
.and_then(|calendar| sam_engine::compat::working_minutes_between(calendar, &start, &held).ok());
            let a_day_apart = span.zip(original).is_none_or(|(span, original)| (span - original).abs() >= 8 * 60);
            let keeps_original = completed && a_day_apart && self.duration_agrees.contains(id);
            if let (false, false, Some(calendar)) = (held.is_empty(), start.is_empty(), self.calendars.get(id))
                && !keeps_original
                && held.as_str() >= start.as_str()
                && let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &start, &held)
                && minutes >= 0
            {
                // A file finish at the start of a working period (a file's "end of day" written as the next morning, EC1110
                // in a reference case: 2010-09-23 08:00 for 120 h from 09-01 08:00) is the end of the period before it in the 25.12 release
                let finish = sam_engine::compat::started_planned_dates(calendar, &start, minutes, true)
.ok().and_then(|(_, f)| f).filter(|f| !f.is_empty()).unwrap_or_else(|| held.clone());
                set(row, "target_end_date", &finish);
                let kept = get(row, "target_drtn_hr_cnt").parse::<f64>().is_ok_and(|h| (h * 60.0).round() as i64 == minutes);
                if !kept {
                    set(row, "target_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
                    self.respanned.borrow_mut().insert(id.to_owned());
                }
            } else if keeps_original && !held.is_empty() && held.as_str() >= start.as_str() {
                // The duration stays the assignment's, and the Planned Finish stays the file's (a completed activity's Planned dates are
                // kept beside its duration, as before this rule).
                set(row, "target_end_date", &held);
            }
        }
        // A milestone completed with no Planned dates (Update Progress finishing a milestone the file left blank, the stepped the 25.12 release
        // exports of steps-update-progress-cycle-ad and -rl, 4 of 4 exports, 2 values each) holds its actual date as both Planned dates.
        // Only one that this schedule completes: a milestone the file already holds Complete with no Planned dates keeps them blank
        // (the 25.12 release fuzz s3798966 A1040, s4043565 A1030 / A1040 / A1200: input TK_Complete, actual dates set, Planned blank, blank).
        // Run8-lev: a start milestone the file holds Complete WITH an actual start takes it too (a finish milestone stays blank: The standard
        // exports of 362 completed finish milestones in the fuzz list, measure E5): The 25.12 release hds2-shift-cal-* A1000 (start milestone,
        // actual 1 Mar 08:00, no Planned date columns, 8 cases): Planned 1 Mar 08:00; s4043565's finish milestones have no
        // actual start in the file and stay blank.
        if completed && unlocked && matches!(get(row, "task_type"), "TT_Mile" | "TT_FinMile")
            && (!self.input_status.borrow().get(id).is_some_and(|s| s == "TK_Complete")
                || (get(row, "task_type") == "TT_Mile" && !self.input_actual_start.borrow().get(id).is_none_or(|s| s.is_empty())))
            && get(row, "target_start_date").is_empty() && get(row, "target_end_date").is_empty()
            && !get(row, "act_start_date").is_empty()
        {
            let (start, finish) = (get(row, "act_start_date").to_owned(), get(row, "act_end_date").to_owned());
            set(row, "target_start_date", &start);
            set(row, "target_end_date", if finish.is_empty() { &start } else { &finish });
        }
        // A Complete activity the file gives a Planned Start and a Planned Duration but no Planned Finish gets the finish as the
        // 154 files, 208 of them Finish Milestones, e.g. a reference case 40 h from 2026-10-20 06:00 to 10-23 10:00, a reference case
        // a milestone at its own date; a reference case a Finish Milestone with a Mandatory Start this Schedule completes). Blank
        // Planned Start AND Finish stay blank (fuzz s3798966, s4043565: calcA ff8c2951), as does a completed-by-this-Schedule
        // milestone's rule above.
        if completed && unlocked && !get(row, "target_start_date").is_empty() && get(row, "target_end_date").is_empty() {
            let start = get(row, "target_start_date").to_owned();
            let minutes = get(row, "target_drtn_hr_cnt").parse::<f64>().ok().filter(|h| h.is_finite() && *h >= 0.0)
.map(|h| (h * 60.0).round() as i64);
            if let (Some(calendar), Some(minutes)) = (self.calendars.get(id), minutes) {
                if let Ok((_, Some(finish))) = sam_engine::compat::started_planned_dates(calendar, &start, minutes, true) {
                    set(row, "target_end_date", &finish);
                }
            } else if minutes == Some(0) {
                set(row, "target_end_date", &start);
            }
        }
        // Trace3: a Not Started Finish Milestone
        // whose primary constraint is a Mandatory Start is exported by the 25.12 release as Complete (phys 100) with Planned Finish = Planned
        // Start and no actual dates; the row here stays Not Started and the Planned Finish blank. The 25.12 release cx25 + fuzzin + lev-all
        // (evidence run10-trace3 scan5.py, 1,788 Not Started finish milestones in the inputs): the 3 with a Mandatory Start primary
        // are all exported that way, none of the others (MEO, MEOB, MEOA, MANDFIN, ALAP, MSO...) is.
        if unstarted && unlocked
            && ((get(row, "task_type") == "TT_FinMile" && get(row, "cstr_type") == "CS_MANDSTART")
                || (get(row, "task_type") == "TT_Mile" && get(row, "cstr_type") == "CS_MANDFIN"))
            && !get(row, "target_start_date").is_empty() && get(row, "target_end_date").is_empty()
        {
            let start = get(row, "target_start_date").to_owned();
            set(row, "target_end_date", &start);
        }
        // A started Resource Dependent activity without Planned dates takes them from its actual
        // in the input it keeps them (no receipt has one).
        // One whose file holds a Planned Start but no Planned Finish gets it as the start plus the Planned Duration on the
        if !unstarted && unlocked && get(row, "task_type") == "TT_Rsrc"
            && !get(row, "target_start_date").is_empty() && get(row, "target_end_date").is_empty()
        {
            self.started_planned(id, row, true);
        }
        // An In Progress one whose file holds Planned dates takes them from its assignments the same way: the Planned Start
        // moves to the assignment calendar's next working time and the Planned Duration becomes the activity-calendar time
        // between the Planned dates (the 25.12 release public corpus RD2 group, 101 files: a reference case and a reference case and A1180
        // 07:00 -> 08:00 with 8 h -> 7 h and 12 h -> 11 h, a reference case 06:00 -> 07:00, 8 h -> 7 h; SAM kept the file's values).
        let planned_empty = get(row, "target_start_date").is_empty();
        if !unstarted && unlocked && get(row, "task_type") == "TT_Rsrc" && (planned_empty || get(row, "status_code") == "TK_Active") {
            if planned_empty {
                self.started_planned(id, row, true);
            }
            // hds-rd-start-*, `sam_domain::assignments::PLANNED_FIELD`): hds-rd-start-fri A1020, actual start Fri 5 Mar 08:00
            // on a Monday to Thursday crew, Planned Start Mon 8 Mar 06:00, Planned Finish Tue 16 Mar 11:00 and Planned Duration
            if let Some(planned) = values.get(sam_domain::assignments::PLANNED_FIELD)
.and_then(|v| serde_json::from_str::<sam_domain::assignments::ResourcePlanned>(v).ok())
            {
                set(row, "target_start_date", &planned.start);
                set(row, "target_end_date", &planned.finish);
                if let Some(calendar) = self.calendars.get(id)
                    && let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &planned.start, &planned.finish)
                {
                    set(row, "target_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
                }
            }
        }
        // A started Level of Effort, in progress or completed before this schedule: Planned
        // Start on the next working time and Planned Finish = Planned Start plus Planned
        // receipts: 81 of 81 in progress after Schedule and 17 of 17 completed on input). One
        // that this schedule completes takes the same rule: 2 of the 6 such
        // development receipts follow its calendar (a reference case, 2026-09-25 07:00 + 186 h =
        // 10-20 17:30; a reference case) where keeping the input's Planned dates matched 1 (a reference case,
        // whose input already agreed); the other 4 count the duration in elapsed hours
        // (q5-gfs-inside, q5-gfs-start, q5-gss-start A1200: 01-09 09:00 + 298 h = 01-21 19:00;
        // gentrial1-02 A1140) and what separates them is unverified.
        if !unstarted && unlocked && get(row, "task_type") == "TT_LOE" {
            self.started_planned(id, row, true);
            // The first Level of Effort of the file that this Schedule completes: elapsed clock hours (see `first_loe_task_id`).
            let completed_now = completed && get(source.unwrap_or(row), "status_code") != "TK_Complete";
            if completed_now && self.first_loe_task_id.as_deref() == Some(get(row, "task_id")) {
                let fmt = "%Y-%m-%d %H:%M";
                if let (Ok(start), Ok(hours)) = (
                    chrono::NaiveDateTime::parse_from_str(get(row, "target_start_date"), fmt),
                    get(row, "target_drtn_hr_cnt").parse::<f64>(),
) {
                    let finish = start + chrono::Duration::minutes((hours * 60.0).round() as i64);
                    set(row, "target_end_date", &finish.format(fmt).to_string());
                }
            }
            // A Level of Effort Not Started in the file with no Planned Duration that this Schedule completes has the Data Date as both
            // Planned dates: The 25.12 release fuzz, true inputs: 14 of 14 such rows (fz-s4704897 A2970 03-01 10:30, fz-s1233877 03-16
            // 08:00, fz-s5703016, fz-s2181903 A1080, fz-s1191833, fz-s2491689 A3690 / A3710), where SAM wrote the actual start. With
            // a Planned Duration in the file (fz-s9832390 A1050, fz-s9008424 A1040) the standard behaviour kept the actual start.
            if completed_now && self.input_status.borrow().get(id).is_some_and(|s| s == "TK_NotStart")
                && zero_or_blank(get(source.unwrap_or(row), "target_drtn_hr_cnt")) && !self.data_date.is_empty()
            {
                // r12 taskdates: the file's own Data Date when Schedule moved it to the Forecast Start (the 25.12 release fz-s5511811 A1790:
                // file Data Date Fri 9 Jul 06:00, Forecast Start Wed 14 Jul 06:00, Planned 9 Jul 06:00; the only such file among the
                // 35 fuzz Level of Effort activities started or completed by Schedule, the others have both dates equal).
                let mut dd = if self.import_data_date.is_empty() { self.data_date.clone() } else { self.import_data_date.clone() };
                // A Data Date on a non-working day of the LOE calendar moves to its next working start (the 25.12 release grid probe tl4 and
                // fz-s7793574 A1290: DD Sat 06-19 08:00 -> Mon 06-21 06:00; a 7x24 calendar keeps it; a working-day DD stays).
                if let Some(calendar) = self.file_calendars.get(id).or_else(|| self.calendars.get(id))
                    && let Some(day) = dd.get(..10)
                    && let Ok(0) = sam_engine::compat::working_minutes_between(calendar, &format!("{day} 00:00"), &format!("{day} 23:59"))
                    && let Ok((next, _)) = sam_engine::compat::started_planned_dates(calendar, &dd, 0, false)
                {
                    dd = next;
                }
                set(row, "target_start_date", &dd);
                set(row, "target_end_date", &dd);
            }
        }
        for (early, planned, remaining) in [
            ("early_start_date", "target_start_date", "restart_date"),
            ("early_end_date", "target_end_date", "reend_date"),
        ] {
            let date = leveled_or_early(values, remaining, early);
            // A Finish Milestone the schedule leaves without dates
            // keeps its Planned dates as expected.
            // A not started Level of Effort the file gives no Planned Duration keeps its Planned Finish (the 25.12 release fuzz s5478432
            // ACT-0006 / -0007: 32 h remaining, Planned Duration 0, Planned dates 2027-05-31 08:00 kept, where its early finish
            // was 06-02 00:00).
            let loe_zero_planned = planned == "target_end_date" && get(row, "task_type") == "TT_LOE"
                && !get(row, planned).is_empty() && zero_or_blank(get(row, "target_drtn_hr_cnt"))
                && get(row, planned) == get(row, "target_start_date");
            if unstarted && unlocked && !date.is_empty() && !loe_zero_planned {
                set(row, planned, date);
            }
            if planned == "target_end_date"
                && let Some(finish) = planned_finish
            {
                set(row, planned, finish);
            }
            set(row, remaining, if completed { "" } else { date });
        }
        for (late, remaining) in [
            ("late_start_date", "rem_late_start_date"),
            ("late_end_date", "rem_late_end_date"),
        ] {
            set(
                row,
                remaining,
                if completed { "" } else { get(values, late) },
);
        }
        // Nightlev: with Link Budget off a Not Started Resource Dependent activity keeps its Planned Duration when Schedule changes
        // its Remaining Duration (the 25.12 release fuzz, rdtdur.py: 55 kept, 4 took the new remaining; with the flag on 221 took it).
        // Run8-lev: a Task Dependent one too, whose Remaining Duration the import took to its units over Units/Time (`project_import`,
        // Link Budget off): The 25.12 release fz-s4376650 ACT-0019 kept Planned Duration 2.5 h and Planned Finish 15:30 beside the
        // remaining 2.48333 h (early finish 15:29); fz-s9748898 A2340 20.75 h beside 20.7667 h, fz-s3462880 A1410 6.5 h.
        // Run8-lev: a Level of Effort too: The 25.12 release fz-s1462343 (Link off, no Planned date columns) A3070 / A3080 / A3090 / A3100 /
        // A3120 keep Planned Duration 0 and Planned Finish = Planned Start (the early start), where SAM wrote the remaining 293 h etc.
        let keeps_planned = !self.link_planned && matches!(get(row, "task_type"), "TT_Rsrc" | "TT_Task" | "TT_LOE");
        if unstarted && unlocked && !planned_unlike_remaining && !keeps_planned {
            set(row, "target_drtn_hr_cnt", get(values, "remain_drtn_hr_cnt"));
        }
        // Link Budget and At Completion off (PROJECT rem_target_link_flag N): a not-started activity whose Planned
        // Duration differs from its Remaining Duration keeps its Planned Duration; its Planned Start is its early start
        // such development rows' Planned Duration, a reference case, -n-y and pub-xer-checker-expressway;
        // expressway BEW/PR/FC/1250 9857.0667 h to 2016-08-29 09:04 against an early finish 2016-08-28 17:00).
        // Nightlev: also where the two durations agree: The 25.12 release fz-s1462343 (Link Budget off) A1160, 4 h Planned and Remaining, early
        // 9 Jul 08:30 to 12 Jul 08:00 (held by an assignment): Planned Finish 9 Jul 12:30, the start plus its Planned Duration; A1250 56 h:
        // 21 Jul 12:00 against an early finish of 13:00 (20 such rows in lev-all).
        if unstarted && unlocked && !self.link_planned && (task_like || matches!(get(row, "task_type"), "TT_Rsrc" | "TT_LOE")) {
            self.started_planned(id, row, true);
        }
    }

    /// Run8-lev: with Link Budget and At Completion off, a Not Started Resource Dependent activity's Planned Finish reaches the
    /// planned point of an assignment whose lag passes it (no planned units, `assignment`), and its Planned Duration is then the
    /// activity-calendar time from its Planned Start: The 25.12 release fz-s2169792 A1270 (8 h planned, RES2 lag 16 h): Planned 6 Jul
    /// 08:00 - 8 Jul 08:00, 16 h; A1570 8 h -> 24 h (lag 24 h), fz-s9748898 A1940 4 -> 8 h, A2490 12.25 -> 16 h, fz-s4376650
    /// ACT-0005 4 -> 24 h; SAM kept the file's duration and finish. Link-off lev-all and fuzz cases:
    /// 13 of 13 activities whose lagged point passes the file's Planned Finish end there.
    pub(crate) fn rd_planned_reach(&self, tasks: &mut [Cells], assignments: &[Cells], project: &str) {
        if self.link_planned {
            return;
        }
        let mut latest = BTreeMap::<String, String>::new();
        for row in assignments.iter().filter(|r| get(r, "proj_id") == project) {
            let finish = get(row, "target_end_date");
            if finish.is_empty() || get(row, "target_start_date") != finish || !zero_or_blank(get(row, "target_qty")) {
                continue;
            }
            let entry = latest.entry(get(row, "task_id").to_owned()).or_default();
            if finish > entry.as_str() {
                *entry = finish.to_owned();
            }
        }
        let import = self.rd_import_finish.borrow();
        for row in tasks.iter_mut().filter(|r| get(r, "proj_id") == project && get(r, "task_type") == "TT_Rsrc" && get(r, "status_code") == "TK_NotStart") {
            // Run8-lev: the latest planned finish of its driving assignments' import windows (`assignment`), earlier or later.
            if let Some((finish, true)) = import.get(get(row, "task_code"))
                && !finish.is_empty()
                && !get(row, "target_start_date").is_empty()
                && finish.as_str() >= get(row, "target_start_date")
                && let Some(calendar) = self.calendars.get(get(row, "task_code"))
                && let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, get(row, "target_start_date"), finish)
            {
                set(row, "target_end_date", finish);
                set(row, "target_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
                continue;
            }
            let Some(finish) = latest.get(get(row, "task_id")).cloned() else { continue };
            let start = get(row, "target_start_date").to_owned();
            if start.is_empty() || get(row, "target_end_date").is_empty() || finish.as_str() <= get(row, "target_end_date") {
                continue;
            }
            let Some(calendar) = self.calendars.get(get(row, "task_code")) else { continue };
            let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &start, &finish) else { continue };
            set(row, "target_end_date", &finish);
            set(row, "target_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
        }
    }

    /// WBS Summary Planned dates, after every TASK row has its own (`task`): Planned Start is
    /// the earliest and Planned Finish the latest Planned date of the activities in its WBS
    /// element and the elements below it (any type but WBS Summary, Level of Effort included),
    /// and Planned Duration is the working time between them on the summary's own calendar.
    /// The 22.12 release development receipts: dates 148 of 148 summaries with members
    /// (118 in progress, 25 not started, 5 completed), duration 169 of 169. A summary without
    /// members, with a locked plan or with a member lacking Planned dates keeps its values.
    pub(crate) fn summary_planned(&self, tasks: &mut [Cells], wbs: &[Cells], project: &str) {
        let parents: BTreeMap<&str, &str> = wbs
.iter()
.map(|w| (get(w, "wbs_id"), get(w, "parent_wbs_id")))
.collect();
        let own = |r: &Cells| get(r, "proj_id") == project;
        // WBS element -> (earliest Planned Start, latest Planned Finish, all members dated).
        let mut envelopes = BTreeMap::<String, (String, String, bool)>::new();
        for row in tasks.iter().filter(|r| own(r) && get(r, "task_type") != "TT_WBS") {
            let (start, finish) = (get(row, "target_start_date"), get(row, "target_end_date"));
            // A Completed member without Planned dates (a finish milestone completed at its actual date) adds nothing to the
            // envelope and does not stop it: The 25.12 release 12 of 12 summaries over such a member show the envelope of the dated
            // members.
            if (start.is_empty() || finish.is_empty()) && get(row, "status_code") == "TK_Complete" {
                continue;
            }
            let mut at = get(row, "wbs_id");
            for _ in 0..=parents.len() {
                if at.is_empty() {
                    break;
                }
                let entry = envelopes
.entry(at.to_owned())
.or_insert_with(|| (start.to_owned(), finish.to_owned(), true));
                if start.is_empty() || finish.is_empty() {
                    entry.2 = false;
                } else {
                    if entry.0.is_empty() || start < entry.0.as_str() {
                        entry.0 = start.to_owned();
                    }
                    if entry.1.is_empty() || finish > entry.1.as_str() {
                        entry.1 = finish.to_owned();
                    }
                }
                at = parents.get(at).copied().unwrap_or_default();
            }
        }
        for row in tasks.iter_mut().filter(|r| own(r) && get(r, "task_type") == "TT_WBS") {
            if get(row, "lock_plan_flag") == "Y" || !self.results.contains_key(get(row, "task_code")) {
                continue;
            }
            let Some((start, finish, true)) = envelopes.get(get(row, "wbs_id")).cloned() else { continue };
            set(row, "target_start_date", &start);
            set(row, "target_end_date", &finish);
            if let Some(calendar) = self.calendars.get(get(row, "task_code"))
                && let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &start, &finish)
            {
                set(row, "target_drtn_hr_cnt", &sam_domain::work_time::format_minutes(minutes));
            }
        }
    }

    /// WBS Summary remaining dates, after every TASK row has its final ones: its Remaining Start and Finish are the
    /// earliest restart and latest reend of the unfinished activities in its WBS element and below, its Remaining Duration the working
    /// time between them on the summary's calendar, and its float runs from that finish. The engine rolls these up from its own member
    /// dates (`output::assemble`); a Resource Dependent member whose remaining span the export layer moves afterwards (the file's
    /// assignment span, `zero_unit_span`) leaves that stale: The 25.12 release fuzz fz-s5728419 A2990 / A3000 / A3010 (reend 2028-03-09 12:00
    /// from A2720 against an early finish 02-10; Remaining Duration 600 h, SAM 376 h = the early span; total float -132, SAM +92).
    /// Total float and free float move only where they still hold the early-finish form, as the engine does.
    pub(crate) fn summary_remaining(&self, tasks: &mut [Cells], wbs: &[Cells], project: &str) {
        let parents: BTreeMap<&str, &str> = wbs.iter().map(|w| (get(w, "wbs_id"), get(w, "parent_wbs_id"))).collect();
        let own = |r: &Cells| get(r, "proj_id") == project;
        let mut spans = BTreeMap::<String, (String, String)>::new();
        for row in tasks.iter().filter(|r| own(r) && get(r, "task_type") != "TT_WBS" && get(r, "status_code") != "TK_Complete") {
            let (start, finish) = (get(row, "restart_date"), get(row, "reend_date"));
            if start.is_empty() || finish.is_empty() {
                continue;
            }
            let mut at = get(row, "wbs_id");
            for _ in 0..=parents.len() {
                if at.is_empty() {
                    break;
                }
                let entry = spans.entry(at.to_owned()).or_insert_with(|| (start.to_owned(), finish.to_owned()));
                if start < entry.0.as_str() {
                    entry.0 = start.to_owned();
                }
                if finish > entry.1.as_str() {
                    entry.1 = finish.to_owned();
                }
                at = parents.get(at).copied().unwrap_or_default();
            }
        }
        let minutes = |v: &str| v.trim().parse::<f64>().ok().map(|h| (h * 60.0).round() as i64);
        for row in tasks.iter_mut().filter(|r| own(r) && get(r, "task_type") == "TT_WBS" && get(r, "status_code") != "TK_Complete") {
            if !self.results.contains_key(get(row, "task_code")) {
                continue;
            }
            let Some((start, finish)) = spans.get(get(row, "wbs_id")).cloned() else { continue };
            let (early_start, early_end, late_end) = (get(row, "early_start_date").to_owned(), get(row, "early_end_date").to_owned(), get(row, "late_end_date").to_owned());
            if early_start.is_empty() || early_end.is_empty() || (start == early_start && finish == early_end) {
                continue;
            }
            let Some(calendar) = self.calendars.get(get(row, "task_code")) else { continue };
            let Ok(remaining) = sam_engine::compat::working_minutes_between(calendar, &start, &finish) else { continue };
            set(row, "restart_date", &start);
            set(row, "reend_date", &finish);
            set(row, "remain_drtn_hr_cnt", &sam_domain::work_time::format_minutes(remaining.max(0)));
            if late_end.is_empty() {
                continue;
            }
            let (Ok(delta), Ok(early_to_late)) = (
                sam_engine::compat::working_minutes_between(calendar, &early_end, &finish),
                sam_engine::compat::working_minutes_between(calendar, &early_end, &late_end),
) else { continue };
            if delta != 0 && minutes(get(row, "total_float_hr_cnt")) == Some(early_to_late) {
                set(row, "total_float_hr_cnt", &sam_domain::work_time::format_minutes(early_to_late - delta));
                if let Some(free) = minutes(get(row, "free_float_hr_cnt")) {
                    set(row, "free_float_hr_cnt", &sam_domain::work_time::format_minutes((free - delta).max(0)));
                }
            }
        }
    }

    /// The assignment's Planned dates as the 25.12 release writes them after Schedule (170 of 170 assignment
    /// rows of the 21 development cases with assignments, Task and Resource Dependent): Planned Start
    /// is the activity's Planned Start once the assignment started (below), otherwise its remaining start; Planned Finish
    /// is the activity's Planned Finish once started. A not-started one finishes its planned units at its
    /// pub-xer-checker-expressway rows where that differs from its remaining finish, e.g. BEW/ST/IC10/1010
    /// 5.1.7(i)a: 24.9167 h from 2014-03-31 09:30 to 2014-04-03 07:25, the activity's 54 h ending 04-08 09:30;
    /// it is the remaining finish wherever planned and remaining work agree, as in the 170).
    ///
    /// A started assignment's Planned Start is its activity's Planned Start: The standard behaviour wrote the activity's
    /// Planned Start on 17,986 of 17,986 started and completed assignment rows of 25.12 release development exports (the 475
    /// 16.2 schedules (246 where it is not the actual start, some months apart).
    /// The actual start stands in when the activity has no Planned Start.
    /// Returns true where a started Resource Dependent assignment kept a Planned Finish of its own (its planned Units/Time then
    /// stays as the file holds it, `assignment`).
    fn planned_assignment_dates(&self, activity: &str, resource: &str, task: &Cells, row: &mut Cells, held_finish: &str, lag_unapplied: bool) -> bool {
        let started = !get(row, "act_start_date").is_empty();
        // Calc r8: a started or completed Resource Dependent assignment whose file Planned Start is its own, unlike its activity's
        // file Planned Start, keeps it: The 25.12 release fuzz (inputs are the standard exports), 87 of 87 such rows on In Progress and completed
        // activities (fz-s9082828 ACT-0008 RES4LABOR Thu 21 Jan 07:00 beside the activity's Wed 20 Jan 08:00, which SAM wrote;
        // 79 rows SAM differed on).
        let file_activity_start = self.input_planned_start.borrow().get(activity).cloned().unwrap_or_default();
        let own_start = started && get(task, "task_type") == "TT_Rsrc" && !get(row, "target_start_date").is_empty()
            && !file_activity_start.is_empty() && get(row, "target_start_date") != file_activity_start;
        let start = if own_start {
            get(row, "target_start_date")
        } else if !started {
            get(row, "restart_date")
        } else if get(task, "target_start_date").is_empty() {
            get(row, "act_start_date")
        } else {
            get(task, "target_start_date")
        }
.to_owned();
        // actual start 9 Mar, assignment from 11 Mar, priced 11 to 15 Mar).
        let lag_minutes = (["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter().filter_map(|f| get(row, f).parse::<f64>().ok()).fold(0.0, f64::max) * 60.0).round() as i64;
        let start = match self.calendars.get(activity) {
            Some(calendar) if started && lag_unapplied && lag_minutes > 0 && get(task, "task_type") == "TT_Task" => {
                sam_engine::compat::lagged_start(calendar, &start, lag_minutes).unwrap_or(start)
            }
            // row Tue 27 Apr 08:00): an In Progress Resource Dependent assignment with a lag and no Planned Start of its own is planned
            // its lag later on its crew's calendar. The 25.12 release fuzz captures, every In Progress such row (12): the lagged start in 12 of 12
            // (fz-s6809816 A1020 Thu 8 Jul, fz-s4646385 Mon 26 Apr, fz-s2169792 A1370 / X61, fz-s1190647 A1050, fz-s3015535 A1020 and
            // A1020 RES3, fz-s7562179 A1050, fz-s5810578 A1030, fz-s6888099 A1010, fz-s4376650 RES4), against the activity's start in none.
            Some(calendar) if started && !own_start && lag_minutes > 0 && get(task, "task_type") == "TT_Rsrc" && get(task, "status_code") == "TK_Active" => {
                let crew = self.crew(activity, resource).unwrap_or(calendar);
                sam_engine::compat::lagged_start(crew, &start, lag_minutes).unwrap_or(start)
            }
            _ => start,
        };
        // A Resource Dependent assignment works on its resource calendar: its remaining finish stands.
        let task_dependent = get(task, "task_type") == "TT_Task";
        // A started Task Dependent assignment whose file finish equals its activity's file Planned Finish keeps that
        // 1,881 of 1,881 started assignment rows hold their file finish, 44 of them beside an activity whose Planned
        // Finish moved a day, V3104180 2008-01-02 against 01-01).
        // So does one whose file Planned Finish is its own, unlike its activity's, also on an activity whose assignments drive
        // its dates (nightcov, startfin2.py over the development lists and fuzz development cases: 5 of 5 such rows kept by
        // The 25.12 release, pub-xernative-wk2 340 M04 / M06 / M07 / M09, all Drive Activity Dates, 10 h to Mon 24 Feb 14:00 beside
        // the activity's Tue 11 Mar 10:00, and a reference case EC1030 completed; none written as the activity's).
        let file_finish = self.input_planned_finish.borrow().get(activity).cloned();
        let own_task_span = started && task_dependent && !held_finish.is_empty()
            && file_finish.as_deref().is_some_and(|f| !f.is_empty() && f != held_finish);
        let keeps_held = own_task_span || (started && task_dependent && !held_finish.is_empty()
            && file_finish.as_deref().is_some_and(|f| f == held_finish));
        // A started Resource Dependent assignment whose file Planned Finish is its own, unlike its activity's file Planned Finish,
        // keeps it (the 25.12 release a reference case: the CREWSTANDARD assignment's 20 units from Tue 19 Jan 08:00
        // to Mon 25 Jan 17:00 at 0.5 an hour stayed beside its activity's Tue 26 Jan 17:00, where SAM wrote 26 Jan and 20 over
        // 48 h; the development's other started Resource Dependent assignments end with their activity and follow it). Calc6,
        let own_rd_span = started && get(task, "task_type") == "TT_Rsrc" && !held_finish.is_empty()
            && self.input_planned_finish.borrow().get(activity).is_some_and(|f| !f.is_empty() && f != held_finish);
        // A not started driving Task Dependent assignment whose Units/Time no longer matches its units over the activity's
        // Planned Duration (the file's span re-spanned the duration, `project_import`: a reference case EC1270, 480 units at 1 an hour
        // against 479 h, the 25.12 release 1.00208768267223) takes units over that duration, and so ends with its activity.
        // Run8-lev: each rate over its own duration, the planned one over the Planned Duration and the remaining one over the
        // Remaining Duration, which differ where Link Budget and At Completion is off and the Planned Duration stays
        // (`task`): The 25.12 release fz-s8747395 A1130 (Fixed Units, 8 units at 2 over 4 h, leveled remaining 96 h): planned 2,
        // remaining 0.0833333333333333 (8 over 96 h).
        // Run10 p5fix (the 25.12 release probe5 case7): not a lagged row, whose rates are set over its remaining window less the lag (`assignment_rows`).
        if !started && task_dependent && self.driven.contains(activity) {
            let file_hours = self.input_duration.borrow().get(activity).and_then(|h| h.parse::<f64>().ok());
            let file_remaining = self.input_remaining.borrow().get(activity).and_then(|h| h.parse::<f64>().ok()).or(file_hours);
            let rates_same = get(row, "target_qty_per_hr") == get(row, "remain_qty_per_hr");
            for (units, rate, duration, file_hours) in [("target_qty", "target_qty_per_hr", "target_drtn_hr_cnt", file_hours),
                ("remain_qty", "remain_qty_per_hr", "remain_drtn_hr_cnt", file_remaining)]
            {
                let Some(file_hours) = file_hours else { continue };
                let Ok(hours) = get(task, duration).parse::<f64>() else { continue };
                // Whole minutes apart (a 7.0 release file's 9857.0667 h is SAM's 9857.06666 h: pub-xer-checker-expressway BEW/RD/INI/1090
                // keeps its 8-place 0.00085012, measure E2).
                let apart = if rate == "remain_qty_per_hr" { (hours * 60.0).round() != (file_hours * 60.0).round() } else { (hours - file_hours).abs() > 1e-9 };
                // p5fix: a lagged row whose duration moved keeps the rate `assignment_rows` set over its window less the lag.
                if lag_minutes > 0 && apart {
                    continue;
                }
                // Calc3: a file's rate rounded to 8 places (0.05543237) is rewritten as the units over the duration at full
                // precision (0.0554323719512195) though the duration is unchanged: The 25.12 release a reference case, 163 rows of 163 whose rate
                // is the units over the unchanged Planned Duration (EC1550 Drywall: 36 units over 1,968 h).
                // Only a rate printed to 8 places or fewer, and a remaining one only where its units are the planned units
                // (the 25.12 release kept the 15-digit planned rates and the remaining rates of units unlike the planned ones in
                // pub-xer-checker-expressway: BEW/CL/GEN/1000 14 of 18 units at 0.12962963, 985 rows).
                let places = get(row, rate).split('.').nth(1).map_or(0, str::len);
                let rounded_rate = !apart && places <= 8 && (rate == "target_qty_per_hr" || (rates_same && get(row, "remain_qty") == get(row, "target_qty"))) && hours > 0.0 && get(row, units).parse::<f64>().is_ok_and(|q| {
                    get(row, rate).parse::<f64>().is_ok_and(|old| q > 0.0 && (q / hours - old).abs() > 1e-9 * old.abs().max(1e-9) && (q / hours - old).abs() <= 1e-6 * old.abs().max(1.0))
                });
                if !(hours > 0.0 && file_hours > 0.0 && (apart || rounded_rate)) {
                    continue;
                }
                // Only a rate that was the units over the file's own duration moves with it.
                if let (Ok(q), Ok(old)) = (get(row, units).parse::<f64>(), get(row, rate).parse::<f64>())
                    && q > 0.0
                    && (q / file_hours - old).abs() <= 1e-6 * (q / file_hours).abs().max(1.0)
                {
                    set(row, rate, &compat_number(q / hours));
                }
            }
        }
        // A driving assignment ends with its activity's re-spanned Planned Finish, not the file's raw one (`task`: EC1110 in
        // a reference case, file 2010-09-23 08:00, activity and assignment 09-22 17:00 in the 25.12 release).
        // the file printed as a rounded quotient (7 or 8 places), works the file window's working hours from the activity's calculated
        // start: The 25.12 release a reference case (EC1590 696 h from 2011-10-28 12:00 ends 2012-03-02 10:28 beside the file's 12:00 on the activity
        // calendar; EC1280 887 h ends 10-17 10:28; EC1550 36 units over 657 h). Its Units/Time is the units over those hours (below).
        // Accuracy 0.4.8: so does one with a lag of its own or that starts later than its activity in the file, whatever its Units/Time looks
        // like, and the hours are the ACTIVITY calendar's (a Task Dependent assignment works on it): rule-eval over cx25, fuzzin and
        // lev-all, planned units over the activity calendar's hours in the file window: 97 rows of 97 (77 with a rate printed to 7 or 8
        // places, 20 with a round one: EC2380 Concrete-Sub 96 units at 1 over 95 h is 1.01052631578947; EC2170 FCarp 120 over 1,967 h on
        // the activity's calendar, 1,968 on the crew's; EC1430 Concrete-Sub, lag 24 h, 377.491524 over 695 h).
        let starts_later = self.input_planned_start.borrow().get(activity).is_some_and(|a| !a.is_empty() && get(row, "target_start_date") > a.as_str());
        let own_window_hours = if !started && task_dependent && (lag_minutes == 0 || starts_later) && self.driven.contains(activity) && !held_finish.is_empty()
            && file_finish.as_deref().is_some_and(|f| !f.is_empty() && (f != held_finish || starts_later))
            && get(row, "remain_qty") == get(row, "target_qty") && !zero_or_blank(get(row, "target_qty")) && !get(task, "restart_date").is_empty()
        {
            self.calendars.get(activity).and_then(|rc| {
                // The file's own window hours (its Planned Start to Planned Finish), laid out from the activity's calculated start.
                let minutes = sam_engine::compat::working_minutes_between(rc, get(row, "target_start_date"), held_finish).ok().filter(|m| *m > 0)?;
                // A Units/Time that already fills its window to the minute stands (fuzz-rx-all fz-s1491565 A1690: 1.62 units at 0.25 is
                // 6 h 28.8 min in a window of 6 h 29 min, kept), unless the file printed it as a rounded quotient (7 or 8 places).
                let held_rate = get(row, "target_qty_per_hr");
                let quotient = matches!(held_rate.split('.').nth(1).map(str::len), Some(7 | 8));
                let fills_window = get(row, "target_qty").parse::<f64>().ok().zip(held_rate.parse::<f64>().ok().filter(|r| *r > 0.0))
.is_some_and(|(units, rate)| (units / rate * 60.0 - minutes as f64).abs() < 1.0);
                if fills_window && !quotient {
                    return None;
                }
                // A row that starts later in the file than its activity starts later by the same working time from the activity's
                // calculated start: The 25.12 release a reference case EC2150 Paint#2 (file 2012-05-02 07:00 beside the activity's 2012-03-21 07:00;
                // activity 03-20 09:49, row 05-01 09:49 to 08-27 08:49, 655 h = the file window, 40 units / 655).
                let offset = self.input_planned_start.borrow().get(activity).filter(|a| !a.is_empty())
.and_then(|a| sam_engine::compat::working_minutes_between(rc, a, get(row, "target_start_date")).ok())
.filter(|m| *m > 0);
                let from = match offset {
                    Some(d) => sam_engine::compat::lagged_start(rc, get(task, "restart_date"), d).ok()?,
                    None => get(task, "restart_date").to_owned(),
                };
                let end = sam_engine::compat::started_planned_dates(rc, &from, minutes, true).ok()?.1?;
                Some((minutes, end, from))
            })
        } else {
            None
        };
        let start = match &own_window_hours { Some((_, _, from)) => from.clone(), None => start };
        let finish = if let Some((_, end, _)) = &own_window_hours {
            end.clone()
        } else if keeps_held && !own_task_span && self.driven.contains(activity) && !get(task, "target_end_date").is_empty() {
            get(task, "target_end_date").to_owned()
        } else if keeps_held || own_rd_span {
            held_finish.to_owned()
        } else if started {
            get(task, "target_end_date").to_owned()
        } else {
            // Planned work but no remaining work (its remaining finish is its remaining start): where the planned work spans the
            // activity's remaining duration it finishes with the activity, not at its own empty remaining span (nightcov,
            // rem0fin.py: pub-xer-checker-expressway BEW/RD1/EW/1040 2.2.5(vii), 3 units at 0.166666666666667 over the
            // activity's 18 h, the 25.12 release Tue, the activity's finish; the only such row in the development lists
            // and fuzz development cases).
            let positive = |field: &str| get(row, field).parse::<f64>().is_ok_and(|v| v > 0.0 && v.is_finite());
            let no_remaining_span = task_dependent && positive("target_qty") && positive("target_qty_per_hr")
                && zero_or_blank(get(row, "remain_qty")) && !get(row, "restart_date").is_empty()
                && get(row, "reend_date") == get(row, "restart_date") && !get(task, "reend_date").is_empty();
            // Run8-calc5: a not started assignment (Task or Resource Dependent) on its activity's whole remaining window ends at the
            // activity's Planned Finish, not at its remaining finish. The two differ in the
            // form of a finish at the end of a working period (the 25.12 release fz-s8807372: Planned Finish Wed 3 Feb 17:00 beside Remaining
            // Finish Thu 4 Feb 08:00 on A1020, 50 of 50 such assignment rows; 12:00 beside 13:00 at a lunch break; fuzz exports: every one of 2,635 such Task and Resource Dependent rows holds the
            // activity's Planned Finish).
            let with_activity = !started && !get(task, "target_end_date").is_empty()
                && get(row, "restart_date") == get(task, "restart_date") && get(row, "reend_date") == get(task, "reend_date");
            task_dependent.then(|| self.planned_work_finish(activity, &start, row)).flatten()
.unwrap_or_else(|| if no_remaining_span {
                    get(task, "reend_date")
                } else if with_activity {
                    get(task, "target_end_date")
                } else {
                    get(row, "reend_date")
                }.to_owned())
        };
        set(row, "target_start_date", &start);
        set(row, "target_end_date", &finish);
        if own_window_hours.is_some() {
            set(row, "restart_date", &start);
            set(row, "reend_date", &finish);
        }
        // Its Planned Units/Time is then its planned units over the working time of that span, which is longer than
        // the activity's Planned Duration when the finish was kept (V3104180 in rehab-2: 18.72 units over 128 h from
        // 2007-12-09 to 2008-01-02, 0.14625, where the activity's 120 h give 0.156).
        // So too where the activity's Planned Duration was re-spanned between its kept Planned dates (`task`, driving
        // An assignment on its own span keeps the planned Units/Time the file holds (wk2 340 materials: The 25.12 release kept 6.5, 4.1, 1.3).
        if keeps_held && !own_task_span && (finish != get(task, "target_end_date") || self.respanned.borrow().contains(activity)) {
            if let (Some(calendar), Ok(units)) = (self.calendars.get(activity), get(row, "target_qty").parse::<f64>()) {
                if let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &start, &finish) {
                    if minutes > 0 && units > 0.0 {
                        set(row, "target_qty_per_hr", &compat_number(units / (minutes as f64 / 60.0)));
                    }
                }
            }
        }
        // r12 units9: an assignment on its own span whose Units/Time the file printed as a rounded quotient (7 or 8 places, not a chosen
        // 6.5 or 4.1) takes its units over the working time of that span at full precision: The 25.12 release a reference case EC1030 Completed, planned
        // 2010-09-01 08:00 to 2011-01-06 09:00 beside the activity's 01-11: 377.491524 units over 697 h, 0.541594725968436 for the file's
        // 0.54237288 (the span's crew calendar; cx25 + fuzz true inputs hold no other started Task Dependent row on its own span).
        if own_task_span && task_dependent && !get(row, "target_qty_per_hr").is_empty()
            && matches!(get(row, "target_qty_per_hr").split('.').nth(1).map(str::len), Some(7 | 8))
            && let (Some(calendar), Ok(units)) = (self.calendars.get(activity), get(row, "target_qty").parse::<f64>())
            && let Ok(minutes) = sam_engine::compat::working_minutes_between(self.crew(activity, resource).unwrap_or(calendar), &start, &finish)
            && minutes > 0 && units > 0.0
        {
            set(row, "target_qty_per_hr", &compat_number(units / (minutes as f64 / 60.0)));
        }
        // Run8-lev: a started or completed driving Task Dependent assignment whose planned units are off its Units/Time over the
        // -> 0.499591836734694; fz-s9748898 A1450 RES3 0.62 over 2.5 h -> 0.248 (SAM kept 0.5 and 0.25).
        if started && task_dependent && held_finish.is_empty() && lag_minutes == 0 && self.driven.contains(activity)
            && let (Ok(q), Ok(r), Ok(d)) = (get(row, "target_qty").parse::<f64>(), get(row, "target_qty_per_hr").parse::<f64>(), get(task, "target_drtn_hr_cnt").parse::<f64>())
            && q > 0.0 && d > 0.0 && (q - r * d).abs() > 1e-6
        {
            set(row, "target_qty_per_hr", &compat_number(q / d));
        }
        // Calc3: a Not Started driving Task Dependent assignment whose window ends before its activity's keeps that window, and its
        // Units/Time is its units over the working time of the window: The 25.12 release a reference case (EC1550 Paint 36 units, 2011-11-02 10:40 to
        // 2012-02-29 11:40 beside the activity's 2012-10-19: 0.0547945205479452 for the file's 0.05487805; the 24 rows of 24 whose
        // window is shorter than their activity's with the duration unchanged).
        if !started && task_dependent && (lag_minutes == 0 || own_window_hours.is_some()) && self.driven.contains(activity) && !finish.is_empty()
            && (finish != get(task, "target_end_date") || own_window_hours.is_some()) && get(row, "restart_date") == start
            && let (Some(calendar), Ok(units), Ok(rate), Ok(remain), Ok(remain_rate)) = (
                self.calendars.get(activity), get(row, "target_qty").parse::<f64>(), get(row, "target_qty_per_hr").parse::<f64>(),
                get(row, "remain_qty").parse::<f64>(), get(row, "remain_qty_per_hr").parse::<f64>())
            && let Ok(minutes) = own_window_hours.as_ref().map(|(m, _, _)| Ok(*m))
.unwrap_or_else(|| sam_engine::compat::working_minutes_between(self.crew(activity, resource).unwrap_or(calendar), &start, &finish))
            && minutes > 0 && units > 0.0
            // Without a window of its own only a rate the file printed as a rounded quotient (7 or 8 places) moves, not a chosen one
            // (fz-s1491565 A1690 0.25 stays).
            && (own_window_hours.is_some() || matches!(get(row, "target_qty_per_hr").split('.').nth(1).map(str::len), Some(7 | 8)))
            && (units / (minutes as f64 / 60.0) - rate).abs() > 1e-9 * rate.abs().max(1e-9)
            && (units / (minutes as f64 / 60.0) - rate).abs() <= 2e-2 * rate.abs().max(1e-9)
        {
            let planned = compat_number(units / (minutes as f64 / 60.0));
            set(row, "target_qty_per_hr", &planned);
            if (remain - units).abs() < 1e-9 && (remain_rate - rate).abs() < 1e-12 {
                set(row, "remain_qty_per_hr", &planned);
            }
        }
        own_rd_span
    }

    /// Run9 L38: an In Progress Task Dependent assignment whose remaining units over its remaining Units/Time are shorter than
    /// its activity's remaining span works that long from the activity's restart, not the whole span: its Remaining Finish is the
    /// restart plus those hours of working time on the activity calendar, and its Remaining Late Start the activity's late
    /// finish less them (the activity's late finish stays its Remaining Late Finish). The 25.12 release (run9-fix iplen3.py over the 1,633
    /// and all 25 start with it and end earlier, among them fz-s1547402 A1040 RES3 (0.96196 units at 0.25 an hour, 3.848 h from Fri 22
    /// Jan 11:00 to 15:51, the activity's 9 h ending Sat 23 Jan 11:00), fz-s4043565 A1320 (71 h of 71.67, 13:00 beside 13:40),
    /// fz-s3462880 A1570 (93 h of 147.5, Tue 10 Aug 10:00) and A1590 on a 12-hour calendar; the other 2,158 rows are as long as their
    /// activity and end with it. Only a row SAM wrote on the activity's own restart and finish, with no lag, takes it (a row that
    /// already keeps a span of its own is left); the late start of fz-s1547402 A1040 / A1120 stays the standard odd value.
    fn short_remaining_row(&self, activity: &str, task: &Cells, row: &mut Cells) {
        if get(task, "task_type") != "TT_Task" || get(task, "status_code") != "TK_Active"
            || get(row, "restart_date").is_empty() || get(row, "restart_date") != get(task, "restart_date")
            || get(row, "reend_date").is_empty() || get(row, "reend_date") != get(task, "reend_date")
            || ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter().any(|f| get(row, f).parse::<f64>().is_ok_and(|v| v > 0.0))
        {
            return;
        }
        let (Ok(units), Ok(rate)) = (get(row, "remain_qty").parse::<f64>(), get(row, "remain_qty_per_hr").parse::<f64>()) else { return };
        if !(units > 0.0 && rate > 0.0 && units.is_finite() && rate.is_finite()) {
            return;
        }
        let Some(calendar) = self.calendars.get(activity) else { return };
        let minutes = (units / rate * 60.0).round() as i64;
        let Ok(span) = sam_engine::compat::working_minutes_between(calendar, get(row, "restart_date"), get(row, "reend_date")) else { return };
        // Shorter by more than a minute of rounding.
        if minutes <= 0 || minutes + 1 >= span {
            return;
        }
        let late_end = get(row, "rem_late_end_date").to_owned();
        if late_end.is_empty() {
            return;
        }
        let Ok((finish, late_start)) = sam_engine::compat::assignment_span(calendar, get(row, "restart_date"), &late_end, minutes) else { return };
        set(row, "reend_date", &finish);
        set(row, "rem_late_start_date", &late_start);
    }

    /// A Task Dependent assignment with no units and a span of its own (its file dates end unlike its activity's) keeps
    /// that span of working time on the activity's calendar from the activity's calculated start (the 25.12 release,
    /// pub-xer-splitter-rehab-2: V3101240 EB5 held 2008-06-04 to 06-16 beside its activity's 06-04 to 06-08 and the standard behaviour kept
    /// it; V3102290 CF 2008-09-25 to 10-12 beside 10-05, kept), and its Remaining Late Start is its Remaining Late
    /// Finish less that span (V3101240 EB5 2008-08-11 08:00 for a late finish 2008-08-23 17:00). An assignment whose
    /// dates equal its activity's follows the activity. `held` is the row's restart, finish and Planned Finish as read.
    fn zero_unit_span(&self, activity: &str, task: &Cells, row: &mut Cells, held: &[String; 3]) {
        // Task Dependent assignments whose file span ends before their activity's, e.g. 100 M04 10 units at 1 an hour
        // from Mon to Tue beside the activity's Thu, late start Wed):
        // The standard behaviour wrote the file's span back.
        if get(task, "task_type") != "TT_Task"
            || get(task, "status_code") == "TK_Complete" || held[0].is_empty() || held[1].is_empty()
        {
            return;
        }
        let spans = self.input_spans.borrow();
        let Some((_, activity_finish)) = spans.get(activity) else { return };
        if *activity_finish == held[1] {
            return;
        }
        let Some(calendar) = self.calendars.get(activity) else { return };
        let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, &held[0], &held[1]) else { return };
        // A span that starts after its activity's start stays where the file has it (wk2 160 L02: Sun 16 Feb 10:00 to
        // Sat 22 Feb 10:00 beside an activity starting Thu 13 Feb); one that starts with it follows the activity.
        let moved = !spans.get(activity).is_some_and(|(restart, _)| *restart == held[0]);
        //... unless Schedule moved the activity: then it starts the same working time after it (accuracy 0.4.8, a reference case EC2150 and EC2210
        // Paint, lag 240 h: file 2 May 07:00, activity now 20 Mar 09:49, row 1 May 09:49; `moved_with_activity` below).
        let start = if moved {
            spans.get(activity).filter(|(restart, _)| !restart.is_empty() && *restart < held[0] && restart != get(task, "restart_date"))
.and_then(|(restart, _)| sam_engine::compat::working_minutes_between(calendar, restart, &held[0]).ok().filter(|m| *m > 0))
.and_then(|after| sam_engine::compat::lagged_start(calendar, get(task, "restart_date"), after).ok())
.unwrap_or_else(|| held[0].clone())
        } else {
            get(task, "restart_date").to_owned()
        };
        let late_end = get(row, "rem_late_end_date").to_owned();
        if minutes <= 0 || start.is_empty() || late_end.is_empty() {
            return;
        }
        let Ok((finish, late_start)) = sam_engine::compat::assignment_span(calendar, &start, &late_end, minutes) else { return };
        set(row, "restart_date", &start);
        set(row, "reend_date", &finish);
        set(row, "rem_late_start_date", &late_start);
        let zero_units = ["target_qty", "remain_qty", "act_reg_qty"].iter().all(|field| zero_or_blank(get(row, field)));
        if get(task, "status_code") == "TK_NotStart" && zero_units {
            set(row, "target_end_date", &finish);
        }
    }

    /// `start` plus the assignment's planned units over its planned Units/Time (whole minutes) on the activity
    /// calendar; None without a positive rate and units or a resolved calendar.
    fn planned_work_finish(&self, activity: &str, start: &str, row: &Cells) -> Option<String> {
        let (units, rate) = (get(row, "target_qty").parse::<f64>().ok()?, get(row, "target_qty_per_hr").parse::<f64>().ok()?);
        if start.is_empty() || !(units > 0.0 && rate > 0.0 && units.is_finite() && rate.is_finite()) {
            return None;
        }
        let minutes = (units / rate * 60.0).round() as i64;
        // Planned work that spans the activity's remaining duration finishes where the remaining work does (the
        // remaining finish the standard behaviour writes, on the 170 rows above, e.g. dd-mixed-currency-02 A1080 2027-02-24 08:00).
        let remaining = sam_domain::schedule::Hours::parse(get(&self.results.get(activity)?.values, "remain_drtn_hr_cnt")).ok()?;
        if minutes == i64::from(remaining.minutes()) {
            return None;
        }
        let calendar = self.calendars.get(activity)?;
        sam_engine::compat::started_planned_dates(calendar, start, minutes, true).ok()?.1
    }

    /// TASKPRED `aref` and `arls` after Schedule, the relationship's early and late dates the rules saved on
    /// the successor (crates/engine/src/compat/relationship_dates.rs has the standard rule and its numbers). `tasks` maps
    /// each exported task_id to its activity ID and task_type. A link to or from a WBS Summary has neither (the standard behaviour
    /// 25.12 writes both blank on every such development row). Rows of other projects are left alone; a row the
    /// calculation has no entry for keeps its cells and is counted in one warning.
    pub(crate) fn relationships(
        &self,
        rows: &mut [Cells],
        tasks: &BTreeMap<String, (String, String)>,
        project: &str,
        warnings: &mut BTreeSet<String>,
) {
        use sam_domain::relationship_dates::{RESULT_FIELD, RelationshipDates};
        let mut kept = 0usize;
        for row in rows {
            // A blank project column belongs to this project when both activities do.
            let own = |field: &str| matches!(get(row, field), "") || get(row, field) == project;
            if !own("proj_id") || !own("pred_proj_id") {
                continue;
            }
            let (Some((pred, pred_type)), Some((succ, succ_type))) =
                (tasks.get(get(row, "pred_task_id")), tasks.get(get(row, "task_id")))
            else {
                continue;
            };
            if pred_type == "TT_WBS" || succ_type == "TT_WBS" {
                set(row, "aref", "");
                set(row, "arls", "");
                continue;
            }
            let kind = match get(row, "pred_type") {
                "PR_SS" => "SS",
                "PR_FF" => "FF",
                "PR_SF" => "SF",
                // The importer reads any other spelling as FS (source_schedule::relationships).
                _ => "FS",
            };
            let lag = match get(row, "lag_hr_cnt") {
                "" => Some(0),
                text => sam_domain::work_time::parse_xer_minutes(text).ok().map(|(minutes, _)| minutes),
            };
            let saved = self.results.get(succ.as_str()).map(|r| RelationshipDates::read(r.values.get(RESULT_FIELD)));
            let found = match saved {
                Some(Ok(list)) => list
.into_iter()
.find(|r| r.predecessor == *pred && r.relationship_type == kind && Some(r.lag_minutes) == lag),
                Some(Err(error)) => {
                    warnings.insert(error);
                    None
                }
                None => None,
            };
            match found {
                Some(dates) => {
                    set(row, "aref", &dates.early);
                    set(row, "arls", &dates.late);
                }
                None => kept += 1,
            }
        }
        if kept > 0 {
            warnings.insert(format!(
                "TASKPRED.aref, arls: {kept} relationship(s) have no calculated relationship dates and keep the values the file has."
));
        }
    }

    pub(crate) fn assignment(
        &self,
        activity: &str,
        resource: &str,
        task: &Cells,
        row: &mut Cells,
        warnings: &mut BTreeSet<String>,
) -> Result<()> {
        self.assignment_rows(activity, resource, task, row, warnings)?;
        // Run10 rdunits: with Link Budget and At Completion on, the 25.12 release wrote a Not Started Resource Dependent assignment's planned
        // Units/Time equal to its remaining one (3,321 of 3,321 such rows of the 475, coverage and corpus exports; the 27 link-on
        // fuzz files whose planned rate SAM spread over the activity's own hours, ignoring the crew's calendar and lag, kept the
        // remaining rate in the standard behaviour). The remaining Units/Time is the one placed over the crew's window above.
        if self.link_planned
            && get(task, "task_type") == "TT_Rsrc"
            && get(task, "status_code") == "TK_NotStart"
            && get(row, "act_start_date").is_empty()
            && get(row, "remain_qty_per_hr").parse::<f64>().is_ok()
        {
            let remaining = get(row, "remain_qty_per_hr").to_owned();
            set(row, "target_qty_per_hr", &remaining);
        }
        // Run10 rdunits3: with Use Expected Finish Dates on, a Not Started Resource Dependent activity that has an Expected Finish has
        // each assignment's remaining units equal to its Units/Time over the crew's working time in the assignment's own remaining
        // window, however short the Expected Finish cut that window or empty (rule-eval on the 353 such rows of the 475, coverage,
        // corpus, fuzz and leveling exports: remain_qty = remain_qty_per_hr x crew hours between the standard restart and reend, 351 right,
        // 16 of the 16 SAM differed on fixed: a reference case 8 units at 1 an hour, window 12:00 to 16:00 on the 08:00-16:00 crew, release 4,
        // SAM 0; a reference case and a reference case a window of no length, release 0, SAM 40 and 8; a reference case 106 for SAM's 147; a reference case
        // 52 and 34 for 0). The same for an In Progress one (153 rows, 152 right, 9 fixes, 1 break, fz-s5810578 A1030 Fixed Quantity;
        // a reference case 7, a reference case 29 and 14.5, a reference case X11 29 and 14.5, X12 72, a reference case X6 40, fz-s9256919 A1030 180 and 120). The planned
        // units follow the remaining ones of a Not Started one while the file linked them.
        if self.use_expected_finish
            && get(task, "task_type") == "TT_Rsrc"
            && matches!(get(task, "status_code"), "TK_NotStart" | "TK_Active")
            && !get(task, "expect_end_date").is_empty()
            && (get(task, "status_code") == "TK_Active" || get(row, "act_start_date").is_empty())
            && !get(row, "restart_date").is_empty()
            && !get(row, "reend_date").is_empty()
            && let Ok(rate) = get(row, "remain_qty_per_hr").parse::<f64>()
            && rate > 0.0
            && let Ok(old) = get(row, "remain_qty").parse::<f64>()
            && let Some(calendar) = self.calendars.get(activity)
        {
            let crew = self.crew(activity, resource).map(|crew| &**crew).unwrap_or(&**calendar);
            if let Ok(minutes) = sam_engine::compat::working_minutes_between(crew, get(row, "restart_date"), get(row, "reend_date")) {
                let scaled = rate * (minutes as f64 / 60.0);
                if (scaled - old).abs() > 1e-9 {
                    let planned_follows = get(task, "status_code") == "TK_NotStart" && self.link_planned && get(row, "target_qty") == get(row, "remain_qty");
                    let mut fields = vec![("remain_qty", "remain_cost")];
                    if planned_follows {
                        fields.push(("target_qty", "target_cost"));
                    }
                    for (field, cost_field) in fields {
                        let before = get(row, field).parse::<f64>().unwrap_or(0.0);
                        set(row, field, &compat_number(scaled));
                        self.unprinted.borrow_mut().insert((get(row, "taskrsrc_id").to_owned(), field.to_owned()), scaled);
                        if let Ok(cost) = get(row, cost_field).parse::<f64>() {
                            let places = get(row, cost_field).split_once('.').map_or(0, |(_, f)| f.len());
                            let price = get(row, "cost_per_qty").parse::<f64>().ok();
                            let value = if before != 0.0 { Some(cost * scaled / before) } else { price.map(|p| p * scaled) };
                            if let Some(value) = value {
                                set(row, cost_field, &format!("{:.*}", places, value));
                            }
                        }
                    }
                }
            }
        }
        // Run10 rdunits3: a Completed Resource Dependent assignment's planned Units/Time is its planned units over the crew's own
        // working time in the assignment's Planned dates, whether or not the crew calendar is the activity's, whatever the lag and
        // the activity's duration (rule-eval on the 950 Completed Resource Dependent rows of the batch 2 measure: 877 of the 881
        // that have a window right, 28 fixes, 4 breaks that are one activity, fz-s4060678 A1020, whose window is 9 crew hours for
        // 16 units at rate 1). The earlier rules (units / (duration - lag), then edb4cddd's shorter of that and the crew's hours)
        // broke 56 rows where the crew's time exceeds the duration, e.g. fz-s4113271 A1070 8 / 44. When the window holds no crew
        // time (the lagged rows with empty Planned dates, 69 rows) the standard behaviour keeps the rate the file has (68 of 69 already match; units /
        // duration would break 3 whose units were rounded), so the value above stays.
        // Run10 rdunits5: a started or completed assignment whose crew is a same-name resource merged (`own_crews`) starts at the
        // crew's own next working time from the activity's start (the activity calendar's next working time from the actual start),
        // and counts its Units/Time on the crew's own calendar (rule-eval, lists cx25 + fuzzin + lev-all, rows without a lag: start
        // 871 of 872 Completed, 15 fixes, 0 breaks; In Progress 1096 of 1097, 1 fix; rate Completed 839 of 843 against 815, In
        // Progress 997 of 997 against 992). Only a row whose own crew calendar differs from the kept record's takes it.
        if get(task, "task_type") == "TT_Rsrc"
            && matches!(get(task, "status_code"), "TK_Complete" | "TK_Active")
            && self.input_status.borrow().get(activity).is_some_and(|s| s == get(task, "status_code"))
            && without_lag(row)
            && !get(row, "target_end_date").is_empty()
            && !get(task, "act_start_date").is_empty()
            && self.own_crews.contains_key(&(activity.to_owned(), resource.to_owned()))
            && let (Some(calendar), Some(crew)) = (self.calendars.get(activity), self.crew(activity, resource))
            && let Ok((from_actual, _)) = sam_engine::compat::started_planned_dates(calendar, get(task, "act_start_date"), 0, false)
            && let Ok((own_start, _)) = sam_engine::compat::started_planned_dates(crew, &from_actual, 0, false)
        {
            set(row, "target_start_date", &own_start);
            if get(task, "status_code") == "TK_Active" {
                if let Ok(units) = get(row, "target_qty").parse::<f64>()
                    && units > 0.0
                    && let Ok(minutes) = sam_engine::compat::working_minutes_between(crew, &own_start, get(row, "target_end_date"))
                    && minutes > 0
                {
                    set(row, "target_qty_per_hr", &compat_number(units / (minutes as f64 / 60.0)));
                }
            }
        }
        // and Units; corpus fz-s7073122 A1020 RES2LABOR 4 and RES3EQUIP 16, A1250 RES2LABOR 4, A1320 RES3EQUIP 0.62, with the keeping of A1320
        // RES1 2.5 and A1250 RES1 2): a Completed Resource Dependent assignment with a curve whose crew has no working time in the actual
        // window (a weekday crew, weekend actuals) has no actual regular units; the cost it was priced at stays. The activity's work total
        // (`source_schedule::roll_up_work`) then sums the zeroed row. Only Fixed Units and Fixed Duration and Units (fz-s3342332 A1520, Fixed
        // Duration and Units/Time with a curve, kept its units).
        if get(task, "task_type") == "TT_Rsrc"
            && get(task, "status_code") == "TK_Complete"
            && self.input_status.borrow().get(activity).is_some_and(|s| s == "TK_Complete")
            && matches!(get(task, "duration_type"), "DT_FixedQty" | "DT_FixedDUR2")
            && !get(row, "curv_id").is_empty()
            && !zero_or_blank(get(row, "act_reg_qty"))
            && !get(row, "act_start_date").is_empty()
            && !get(row, "act_end_date").is_empty()
            && let Some(crew) = self.crew(activity, resource)
            && sam_engine::compat::working_minutes_between(crew, get(row, "act_start_date"), get(row, "act_end_date")).is_ok_and(|m| m == 0)
        {
            set(row, "act_reg_qty", "0");
        }
        if get(task, "task_type") == "TT_Rsrc"
            && get(task, "status_code") == "TK_Complete"
            && self.input_status.borrow().get(activity).is_some_and(|s| s == "TK_Complete")
            && let Ok(units) = get(row, "target_qty").parse::<f64>()
            && units > 0.0
            && let Some(calendar) = self.calendars.get(activity)
        {
            let crew = self.crew(activity, resource).map(|crew| &**crew).unwrap_or(&**calendar);
            if let Ok(minutes) = sam_engine::compat::working_minutes_between(crew, get(row, "target_start_date"), get(row, "target_end_date"))
                && minutes > 0
            {
                set(row, "target_qty_per_hr", &compat_number(units / (minutes as f64 / 60.0)));
            }
        }
        Ok(())
    }

    fn assignment_rows(
        &self,
        activity: &str,
        resource: &str,
        task: &Cells,
        row: &mut Cells,
        warnings: &mut BTreeSet<String>,
) -> Result<()> {
        let values = &self.results[activity].values;
        let owner = format!("TASKRSRC[{}]", get(row, "taskrsrc_id"));
        fill_import_defaults(row);
        self.import_units_per_time(activity, task, row);
        // The file's own assignment dates, before the calculated ones replace them (zero-unit rows keep them).
        let held = [get(row, "restart_date"), get(row, "reend_date"), get(row, "target_end_date")].map(str::to_owned);
        if !held[0].is_empty() && !held[1].is_empty()
            && self.input_spans.borrow().get(activity).is_some_and(|(restart, reend)| (restart, reend) != (&held[0], &held[1]))
        {
            self.own_assignment_spans.borrow_mut().insert(get(row, "taskrsrc_id").to_owned(), (held[0].clone(), held[1].clone()));
        }
        let held_planned_rate = get(row, "target_qty_per_hr").to_owned();
        // The file's planned and remaining Units/Time held apart (a Resource Dependent assignment keeps the planned one, below).
        let rates_apart = matches!(
            (get(row, "target_qty_per_hr").parse::<f64>(), get(row, "remain_qty_per_hr").parse::<f64>()),
            (Ok(p), Ok(r)) if p > 0.0 && (p - r).abs() > 1e-12
);
        if get(task, "task_type") == "TT_LOE" {
            // Run10 importnorm (Root D; the true inputs of the fuzz corpus whose projects hold Allow negative actual units N: fz-s6888099
            // A1080 In Progress, act_reg_qty -20 / remain_qty 20 / act_reg_cost -3000 / remain_cost 3000 -> The 25.12 release act_reg_qty 0,
            // remain_qty 0, remain_qty_per_hr 0, at completion 0, both costs kept). With the option On (fz-s6642500 A1110, project 1000 Y:
            // -40 / 40 and -20 / 20 kept) nothing changes, and a Completed LOE keeps its negative units whatever the option (probe4 cl2).
            if get(task, "status_code") == "TK_Active" && !self.allow_negative_actuals
                && get(row, "act_reg_qty").trim().parse::<f64>().is_ok_and(|q| q < 0.0)
            {
                set(row, "act_reg_qty", "0");
                set(row, "remain_qty", "0");
                set(row, "remain_qty_per_hr", "0");
            }
            // Run10 tlw3 (batch 5): a Level of Effort assignment's Units/Time is its units over the activity's duration as the Schedule
            // leaves it (the 25.12 release true inputs, every LOE assignment of cx25 + fuzzin + lev-all: 15 of 15 rows with a Remaining Duration
            // above 0 hold remain_qty / remaining duration, 8 of 8 with a Planned Duration above 0 hold target_qty / planned duration:
            // fz-s2167729 A1050 0.25 -> 0, fz-s6642500 A1110 1 -> 0.2322206095791 (40 over 172.25 h), A1120 2 -> 0, fz-s9432389 A1060
            // 1 -> 0, fz-s2081212 10 -> 0). A zero duration keeps the file's rate (fz-s9082828 ACT-0011 1 and 2 on a 0 h LOE), except a
            // Level of Effort this Schedule completes, whose remaining Units/Time is 0 (fz-s6703525 A1130, fz-s5976273 A1170 x2).
            let activity_hours = |field: &str| get(task, field).parse::<f64>().ok().filter(|h| h.is_finite());
            let (units_left, units_planned) = (
                get(row, "remain_qty").parse::<f64>().ok().filter(|u| u.is_finite()),
                get(row, "target_qty").parse::<f64>().ok().filter(|u| u.is_finite()),
);
            if let (Some(left), Some(hours)) = (units_left, activity_hours("remain_drtn_hr_cnt"))
                && hours > 0.0 && get(task, "status_code") != "TK_Complete" && !get(row, "remain_qty_per_hr").is_empty()
            {
                set(row, "remain_qty_per_hr", &compat_number(left / hours));
            } else if get(task, "status_code") == "TK_Complete" && !get(row, "remain_qty_per_hr").is_empty()
                && self.input_status.borrow().get(activity).is_some_and(|s| s != "TK_Complete")
            {
                set(row, "remain_qty_per_hr", "0");
            }
            if let (Some(planned), Some(hours)) = (units_planned, activity_hours("target_drtn_hr_cnt"))
                && hours > 0.0 && !get(row, "target_qty_per_hr").is_empty()
            {
                set(row, "target_qty_per_hr", &compat_number(planned / hours));
            }
            // Its assignment rows carry the activity's own dates: 23 of 23 LOE assignment rows of the three lists (3 In Progress, 14 Not
            // Started, 6 Completed) hold the activity's Remaining / Planned dates and Remaining Late Start, where SAM left a file with
            // none blank (fz-s2167729 A1050, fz-s6703525 A1130 and fz-s5976273 A1170 Planned 04-08 08:00, fz-s3625452 A2720). The
            // Remaining Late Finish differs on 4 rows (the next working time) and stays as it is.
            for field in ["restart_date", "reend_date", "target_start_date", "target_end_date", "rem_late_start_date"] {
                if get(row, field) != get(task, field) {
                    let value = get(task, field).to_owned();
                    set(row, field, &value);
                }
            }
            // r12 late7 (the 25.12 release fuzz true inputs, the 13 Not Started / In Progress LOE assignments: 13 of 13 hold a Remaining Late
            // Finish and the file's has none; 10 equal the activity's late finish, the 3 beside an FS successor at the end of a working
            // period its calendar's next start, `loe_wbs::backward`): fz-s2081212 A0007 12:45, fz-s6642500 A1110 / A1120, fz-s9432389
            // A1050 / A1060, fz-s2892353 A1040, fz-s9010201 A1050, fz-s4646385 / fz-s2167729 / fz-s2836024 (blank in SAM before). A row the
            // file already gives a value keeps it; a Completed LOE has none.
            if get(task, "status_code") != "TK_Complete" && get(row, "rem_late_end_date").is_empty() {
                let value = match values.get(sam_domain::assignments::LOE_ROW_LATE_FIELD) {
                    Some(row_late) => row_late.to_owned(),
                    None => get(task, "rem_late_end_date").to_owned(),
                };
                set(row, "rem_late_end_date", &value);
            }
            warnings.insert(format!("{owner}.restart_date, reend_date, rem_late_start_date, rem_late_end_date, target_qty_per_hr, remain_qty_per_hr: LOE assignment calculation mapping unverified"));
            return Ok(());
        }
        let calculated = values
.get(sam_domain::assignments::RESULT_FIELD)
.map(|v| {
                serde_json::from_str::<Vec<ResourceCalculation>>(v)
.map_err(|e| format!("{owner}: {e}"))
            })
.transpose()?
.unwrap_or_default();
        // The 25.12 release writes a Task Dependent activity's remaining window on each of its assignments:
        // restart_date, reend_date, rem_late_start_date and rem_late_end_date equal the activity's
        // in 148 of 148 TT_Task assignment rows of the 15 DD development cases (none has an
        // assignment lag; a completed activity's are blank). SAM uses that rule where Schedule has
        // no typed result for the assignment (a retained assignment). With a lag, or on another
        // activity type, the assignment's own dates are unverified and stay as the source has them.
        let follows_task = get(task, "task_type") == "TT_Task" && without_lag(row);
        // A Task Dependent assignment with a lag starts that long after its activity and spreads its units over the rest of the
        // 9 Mar: assignment 11 to 15 Mar at 1.66666666666667 an hour, late start 2 Apr beside the activity's 31 Mar).
        let lag_minutes = (["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter().filter_map(|f| get(row, f).parse::<f64>().ok()).fold(0.0, f64::max) * 60.0).round() as i64;
        // The file's own assignment already starts after its lag when its start is not the activity's (pub-xernative-wk2, the 8.2 release: The standard behaviour kept
        // those rows' dates and rates); only a lag the file has not applied is applied here (the 25.12 release pricing-a P11, whose input starts
        // the assignment with the activity).
        let lag_unapplied = held[0].is_empty() || self.input_spans.borrow().get(activity).is_none_or(|(restart, _)| *restart == held[0]);
        let lagged_task = get(task, "task_type") == "TT_Task" && lag_minutes > 0 && lag_unapplied && get(task, "status_code") != "TK_Complete";
        // pub-xernative-wk2 once the standard single load of repeated assignments lets its resource copy type it; 186 values otherwise).
        let lag_applied_in_file = get(task, "task_type") == "TT_Task" && lag_minutes > 0 && !lag_unapplied;
        //... unless Schedule moved the activity: then the row moves with it, the same working time after the activity's start and for the
        // file window's working hours, on the activity calendar. Accuracy 0.4.8, every such row of the reference files: 9 of 9 where the
        // activity moved,
        // and the file's own dates in 54 of 54 where it stayed. The working minutes: (after the activity's start, of the window).
        let moved_with_activity = if lag_applied_in_file && get(task, "status_code") == "TK_NotStart" && !held[1].is_empty() {
            self.input_spans.borrow().get(activity).filter(|(restart, _)| !restart.is_empty() && restart != get(task, "restart_date") && *restart < held[0])
.and_then(|(restart, _)| {
                    let calendar = self.calendars.get(activity)?;
                    let between = |a: &str, b: &str| sam_engine::compat::working_minutes_between(calendar, a, b).ok().filter(|m| *m > 0);
                    Some((between(restart, &held[0])?, between(&held[0], &held[1])?))
                })
        } else {
            None
        };
        // A finished assignment (no remaining units on an activity Schedule leaves no remaining duration) keeps the
        // Remaining Units/Time the file holds: The 25.12 release kept the input's remain_qty_per_hr on 123 of 123 such rows of
        // the development exports (104 TT_Task, 19 TT_Rsrc, all TK_Complete; dd-mixed-calendars-02 A1010 1, A1020
        // 0.5, A1060 2), where SAM's calculation has no remaining work to divide and gives 0.
        // A finished assignment of an activity Schedule leaves with no remaining duration keeps no remaining units:
        // The 25.12 release wrote remain_qty 0 on 13 of 13 such development rows whose file held 6 (a reference case,
        // -b-01 and -b-02, A1010 RES1: 16 actual, 6 remaining in the file), and so no remaining cost.
        if !get(row, "act_end_date").is_empty() && zero_or_blank(get(values, "remain_drtn_hr_cnt")) && !zero_or_blank(get(row, "remain_qty")) {
            set(row, "remain_qty", "0");
        }
        // The completed Resource Dependent activity the import reopened by its Expected Finish (project_import.rs) has no
        if get(task, "task_type") == "TT_Rsrc" && get(task, "status_code") == "TK_Active"
            && self.input_status.borrow().get(activity).is_some_and(|s| s == "TK_Complete")
        {
            set(row, "act_end_date", "");
        }
        // A Not Started Level of Effort's assignment without units, with Link Budget on, has its Units/Time rewritten as its units over
        // its duration, 0 over a duration of hours: remaining over the Remaining Duration, planned over the Planned Duration (a zero
        // Planned Duration leaves the file's rate). The 25.12 release fuzz exports: 8 of 8 rows with Link Budget on
        // (fz-s2167729 A1050 0.25 -> 0 and 0, fz-s2081212 10 -> 0, fz-s2836024 A1520, fz-s3625452 A2720; fz-s2892353 A1040 a zero
        // Planned Duration beside 799 h remaining: planned 0.5 kept, remaining 0), where the 2 rows of files with it off keep the
        // file's rates (fz-s9082828).
        if self.link_planned && get(task, "task_type") == "TT_LOE" && get(task, "status_code") == "TK_NotStart" {
            let hours_left = !zero_or_blank(get(values, "remain_drtn_hr_cnt"));
            if hours_left && zero_or_blank(get(row, "remain_qty")) && !get(row, "remain_qty_per_hr").is_empty() {
                set(row, "remain_qty_per_hr", "0");
            }
            if !zero_or_blank(get(task, "target_drtn_hr_cnt")) && zero_or_blank(get(row, "target_qty")) && !get(row, "target_qty_per_hr").is_empty() {
                set(row, "target_qty_per_hr", "0");
            }
        }
        let finished = zero_or_blank(get(values, "remain_drtn_hr_cnt")) && zero_or_blank(get(row, "remain_qty"));
        let zero_rd_follows_activity = get(task, "task_type") == "TT_Rsrc" && get(task, "status_code") == "TK_NotStart"
            && ["target_qty", "remain_qty", "target_qty_per_hr", "remain_qty_per_hr"].iter().all(|f| zero_or_blank(get(row, f)))
            && !get(row, "target_qty").is_empty() && !get(row, "target_qty_per_hr").is_empty() && without_lag(row);
        let file_remaining_rate = get(row, "remain_qty_per_hr").to_owned();
        let old_remain_equals_target = get(row, "target_qty") == get(row, "remain_qty");
        let placed = if let Some(r) = calculated.iter().find(|r| r.resource_id == resource).filter(|_| !lagged_task) {
            // A row whose file applied its lag keeps the file's dates and takes Schedule's rates over its own span (pub-xernative-wk2
            // 140 L02: 148 units from 2014-01-20 14:00, 2.46666667 -> The 2.46 release666666666667).
            if !lag_applied_in_file {
                set(row, "restart_date", &r.start);
                set(row, "reend_date", &r.finish);
                // A lag as long as the activity leaves the assignment no work: The 25.12 release wrote no units (a reference case
                // A1070: 8 units, 16 h lag, 8 h activity: units 0, costs 0, the dates the lag's end).
                // The same with no lag when the crew works none of the activity's remaining duration from the data date (hds2-shift-cal-target
                // A1050, the 25.12 release: target and remaining units 0, Units/Time kept).
                if (lag_minutes > 0 || !zero_or_blank(&r.remaining_units_per_hour)) && !r.start.is_empty() && r.start == r.finish && get(task, "task_type") == "TT_Rsrc"
                    // Without a lag only where the activity still has remaining duration the crew cannot work (the data-date crew-day-off
                    // case, review F21-3); a zero-duration Resource Dependent activity keeps its real units.
                    && (lag_minutes > 0 || !zero_or_blank(get(values, "remain_drtn_hr_cnt")))
                    // Nightcalc: a started assignment already without remaining units keeps its planned units (its remaining
                    // window, resource_dependent.rs, may be a point where its crew does not work inside the activity's).
                    && !(!get(row, "act_start_date").is_empty() && zero_or_blank(get(row, "remain_qty")))
                {
                    for field in ["target_qty", "remain_qty"] {
                        set(row, field, "0");
                    }
                }
            }
            // Rdqty: a not-started Resource Dependent assignment re-derived its Units/Time at import, so its
            // units follow the placed working time (or are none where the import window had no working time).
            if let (Some([placed, window]), false) = (r.remaining_units_scale, lag_applied_in_file) {
                // Fprdfinal: an In Progress assignment (rdalap3 a0af7856:
                // Fixed Units/Time placed by its Expected Finish) keeps its planned units; only the remaining units follow the
                // whose remaining units changed): target_qty as the file gave it on 72 of 74 (the other 2 are rdalap3
                // d3a7e8fb's zero Planned Duration rows, 0); a reference case ZZ-CPP-RDXP X1 R1: 120 kept, remaining 29 -> 72 (SAM wrote
                // 297.93 planned, the remaining scale applied to it as well).
                // Run10 expfinish (batch 4): a Task Dependent row's scale is the Expected Finish's duration-type rule (engine
                // `task_assignment_results`): the remaining units follow; the planned units follow the planned duration below.
                let fields: &[(&str, &str)] = if get(task, "status_code") == "TK_Active" || get(task, "task_type") == "TT_Task" {
                    &[("remain_qty", "remain_cost")]
                } else {
                    &[("target_qty", "target_cost"), ("remain_qty", "remain_cost")]
                };
                for &(field, cost_field) in fields {
                    // Run10 gridunits: with Link Budget and At Completion off a Not Started Fixed Duration and Units/Time row keeps its
                    // planned units (grid2 g246S: target_qty 24 beside remaining 88 / 329).
                    if field == "target_qty" && !self.link_planned && get(task, "duration_type") == "DT_FixedDrtn" && get(task, "status_code") == "TK_NotStart" {
                        continue;
                    }
                    if let Ok(units) = get(row, field).parse::<f64>() {
                        let old_units = units;
                        // The standard behaviour keeps the Units/Time to its 15 digits and multiplies it by the placed hours (A1320 in a reference case:
                        // 40 units over 39 h, 1.02564102564103 over 67.5 h = 69.2307692307695).
                        // Nightcov: the placed hours first, then the product (rate x (minutes / 60)): The 25.12 release a reference case
                        // a reference case-R4 6.15384615384615 x 30 h = 184.615384615385, a reference case 91.6788321167882, a reference case 134.545454545455,
                        // a reference case 294.545454545455 and A1320 above, 5 of 5, where (rate x minutes) / 60 gave one unit lower on 4.
                        let rate = compat_number(units / (window as f64 / 60.0)).parse::<f64>().unwrap_or(0.0);
                        let scaled = if placed == 0 { 0.0 } else { rate * (placed as f64 / 60.0) };
                        set(row, field, &compat_number(scaled));
                        self.unprinted.borrow_mut().insert((get(row, "taskrsrc_id").to_owned(), field.to_owned()), scaled);
                        // The cost is units times price, so it follows the units (F45-1): same decimals as the file's cost.
                        // Run10 gridunits: not a Not Started Fixed Duration and Units/Time one whose units stay above 0: The 25.12 release left its costs
                        // (grid tg4: 40 of 40 rows, remain_cost 2000 beside 217.78 units; fuzzin fz-s9504019 A1170 R3 / R4 / R5 3,800 / 1,100 /
                        // 3,000 beside 80 / 32 / 40 units); units scaled to 0 take a cost of 0.
                        let keeps_cost = get(task, "duration_type") == "DT_FixedDrtn" && get(task, "status_code") == "TK_NotStart" && scaled > 0.0;
                        if old_units != 0.0 && !keeps_cost {
                            if let Ok(cost) = get(row, cost_field).parse::<f64>() {
                                let places = get(row, cost_field).split_once('.').map_or(0, |(_, f)| f.len());
                                let text = format!("{:.*}", places, cost * scaled / old_units);
                                set(row, cost_field, &text);
                            }
                        }
                    }
                }
            }
            // Run10 expfinish (batch 4): the planned units of a Not Started Task Dependent row whose Units/Time stays are that rate over the
            // activity's Planned Duration as Schedule leaves it (fz-s1433653 A1040 8 to 36 with the duration; fz-s1547402 A1030 and
            // fz-s8807372 A1660 keep their 4 and 8 beside a Planned Duration that stayed).
            if let (Some(_), false) = (r.remaining_units_scale, lag_applied_in_file)
                && get(task, "task_type") == "TT_Task" && get(task, "status_code") == "TK_NotStart" && self.link_planned
                && let (Ok(rate), Ok(hours), Ok(old)) = (
                    get(row, "target_qty_per_hr").parse::<f64>(), get(task, "target_drtn_hr_cnt").parse::<f64>(), get(row, "target_qty").parse::<f64>(),
)
                && rate > 0.0
                && (rate * hours - old).abs() > 1e-9
                && old_remain_equals_target
            {
                let scaled = rate * hours;
                set(row, "target_qty", &compat_number(scaled));
                self.unprinted.borrow_mut().insert((get(row, "taskrsrc_id").to_owned(), "target_qty".to_owned()), scaled);
                if let Ok(cost) = get(row, "target_cost").parse::<f64>() && old != 0.0 {
                    let places = get(row, "target_cost").split_once('.').map_or(0, |(_, f)| f.len());
                    set(row, "target_cost", &format!("{:.*}", places, cost * scaled / old));
                }
            }
            for (field, units, value) in [
                ("target_qty_per_hr", "target_qty", &r.planned_units_per_hour),
                ("remain_qty_per_hr", "remain_qty", &r.remaining_units_per_hour),
            ] {
                // The Units/Time the row already holds stays when it is the standard rendering of the calculated rate
                //. An 8-place planned rate
                // of a started activity does not stay: The 25.12 release rewrote it at 15 digits.
                // A Resource Dependent assignment whose file holds the planned and the remaining Units/Time apart keeps
                // beside remaining 0.5, 5 of 5 rows).
                let (planned_held, remaining_held) = (get(row, "target_qty_per_hr").parse::<f64>(), get(row, "remain_qty_per_hr").parse::<f64>());
                if field == "target_qty_per_hr" && get(task, "task_type") == "TT_Rsrc"
                    && matches!((planned_held, remaining_held), (Ok(p), Ok(r)) if p > 0.0 && (p - r).abs() > 1e-12)
                {
                    continue;
                }
                // pub-xernative-wk2 8.2, 101 of 101 repeating quotients such as 21.42857143; terminal-building-airport 5.0,
                // 18 of 18); the 7.0 file keeps them (pub-xer-checker-expressway, 1,547 rows).
                // A Level of Effort the Schedule completes (its assignment had no actual finish in the file) keeps no remaining Units/Time:
                // The 25.12 release fuzz, true inputs: fz-s6703525 A1130 0.5 -> 0, fz-s5976273 A1170 1.5 and 2 -> 0, 3 of 3 rows.
                if field == "remain_qty_per_hr" && get(task, "task_type") == "TT_LOE" && get(task, "status_code") == "TK_Complete"
                    && zero_or_blank(value) && get(row, "act_end_date").is_empty() && !get(row, field).is_empty()
                {
                    set(row, field, "0");
                    continue;
                }
                let eight_places_held = (field == "remain_qty_per_hr" || get(task, "status_code") == "TK_NotStart")
                    && !(self.rewrites_eight_places && get(task, "status_code") == "TK_NotStart");
                if held_rate(get(row, field), get(row, units), value, eight_places_held) {
                    continue;
                }
                if field == "remain_qty_per_hr" && finished && zero_or_blank(value) && !get(row, field).is_empty() {
                    continue;
                }
                // A Not Started row whose held Units/Time over its remaining units already gives the activity's Remaining Duration to the
                // minute keeps that Units/Time: derived the duration from it (units over the held rate, 5.19 / 0.25 = 20.76 h = 20.7667 h)
                // A1240, fz-s3462880 A1410 / A1440 / A1520, fz-s8220203 A1380 / A1720, fz-s2297324 A1450 / A1510, fz-s1491565 A1690,
                // fz-s5227962 A1360, fz-s8807372 A2890 / A1240: The 0.25 release, SAM 0.2499197).
                if field == "remain_qty_per_hr" && get(task, "status_code") == "TK_NotStart" && get(task, "task_type") == "TT_Task"
                    // A rate printed to 8 or more places is a rounded repeating value (pub-xernative-wk2: 0.04285714), which the standard behaviour recomputes
                    // at full precision (0.0428571428571429); the rule is for the clean rates of the fuzz rows (0.25).
                    && get(row, field).split_once('.').is_none_or(|(_, places)| places.trim_end_matches('0').len() < 8) {
                    if let (Ok(units_left), Ok(held), Ok(hours)) = (
                        get(row, "remain_qty").parse::<f64>(), get(row, field).parse::<f64>(), get(values, "remain_drtn_hr_cnt").parse::<f64>(),
) && held > 0.0 && units_left > 0.0 && hours > 0.0
                        && ((units_left / held * 60.0).round() - (hours * 60.0).round()).abs() < 0.5
                    {
                        continue;
                    }
                }
                // Run10 trace8d (rule scan, every Not Started Task row of cx25 + fuzzin + lev-all in a Link Budget off project whose
                // Remaining Duration the Schedule left as the file has it: 905 rows, the standard behaviour keeps the file's remaining Units/Time on 905 of
                // 905, SAM wrote units over the duration on 6 of them: fz-s9748898 A1990 / A2260, fz-s8807372 A2620 6.12 units at 0.5
                // over 12.25 h, the 0.5 release, SAM 0.49959; 7 rows whose duration moved are untouched).
                if field == "remain_qty_per_hr" && get(task, "status_code") == "TK_NotStart" && get(task, "task_type") == "TT_Task" && !self.link_planned
                    && get(row, field).parse::<f64>().is_ok_and(|held| held > 0.0)
                    && let (Some(input), Ok(now)) = (
                        self.input_remaining.borrow().get(activity).and_then(|h| h.trim().parse::<f64>().ok()), get(values, "remain_drtn_hr_cnt").parse::<f64>(),
)
                    && (input - now).abs() < 0.01
                {
                    continue;
                }
                // Nightlev: Link Budget and At Completion off keeps the planned Units/Time the file holds where the calculation
                // has none to give (a zero-duration activity): The 25.12 release fz-s3462880 A1210, A1390, A1450, A1510, fz-s2169792 A1390,
                // X 25 (13 rows: the file's 1, 2, 1.5, 0.25 kept, SAM wrote 0). With Link on too where the Planned Duration is
                // zero (nightcov, zerodur.py: every zero-duration activity of the development lists and the fuzz development
                // cases whose assignment holds a planned Units/Time kept it in the 25.12 release, 3 of 3 rows with Link Y such as
                // pub-xer-parser-test A1610 GS, 41 with no flag; none written as 0).
                if field == "target_qty_per_hr" && zero_or_blank(value) && !zero_or_blank(get(row, field))
                    && (!self.link_planned || zero_or_blank(get(task, "target_drtn_hr_cnt")))
                {
                    continue;
                }
                if let Some(number) = decimal(value) {
                    set(row, field, &number);
                } else if !value.is_empty() {
                    warnings.insert(format!(
                        "{owner}.{field}: {value} requires rounding to fit an XER decimal"
));
                }
            }
            !lag_applied_in_file
        } else if lagged_task {
            let calendar = self.calendars.get(activity);
            let start = calendar.and_then(|c| sam_engine::compat::lagged_start(c, get(task, "restart_date"), lag_minutes).ok());
            set(row, "restart_date", start.as_deref().unwrap_or(get(task, "restart_date")));
            set(row, "reend_date", get(task, "reend_date"));
            if let (Some(calendar), Some(start)) = (calendar, start.as_deref()) {
                if let Ok(minutes) = sam_engine::compat::working_minutes_between(calendar, start, get(task, "reend_date")) {
                    if minutes > 0 {
                        for (field, units) in [("target_qty_per_hr", "target_qty"), ("remain_qty_per_hr", "remain_qty")] {
                            if let Ok(quantity) = get(row, units).parse::<f64>() {
                                if quantity > 0.0 {
                                    set(row, field, &compat_number(quantity / (minutes as f64 / 60.0)));
                                }
                            }
                        }
                    }
                }
            }
            true
        } else if lag_applied_in_file {
            fifteen_digit_rates(task, row, self.rewrites_eight_places);
            false
        } else if follows_task {
            for field in ["restart_date", "reend_date"] {
                set(row, field, get(task, field));
            }
            fifteen_digit_rates(task, row, self.rewrites_eight_places);
            true
        } else {
            warnings.insert(format!("{owner}.restart_date, reend_date, target_qty_per_hr, remain_qty_per_hr: no reviewed result for assignment {resource}"));
            fifteen_digit_rates(task, row, self.rewrites_eight_places);
            false
        };
        // A Fixed Units/Time (and a Fixed Duration and Units/Time: fz-s3498001 A1040 Active, 92 -> 51 h to its Expected Finish, units 184 ->
        // 102 at 2 an hour) Task Dependent activity whose Remaining Duration Schedule moved (an Expected Finish stretching a Not Started
        // one, a started one's remaining span) keeps its Units/Time and takes remaining units = Units/Time x Remaining Duration, the
        // duration-type rule: The 25.12 release fuzz exports, true inputs: fz-s5728419 A2720 32 -> 236 h at 1 (SAM kept 32 units at
        // 0.1356/h), fz-s1433653 A1040 8 -> 36, fz-s2633312 196, fz-s5227962 A1390 Active 329.25; a Not Started one's planned units follow.
        // Run10 tlw3 (batch 5): an In Progress one without an Expected Finish keeps the units its file holds when the Remaining Duration
        // changes (the duration comes from the assignments' own units over Units/Time, or from a link): rule-eval on the 54 Task
        // Dependent Fixed Units/Time and Fixed Duration & Units/Time rows whose Remaining Duration Schedule moved by over 4 h (cx25 + fuzzin
        // + lev-all): the Expected Finish rule above on the Active rows without one broke 13 (fz-s4043565 A1320 142 -> 143.33,
        // fz-s5511811 A1540, fz-s2633312 A0038, fz-s1705563 A1040 / A1050, fz-s2836024 A1030, fz-s5227962 A1180, fz-s3870559 A1020); with
        // the Expected Finish condition 47 of 54 right, 13 fixes, the 7 breaks being three curved rows SAM places elsewhere (fz-s6380514,
        // fz-s8443607 A1660, fz-s6894376 A1070) that this branch does not reach.
        // Run10 p5fix (probe5 case7-linkY e03-e06: rate 1 at 24 units over 24 h, lag 4 / 8, Expected Finish to 104 h: rate 1.2 / 1.5, units 120 / 144): with the
        // link on a lagged Not Started row's rate is first its units over the file's duration less the lag, and the Expected Finish scales that rate.
        let file_remaining_rate = if self.link_planned && lag_minutes > 0 && !lag_applied_in_file && get(task, "task_type") == "TT_Task" && get(task, "status_code") == "TK_NotStart"
            && let (Ok(units), Some(file_hours)) = (get(row, "remain_qty").parse::<f64>(), self.input_remaining.borrow().get(activity).and_then(|h| h.trim().parse::<f64>().ok()))
            && units > 0.0 && file_hours - lag_minutes as f64 / 60.0 > 1e-9
        {
            compat_number(units / (file_hours - lag_minutes as f64 / 60.0))
        } else {
            file_remaining_rate
        };
        if get(task, "task_type") == "TT_Task" && matches!(get(task, "duration_type"), "DT_FixedRate" | "DT_FixedDrtn") && get(task, "status_code") != "TK_Complete"
            && (get(task, "status_code") != "TK_Active" || !get(task, "expect_end_date").is_empty())
            && placed
            && let (Ok(rate), Ok(hours), Ok(current)) = (
                file_remaining_rate.parse::<f64>(), get(values, "remain_drtn_hr_cnt").parse::<f64>(), get(row, "remain_qty").parse::<f64>(),
)
            && rate > 0.0 && hours > 0.0
            && self.input_remaining.borrow().get(activity).and_then(|input| input.trim().parse::<f64>().ok()).is_some_and(|input| (input - hours).abs() > 4.0)
            // R10 bisect: a Remaining Duration SAM's calendar rounding moved by an hour or two is not a Schedule move (a reference case Harbour Pointe
            // EC1280 960 -> 959 h, EC1270 480 -> 479 h, Fixed Duration, no Expected Finish: The standard behaviour keeps the file's 1440 / 960 units; this rule
            // scaled them and moved 732 cells); the moves it was made for are whole shifts (8 -> 36 h, 32 -> 236 h, 92 -> 51 h).
            // Run10 p5fix (the 25.12 release probe5 case7 e01-e24, link on and off, 12 of 12 per file): with an assignment lag a Not Started row's units are
            // its rate x (new remaining duration - lag), the rate kept (rate 1, remaining 104 h, lag 0 / 4 / 8: 104 / 100 / 96 units).
            && let Ok(units) = sam_domain::assignments::compat_units(&file_remaining_rate, &{
                let lag_hours = if get(task, "status_code") == "TK_NotStart" && lag_minutes > 0 && !lag_applied_in_file { lag_minutes as f64 / 60.0 } else { 0.0 };
                if lag_hours > 0.0 { compat_number((hours - lag_hours).max(0.0)) } else { get(values, "remain_drtn_hr_cnt").to_owned() }
            })
            && units.parse::<f64>().is_ok_and(|u| (u - current).abs() > 1e-6)
        {
            set(row, "remain_qty", &units);
            set(row, "remain_qty_per_hr", &file_remaining_rate);
            if get(task, "status_code") == "TK_NotStart" && self.link_planned {
                set(row, "target_qty", &units);
                set(row, "target_qty_per_hr", &file_remaining_rate);
            }
        }
        // Run10 gridunits (the 25.12 release grid, 40 Task Dependent scenarios with an assignment lag, every duration type and status; the corpus holds no
        // Task Dependent row with a lag): the lag leaves the assignment less time than its activity, and its Units/Time is its units over what
        // is left. Planned: planned units over the Planned Duration less the lag (24 units, 24 h, lag 4: 1.2; 40 units, 24 h, lag 16: 5; In
        // Progress and Completed too, 40 over 40 h less 4 = 1.1111). Remaining: a Not Started row's remaining units over the Remaining Duration
        // less the lag (24 over 28 h less 4 h = 1; 40 over 56 h less 16 h = 1), an In Progress row's over the whole Remaining Duration (32 over
        // 32 h = 1, lag 4 and 16), a Completed row keeps the file's. SAM took the remaining window less the lag for both rates and left a
        // Completed row's planned rate unchanged.
        if get(task, "task_type") == "TT_Task" && lag_minutes > 0 && !lag_applied_in_file {
            let lag_hours = lag_minutes as f64 / 60.0;
            if let (Ok(planned_units), Ok(planned_hours)) = (get(row, "target_qty").parse::<f64>(), get(task, "target_drtn_hr_cnt").parse::<f64>())
                && planned_units > 0.0 && planned_hours - lag_hours > 1e-9
            {
                set(row, "target_qty_per_hr", &compat_number(planned_units / (planned_hours - lag_hours)));
            }
            let remaining_hours = get(values, "remain_drtn_hr_cnt").parse::<f64>().ok();
            // Fixed Units/Time and Fixed Duration and Units/Time keep the file's Units/Time (g108 / g313 / g631 rows release 1 beside a window of
            // 16 / 32 h): only the types that keep their units re-derive the remaining rate over the window.
            // Run10 p5fix (the 25.12 release probe5 case7-linkN / case7-linkY, 42 scenarios each): that holds with Link Budget off, where the Remaining
            // Duration is units over rate plus the lag (project_import). With the link on the duration stays the file's and EVERY Task
            // Dependent type re-derives its rate = units / (remaining - lag) (16 units over 16 h, lag 4: 1.333; 40 over 24 h, lag 8: 2.5).
            let keeps_rate = matches!(get(task, "duration_type"), "DT_FixedRate" | "DT_FixedDrtn") && !self.link_planned;
            let window = match get(task, "status_code") {
                _ if keeps_rate => None,
                "TK_NotStart" => remaining_hours.map(|h| h - lag_hours),
                "TK_Active" => remaining_hours,
                _ => None,
            };
            if let (Some(window), Ok(units)) = (window, get(row, "remain_qty").parse::<f64>())
                && units > 0.0 && window > 1e-9
                // A held rate that is already the units over the window (to 8 printed places: a reference case EC1180 0.77720207, EC1600 1.02272727, the standard behaviour keeps
                // it) stays where the link-on re-derivation reaches the types that used to keep their rate.
                && !(self.link_planned && matches!(get(task, "duration_type"), "DT_FixedRate" | "DT_FixedDrtn")
                    && get(row, "remain_qty_per_hr").parse::<f64>().is_ok_and(|held| (held - units / window).abs() <= 1e-6 * (units / window).max(1.0)))
            {
                set(row, "remain_qty_per_hr", &compat_number(units / window));
            }
            // A lag as long as the duration leaves the row no time: the planned units are 0 (link on and off), and with the link on the
            // remaining units too (probe5: link Y lag 16 on 16 h: planned and remaining units 0; link N: target 0, remaining 16 / 40 kept).
            let status = get(task, "status_code");
            let zero_planned = get(task, "target_drtn_hr_cnt").parse::<f64>().is_ok_and(|h| h > 0.0 && h - lag_hours <= 1e-9);
            let zero_remaining = self.link_planned && status == "TK_NotStart" && remaining_hours.is_some_and(|h| h > 0.0 && h - lag_hours <= 1e-9);
            for (zero, units, cost) in [(zero_planned && status == "TK_NotStart", "target_qty", "target_cost"), (zero_remaining, "remain_qty", "remain_cost")] {
                if zero && get(row, units).parse::<f64>().is_ok_and(|u| u > 0.0) {
                    set(row, units, "0");
                    if !get(row, cost).is_empty() {
                        let places = get(row, cost).split_once('.').map_or(0, |(_, f)| f.len());
                        set(row, cost, &format!("{:.*}", places, 0.0));
                    }
                }
            }
        }
        // Run10 gridunits (the 25.12 release grid, 21 In Progress scenarios with an Expected Finish; fuzzin / lev-all fz-s3870559 A1020 / A1040,
        // fz-s4269390 A1170, fz-s9256919 A1030): an In Progress Fixed Duration and Units (or Fixed Duration and Units/Time under Duration
        // % Complete) activity whose Expected Finish stretched its Remaining Duration past its Planned Duration loses its actual units
        // (act_reg_qty 8 -> 0, 12 -> 0, 36 -> 0), and a Fixed Duration and Units one its remaining units are the planned units again
        // (remain_qty 32 -> 40, 8 -> 20, 144 -> 180) at Units/Time = units over the new remaining. The Expected Finish has to be what
        // ends the activity (the standard early finish at or before it: fz-s2181903 A1040 and fz-s3870559 A1010, finishing after theirs, kept
        // their actuals). rule-eval on cx25 + fuzzin + lev-all, every In Progress row of those two types with an Expected Finish and
        // actual units: 17 of 17 right, 8 fixes, 0 breaks.
        if self.use_expected_finish && matches!(get(task, "task_type"), "TT_Task" | "TT_Rsrc") && get(task, "status_code") == "TK_Active"
            && !get(task, "expect_end_date").is_empty()
            && (get(task, "duration_type") == "DT_FixedDUR2" || (get(task, "duration_type") == "DT_FixedDrtn" && get(task, "complete_pct_type") == "CP_Drtn"))
            && let (Ok(remaining), Ok(planned)) = (get(values, "remain_drtn_hr_cnt").parse::<f64>(), get(task, "target_drtn_hr_cnt").parse::<f64>())
            && remaining > planned
            && !get(values, "early_end_date").is_empty()
            && get(values, "early_end_date") <= get(task, "expect_end_date")
            && get(row, "act_reg_qty").parse::<f64>().is_ok_and(|actual| actual > 0.0)
        {
            set(row, "act_reg_qty", "0");
            if get(task, "duration_type") == "DT_FixedDUR2"
                && let Ok(planned_units) = get(row, "target_qty").parse::<f64>()
                && planned_units > 0.0
            {
                let planned_text = get(row, "target_qty").to_owned();
                // The Units/Time is the units over the assignment's own remaining window: a Task Dependent row's is the activity's
                // Remaining Duration, a Resource Dependent crew's the crew's working time between its restart and reend.
                let window_hours = if get(task, "task_type") == "TT_Task" {
                    Some(remaining)
                } else {
                    self.calendars.get(activity).and_then(|calendar| {
                        let crew = self.resource_calendars.get(resource).map(|crew| &**crew).unwrap_or(&**calendar);
                        sam_engine::compat::working_minutes_between(crew, get(row, "restart_date"), get(row, "reend_date")).ok()
                    }).map(|minutes| minutes as f64 / 60.0).filter(|hours| *hours > 0.0)
                };
                set(row, "remain_qty", &planned_text);
                self.unprinted.borrow_mut().insert((get(row, "taskrsrc_id").to_owned(), "remain_qty".to_owned()), planned_units);
                if let Some(hours) = window_hours {
                    set(row, "remain_qty_per_hr", &compat_number(planned_units / hours));
                }
            }
        }
        let mut late_placed = false;
        if let Some(late) = values.get(sam_domain::assignments::LATE_WINDOW_FIELD) {
            let late: Vec<sam_domain::assignments::ResourceLateWindow> =
                serde_json::from_str(late).map_err(|e| format!("{owner}: {e}"))?;
            if let Some(r) = late.iter().find(|r| r.resource_id == resource) {
                set(row, "rem_late_start_date", &r.late_start);
                set(row, "rem_late_end_date", &r.late_finish);
                late_placed = true;
            }
        }
        if !late_placed && lagged_task {
            let moved = self.calendars.get(activity).and_then(|c| sam_engine::compat::lagged_start(c, get(task, "rem_late_start_date"), lag_minutes).ok());
            set(row, "rem_late_start_date", moved.as_deref().unwrap_or(get(task, "rem_late_start_date")));
            set(row, "rem_late_end_date", get(task, "rem_late_end_date"));
        } else if !late_placed && let Some((_, window)) = moved_with_activity
            && let Some(calendar) = self.calendars.get(activity)
            && let Ok((_, late)) = sam_engine::compat::assignment_span(calendar, get(task, "restart_date"), get(task, "rem_late_end_date"), window)
        {
            // Its late finish is the activity's, its late start the window's hours before that (9 of 9: EC2150 Paint 2013-10-29 13:40 to
            // 2014-02-24 11:40, where its early finish is 1,073 h before the activity's).
            set(row, "rem_late_start_date", &late);
            set(row, "rem_late_end_date", get(task, "rem_late_end_date"));
        } else if !late_placed && follows_task {            for field in ["rem_late_start_date", "rem_late_end_date"] {
                set(row, field, get(task, field));
            }
        } else if !late_placed {
            warnings.insert(format!(
                "{owner}.rem_late_start_date, rem_late_end_date: no reviewed late assignment window"
));
        }
        // A not started Resource Dependent assignment with no units and no Units/Time works no hours of its own: The 25.12 release wrote the
        // restart, reend, target_start, target_end, rem_late_start and rem_late_end all the activity's).
        if zero_rd_follows_activity {
            for field in ["restart_date", "reend_date", "target_start_date", "target_end_date", "rem_late_start_date", "rem_late_end_date"] {
                if get(row, field).is_empty() && !get(task, field).is_empty() {
                    set(row, field, get(task, field));
                }
            }
        }
        let own_rd_span = placed && self.planned_assignment_dates(activity, resource, task, row, &held[2], lag_unapplied);
        if let Some((after, window)) = moved_with_activity
            && let Some(calendar) = self.calendars.get(activity)
            && let Ok(start) = sam_engine::compat::lagged_start(calendar, get(task, "restart_date"), after)
            && let Ok((_, Some(finish))) = sam_engine::compat::started_planned_dates(calendar, &start, window, true)
        {
            for (field, date) in [("restart_date", &start), ("reend_date", &finish), ("target_start_date", &start), ("target_end_date", &finish)] {
                set(row, field, date);
            }
            for (units, rate) in [("target_qty", "target_qty_per_hr"), ("remain_qty", "remain_qty_per_hr")] {
                if let Ok(q) = get(row, units).parse::<f64>() && q > 0.0 && !get(row, rate).is_empty() {
                    set(row, rate, &compat_number(q / (window as f64 / 60.0)));
                }
            }
        }
        if placed {
            self.short_remaining_row(activity, task, row);
        }
        // A started Resource Dependent assignment on a calendar unlike its activity's, where the file has no Planned dates: its
        // own calendar's Planned Start and planned Units/Time (the 25.12 release hds-rd-start-*: A1030's Monday to Thursday crew from Mon
        // 8 Mar 06:00 beside its activity's Fri 5 Mar 08:00; hds-rd-start-thu-0600 A1020 60 units over 55 h from Thu 06:00,
        if placed && get(task, "task_type") == "TT_Rsrc" && !get(row, "act_start_date").is_empty()
            && self.input_planned_finish.borrow().get(activity).is_some_and(|f| f.is_empty())
            && let Some(planned) = values.get(sam_domain::assignments::PLANNED_FIELD)
        {
            let planned: sam_domain::assignments::ResourcePlanned = serde_json::from_str(planned).map_err(|e| format!("{owner}: {e}"))?;
            if planned.start == get(task, "target_start_date")
                && let Some(r) = planned.assignments.iter().find(|r| r.resource_id == resource)
            {
                set(row, "target_start_date", &r.start);
                if !r.finish.is_empty() {
                    set(row, "target_end_date", &r.finish);
                }
                // Units/Time held.
                // Nightlev2: a completed activity's lagged assignment whose lag reaches past the planned work has none either
                // (the 25.12 release fz-s9748898 A1270, A1330, A1520 RES1, A1880, A2030 RES5: planned units 0 at the file's Units/Time,
                // Planned Start = Planned Finish at the lag's end; engine `resource_dependent::annotate`).
                let zero_row = get(task, "status_code") == "TK_Complete" && r.start == r.finish;
                // Nightcalc R33: also an assignment that ends at its own Planned Start because it starts after the activity's
                // planned work (`resource_dependent` ipplanmax.py: 34 of 34 with 0 planned units).
                let ends_at_start = !r.finish.is_empty() && r.finish == r.start;
                if planned.finish == planned.start || zero_row || ends_at_start {
                    set(row, "target_qty", "0");
                    if get(row, "target_cost").parse::<f64>().is_ok_and(|c| c != 0.0) {
                        set(row, "target_cost", "0");
                    }
                }
                if let Some(rate) = decimal(&r.planned_units_per_hour).filter(|r| !r.is_empty()) {
                    set(row, "target_qty_per_hr", &rate);
                } else if zero_row && !held_planned_rate.is_empty() {
                    // Nightlev2: at the file's Units/Time (fz-s9748898 A1520 RES1 2, A1700 RES2 0.5; SAM wrote the started
                    // rate 2.28571428571429 and 0.51 that `started_planned_rate` spreads over the activity's window).
                    set(row, "target_qty_per_hr", &held_planned_rate);
                }
            }
        }
        // One whose activity's file holds a Planned Start counts its planned Units/Time from that Planned Start, not from the
        // actual start (`sam_engine::compat` started_planned_rate): its planned units over its resource calendar's working time
        // between the Planned Start (on the activity calendar's next working time) and that plus the Planned Duration there
        // closed Tue 18 Jun and its crew's open, Planned Start Wed 19 Jun 07:00: 170 units over the crew's 150 h to Wed 10 Jul
        // 17:00, 1.13333333333333, where counting from the actual start gave 160 h and 1.0625; a reference case
        if placed && !rates_apart && get(task, "task_type") == "TT_Rsrc" && get(task, "status_code") == "TK_Active" {
            let planned_start = self.input_planned_start.borrow().get(activity).cloned().unwrap_or_default();
            let actual = get(task, "act_start_date").to_owned();
            let minutes = get(task, "target_drtn_hr_cnt").parse::<f64>().map(|h| (h * 60.0).round() as i64);
            if let (false, false, Some(calendar), Ok(minutes), Ok(units)) =
                (planned_start.is_empty(), actual.is_empty(), self.calendars.get(activity), minutes, get(row, "target_qty").parse::<f64>())
                && let Ok((start, Some(finish))) = sam_engine::compat::started_planned_dates(calendar, &planned_start, minutes, true)
                && sam_engine::compat::started_planned_dates(calendar, &actual, 0, false).is_ok_and(|(from_actual, _)| from_actual != start)
                && let Ok(span) = sam_engine::compat::working_minutes_between(
                    self.crew(activity, resource).unwrap_or(calendar), &start, &finish)
                && span > 0 && units > 0.0
            {
                set(row, "target_qty_per_hr", &compat_number(units / (span as f64 / 60.0)));
            }
        }
        // The started Resource Dependent assignment that kept its own Planned Finish spreads its planned units over its own
        // Planned dates on its resource calendar (A1090 CREWSTANDARD: 20 units over 40 h, 0.5, the file's value;
        // `planned_assignment_dates`); without a span the file's Units/Time stays.
        if own_rd_span {
            let span = self.calendars.get(activity).and_then(|calendar| {
                sam_engine::compat::working_minutes_between(self.crew(activity, resource).unwrap_or(calendar),
                    get(row, "target_start_date"), get(row, "target_end_date")).ok()
            });
            match (span, get(row, "target_qty").parse::<f64>()) {
                (Some(span), Ok(units)) if span > 0 && units > 0.0 => set(row, "target_qty_per_hr", &compat_number(units / (span as f64 / 60.0))),
                _ if !held_planned_rate.is_empty() => set(row, "target_qty_per_hr", &held_planned_rate),
                _ => {}
            }
        }
        // Nightlev: Link Budget and At Completion off: a Not Started Resource Dependent activity's assignment (no lag) has its planned
        // units over its resource calendar's working time in the activity's Planned dates (Planned Start plus Planned Duration,
        // `task`) as its planned Units/Time; the remaining one stays the file's. The 25.12 release fuzz, flag-N cases (evidence
        // 1.88235294117647 beside the remaining 2. Lagged ones keep the file's (47 of 77 would fit, unverified).
        // Nightlev: with Link Budget off a Not Started activity's unlagged assignment takes its activity's Planned dates (the 25.12 release fuzz,
        if matches!(get(task, "task_type"), "TT_Task" | "TT_Rsrc") && get(task, "status_code") == "TK_NotStart" && !self.link_planned
            && without_lag(row) && !get(task, "target_start_date").is_empty() && !get(task, "target_end_date").is_empty()
            // Not one the file gives Planned dates of its own (real-expressway, the 7.0 release: assignments with their own durations keep
            // them; measure N10 found 69 values lost on pub-xer-checker-expressway-project).
            && held.iter().all(String::is_empty)
        {
            set(row, "target_start_date", get(task, "target_start_date"));
            set(row, "target_end_date", get(task, "target_end_date"));
        }
        // Nightlev2: a lagged one the same way from its lag on its crew's calendar after the activity's Planned Start (the 25.12 release
        // fz-s9748898, Link off, 5 of 5 lagged rows: A1560 RES3 lag 16 h, Planned -> row to,
        // 120 units over the crew's 104 h, 1.15384615384615; A1690 2.5, A1970 1.25, A2420 5.05263157894737), and the planned
        // units, where the row holds none yet, are its remaining units (a Not Started row's are the same: A1290 RES2 48, the standard behaviour
        // 1.88235294117647, where SAM kept the file's 2).
        let lag_minutes = (["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter().filter_map(|f| get(row, f).parse::<f64>().ok()).fold(0.0, f64::max) * 60.0).round() as i64;
        let link_off_rd = get(task, "task_type") == "TT_Rsrc" && get(task, "status_code") == "TK_NotStart" && !self.link_planned
            && !get(task, "target_start_date").is_empty() && !get(task, "target_end_date").is_empty();
        let crew = self.calendars.get(activity).map(|calendar| self.crew(activity, resource).unwrap_or(calendar));
        // Run8-lev: a driving assignment's planned length is its import window: its crew's working time from the data date over the
        // activity's file Planned Duration (counted on the activity calendar, its base calendar's holidays included), less its lag;
        // it works that from the activity's Planned Start (its lag after it, on its crew's calendar) at its planned units over that
        // length, and the activity's Planned Finish is the latest of those finishes (`rd_planned_reach`). The 25.12 release fz-s5511811
        // A1700 (Fixed Units, 4 h planned, data date Fri 9 Jul 06:00 on a 06:00-22:30 two-shift activity calendar): RES3 (07:00-17:00
        // crew, 4 units at 1) works 3 h, Wed 14 Jul 14:30 - Thu 15 Jul 07:30 at 1.33333333333333, the activity's Planned Finish
        // 07:30 and Planned Duration 9.5 h, where SAM ended RES3 with the activity's 4 h at 18:30 (1.6); A1690 (Fixed Duration, 160 h
        // on a 24-hour calendar): RES1 (lag 24 h, two-shift crew) 79.5 - 24 = 55.5 h at 0.720720720720721, Planned Duration 167.5
        // h; fz-s9748898 A1610 120 -> 114.5 h, A2400 (Project calendar on the Global base, holiday Mon 18 Oct) RES4 160 h. Link-off
        // lopd.py): 58 of 58 Planned Finishes, against 23 for the file's Planned Duration and 18 for each row's units over its rate.
        let driving_row = get(row, "rollup_dates_flag") != "N" && get(row, "rsrc_type") != "RT_Mat";
        // Run10 rdunits: counted from the file's own Data Date when Schedule moved it to the Forecast Start (the 25.12 release fz-s4440901,
        // Data Date Fri 11 Jun 10:30, Forecast Start Tue 22 Jun 08:00 on a project that uses it: A2530 8 h on a 4x10 calendar, crew 5x8,
        // 11.5 h; A2540 7x8 -> 5.5 h; A2910 32 h -> 16 h; A3110 24 h -> 8 h; counted from 22 Jun every one was 8 h or the crew's whole
        // days, 11 of 11 rows of that file).
        let import_from = if self.import_data_date.is_empty() { self.data_date.clone() } else { self.import_data_date.clone() };
        let import_work = if link_off_rd && driving_row && held.iter().all(String::is_empty) && !import_from.is_empty()
            && let (Some(crew), Some(calendar)) = (crew, self.calendars.get(activity))
            && let Some(minutes) = self.input_duration.borrow().get(activity).and_then(|h| h.parse::<f64>().ok()).map(|h| (h * 60.0).round() as i64)
            && minutes > 0
            && let Ok(end) = sam_engine::compat::finish_after(calendar, &import_from, minutes)
            && let Ok(window) = sam_engine::compat::working_minutes_between(crew, &import_from, &end)
        {
            Some(window - lag_minutes)
        } else {
            None
        };
        if link_off_rd && driving_row {
            let mut placed: Option<String> = None;
            if let (Some(work), Some(crew)) = (import_work, crew)
                && (work > 0 || lag_minutes > 0)
                && let Ok(start) = sam_engine::compat::lagged_start(crew, get(task, "target_start_date"), lag_minutes)
            {
                let units = get(row, "target_qty").parse::<f64>().ok().filter(|u| *u > 0.0)
.or_else(|| get(row, "remain_qty").parse::<f64>().ok());
                if work > 0 && let Ok(finish) = sam_engine::compat::finish_after(crew, &start, work) {
                    set(row, "target_start_date", &start);
                    set(row, "target_end_date", &finish);
                    if let Some(units) = units.filter(|u| *u > 0.0) {
                        set(row, "target_qty_per_hr", &compat_number(units / (work as f64 / 60.0)));
                    }
                    placed = Some(finish);
                } else if work <= 0 {
                    // A lag the window does not outlast leaves no planned work: a point at its lagged start (below).
                    set(row, "target_start_date", &start);
                    set(row, "target_end_date", &start);
                    set(row, "target_qty", "0");
                    placed = Some(start);
                }
            }
            let row_placed = placed.is_some();
            {
                let mut map = self.rd_import_finish.borrow_mut();
                let entry = map.entry(activity.to_owned()).or_insert_with(|| (String::new(), true));
                match placed {
                    Some(finish) => {
                        if finish > entry.0 {
                            entry.0 = finish;
                        }
                    }
                    None => entry.1 = false,
                }
            }
            if row_placed {
                self.zero_unit_span(activity, task, row, &held);
                return Ok(());
            }
        }
        let lagged = if link_off_rd && lag_minutes > 0 && held.iter().all(String::is_empty) && let Some(crew) = crew {
            sam_engine::compat::lagged_start(crew, get(task, "target_start_date"), lag_minutes).ok()
        } else {
            None
        };
        let lagged_from = if let Some(start) = lagged.clone().filter(|s| s.as_str() < get(task, "target_end_date")) {
            set(row, "target_start_date", &start);
            set(row, "target_end_date", get(task, "target_end_date"));
            Some(start)
        } else {
            None
        };
        // Run8-lev: a lag that reaches the activity's Planned Finish leaves the row no planned work: no planned units, a point at
        // its lagged start, its Units/Time kept (the 25.12 release fz-s9748898, Link off: A1770 RES2, lag 24 h on a 24 h plan from Fri 24 Sep
        // 10:30: planned 0 units at Wed 29 Sep 10:30 beside 48 remaining units; A2380 RES3, A1330 RES3, A1940 RES1, A2490 RES5),
        // as the standard behaviour writes the completed activity's such rows (above).
        if let Some(start) = lagged.filter(|s| s.as_str() >= get(task, "target_end_date")) {
            set(row, "target_start_date", &start);
            set(row, "target_end_date", &start);
            set(row, "target_qty", "0");
        }
        let rate_from = if without_lag(row) { Some(get(task, "target_start_date").to_owned()) } else { lagged_from };
        let planned_units = get(row, "target_qty").parse::<f64>().ok().filter(|u| *u > 0.0)
.or_else(|| get(row, "remain_qty").parse::<f64>().ok());
        if link_off_rd
            && let (Some(crew), Some(from), Some(units)) = (crew, rate_from, planned_units)
            && units > 0.0
            && let Ok(span) = sam_engine::compat::working_minutes_between(crew, &from, get(task, "target_end_date"))
            && span > 0
        {
            set(row, "target_qty_per_hr", &compat_number(units / (span as f64 / 60.0)));
        }
        self.zero_unit_span(activity, task, row, &held);
        Ok(())
    }
}

/// The crews' own pre-merge calendars of started assignments (`Calculated::own_crews`), against the kept records in `resource_calendars`.
fn own_crew_calendars(doc: &ProjectDocument, packet: Option<&crate::XerDocument>, resource_calendars: &BTreeMap<String, std::rc::Rc<Calendar>>) -> BTreeMap<(String, String), std::rc::Rc<Calendar>> {
    let mut own_crews = BTreeMap::<(String, String), std::rc::Rc<Calendar>>::new();
        if let Some(packet) = packet
            && let (Ok(task), Ok(assign), Ok(rsrc), Ok(calendar_table), Ok(project_table)) =
                (packet.table("TASK"), packet.table("TASKRSRC"), packet.table("RSRC"), packet.table("CALENDAR"), packet.table("PROJECT"))
            && let (Ok(proj_short), Ok(proj_id), Ok(task_proj), Ok(task_id), Ok(code), Ok(as_task), Ok(as_rsrc)) = (
                project_table.field("proj_short_name"), project_table.field("proj_id"), task.field("proj_id"), task.field("task_id"),
                task.field("task_code"), assign.field("task_id"), assign.field("rsrc_id"))
            && let (Ok(r_id), Ok(r_name), Ok(r_cal), Ok(c_id), Ok(c_data)) = (
                rsrc.field("rsrc_id"), rsrc.field("rsrc_short_name"), rsrc.field("clndr_id"), calendar_table.field("clndr_id"), calendar_table.field("clndr_data"))
            && let Some(own_project) = project_table.rows.iter().find(|row| row[proj_short].trim() == doc.input.project.id).map(|row| row[proj_id].as_str())
        {
            let rsrc_rows: BTreeMap<&str, (&str, &str)> = rsrc.rows.iter().map(|row| (row[r_id].as_str(), (row[r_name].trim(), row[r_cal].trim()))).collect();
            let calendar_data: BTreeMap<&str, &str> = calendar_table.rows.iter().map(|row| (row[c_id].as_str(), row[c_data].as_str())).collect();
            let code_of: BTreeMap<&str, &str> = task.rows.iter().filter(|row| row[task_proj].as_str() == own_project)
.map(|row| (row[task_id].as_str(), row[code].as_str())).collect();
            let activity_of: BTreeMap<&str, &str> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).map_or(a.id.as_str(), String::as_str), a.id.as_str())).collect();
            let mut parsed_by_calendar = BTreeMap::<&str, Option<crate::project_import::calendar::ParsedCalendar>>::new();
            for row in &assign.rows {
                let Some(source_code) = code_of.get(row[as_task].as_str()) else { continue };
                let Some(activity) = activity_of.get(source_code) else { continue };
                let Some(&(name, calendar_id)) = rsrc_rows.get(row[as_rsrc].as_str()) else { continue };
                let Some(kept) = resource_calendars.get(name) else { continue };
                let Some(text) = calendar_data.get(calendar_id) else { continue };
                let Some(parsed) = parsed_by_calendar.entry(calendar_id).or_insert_with(|| crate::project_import::calendar::weekly(text).ok()) else { continue };
                if parsed.weekdays == kept.working_weekdays
                    && parsed.intervals == kept.work_intervals
                    && parsed.weekday_intervals == kept.weekday_intervals
                    && parsed.exceptions == kept.exceptions
                {
                    continue;
                }
                let mut own = (**kept).clone();
                own.working_weekdays = parsed.weekdays.clone();
                own.work_intervals = parsed.intervals.clone();
                own.weekday_intervals = parsed.weekday_intervals.clone();
                own.exceptions = parsed.exceptions.clone();
                own_crews.insert(((*activity).to_owned(), name.to_owned()), std::rc::Rc::new(own));
            }
        }
    own_crews
}

impl Calculated<'_> {
    /// Nightlev2: each crew's calendar from the file's RSRC rows (rsrc_short_name -> clndr_id -> the imported calendar, base
    /// applied), for a document whose resource directory is empty (the comparison runs on the imported snapshot alone: trace on
    /// The 25.12 release fz-s9748898 found no resource in it, so every rule reading a crew's calendar here, the started Resource Dependent
    /// planned Units/Time, the own-span rows and the Link-off planned Units/Time, worked the activity calendar instead: A1290 RES2
    /// 48 units over the activity's 24 h, 2, where counts the crew's Global 5x8 25.5 h, 1.88235294117647; A2420 RES2's lagged
    /// Planned Start 12:30 on the activity's 7.5 h calendar where the standard behaviour has 11:00). A Material resource has no calendar in the standard behaviour.
    pub(crate) fn crews_from_file(&mut self, doc: &ProjectDocument, rsrc: Option<&Table>, calendar_ids: Option<&BTreeMap<String, String>>) {
        let (false, Some(table), Some(ids)) = (doc.resource_directory.iter().any(|r| r.calendar_id.is_some()), rsrc, calendar_ids) else { return };
        let (Ok(name), Ok(calendar)) = (table.field("rsrc_short_name"), table.field("clndr_id")) else { return };
        let kind = table.field("rsrc_type").ok();
        for row in &table.rows {
            if kind.is_some_and(|k| row[k].trim() == "RT_Mat") {
                continue;
            }
            let Some(id) = ids.get(row[calendar].trim()) else { continue };
            if let Some(resolved) = doc.input.calendar_by_id(id).and_then(|c| doc.input.resolved(c).ok()) {
                self.resource_calendars.entry(row[name].trim().to_owned()).or_insert_with(|| std::rc::Rc::new(resolved));
            }
        }
        // The own crews were compared against the kept records, which this fills in: build them now (run10 owncrews).
        let packet = doc.source_xer.as_ref().and_then(|source| crate::retained_packet(source).ok());
        self.own_crews = own_crew_calendars(doc, packet.as_ref(), &self.resource_calendars);
    }

    /// The 25.12 release's import of a Task Dependent assignment that holds no dates of its own (no planned or remaining start or finish, no
    /// lag) on a Not Started activity: the assignment spans its activity, so its Units/Time is its units over the activity's Planned
    /// Duration, whatever rate the file holds (row 61 A1080 EXC: 8 units at 1 an hour on a 16 h activity, the standard export before and after
    /// Update Progress 0.5 for both Units/Time, for all four duration types; the RES2 row beside it held 0.5 already). A rate that
    /// fits stays as the file writes it. `resource_copy` gives Schedule the same assignment (no duration of its own).
    fn import_units_per_time(&self, activity: &str, task: &Cells, row: &mut Cells) {
        // Run10 trace8d (rule scan over every Not Started Task row of cx25 + fuzzin + lev-all, Link Budget on): a row that holds only its
        // rolled-up Planned Start (no end, restart or reend) has no dates of its own to protect; the 4 rows whose units do not fit the
        // file's Units/Time over the duration
        // are all rewritten to units over the duration, and the rows that keep the file's rate (a reference case, 11 rows each with all four
        // dates) stay out of this branch.
        let own_dates = ["target_end_date", "restart_date", "reend_date"].iter().any(|f| !get(row, f).is_empty());
        let not_started = self.input_status.borrow().get(activity).is_some_and(|s| s == "TK_NotStart");
        let spans = match get(task, "task_type") {
            "TT_Task" => true,
            // A Resource Dependent activity's Fixed Units / Fixed Duration assignments too; Fixed Units/Time (DT_FixedRate) keep the file's rate.
            "TT_Rsrc" => get(task, "duration_type") != "DT_FixedRate",
            _ => false,
        };
        if !spans || own_dates || !not_started || !without_lag(row) {
            return;
        }
        let Some(hours) = self.input_duration.borrow().get(activity).and_then(|h| h.parse::<f64>().ok()).filter(|h| *h > 0.0) else { return };
        let number = |field: &str| get(row, field).parse::<f64>().unwrap_or(0.0);
        // The units the file held: progress entered since the import (source_schedule.rs progress_to_row) moved remaining units to actual,
        // and a Not Started activity's file holds no actual units.
        let held = [("target_qty_per_hr", number("target_qty")), ("remain_qty_per_hr", number("remain_qty") + number("act_reg_qty"))];
        for (field, units) in held {
            // Run10 gridunits (the 25.12 release grid tg3, 25 Task Dependent Fixed Units/Time rows; fuzzin and lev-all link-off Not Started Task rows
            // with units rounded off their duration, rule-eval on cx25 + fuzzin + lev-all: the file's remaining Units/Time stays on 32 of 32
            // rows, 31 of them SAM wrong today (fz-s5227962 A1360 0.25, SAM 0.2498; fz-s3462880 A1410 / A1440 / A1520; fz-s9748898 A1400 /
            // A1990 / A2260 / A2340), 0 breaks): with Link Budget and At Completion off the Remaining Duration is the units over that rate
            // (`project_import`), so only the planned Units/Time is re-derived over the Planned Duration (974 of 974 rows).
            if field == "remain_qty_per_hr" && !self.link_planned {
                continue;
            }
            let Ok(rate) = get(row, field).parse::<f64>() else { continue };
            if rate > 0.0 && units > 0.0 && (rate * hours - units).abs() > 1e-6 * units.max(1.0) {
                set(row, field, &compat_number(units / hours));
            }
        }
    }
}

/// quantities and lags 0, costs 0.0000. Only a column the row already has and holds blank.
fn fill_import_defaults(row: &mut Cells) {
    const DEFAULTS: [(&str, &str); 11] = [
        ("rate_type", "COST_PER_QTY"), ("cost_per_qty_source_type", "ST_Rsrc"), ("rollup_dates_flag", "Y"),
        ("act_reg_qty", "0"), ("act_ot_qty", "0"), ("target_lag_drtn_hr_cnt", "0"), ("relag_drtn_hr_cnt", "0"),
        ("act_this_per_qty", "0"), ("act_reg_cost", "0.0000"), ("act_ot_cost", "0.0000"), ("act_this_per_cost", "0.0000"),
    ];
    for (field, value) in DEFAULTS {
        if row.get(field).is_some_and(|v| v.trim().is_empty()) {
            set(row, field, value);
        }
    }
}

/// and coverage development cases): a milestone (start or finish) shows 100 once completed and 0 while not started
/// (151 of 151 completed start milestones the standard behaviour reads as not started, 100 -> 0, dd-mixed-calendars-01 A1000; 141 of 141
/// completed milestones whose input said 0, 0 -> 100; 1,627 of 1,627 milestones already agreeing), and a Level of
/// Effort this schedule completes shows 100. Other activities keep the input's
/// value (26,403 tasks unchanged). A project whose percent complete follows its activity steps (PROJECT
/// step_complete_flag Y) keeps the cells: The standard behaviour kept 100 on both reset milestones of a reference case/-02, so
/// the rule there is unverified. `source` is the input row (None when the export has none).
pub(crate) fn physical_percent(row: &mut Cells, source: Option<&Cells>, steps: bool) {
    if steps {
        return;
    }
    let status = get(row, "status_code");
    let value = match get(row, "task_type") {
        "TT_Mile" | "TT_FinMile" => match status {
            "TK_Complete" => "100",
            // Only a milestone the input marked Complete is reset (151 of 151); one the input already held Not Started keeps its
            // cell.
            "TK_NotStart" if source.is_some_and(|s| get(s, "status_code") == "TK_NotStart") => return,
            "TK_NotStart" => "0",
            _ => return,
        },
        "TT_LOE" if status == "TK_Complete" && source.is_some_and(|s| get(s, "status_code") != "TK_Complete") => "100",
        // An activity that Update Progress or Apply Actuals finished is 100% complete (the 25.12 release behaviour,:
        _ if status == "TK_Complete" && source.is_some_and(|s| get(s, "status_code") != "TK_Complete") => "100",
        _ => return,
    };
    set(row, "phys_complete_pct", value);
}

/// A WBS element without an estimated weight takes 1, as the 25.12 release writes it after import (16 of 16 development rows,
/// blank or without the column; pub-compat-mcp-float-type-min). A missing column is filled by `xer_layout::conform`.
pub(crate) fn wbs_weight(row: &mut Cells) {
    if row.contains_key("est_wt") && get(row, "est_wt").is_empty() {
        set(row, "est_wt", "1");
    }
    // The 25.12 release writes sum_data_flag N on every WBS element after Schedule, whatever the file held.
    if row.contains_key("sum_data_flag") {
        set(row, "sum_data_flag", "N");
    }
}

/// Whether the 25.12 release writes 0 where an activity's work or nonlabor quantity is blank or the column is missing. It does
/// for a Not Started activity (every quantity) and for a Complete one's remaining quantity; an Active activity keeps all
/// of its blanks and a Complete one its actual and planned blanks (xerformat3: a reference case, 24 Not Started rows 0, 7 Active
/// rows blank, 4 Complete rows blank but remaining 0; fuzz fz-s8350084, 57 Not Started rows 0, 151 Complete rows
pub(crate) fn quantity_is_zero_in_compat(row: &Cells, field: &str) -> bool {
    quantity_zero(row, field, true)
}

/// `quantity_is_zero_in_compat` with the project's Link Budget and At Completion for not started activities (PROJECT
/// rem_target_link_flag): with it off a Not Started activity keeps its blank Remaining and Planned quantities, only the actual
/// Started tasks without assignments: the 6 with the flag N kept 155 blanks, fz-s1462343 108 tasks; the 9 with Y or no flag
/// wrote 0 on 259).
fn quantity_zero(row: &Cells, field: &str, link_planned: bool) -> bool {
    match get(row, "status_code") {
        // Run10 tlw3 (batch 5): a Complete Finish Milestone's blank actual and planned quantities are 0 as well (the 25.12 release fuzz, true
        // inputs: 19 of 19 Complete finish milestones whose file holds the column blank and no actual start, e.g. fz-s2555262 A1020
        // / A1150 / A1440 / A1470; no counter-example: the Complete Tasks that keep blanks are all Tasks, the Milestones already 0).
        "TK_Complete" => field.starts_with("remain_") || get(row, "task_type") == "TT_FinMile",
        "TK_Active" => false,
        _ => link_planned || field.starts_with("act_") || matches!(get(row, "task_type"), "TT_Mile" | "TT_FinMile"),
    }
}

/// A blank work or nonlabor quantity of an activity is 0 in the 25.12 release's export where `quantity_is_zero_in_compat` says so.
/// An activity Update Progress or Apply Actuals started or completed (its input row was Not Started) has every blank quantity 0 (the 25.12 release
/// row 61 A1100 / A1110 / A1120 / A1130 act_equip_qty: input blank, the standard export after Update Progress 0); one already Active or Complete in the
/// input keeps its blanks.
pub(crate) fn blank_quantities(row: &mut Cells, source: Option<&Cells>, link_planned: bool, link_actuals: bool) {
    let completed_since = get(row, "status_code") != "TK_NotStart" && source.is_some_and(|s| get(s, "status_code") == "TK_NotStart");
    for field in ["act_work_qty", "remain_work_qty", "target_work_qty", "act_equip_qty", "remain_equip_qty", "target_equip_qty"] {
        // Run10 tlw4 (batch 6): a Level of Effort the Schedule started or completed keeps its blank Planned Quantity (the 25.12 release fuzz,
        // true inputs, every LOE whose file status changed with the column blank: target_work_qty stayed blank on 4 of 5 -- fz-s5511811
        // A1790 / A1800, fz-s2555262 A3390 / A3440; fz-s4511025 A3520 wrote 0), and the Remaining Quantity of one that went Not Started
        // to In Progress stays blank on 2 of 2 (A1800, A3440); its blank Actual Quantity and the remaining one of a completed LOE are 0.
        let loe_keeps_blank = completed_since && get(row, "task_type") == "TT_LOE"
            // r12 units9: the Planned Quantity keeps its blank only where the project has Link Budget and At Completion off
            // (rem_target_link_flag N: fz-s5511811 A1790 / A1800, fz-s2555262 A3390 / A3440); fz-s4511025 A3520, flag Y, wrote 0.
            && ((field == "target_work_qty" && !link_planned) || (field == "remain_work_qty" && get(row, "status_code") == "TK_Active"));
        // Run10 tlw6: the blank Actual Quantity of a started Level of Effort or WBS Summary (no assignments) is 0 where the project links
        // percent complete and actual units (PROJECT act_pct_link_flag Y or absent) and stays blank with it N (the 25.12 release fuzz, true inputs,
        // every In Progress LOE / WBS Summary row with the column blank and no assignment: flag Y 5 of 5 write 0, flag N 6 of 6 keep the
        // blank -- fz-s4511025 A3470 / A3490 / A3500, fz-s5511811 A1830 / A1840, fz-s8350084 A3130 against fz-s2555262 A3400-A3460,
        // fz-s4440901 A3310; Tasks follow neither flag and keep their blanks).
        let started_summary = field == "act_work_qty" && link_actuals && matches!(get(row, "task_type"), "TT_LOE" | "TT_WBS")
            && (get(row, "status_code") == "TK_Active"
                || (get(row, "status_code") == "TK_Complete" && source.is_some_and(|s| get(s, "status_code") == "TK_Active")));
        if row.contains_key(field) && get(row, field).is_empty() && !loe_keeps_blank && (completed_since || started_summary || quantity_zero(row, field, link_planned)) {
            set(row, field, "0");
        }
    }
}

/// SCHEDOPTIONS cells the 25.12 release writes in its own form: a leveling priority "field,ASC" becomes
/// "field,ASC_BY_FIELD/ASC", entries still separated and ended by U+007F (3 of 3 development inputs with the short
/// form, pub-xernative-wk2 "priority_type,ASC"; 16 already in the standard form kept). DESC is unverified and kept.
pub(crate) fn schedule_options(row: &mut Cells) {
    let list = get(row, "LevelPriorityList");
    if list.is_empty() {
        return;
    }
    let rewritten: Vec<String> = list
.split('\u{7f}')
.map(|entry| match entry.split_once(',') {
            Some((field, "ASC")) if !field.is_empty() => format!("{field},ASC_BY_FIELD/ASC"),
            _ => entry.to_owned(),
        })
.collect();
    let rewritten = rewritten.join("\u{7f}");
    if rewritten != list {
        set(row, "LevelPriorityList", &rewritten);
    }
}

/// The SCHEDOPTIONS cells of a project the 25.12 release gives its own schedule options row (an input without one: 2 of 2
/// development files, pub-mpxj-percent-complete-8-4 and pub-mpxj-resource-rates-test, identical rows): its leveling
/// and multiple float path defaults beside the scheduling options SAM holds. Only cells the row lacks are filled.
pub(crate) fn new_schedule_options(row: &mut Cells) {
    for (field, value) in [
        ("level_float_thrs_cnt", "0"),
        ("level_outer_assign_flag", "N"),
        ("level_outer_assign_priority", "5"),
        ("level_over_alloc_pct", "25"),
        ("level_within_float_flag", "N"),
        ("level_keep_sched_date_flag", "Y"),
        ("level_all_rsrc_flag", "Y"),
        ("limit_multiple_longest_path_calc", "Y"),
        ("max_multiple_longest_path", "10"),
        ("use_total_float_multiple_longest_paths", "Y"),
        ("key_activity_for_multiple_longest_paths", ""),
        ("LevelPriorityList", "priority_type,ASC_BY_FIELD/ASC\u{7f}\u{7f}"),
    ] {
        if !row.contains_key(field) {
            set(row, field, value);
        }
    }
}

/// Actual This Period after Schedule, the 25.12 release's. With PROJECT act_this_per_link_flag Y (actual this
/// period linked to actual to date, and no stored period): an assignment's act_this_per_qty is its act_reg_qty plus
/// act_ot_qty and its act_this_per_cost its act_reg_cost plus act_ot_cost (15,763 of 15,763 development assignments
/// with actual units, 279 of them 0 in the input: dd-mixed-calendars-01 A1010 RESOURCE1 24 h, 2,040.0000); an
/// activity's act_this_per_work_qty and act_this_per_equip_qty are its act_work_qty and act_equip_qty (every
/// development row). With N: the assignments keep their
/// cells (21 of 21), and an activity without the columns shows 0 Labor units this period (40 of 40) and 0 Nonlabor
/// units while not started, blank once started (19 and 21). A project without the flag keeps every cell. A negative
/// act_this_per_cost -1560.0000); an assignment whose actuals are not plain decimals keeps its cells and is counted in
/// one warning, and the export is never refused for it (pub-xer-splitter-rehab-2).
pub(crate) fn actual_this_period(
    overlay: &mut crate::xer_overlay::Overlay<'_>,
    project: &str,
    warnings: &mut BTreeSet<String>,
) -> Result<()> {
    let projects = overlay.rows("PROJECT");
    let Some(flag) = projects
.iter()
.find(|r| get(r, "proj_id") == project)
.map(|r| get(r, "act_this_per_link_flag").to_owned())
.filter(|f| matches!(f.as_str(), "Y" | "N"))
    else {
        return Ok(());
    };
    let linked = flag == "Y";
    if linked {
        let mut assignments = overlay.rows("TASKRSRC");
        let (mut changed, mut kept) = (false, 0usize);
        for row in assignments.iter_mut().filter(|r| get(r, "proj_id") == project) {
            let value = |field: &str| match get(row, field) { "" => "0".to_owned(), v => v.to_owned() };
            let (Ok(qty), Ok(cost)) = (
                sam_domain::costs::signed_sum(&value("act_reg_qty"), &value("act_ot_qty")),
                sam_domain::costs::signed_sum(&value("act_reg_cost"), &value("act_ot_cost")),
) else {
                kept += 1;
                continue;
            };
            for (field, total) in [("act_this_per_qty", qty), ("act_this_per_cost", cost)] {
                let current = match get(row, field) { "" => "0", v => v };
                // A cell already holding that amount keeps its own text.
                let same = current == total || sam_domain::costs::signed_equal(current, &total).unwrap_or(false);
                if !row.contains_key(field) || !same {
                    set(row, field, &total);
                    changed = true;
                }
            }
        }
        if changed {
            overlay.replace("TASKRSRC", assignments);
        }
        if kept > 0 {
            warnings.insert(format!(
                "TASKRSRC.act_this_per_qty, act_this_per_cost: {kept} assignment(s) with actuals that are not plain unsigned decimals keep the values the file has."
));
        }
    }
    let mut tasks = overlay.rows("TASK");
    let mut changed = false;
    for row in tasks.iter_mut().filter(|r| get(r, "proj_id") == project) {
        for (this_period, actual) in [("act_this_per_work_qty", "act_work_qty"), ("act_this_per_equip_qty", "act_equip_qty")] {
            let value = if linked {
                if !row.contains_key(actual) {
                    continue;
                }
                // A blank actual is 0 units this period (611 of 611 development rows, pub-xer-splitter-rehab-2).
                match get(row, actual) { "" => "0", v => v }.to_owned()
            } else {
                if row.contains_key(this_period) {
                    continue;
                }
                let started = get(row, "status_code") != "TK_NotStart";
                if this_period == "act_this_per_equip_qty" && started { String::new() } else { "0".into() }
            };
            if !row.contains_key(this_period) || get(row, this_period) != value {
                set(row, this_period, &value);
                changed = true;
            }
        }
    }
    if changed {
        overlay.replace("TASK", tasks);
    }
    Ok(())
}

/// ACTVCODE total_assignments, the 25.12 release's count of the activities a code value is assigned to (TASKACTV rows of that
/// code), blank for a value assigned to none: 254 of 254 development rows, none of the inputs having the column
/// (pub-xernative-wk2 01 project 198).
pub(crate) fn activity_code_counts(overlay: &mut crate::xer_overlay::Overlay<'_>) {
    let mut codes = overlay.rows("ACTVCODE");
    if codes.is_empty() {
        return;
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for row in overlay.rows("TASKACTV") {
        *counts.entry(get(&row, "actv_code_id").to_owned()).or_default() += 1;
    }
    for row in &mut codes {
        let value = counts.get(get(row, "actv_code_id")).map(usize::to_string).unwrap_or_default();
        set(row, "total_assignments", &value);
    }
    overlay.replace("ACTVCODE", codes);
}

/// An activity's remaining (and a not-started one's Planned) date: the leveled `remaining` value when Level Resources
/// left one in the results, else its early date. With "Preserve scheduled early and late dates" the leveled
/// dates are the remaining dates and the Planned dates of a not-started activity, while the early dates stay the
/// Schedule's.
fn leveled_or_early<'v, C: crate::cells::CellLookup + ?Sized>(values: &'v C, remaining: &str, early: &str) -> &'v str {
    values.cell(remaining).map_or_else(|| get(values, early), String::as_str)
}

/// Whether `held`, the Units/Time a row holds, is the standard rendering of `calculated` (an exact "n/d" or decimal
/// rate SAM calculated for `units` over the assignment's duration): the same number, the rate the standard behaviour writes for it to 15
/// significant digits (`compat_number`, release 22 and later), or the 8-place rate the 7.0 release holds, whose product with the
/// duration rounds to the units at 6 places (real-expressway: 0.11111111 for 124.999999 units over 1,125 hours).
pub(crate) fn held_rate(held: &str, units: &str, calculated: &str, eight_places_held: bool) -> bool {
    let number = |text: &str| -> Option<f64> {
        match text.split_once('/') {
            Some((n, d)) => Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?),
            None => text.parse::<f64>().ok(),
        }
    };
    let (Some(h), Some(u), Some(c)) = (number(held), number(units), number(calculated)) else { return false };
    if held.is_empty() || !h.is_finite() || !c.is_finite() {
        return false;
    }
    if decimal(calculated).is_some_and(|text| text.parse::<f64>().ok() == Some(h)) || compat_number(c).parse::<f64>().ok() == Some(h) {
        return true;
    }
    // The standard 15 significant digits, one unit off in the last (the 25.12 release kept the input's 2.06481481481482 where SAM's
    // Also where the standard rendering ended in zeros it dropped (nightcov: pub-xer-checker-expressway BEW/PR/DS/1110 1.3.5(i)a held
    // 0.0008994708994709, the standard print of 0.17 / 189 with 13 digits left, kept by the 25.12 release; SAM's exact 17/18900 renders
    // 0.000899470899470899): twelve or more significant digits are a rendering, not a typed rate.
    let significant = held.trim_start_matches(['0', '.']).chars().filter(char::is_ascii_digit).count();
    if significant >= 12 && c != 0.0 && ((h - c) / c).abs() <= 1.0e-14 * 1.5 {
        return true;
    }
    if !eight_places_held || c == 0.0 || u == 0.0 {
        return false;
    }
    let hours = u / c;
    // The 7.0 release: units are the held rate times the duration rounded to 6 places, or the held rate is units over duration
    // rounded to 8 places (real-expressway: 0.04504505 for 15 units over 333 hours).
    let eight_places = held.split_once('.').is_none_or(|(_, f)| f.trim_end_matches('0').len() <= 8);
    eight_places && ((h * hours * 1e6).round() == (u * 1e6).round() || (c * 1e8).round() == (h * 1e8).round())
}

/// An 8-place planned Units/Time of a started activity that is the rounding of its planned units over its Planned
/// rows of pub-xer-splitter-rehab-2, the 6.0 release, e.g. V3101050 CC 7.84 units over 24 h held 0.32666667, the standard behaviour
/// 0.326666666666667; pub-xernative-wk2 340 LB4 0.60909091 to 0.609090909090909, its remaining rate kept). Remaining
/// rates and the rates of not-started activities stay as held: rewrote those of pub-xernative-wk2 (the 8.2 release) and
/// pub-compat-viewer-terminal-building-airport (the 5.0 release) but kept the 638 of pub-xer-splitter-rehab-2 (unverified).
fn fifteen_digit_rates(task: &Cells, row: &mut Cells, rewrites_eight_places: bool) {
    let not_started = get(task, "status_code") == "TK_NotStart";
    if not_started && !rewrites_eight_places {
        return;
    }
    // 8 places, 253.39924 and 1343 units over 110 h, the 25.12 release 2.30362945454545 and 12.2090909090909; started rows with an
    // 8-place remaining rate equal to its quotient: 2 of 2 rewritten, none kept on files that follow the 25.12 basis).
    // Only a full 8-place rate equal to its quotient at 8 places, over the exact hour count: a short rate (1.5 for 17.5 units over
    // 11.666667 remaining hours, which the file holds rounded to 6 places) is the file's, and the standard behaviour keeps it (fz-s4043565, -s3870559,
    // -s6519153, -s9711389).
    let rates: &[(&str, &str, &str)] = if not_started || rewrites_eight_places {
        &[("target_qty_per_hr", "target_qty", "target_drtn_hr_cnt"), ("remain_qty_per_hr", "remain_qty", "remain_drtn_hr_cnt")]
    } else {
        &[("target_qty_per_hr", "target_qty", "target_drtn_hr_cnt")]
    };
    for &(field, units, hours) in rates {
        let hours = get(task, hours);
        let held = get(row, field);
        let places = held.split_once('.').map_or(0, |(_, f)| f.len());
        let (Ok(rate), Ok(units), Ok(hours)) = (held.parse::<f64>(), get(row, units).parse::<f64>(), hours.parse::<f64>()) else { continue };
        if places == 0 || places > 8 || !(rate > 0.0 && units > 0.0 && hours > 0.0) {
            continue;
        }
        let remaining_of_started = !not_started && field == "remain_qty_per_hr";
        if remaining_of_started && (places != 8 || (units / hours * 1e8).round() != (rate * 1e8).round()) {
            continue;
        }
        let quotient = units / hours;
        // The 25.12 release also rewrites a started row whose held rate times the planned hours gives its planned units at 6 places
        // 2.812727 units over 10 h, the 0.28 release12727; 11 of 11 such rows, parser-test A7830 0.3076923; the rows the standard behaviour kept, the
        // rates over an assignment's own span, fail both).
        let scale = 10f64.powi(places as i32);
        let started_25_12 = rewrites_eight_places && !not_started;
        let by_units = (rate * hours * 1e6).round() == (units * 1e6).round();
        let by_own_places = (quotient * scale).round() == (rate * scale).round();
        if (quotient * 1e8).round() != (rate * 1e8).round() && !(started_25_12 && (by_units || by_own_places)) {
            continue;
        }
        let text = compat_number(quotient);
        if text.parse::<f64>().ok() != Some(rate) {
            set(row, field, &text);
        }
    }
}

/// A blank cell, or a number equal to zero ("0", "0.0", "0/1").
fn zero_or_blank(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || text.split_once('/').map_or(text, |(n, _)| n).parse::<f64>().is_ok_and(|n| n == 0.0)
}

/// An assignment without a lag (both lag columns blank or zero).
fn without_lag(row: &Cells) -> bool {
    ["relag_drtn_hr_cnt", "target_lag_drtn_hr_cnt"].iter().all(|field| {
        let text = get(row, field);
        text.is_empty() || text.parse::<f64>().is_ok_and(|hours| hours == 0.0)
    })
}


fn decimal(value: &str) -> Option<String> {
    let Some((n, d)) = value.split_once('/') else {
        return Some(value.into());
    };
    let (n, d) = (n.parse::<u128>().ok()?, d.parse::<u128>().ok()?);
    for scale in 0..=12 {
        let scaled = n.checked_mul(10u128.pow(scale))?;
        if d != 0 && scaled % d == 0 {
            let digits = format!("{:0width$}", scaled / d, width = scale as usize + 1);
            if scale == 0 {
                return Some(digits);
            }
            let (whole, fraction) = digits.split_at(digits.len() - scale as usize);
            return Some(format!("{whole}.{fraction}"));
        }
    }
    // Not a short decimal (40/49): written as the standard behaviour writes such a Units/Time.
    (d != 0).then(|| compat_number(n as f64 / d as f64))
}

/// A number as the standard behaviour writes a computed Units/Time in an XER: its double printed to 15 significant digits,
/// trailing zeros removed (40/49 is 0.816326530612245, 2/27 is 0.0740740740740741, 241/24 is 10.0416666666667). Source:
/// x12 and E5 receipts. Replaces the 8-place rounding B18 read from ppmSchema.xml's DATASCALE.
pub fn compat_number(x: f64) -> String {
    sam_domain::compat_version::compat_number(x)
}

#[cfg(test)]
mod covfix_rate_tests {
    use super::*;

    fn row(pairs: &[(&str, &str)]) -> Cells {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// (pub-xer-splitter-rehab-2 V3101050 CC: 7.84 units over 24 h held 0.32666667, the 0.32 release6666666666667); a
    /// not-started activity's stays (V3102150 18: 0.32 units over 120 h, 0.00266667 kept by the standard behaviour), and so does a
    /// remaining rate.
    #[test]
    fn a_started_eight_place_planned_rate_takes_reference_fifteen_digits() {
        let started = row(&[("status_code", "TK_Complete"), ("target_drtn_hr_cnt", "24")]);
        let mut cc = row(&[("target_qty", "7.84"), ("target_qty_per_hr", "0.32666667"), ("remain_qty", "0"), ("remain_qty_per_hr", "0.32666667")]);
        fifteen_digit_rates(&started, &mut cc, false);
        assert_eq!(get(&cc, "target_qty_per_hr"), "0.326666666666667");
        assert_eq!(get(&cc, "remain_qty_per_hr"), "0.32666667");
        let not_started = row(&[("status_code", "TK_NotStart"), ("target_drtn_hr_cnt", "120")]);
        let mut low = row(&[("target_qty", "0.32"), ("target_qty_per_hr", "0.00266667"), ("remain_qty", "0.32"), ("remain_qty_per_hr", "0.00266667")]);
        fifteen_digit_rates(&not_started, &mut low, false);
        assert_eq!(get(&low, "target_qty_per_hr"), "0.00266667");
    }

    /// 15 digits, its remaining rate too (pub-xernative-wk2 20: 1500 units over 70 h held 21.42857143, the standard behaviour
    /// 21.4285714285714); an exact one stays, and a 7.0 file keeps the 8 places (pub-xer-checker-expressway).
    #[test]
    fn a_not_started_eight_place_rate_is_rewritten_only_for_compat_versions_that_do() {
        let task = row(&[("status_code", "TK_NotStart"), ("target_drtn_hr_cnt", "70"), ("remain_drtn_hr_cnt", "70")]);
        let held = [("target_qty", "1500"), ("target_qty_per_hr", "21.42857143"), ("remain_qty", "1500"), ("remain_qty_per_hr", "21.42857143")];
        let mut rewritten = row(&held);
        fifteen_digit_rates(&task, &mut rewritten, true);
        assert_eq!(get(&rewritten, "target_qty_per_hr"), "21.4285714285714");
        assert_eq!(get(&rewritten, "remain_qty_per_hr"), "21.4285714285714");
        let mut kept = row(&held);
        fifteen_digit_rates(&task, &mut kept, false);
        assert_eq!(get(&kept, "target_qty_per_hr"), "21.42857143");
        let mut exact = row(&[("target_qty", "56"), ("target_qty_per_hr", "0.8"), ("remain_qty", "56"), ("remain_qty_per_hr", "0.8")]);
        fifteen_digit_rates(&task, &mut exact, true);
        assert_eq!(get(&exact, "remain_qty_per_hr"), "0.8");
    }

    /// the units at 6 places is the quotient.
    /// Only on the 25.12 basis; a rate over an assignment's own span (held 0.5 for 4 units over 10 h) stays.
    #[test]
    fn a_started_rate_that_rounds_to_the_units_is_the_quotient_on_the_25_12_basis() {
        let task = row(&[("status_code", "TK_Complete"), ("target_drtn_hr_cnt", "10")]);
        let mut hit = row(&[("target_qty", "2.812727"), ("target_qty_per_hr", "0.28127267"), ("remain_qty", "0"), ("remain_qty_per_hr", "0")]);
        fifteen_digit_rates(&task, &mut hit, true);
        assert_eq!(get(&hit, "target_qty_per_hr"), "0.2812727");
        let mut older = row(&[("target_qty", "2.812727"), ("target_qty_per_hr", "0.28127267"), ("remain_qty", "0"), ("remain_qty_per_hr", "0")]);
        fifteen_digit_rates(&task, &mut older, false);
        assert_eq!(get(&older, "target_qty_per_hr"), "0.28127267");
        let mut span = row(&[("target_qty", "4"), ("target_qty_per_hr", "0.5"), ("remain_qty", "4"), ("remain_qty_per_hr", "0.5")]);
        fifteen_digit_rates(&task, &mut span, true);
        assert_eq!(get(&span, "target_qty_per_hr"), "0.5");
    }

    /// A held 15-digit rate one unit off in the last digit is the standard rendering (pub-xer-checker-expressway
    /// BEW/IN/GEN/1000 9.1.6(iv): The 25.12 release kept 2.06481481481482 where the exact quotient renders...481); an
    /// 8-place planned rate of a started activity is not (`eight_places_held` false).
    #[test]
    fn held_rates_keep_reference_last_digit_and_drop_eight_places_only_where_compat_does() {
        assert!(held_rate("2.06481481481482", "223", "223/108", false));
        assert!(held_rate("0.0008994708994709", "0.17", "17/18900", false));
        assert!(!held_rate("0.32666667", "7.84", "49/150", false));
        assert!(held_rate("0.11111111", "124.999999", "124999999/1125000000", true));
    }

    #[test]
    fn zero_or_blank_reads_compat_zero_forms() {
        assert!(zero_or_blank("") && zero_or_blank("0") && zero_or_blank("0.0") && zero_or_blank("0/1"));
        assert!(!zero_or_blank("0.5"));
    }
}

#[cfg(test)]
mod compat_number_tests {
    use super::*;

    /// The standard rates from the receipts and the survey.
    #[test]
    fn rates_are_written_as_compat_writes_them() {
        assert_eq!(compat_number(40.0 / 49.0), "0.816326530612245");
        assert_eq!(compat_number(2.0 / 27.0), "0.0740740740740741");
        assert_eq!(compat_number(241.0 / 24.0), "10.0416666666667");
        // Ties at the 16th digit of the shortest form (nightcov F2 fit): The 25.12 release wrote...839 for 14/81,...571 for 146/280,
        //...455 for 28/110,...571 for 3.2/56,...538 for 280/52,...428 for 4638/70,...519 for 140/27, and 0.0008994708994709
        // for 0.17/189; neither the double's exact value nor its shortest form rounded half-even gives all of them.
        assert_eq!(compat_number(14.0 / 81.0), "0.172839506172839");
        assert_eq!(compat_number(146.0 / 280.0), "0.521428571428571");
        assert_eq!(compat_number(28.0 / 110.0), "0.254545454545455");
        assert_eq!(compat_number(3.2 / 56.0), "0.0571428571428571");
        assert_eq!(compat_number(95.2 / 104.0), "0.915384615384615");
        assert_eq!(compat_number(280.0 / 52.0), "5.38461538461538");
        assert_eq!(compat_number(4638.0 / 70.0), "66.2571428571428");
        assert_eq!(compat_number(140.0 / 27.0), "5.18518518518519");
        assert_eq!(compat_number(0.17 / 189.0), "0.0008994708994709");
        assert_eq!(compat_number(1.0 / 3.0), "0.333333333333333");
        assert_eq!(compat_number(1234567.0 / 7.0), "176366.714285714");
        assert_eq!(compat_number(-2.0 / 3.0), "-0.666666666666667");
        assert_eq!(compat_number(20.0 / 19.0), "1.05263157894737");
        assert_eq!(compat_number(0.5), "0.5");
        assert_eq!(compat_number(12.5), "12.5");
        assert_eq!(compat_number(1.0), "1");
        assert_eq!(compat_number(72.0 / 1125.0), "0.064");
        assert_eq!(decimal("40/49").as_deref(), Some("0.816326530612245"));
        assert_eq!(decimal("1/2").as_deref(), Some("0.5"));
        assert_eq!(decimal("1.05263157894737").as_deref(), Some("1.05263157894737"));
    }
}

pub(crate) fn native(
    doc: &ProjectDocument,
    calc: &CalculatedSchedule,
    mut export: crate::project_export::Export,
) -> Result<crate::project_export::Export> {
    use crate::{TextEncoding, XerDocument, xer_overlay::Overlay};
    // A file written as UTF-8 (letters Windows-1252 cannot write) is read and written as UTF-8.
    let encoding = if export.report.encoding == "utf8" { TextEncoding::Utf8 } else { TextEncoding::Windows1252 };
    let xer = XerDocument::parse_as_compat_loads(export.bytes, encoding)?.0;
    let mut overlay = Overlay::new(&xer);
    let calculated = Calculated::new(doc, calc)?;
    let mut project = overlay.rows("PROJECT");
    for row in &mut project {
        calculated.project(row);
    }
    let project_id = project.first().map(|row| get(row, "proj_id").to_owned());
    let steps = project.first().is_some_and(|row| get(row, "step_complete_flag") == "Y");
    overlay.replace("PROJECT", project);
    let mut tasks = overlay.rows("TASK");
    for row in &mut tasks {
        let id = get(row, "task_code").to_owned();
        calculated.task(
            &id,
            row,
            None,
            doc.activity_planned_finishes.get(&id).map(String::as_str),
);
        physical_percent(row, None, steps);
    }
    if let Some(project_id) = &project_id {
        calculated.summary_planned(&mut tasks, &overlay.rows("PROJWBS"), project_id);
        calculated.summary_remaining(&mut tasks, &overlay.rows("PROJWBS"), project_id);
    }
    let task_ids: BTreeMap<_, _> = tasks.iter().map(|row| (get(row, "task_id"), row)).collect();
    let resources = overlay.rows("RSRC");
    let resource_ids: BTreeMap<_, _> = resources
.iter()
.map(|row| (get(row, "rsrc_id"), get(row, "rsrc_short_name")))
.collect();
    let mut assignments = overlay.rows("TASKRSRC");
    let mut warnings = BTreeSet::new();
    for row in &mut assignments {
        let task = task_ids
.get(get(row, "task_id"))
.ok_or("Missing exported assignment activity")?;
        let resource = resource_ids
.get(get(row, "rsrc_id"))
.copied()
.unwrap_or_default();
        calculated.assignment(get(task, "task_code"), resource, task, row, &mut warnings)?;
    }
    if let Some(project_id) = &project_id {
        let codes: BTreeMap<String, (String, String)> = tasks
.iter()
.filter(|row| get(row, "proj_id") == project_id)
.map(|row| (get(row, "task_id").to_owned(), (get(row, "task_code").to_owned(), get(row, "task_type").to_owned())))
.collect();
        let mut links = overlay.rows("TASKPRED");
        calculated.relationships(&mut links, &codes, project_id, &mut warnings);
        overlay.replace("TASKPRED", links);
    }
    overlay.replace("TASK", tasks);
    overlay.replace("TASKRSRC", assignments);
    if let Some(project_id) = &project_id {
        actual_this_period(&mut overlay, project_id, &mut warnings)?;
    }
    activity_code_counts(&mut overlay);
    // Every table in the standard columns and number text.
    crate::xer_layout::conform(&mut overlay, &calculated.profile, &mut warnings);
    export.bytes = overlay.finish(encoding)?;
    export.report.bytes = export.bytes.len();
    export.report.sha256 = sam_domain::sha256(&export.bytes);
    export.report.calculated_dates_included = true;
    export.report.warnings.retain(|warning| {
        !warning.starts_with("Input-only XER")
            && !warning.starts_with("Planned finish dates used by Check Schedule")
    });
    export.report.warnings.extend(warnings);
    Ok(export)
}

#[cfg(test)]
mod xfit2_tests {
    use super::*;

    fn row(cells: &[(&str, &str)]) -> Cells {
        cells.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    /// The 25.12 release's leveling priority text: pub-xernative-wk2 and the other two short-form inputs.
    #[test]
    fn leveling_priority_takes_reference_form() {
        let mut options = row(&[("LevelPriorityList", "priority_type,ASC\u{7f}\u{7f}")]);
        schedule_options(&mut options);
        assert_eq!(get(&options, "LevelPriorityList"), "priority_type,ASC_BY_FIELD/ASC\u{7f}\u{7f}");
        // The standard form and an empty list stay as they are.
        let before = options.clone();
        schedule_options(&mut options);
        assert_eq!(options, before);
        let mut empty = row(&[("LevelPriorityList", "")]);
        schedule_options(&mut empty);
        assert_eq!(get(&empty, "LevelPriorityList"), "");
    }

    /// The row the standard behaviour writes for a project without schedule options (pub-mpxj-percent-complete-8-4 and
    /// pub-mpxj-resource-rates-test); cells the row has stay.
    #[test]
    fn a_new_schedule_options_row_takes_reference_defaults() {
        let mut options = row(&[("sched_float_type", "FT_FF"), ("level_over_alloc_pct", "40")]);
        new_schedule_options(&mut options);
        for (field, value) in [
            ("level_outer_assign_priority", "5"),
            ("level_over_alloc_pct", "40"),
            ("level_keep_sched_date_flag", "Y"),
            ("level_all_rsrc_flag", "Y"),
            ("max_multiple_longest_path", "10"),
            ("LevelPriorityList", "priority_type,ASC_BY_FIELD/ASC\u{7f}\u{7f}"),
            ("sched_float_type", "FT_FF"),
        ] {
            assert_eq!(get(&options, field), value, "{field}");
        }
    }

    /// Physical % Complete after Schedule, the 25.12 release's (dd-mixed-calendars-01 A1000, f-lp1-noloe a reference case,
    /// f-lp1-x2 a reference case-0, a reference case).
    #[test]
    fn milestones_and_completed_loes_take_reference_physical_percent() {
        let case = |task_type: &str, input_status: &str, status: &str, percent: &str, steps: bool| {
            let source = row(&[("task_type", task_type), ("status_code", input_status), ("phys_complete_pct", percent)]);
            let mut out = source.clone();
            set(&mut out, "status_code", status);
            physical_percent(&mut out, Some(&source), steps);
            get(&out, "phys_complete_pct").to_owned()
        };
        // A completed start milestone the standard behaviour reads as not started: 100 -> 0.
        assert_eq!(case("TT_Mile", "TK_Complete", "TK_NotStart", "100", false), "0");
        // A completed milestone whose input said 0: 0 -> 100.
        assert_eq!(case("TT_Mile", "TK_Complete", "TK_Complete", "0", false), "100");
        assert_eq!(case("TT_FinMile", "TK_Complete", "TK_Complete", "0", false), "100");
        // A Level of Effort this schedule completes: 100; one completed before keeps its value.
        assert_eq!(case("TT_LOE", "TK_Active", "TK_Complete", "0", false), "100");
        assert_eq!(case("TT_LOE", "TK_Complete", "TK_Complete", "0", false), "0");
        // A task keeps the input's value; percent from activity steps keeps every cell.
        assert_eq!(case("TT_Task", "TK_Complete", "TK_Complete", "0", false), "0");
        assert_eq!(case("TT_Mile", "TK_Complete", "TK_NotStart", "100", true), "100");
    }

    /// ACTVCODE total_assignments: the code's TASKACTV rows, blank for none (pub-compat-viewer-terminal-building-airport:
    /// Classification Backfill Works 5).
    #[test]
    fn activity_codes_count_their_assignments() {
        let text = "ERMHDR\t25.12\r\n%T\tACTVCODE\r\n%F\tactv_code_id\tactv_code_type_id\tshort_name\r\n%R\t1\t9\tA\r\n%R\t2\t9\tB\r\n\
            %T\tTASKACTV\r\n%F\ttask_id\tactv_code_type_id\tactv_code_id\tproj_id\r\n%R\t10\t9\t1\t5\r\n%R\t11\t9\t1\t5\r\n%E\r\n";
        let xer = crate::XerDocument::parse(text.as_bytes().to_vec(), crate::TextEncoding::Windows1252).unwrap();
        let mut overlay = crate::xer_overlay::Overlay::new(&xer);
        activity_code_counts(&mut overlay);
        let counts: Vec<String> = overlay.rows("ACTVCODE").iter().map(|r| get(r, "total_assignments").to_owned()).collect();
        assert_eq!(counts, ["2", ""]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::ActivityKey;

    #[test]
    fn loe_status_controls_remaining_windows_and_unstarted_planned_dates() {
        // A not-started LOE takes its Early dates and Remaining Duration as its Planned
        // values even when the input Planned dates diverged (fix-03: The 22.12 release receipts, 26
        // of 26 not-started LOE rows); a started LOE keeps its actuals, and here, with no
        // calendar to move them on, its Planned dates (planned_dates_calcfix_contract has the
        // calendar rule with the standard values).
        for status in ["TK_NotStart", "TK_Active", "TK_Complete"] {
            let result = ActivityResult {
                key: ActivityKey {
                    project: "P".into(),
                    activity: "LOE".into(),
                },
                values: [
                    ("early_start_date", "2026-01-05 08:00"),
                    ("early_end_date", "2026-01-05 17:00"),
                    ("late_start_date", "2026-01-06 08:00"),
                    ("late_end_date", "2026-01-06 17:00"),
                    ("total_float_hr_cnt", "8"),
                    ("free_float_hr_cnt", "0"),
                    (
                        "remain_drtn_hr_cnt",
                        if status == "TK_Complete" { "0" } else { "8" },
),
                ]
.into_iter()
.map(|(key, value)| (key.into(), value.into()))
.collect(),
            };
            let calc = Calculated {
                results: BTreeMap::from([("LOE", &result)]),
                finish: String::new(),
                longest: false,
                calendars: BTreeMap::new(),
                file_calendars: BTreeMap::new(),
                link_planned: true,
                link_actuals: true,
                allow_negative_actuals: false,
                input_spans: Default::default(),
            own_assignment_spans: Default::default(),
            before_schedule_remaining: Default::default(),
                input_planned_finish: Default::default(),
                input_duration: Default::default(),
            input_remaining: Default::default(),
            data_date: String::new(),
            import_data_date: String::new(),
            rd_import_finish: Default::default(),
                input_status: Default::default(),
                input_actual_start: Default::default(),
                rewrites_eight_places: false,
                profile: sam_domain::compat_version::Profile::standalone(),
                first_loe_task_id: None,
                driven: Default::default(),
                duration_agrees: Default::default(),
                respanned: Default::default(),
                unprinted: Default::default(),
                input_planned_start: Default::default(),
                resource_calendars: Default::default(),
                own_crews: Default::default(),
            leveled: false,
            use_expected_finish: false,
            };
            let mut source = Cells::new();
            set(&mut source, "task_type", "TT_LOE");
            set(&mut source, "status_code", status);
            set(&mut source, "target_start_date", "2026-01-02 08:00");
            set(&mut source, "target_end_date", "2026-01-02 17:00");
            set(&mut source, "target_drtn_hr_cnt", "9");
            set(
                &mut source,
                "act_start_date",
                if status == "TK_NotStart" {
                    ""
                } else {
                    "2026-01-01 08:00"
                },
);
            let mut row = source.clone();
            calc.task("LOE", &mut row, Some(&source), None);
            assert_eq!(get(&row, "act_start_date"), get(&source, "act_start_date"));
            let unstarted = status == "TK_NotStart";
            let pick = |early: &'static str, kept: &'static str| if unstarted { early } else { kept };
            assert_eq!(get(&row, "target_start_date"), pick("2026-01-05 08:00", "2026-01-02 08:00"));
            assert_eq!(get(&row, "target_end_date"), pick("2026-01-05 17:00", "2026-01-02 17:00"));
            assert_eq!(get(&row, "target_drtn_hr_cnt"), pick("8", "9"));
            assert_eq!(
                get(&row, "reend_date"),
                if status == "TK_Complete" {
                    ""
                } else {
                    "2026-01-05 17:00"
                }
);
            assert_eq!(
                get(&row, "rem_late_end_date"),
                if status == "TK_Complete" {
                    ""
                } else {
                    "2026-01-06 17:00"
                }
);
        }
    }

    /// fix-03: a started task's Planned Start moves onto the next working time; a
    /// completed task's Planned Finish is Planned Start plus Planned Duration on its calendar.
    /// Run 7 calcfix: an in-progress task's Planned Finish follows the same rule (9 of 9 the 25.12 release
    /// development exports with a disagreeing input; the earlier expectation that it kept its input
    /// Planned Finish was this test's own construction, with no receipt showing it).
    #[test]
    fn started_tasks_take_compat_planned_dates_on_their_calendar() {
        let calendar: Calendar = serde_json::from_value(serde_json::json!({
            "id": "C", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["07:00", "17:00"]],
            "exceptions": [], "hours_per_day": 10, "hours_per_week": 50, "hours_per_month": 200, "hours_per_year": 2400
        }))
.unwrap();
        let result = ActivityResult {
            key: ActivityKey { project: "P".into(), activity: "A".into() },
            values: [
                ("early_start_date", ""),
                ("early_end_date", ""),
                ("late_start_date", ""),
                ("late_end_date", ""),
                ("total_float_hr_cnt", ""),
                ("free_float_hr_cnt", ""),
                ("remain_drtn_hr_cnt", "0"),
            ]
.into_iter()
.map(|(k, v)| (k.into(), v.into()))
.collect(),
        };
        let calc = Calculated {
            results: BTreeMap::from([("A", &result)]),
            finish: String::new(),
            longest: false,
            calendars: BTreeMap::from([("A".to_owned(), std::rc::Rc::new(calendar))]),
            file_calendars: BTreeMap::new(),
            link_planned: true,
            link_actuals: true,
            allow_negative_actuals: false,
            input_spans: Default::default(),
            own_assignment_spans: Default::default(),
            before_schedule_remaining: Default::default(),
            input_planned_finish: Default::default(),
            input_duration: Default::default(),
            input_remaining: Default::default(),
            data_date: String::new(),
            import_data_date: String::new(),
            rd_import_finish: Default::default(),
            input_status: Default::default(),
            input_actual_start: Default::default(),
            rewrites_eight_places: false,
            profile: sam_domain::compat_version::Profile::standalone(),
            first_loe_task_id: None,
            driven: Default::default(),
            duration_agrees: Default::default(),
            respanned: Default::default(),
            unprinted: Default::default(),
            input_planned_start: Default::default(),
            resource_calendars: Default::default(),
            own_crews: Default::default(),
            leveled: false,
            use_expected_finish: false,
        };
        // (status, input start, input finish, hours) -> (planned start, planned finish).
        for (status, start, finish, hours, want_start, want_finish) in [
            ("TK_Complete", "2026-11-02 06:00", "2026-11-02 13:45", "1.25", "2026-11-02 07:00", "2026-11-02 08:15"),
            ("TK_Complete", "2026-11-04 17:00", "2026-11-09 12:00", "10", "2026-11-05 07:00", "2026-11-05 17:00"),
            ("TK_Complete", "2026-11-03 09:00", "2026-11-03 10:00", "1", "2026-11-03 09:00", "2026-11-03 10:00"),
            ("TK_Active", "2026-11-02 06:00", "2026-11-09 17:00", "20", "2026-11-02 07:00", "2026-11-03 17:00"),
        ] {
            let mut source = Cells::new();
            for (k, v) in [("task_type", "TT_Task"), ("status_code", status), ("target_start_date", start),
                ("target_end_date", finish), ("target_drtn_hr_cnt", hours), ("lock_plan_flag", "N")] {
                set(&mut source, k, v);
            }
            let mut row = source.clone();
            calc.task("A", &mut row, Some(&source), None);
            assert_eq!((get(&row, "target_start_date"), get(&row, "target_end_date")), (want_start, want_finish), "{status} {start}");
            assert_eq!(get(&row, "target_drtn_hr_cnt"), hours);
            // A locked plan keeps its input Planned dates.
            let mut locked = source.clone();
            set(&mut locked, "lock_plan_flag", "Y");
            let mut row = locked.clone();
            calc.task("A", &mut row, Some(&locked), None);
            assert_eq!((get(&row, "target_start_date"), get(&row, "target_end_date")), (start, finish));
        }
    }

    /// F-B (r38 L2 F3): a completed activity whose driving assignment holds its own Planned Duration keeps that original
    /// duration (32 h over a two-day Planned span); one whose assignment does not agree is re-spanned between its Planned
    /// dates as before (50 h file, 60 h span); a Planned Finish ahead of the Planned Start gives no span (16 h stays, not 0).
    #[test]
    fn completed_activity_keeps_its_original_duration() {
        let result = ActivityResult {
            key: ActivityKey { project: "P".into(), activity: "A".into() },
            values: [("early_start_date", ""), ("early_end_date", ""), ("late_start_date", ""), ("late_end_date", ""),
                ("total_float_hr_cnt", ""), ("free_float_hr_cnt", ""), ("remain_drtn_hr_cnt", "0")]
.into_iter()
.map(|(k, v)| (k.into(), v.into()))
.collect(),
        };
        // (planned start, planned finish, hours, assignment agrees, wanted hours)
        for (start, finish, hours, agrees, want) in [
            ("2027-03-15 08:00", "2027-03-16 17:00", "32", true, "32"),
            ("2027-03-15 08:00", "2027-03-16 17:00", "32", false, "16"),
            ("2027-03-31 08:00", "2027-03-30 17:00", "16", false, "16"),
            // Off its Planned dates by an hour only (accuracy 0.4.8): the duration follows the dates, agreeing assignment or not.
            ("2027-03-15 08:00", "2027-03-16 16:00", "16", true, "15"),
        ] {
                let calendar: Calendar = serde_json::from_value(serde_json::json!({
                "id": "C", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]],
                "exceptions": [], "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 160, "hours_per_year": 1920
            }))
.unwrap();
            let mut calc = Calculated {
                results: BTreeMap::from([("A", &result)]),
                finish: String::new(),
                longest: false,
                calendars: BTreeMap::from([("A".to_owned(), std::rc::Rc::new(calendar))]),
                file_calendars: BTreeMap::new(),
                link_planned: true,
                link_actuals: true,
                allow_negative_actuals: false,
                input_spans: Default::default(),
                own_assignment_spans: Default::default(),
                before_schedule_remaining: Default::default(),
                input_planned_finish: Default::default(),
                input_duration: Default::default(),
                input_remaining: Default::default(),
                data_date: String::new(),
                import_data_date: String::new(),
                rd_import_finish: Default::default(),
                input_status: Default::default(),
                input_actual_start: Default::default(),
                rewrites_eight_places: false,
                profile: sam_domain::compat_version::Profile::standalone(),
                first_loe_task_id: None,
                driven: BTreeSet::from(["A".to_owned()]),
                duration_agrees: Default::default(),
                respanned: Default::default(),
                unprinted: Default::default(),
                input_planned_start: Default::default(),
                resource_calendars: Default::default(),
                own_crews: Default::default(),
                leveled: false,
                use_expected_finish: false,
            };
            if agrees {
                calc.duration_agrees.insert("A".to_owned());
            }
            let mut source = Cells::new();
            for (k, v) in [("task_type", "TT_Task"), ("status_code", "TK_Complete"), ("target_start_date", start),
                ("target_end_date", finish), ("target_drtn_hr_cnt", hours), ("lock_plan_flag", "N"),
                ("act_start_date", start), ("act_end_date", finish)] {
                set(&mut source, k, v);
            }
            let mut row = source.clone();
            calc.task("A", &mut row, Some(&source), None);
            assert_eq!(get(&row, "target_drtn_hr_cnt"), want, "{start} {finish} {hours} {agrees}");
        }
    }

    /// Accuracy 0.4.8: an assignment that starts after its activity by a lag keeps the file's dates while Schedule leaves the activity
    /// where the file has it, and moves with the activity otherwise: the same working time after its start, for the same working hours,
    /// its late window ending with the activity's.
    #[test]
    fn a_lagged_assignment_moves_with_its_activity() {
        let moved = [("restart_date", "2027-03-08 10:00"), ("reend_date", "2027-03-29 10:00"), ("rem_late_start_date", "2027-03-15 10:00"), ("rem_late_end_date", "2027-04-05 10:00")];
        let stayed = [("restart_date", "2027-03-01 08:00"), ("reend_date", "2027-03-19 17:00"), ("rem_late_start_date", "2027-03-01 08:00"), ("rem_late_end_date", "2027-03-19 17:00")];
        for (dates, want) in [
            (moved, ["2027-03-11 10:00", "2027-03-18 10:00", "2027-03-29 10:00", "2027-04-05 10:00"]),
            (stayed, ["2027-03-04 08:00", "2027-03-10 17:00", "2027-03-15 08:00", "2027-03-19 17:00"]),
        ] {
            let result = ActivityResult {
                key: ActivityKey { project: "P".into(), activity: "A".into() },
                values: BTreeMap::from([("remain_drtn_hr_cnt".to_owned(), "120".to_owned())]),
            };
            let calendar: Calendar = serde_json::from_value(serde_json::json!({
                "id": "C", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]],
                "exceptions": [], "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 160, "hours_per_year": 1920
            }))
.unwrap();
            let calc = Calculated {
                results: BTreeMap::from([("A", &result)]),
                finish: String::new(),
                longest: false,
                calendars: BTreeMap::from([("A".to_owned(), std::rc::Rc::new(calendar))]),
                file_calendars: BTreeMap::new(),
                link_planned: true,
                link_actuals: true,
                allow_negative_actuals: false,
                input_spans: std::cell::RefCell::new(BTreeMap::from([("A".to_owned(), ("2027-03-01 08:00".to_owned(), "2027-03-19 17:00".to_owned()))])),
                own_assignment_spans: Default::default(),
                before_schedule_remaining: Default::default(),
                input_planned_finish: Default::default(),
                input_duration: Default::default(),
                input_remaining: Default::default(),
                data_date: String::new(),
                import_data_date: String::new(),
                rd_import_finish: Default::default(),
                input_status: Default::default(),
                input_actual_start: Default::default(),
                rewrites_eight_places: false,
                profile: sam_domain::compat_version::Profile::standalone(),
                first_loe_task_id: None,
                driven: BTreeSet::from(["A".to_owned()]),
                duration_agrees: Default::default(),
                respanned: Default::default(),
                unprinted: Default::default(),
                input_planned_start: std::cell::RefCell::new(BTreeMap::from([("A".to_owned(), "2027-03-01 08:00".to_owned())])),
                resource_calendars: Default::default(),
                own_crews: Default::default(),
                leveled: false,
                use_expected_finish: false,
            };
            let mut task = Cells::new();
            for (k, v) in [("task_type", "TT_Task"), ("status_code", "TK_NotStart"), ("target_drtn_hr_cnt", "120"), ("target_start_date", dates[0].1), ("target_end_date", dates[1].1)].into_iter().chain(dates) {
                set(&mut task, k, v);
            }
            let mut row = Cells::new();
            for (k, v) in [("taskrsrc_id", "1"), ("target_qty", "20"), ("remain_qty", "20"), ("target_qty_per_hr", "0.5"), ("remain_qty_per_hr", "0.5"),
                ("target_lag_drtn_hr_cnt", "24"), ("relag_drtn_hr_cnt", "24"), ("act_start_date", ""), ("act_end_date", ""), ("rollup_dates_flag", "Y"),
                ("target_start_date", "2027-03-04 08:00"), ("target_end_date", "2027-03-10 17:00"), ("restart_date", "2027-03-04 08:00"), ("reend_date", "2027-03-10 17:00"),
                ("rem_late_start_date", "2027-03-15 08:00"), ("rem_late_end_date", "2027-03-19 17:00")] {
                set(&mut row, k, v);
            }
            calc.assignment("A", "R", &task, &mut row, &mut BTreeSet::new()).unwrap();
            assert_eq!(["restart_date", "reend_date", "rem_late_start_date", "rem_late_end_date"].map(|f| get(&row, f)), want);
            assert_eq!([get(&row, "target_start_date"), get(&row, "target_end_date")], [want[0], want[1]]);
            assert_eq!([get(&row, "target_qty_per_hr"), get(&row, "remain_qty_per_hr")], ["0.5", "0.5"]);
        }
    }
}
