//!.mpp files, Microsoft Project's own binary format (Project 98 to today): read, never written.
//!
//! The binary is read by `mpxj-rs`, a port of the MPXJ library's reader, on the person's own computer. What it finds is written as the
//! same program's XML (`to_xml`) and goes on through read.rs, so an.mpp and the XML saved from it become the same SAM project, with the
//! same refusals, the same rounding and the same notes. Checked so over MPXJ's sample files (tests/mpp_samples.rs).
use super::{Project, Result, container, more::{self, Kind}, read};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};
use mpxj::{
    ConstraintType, DayType, Duration, FieldKey, LocalTimeRange, mpp::mpp_reader::MPPReader, project_calendar::ProjectCalendar, project_file::ProjectFile,
    project_calendar_hours::ProjectCalendarHours, project_properties::ProjectProperties, rate::Rate, rate_helper::RateHelper, relation_type::RelationType,
    resource_type::ResourceType, schedule_from::ScheduleFrom, task::Task, task_mode::TaskMode, task_type::TaskType, time_unit::TimeUnit,
};
use mpxj::project_entity_with_unique_id::ProjectEntityWithUniqueID;
use mpxj::{accrue_type::AccrueType, assignment_field::AssignmentField, field_value::FieldValue, task_field::TaskField, timephased_work::TimephasedWork, work_contour::WorkContour};
use std::{cell::RefCell, fmt::Write, rc::Rc};

const WEEK: [Weekday; 7] = [Weekday::Sun, Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri, Weekday::Sat];
/// The file as the neutral project, and as the XML it was read through.
pub(super) fn project(bytes: &[u8]) -> Result<(Project, Vec<u8>)> {
    // A damaged file may stop the reader in the middle: that is a file SAM cannot read, not a SAM that crashed.
    let read = sam_domain::problem_report::expected(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| to_xml(bytes))));
    let xml = read.map_err(|_| UNREADABLE.to_owned())??;
    let project = read::project(&xml).map_err(|e| without_place(&e))?;
    Ok((project, xml))
}

const UNREADABLE: &str = "SAM could not read this .mpp file: it is damaged, or of a version SAM does not know. In Microsoft Project use File > Save As, choose XML Format and import that file. Nothing was imported.";

/// Without the place in the XML, which the person never saw.
fn without_place(error: &str) -> String {
    match error.rfind(" (byte ") {
        Some(at) if error.ends_with(')') => error[..at].to_owned(),
        _ => error.to_owned(),
    }
}

struct Xml(String);
impl Xml {
    fn open(&mut self, name: &str) { let _ = write!(self.0, "<{name}>"); }
    fn close(&mut self, name: &str) { let _ = write!(self.0, "</{name}>"); }
    fn el(&mut self, name: &str, value: impl std::fmt::Display) {
        self.open(name);
        for c in value.to_string().chars() {
            match c {
                '&' => self.0.push_str("&amp;"),
                '<' => self.0.push_str("&lt;"),
                '>' => self.0.push_str("&gt;"),
                // XML has no place for these; a name in a binary file may hold them.
                c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
                c => self.0.push(c),
            }
        }
        self.close(name);
    }
    fn some(&mut self, name: &str, value: Option<impl std::fmt::Display>) { if let Some(value) = value { self.el(name, value); } }
    fn flag(&mut self, name: &str, value: bool) { self.el(name, u8::from(value)); }
    fn at(&mut self, name: &str, value: Option<NaiveDateTime>) { self.some(name, value.map(|at| at.format("%Y-%m-%dT%H:%M:%S"))); }
}

/// The working time a unit stands for, in minutes, by the file's own hours a day, a week and a month.
struct Units { day: f64, week: f64, month: f64 }
impl Units {
    fn of(p: &ProjectProperties) -> Self {
        let day = p.get_minutes_per_day().filter(|n| *n > 0).map_or(480., f64::from);
        let week = p.get_minutes_per_week().filter(|n| *n > 0).map_or(2400., f64::from);
        Self { day, week, month: day * p.get_days_per_month().filter(|n| *n > 0).map_or(20., f64::from) }
    }
    fn minutes(&self, d: &Duration) -> f64 {
        d.get_duration() * match d.get_units() {
            TimeUnit::Minutes | TimeUnit::ElapsedMinutes | TimeUnit::Percent | TimeUnit::ElapsedPercent => 1.,
            TimeUnit::Hours | TimeUnit::ElapsedHours => 60.,
            TimeUnit::Days => self.day,
            TimeUnit::Weeks => self.week,
            TimeUnit::Months => self.month,
            TimeUnit::Years => self.week * 52.,
            TimeUnit::ElapsedDays => 1_440.,
            TimeUnit::ElapsedWeeks => 10_080.,
            TimeUnit::ElapsedMonths => 43_200.,
            TimeUnit::ElapsedYears => 525_600.,
        }
    }
    /// `PT8H0M0S`; hundredths of a second are the file's own rounding.
    fn iso(&self, d: Option<Duration>) -> Option<String> {
        let hundredths = (self.minutes(&d?) * 6_000.).round();
        if !hundredths.is_finite() { return None; }
        let (sign, n) = if hundredths < 0. { ("-", -hundredths as u64) } else { ("", hundredths as u64) };
        let (hours, minutes, rest) = (n / 360_000, n / 6_000 % 60, n % 6_000);
        Some(if rest % 100 == 0 { format!("{sign}PT{hours}H{minutes}M{}S", rest / 100) } else { format!("{sign}PT{hours}H{minutes}M{}.{:02}S", rest / 100, rest % 100) })
    }
}
/// The code the XML has for a unit, as in DurationFormat and LagFormat.
fn unit_code(unit: TimeUnit) -> u32 {
    match unit {
        TimeUnit::Minutes => 3, TimeUnit::ElapsedMinutes => 4, TimeUnit::Hours => 5, TimeUnit::ElapsedHours => 6, TimeUnit::Days => 7, TimeUnit::ElapsedDays => 8,
        TimeUnit::Weeks => 9, TimeUnit::ElapsedWeeks => 10, TimeUnit::Months | TimeUnit::Years => 11, TimeUnit::ElapsedMonths | TimeUnit::ElapsedYears => 12,
        TimeUnit::Percent => 19, TimeUnit::ElapsedPercent => 20,
    }
}
/// A number without the noise of its binary form.
fn plain(value: f64) -> Option<String> {
    let text = format!("{value:.6}");
    value.is_finite().then(|| text.trim_end_matches('0').trim_end_matches('.').to_owned())
}

/// Money: hundredths of the currency's unit.
fn cents(value: Option<f64>) -> Option<String> {
    value.and_then(|n| plain((n * 1_000_000.).round() / 10_000.))
}
fn accrual(kind: AccrueType) -> u32 {
    match kind { AccrueType::Start => 1, AccrueType::End => 2, AccrueType::Prorated => 3 }
}
fn contour(kind: &WorkContour) -> usize {
    [WorkContour::flat(), WorkContour::back_loaded(), WorkContour::front_loaded(), WorkContour::double_peak(), WorkContour::early_peak(), WorkContour::late_peak(),
        WorkContour::bell(), WorkContour::turtle()].iter().position(|c| c.get_unique_id() == kind.get_unique_id()).unwrap_or(8)
}
/// Notes with plain line breaks; None for none. Taken from the field itself: the reader keeps an.mpp's notes there as text, which its
/// own `get_notes` passes over.
fn noted(value: Option<FieldValue>) -> Option<String> {
    let text = match value? { FieldValue::String(text) => text, FieldValue::Notes(notes) => notes.to_string(), _ => return None };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

fn to_xml(bytes: &[u8]) -> Result<Vec<u8>> {
    if !crate::xml::is_mpp(bytes) {
        return Err("This is not an .mpp file. Nothing was imported.".into());
    }
    let mut reader = MPPReader::new();
    // Views, tables and filters are not imported.
    reader.set_read_presentation_data(false);
    let locked = |e: &str| e.contains("password");
    let file = reader.read_stream(&mut std::io::Cursor::new(bytes)).or_else(|e| {
        if locked(&e.to_string()) {
            return Err("This .mpp file is locked with a password. Open it in Microsoft Project, save it without the password and import it again. Nothing was imported.".to_owned());
        }
        // Microsoft Project opens containers the reader finds untidy: once more with a tidy one.
        let mut again = MPPReader::new();
        again.set_read_presentation_data(false);
        container::rebuilt(bytes).and_then(|tidy| again.read_stream(&mut std::io::Cursor::new(tidy)).ok()).ok_or_else(|| UNREADABLE.to_owned())
    })?;
    let file = file.borrow();
    let p = file.get_project_properties();
    let units = Units::of(p);
    let mut x = Xml("<?xml version=\"1.0\" encoding=\"UTF-8\"?>".into());
    let _ = write!(x.0, "<Project xmlns=\"{}\">", read::NS);
    x.el("BuildNumber", super::merge::FROM_MPP);
    let filled = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
    let summary = file.get_tasks().iter().find(|t| t.borrow().get_unique_id() == Some(0)).and_then(|t| t.borrow().get_name());
    x.some("Name", filled(p.get_name()).or_else(|| filled(p.get_project_title())).or_else(|| filled(summary)));
    x.flag("ScheduleFromStart", p.get_schedule_from() == ScheduleFrom::Start);
    x.at("StartDate", p.get_start_date().or_else(|| file.get_earliest_start_date()));
    x.at("StatusDate", p.get_status_date());
    x.some("CurrencyCode", filled(p.get_currency_code()));
    x.some("CurrencySymbol", filled(Some(p.get_currency_symbol())));
    // The one flag the program writes the other way round.
    x.flag("HonorConstraints", !p.get_honor_constraints());
    for (name, value) in [("Title", p.get_project_title()), ("Subject", p.get_subject()), ("Category", p.get_category()), ("Company", p.get_company()), ("Manager", p.get_manager()), ("Author", p.get_author())] {
        x.some(name, filled(value));
    }
    x.some("MinutesPerDay", p.get_minutes_per_day().filter(|n| *n > 0));
    x.some("MinutesPerWeek", p.get_minutes_per_week().filter(|n| *n > 0));
    x.some("DaysPerMonth", p.get_days_per_month().filter(|n| *n > 0));
    let calendars = file.get_calendars();
    x.some("CalendarUID", p.get_default_calendar_unique_id().or_else(|| calendars.iter().find(|c| !c.borrow().is_derived()).and_then(|c| c.borrow().get_unique_id())));
    let codes = codes(&file);
    let named = named_fields(&file);
    let resource_codes = resource_codes(&file);
    x.open("OutlineCodes");
    for (field, rows) in codes.iter().chain(&resource_codes) {
        x.open("OutlineCode");
        x.el("FieldID", field);
        if let Some((kind, at)) = more::custom(*field).or_else(|| more::resource_custom(*field)) { x.el("FieldName", more::own_name(kind, at)); }
        x.some("Alias", named.iter().find(|(f, _, _)| f == field).and_then(|(_, _, alias)| alias.as_deref()));
        x.open("Values");
        for row in rows {
            x.open("Value");
            x.el("ValueID", &row.id);
            x.el("ParentValueID", row.parent.as_deref().unwrap_or("0"));
            x.el("Value", &row.name);
            x.some("Description", Some(&row.description).filter(|d| !d.is_empty()));
            x.close("Value");
        }
        x.close("Values");
        for flag in ["Enterprise", "ResourceSubstitutionEnabled", "LeafOnly", "AllLevelsRequired", "OnlyTableValuesAllowed"] { x.flag(flag, false); }
        // Without a mask that program drops the values.
        x.open("Masks");
        for level in 1..=if rows.iter().any(|r| r.parent.is_some()) { 5 } else { 1 } {
            x.open("Mask");
            x.el("Level", level);
            x.el("Type", 3);
            x.el("Length", 0);
            x.el("Separator", ".");
            x.close("Mask");
        }
        x.close("Masks");
        x.close("OutlineCode");
    }
    x.close("OutlineCodes");
    let types = named.iter().find(|(_, _, alias)| alias.as_deref() == Some("SAM Types")).and_then(|(field, _, _)| more::custom(*field)).map(|(_, n)| n as i32);
    x.open("ExtendedAttributes");
    for (field, own, alias) in named {
        x.open("ExtendedAttribute");
        x.el("FieldID", field);
        x.el("FieldName", own);
        x.some("Alias", alias);
        x.close("ExtendedAttribute");
    }
    x.close("ExtendedAttributes");
    x.open("Calendars");
    for c in calendars.iter() { calendar(&mut x, c); }
    x.close("Calendars");
    tasks(&mut x, &file, &units, &codes, types);
    resources(&mut x, &file, p, &units, &resource_codes);
    x.open("Assignments");
    // Work that is not spread evenly (a split, a contour) goes row by row, what is done and what is left.
    let stops: std::collections::BTreeMap<i32, Vec<(NaiveDateTime, NaiveDateTime)>> = file.get_tasks().iter().filter_map(|t| {
        let t = t.borrow();
        let parts: Vec<_> = t.get_work_splits().iter().filter_map(|r| r.get_start().zip(r.get_end())).collect();
        (parts.len() > 1).then(|| t.get_unique_id().map(|uid| (uid, parts))).flatten()
    }).collect();
    for a in file.get_resource_assignments().iter() {
        let a = a.borrow();
        let Some(task) = a.get_task_unique_id() else { continue };
        x.open("Assignment");
        x.some("UID", a.get_unique_id());
        x.el("TaskUID", task);
        x.el("ResourceUID", a.get_resource_unique_id().unwrap_or(-65_535));
        let kind = a.get_resource().map(|r| r.borrow().get_type());
        // What a cost resource costs has no units.
        if kind != Some(ResourceType::Cost) { x.some("Units", a.get_units().and_then(|n| plain(n / 100.))); }
        x.el("HasFixedRateUnits", 1);
        // An amount of a material that does not grow with the task's length.
        x.flag("FixedMaterial", kind == Some(ResourceType::Material) && a.get_variable_rate_units().is_none());
        x.at("ActualStart", a.get_actual_start());
        x.at("ActualFinish", a.get_actual_finish());
        x.at("Stop", a.get_stop());
        x.at("Resume", a.get_resume());
        x.some("RemainingCost", cents(a.get_remaining_cost()));
        x.some("Work", units.iso(a.get_work()));
        x.some("ActualWork", units.iso(a.get_actual_work()));
        x.some("RemainingWork", units.iso(a.get_remaining_work()));
        x.some("Cost", cents(a.get_cost()));
        x.some("ActualCost", cents(a.get_actual_cost()));
        x.el("CostRateTable", a.get_cost_rate_table_index());
        x.at("Start", a.get_start());
        x.at("Finish", a.get_finish());
        x.some("Delay", a.get_delay().and_then(|d| plain(whole_delay((units.minutes(&d) * 10.).round(), &a))));
        x.some("WorkContour", a.get_work_contour().map(|c| contour(&c)));
        x.some("Notes", noted(a.get_field(FieldKey::Assignment(AssignmentField::Notes))));
        for n in 0..=10 {
            let (start, finish, work, cost) = if n == 0 { (a.get_baseline_start(), a.get_baseline_finish(), a.get_baseline_work(), a.get_baseline_cost()) }
                else { (a.get_baseline_start_by_index(n), a.get_baseline_finish_by_index(n), a.get_baseline_work_by_index(n), a.get_baseline_cost_by_index(n)) };
            baseline(&mut x, &units, n, start, finish, None, work, cost);
        }
        if stops.contains_key(&task) || a.get_work_contour().is_some_and(|c| contour(&c) != 0) {
            spread(&mut x, &units, a.get_unique_id(), 1, &a.get_raw_timephased_remaining_regular_work());
            spread(&mut x, &units, a.get_unique_id(), 2, &a.get_raw_timephased_actual_regular_work());
        }
        x.close("Assignment");
    }
    x.close("Assignments");
    x.close("Project");
    Ok(x.0.into_bytes())
}

/// An assignment's delay in tenths of a minute. The library reads two of its four bytes, so one of 55 hours and more comes in short by
/// whole turns of 65,536; the dates say how many.
fn whole_delay(read: f64, a: &mpxj::resource_assignment::ResourceAssignment) -> f64 {
    const TURN: f64 = 65_536.;
    let gone = || {
        let (from, to) = (a.get_task()?.try_borrow().ok()?.get_start()?, a.get_start()?);
        let calendar = a.get_effective_calendar()?;
        let calendar = calendar.try_borrow().ok()?;
        (from < to).then(|| calendar.get_work(from, to, TimeUnit::Minutes).get_duration() * 10.)
    };
    gone().map_or(read, |gone| read + ((gone - read) / TURN).round() * TURN)
}

/// Work over time, as the XML has it: `kind` 1 what is left, 2 what is done. Time without a row of its own is said to have none.
fn spread(x: &mut Xml, units: &Units, uid: Option<i32>, kind: u32, rows: &[TimephasedWork]) {
    let mut row = |from: NaiveDateTime, to: NaiveDateTime, value: String| {
        x.open("TimephasedData");
        x.el("Type", kind);
        x.some("UID", uid);
        x.at("Start", Some(from));
        x.at("Finish", Some(to));
        x.el("Unit", 1);
        x.el("Value", value);
        x.close("TimephasedData");
    };
    let mut last: Option<NaiveDateTime> = None;
    for item in rows {
        let (Some(from), Some(to), Some(value)) = (item.get_start(), item.get_finish(), units.iso(item.get_total_amount())) else { continue };
        if let Some(before) = last.filter(|before| *before < from) { row(before, from, "PT0H0M0S".into()); }
        row(from, to, value);
        last = Some(to);
    }
}
#[expect(clippy::too_many_arguments, reason = "one value for each element")]
fn baseline(x: &mut Xml, units: &Units, n: i32, start: Option<NaiveDateTime>, finish: Option<NaiveDateTime>, duration: Option<Duration>, work: Option<Duration>, cost: Option<f64>) {
    if start.is_none() && finish.is_none() { return; }
    x.open("Baseline");
    x.el("Number", n);
    x.at("Start", start);
    x.at("Finish", finish);
    x.some("Duration", units.iso(duration));
    x.some("Work", units.iso(work));
    x.some("Cost", cents(cost));
    x.close("Baseline");
}
/// The custom fields of tasks and resources somebody named: the field's number, its own name and the given one.
fn named_fields(file: &ProjectFile) -> Vec<(i64, String, Option<String>)> {
    let fields = file.get_custom_fields();
    let fields = fields.borrow();
    let mut named: Vec<_> = fields.iter().filter_map(|f| {
        let f = f.borrow();
        let (own, of_task) = match f.get_field_type() { FieldKey::Task(field) => (format!("{field:?}"), true), FieldKey::Resource(field) => (format!("{field:?}"), false), _ => return None };
        let digits = own.find(|c: char| c.is_ascii_digit())?;
        let kind = match &own[..digits] { "OutlineCode" => "Outline Code", kind => kind };
        let (kind, _, _) = more::KINDS.iter().find(|(_, _, name)| *name == kind)?;
        let at = own[digits..].parse().ok()?;
        let field = if of_task { more::number_of(*kind, at)? } else { more::resource_fields().find(|(k, n, _)| k == kind && *n == at)?.2 };
        Some((field, more::own_name(*kind, at), f.get_alias().map(str::to_owned).filter(|a| !a.trim().is_empty())))
    }).collect();
    // The library lists them in another order each time.
    named.sort_unstable();
    named
}
/// The outline codes in use with their values: the file's own list, and what a task has that the list does not hold.
fn codes(file: &ProjectFile) -> Vec<(i64, Vec<more::CodeRow>)> {
    let fields = file.get_custom_fields();
    let fields = fields.borrow();
    (1..=10).filter_map(|n| {
        let own = format!("OutlineCode{n}");
        let mut rows = listed(&fields, |field| matches!(field, FieldKey::Task(field) if format!("{field:?}") == own));
        for t in file.get_tasks().iter() {
            let Some(value) = t.borrow().get_outline_code(n).filter(|v| !v.trim().is_empty()) else { continue };
            if code_row(&rows, &value).is_none() {
                rows.push(more::CodeRow { id: format!("9{:05}", rows.len()), parent: None, name: value, description: String::new() });
            }
        }
        (!rows.is_empty()).then(|| Some((more::number_of(Kind::Code, n as usize)?, rows))).flatten()
    }).collect()
}
/// The resources' own.
fn resource_codes(file: &ProjectFile) -> Vec<(i64, Vec<more::CodeRow>)> {
    let fields = file.get_custom_fields();
    let fields = fields.borrow();
    more::resource_fields().filter(|(kind, _, _)| *kind == Kind::Code).filter_map(|(_, n, number)| {
        let own = format!("OutlineCode{n}");
        let mut rows = listed(&fields, |field| matches!(field, FieldKey::Resource(field) if format!("{field:?}") == own));
        for r in file.get_resources().iter() {
            let Some(value) = r.borrow().get_outline_code_at(n as i32).filter(|v| !v.trim().is_empty()) else { continue };
            if code_row(&rows, &value).is_none() {
                rows.push(more::CodeRow { id: format!("8{:05}", rows.len()), parent: None, name: value, description: String::new() });
            }
        }
        (!rows.is_empty()).then_some((number, rows))
    }).collect()
}
/// The values a code's own list holds.
fn listed(fields: &mpxj::custom_field_container::CustomFieldContainer, of: impl Fn(FieldKey) -> bool) -> Vec<more::CodeRow> {
    fields.iter().filter(|f| of(f.borrow().get_field_type())).flat_map(|f| f.borrow().get_lookup_table().iter().filter_map(|item| Some(more::CodeRow {
        id: item.get_unique_id().to_string(),
        parent: item.get_parent_unique_id().filter(|p| *p > 0).map(|p| p.to_string()),
        name: match item.get_value()? { FieldValue::String(text) => text.clone(), other => format!("{other:?}") },
        description: item.get_description().unwrap_or_default().to_owned(),
    })).collect::<Vec<_>>()).collect()
}
/// The value a task's text names: its whole path, or the value alone.
fn code_row<'a>(rows: &'a [more::CodeRow], text: &str) -> Option<&'a more::CodeRow> {
    let path = |row: &more::CodeRow| {
        let (mut path, mut above) = (row.name.clone(), row.parent.clone());
        for _ in 0..20 {
            let Some(parent) = above.as_deref().and_then(|id| rows.iter().find(|r| r.id == id)) else { break };
            path = format!("{}.{path}", parent.name);
            above.clone_from(&parent.parent);
        }
        path
    };
    rows.iter().find(|r| path(r) == text).or_else(|| rows.iter().find(|r| r.name == text))
}
/// A task's custom fields: every one with a value, as the XML writes its kind.
fn custom_values(x: &mut Xml, t: &Task, units: &Units) {
    let date = |at: Option<NaiveDateTime>| at.map(|at| at.format("%Y-%m-%dT%H:%M:%S").to_string());
    for (kind, fields, _) in &more::KINDS {
        for (at, field) in fields.iter().enumerate() {
            let n = at as i32 + 1;
            let value = match kind {
                Kind::Text => t.get_text(n).filter(|v| !v.is_empty()),
                Kind::Number => t.get_number(n).filter(|v| *v != 0.).and_then(plain),
                Kind::Cost => cents(t.get_cost_at(n).filter(|v| *v != 0.)),
                Kind::Date => date(t.get_date(n)),
                Kind::Start => date(t.get_start_at(n)),
                Kind::Finish => date(t.get_finish_at(n)),
                Kind::Duration => units.iso(t.get_duration_at(n).filter(|d| d.get_duration() != 0.)),
                Kind::Flag => t.get_flag(n).then(|| "1".to_owned()),
                Kind::Code => None,
            };
            let Some(value) = value else { continue };
            x.open("ExtendedAttribute");
            x.el("FieldID", field);
            x.el("Value", value);
            x.close("ExtendedAttribute");
        }
    }
}

fn hours(x: &mut Xml, hours: Option<&ProjectCalendarHours>) {
    let clock = |t: NaiveTime| format!("{:02}:{:02}:00", t.hour(), t.minute());
    x.open("WorkingTimes");
    for range in hours.into_iter().flat_map(ProjectCalendarHours::iter) {
        let range: &LocalTimeRange = range;
        let (Some(from), Some(to)) = (range.get_start(), range.get_end()) else { continue };
        x.open("WorkingTime");
        x.el("FromTime", clock(from));
        x.el("ToTime", clock(to));
        x.close("WorkingTime");
    }
    x.close("WorkingTimes");
}
fn week(x: &mut Xml, types: &[Option<DayType>; 7], of: impl Fn(Weekday) -> (Option<DayType>, Option<ProjectCalendarHours>)) {
    if types.iter().all(|t| matches!(t, None | Some(DayType::Default))) { return; }
    x.open("WeekDays");
    for (n, day) in WEEK.into_iter().enumerate() {
        let (kind, times) = of(day);
        let working = match kind { Some(DayType::Working) => true, Some(DayType::NonWorking) => false, _ => continue };
        x.open("WeekDay");
        x.el("DayType", n + 1);
        x.flag("DayWorking", working);
        if working { hours(x, times.as_ref()); }
        x.close("WeekDay");
    }
    x.close("WeekDays");
}
fn period(x: &mut Xml, from: NaiveDate, to: NaiveDate) {
    x.open("TimePeriod");
    x.el("FromDate", format!("{from}T00:00:00"));
    x.el("ToDate", format!("{to}T23:59:00"));
    x.close("TimePeriod");
}
fn calendar(x: &mut Xml, calendar: &Rc<RefCell<ProjectCalendar>>) {
    let exceptions = calendar.borrow().get_expanded_calendar_exceptions();
    let c = calendar.borrow();
    let Some(uid) = c.get_unique_id() else { return };
    x.open("Calendar");
    x.el("UID", uid);
    x.some("Name", c.get_name());
    x.flag("IsBaseCalendar", !c.is_derived());
    x.some("BaseCalendarUID", c.get_parent_unique_id());
    week(x, c.get_calendar_day_types(), |day| (c.get_calendar_day_type(day), c.get_calendar_hours_for_day(day).cloned()));
    x.open("Exceptions");
    for e in &exceptions {
        let (Some(from), Some(to)) = (e.get_from_date(), e.get_to_date()) else { continue };
        if to < from { continue; }
        x.open("Exception");
        x.flag("EnteredByOccurrences", false);
        x.el("Occurrences", 1);
        period(x, from, to);
        x.some("Name", e.get_name());
        x.el("Type", 1);
        x.flag("DayWorking", e.get_working());
        if e.get_working() { hours(x, Some(e.get_hours())); }
        x.close("Exception");
    }
    x.close("Exceptions");
    x.open("WorkWeeks");
    for w in c.get_work_weeks() {
        let Some((from, to)) = w.get_date_range().and_then(|r| r.get_start().zip(r.get_end())) else { continue };
        if to < from { continue; }
        x.open("WorkWeek");
        period(x, from, to);
        week(x, w.get_calendar_day_types(), |day| (w.get_calendar_day_type(day), w.get_calendar_hours_for_day(day).cloned()));
        x.close("WorkWeek");
    }
    x.close("WorkWeeks");
    x.close("Calendar");
}

/// `types`: the text field in which SAM keeps an activity's types, in a file it wrote. A row there without any, without time and without a
/// link is a WBS element nobody has put an activity in yet; that format knows a group only by the rows under it.
fn tasks(x: &mut Xml, file: &ProjectFile, units: &Units, codes: &[(i64, Vec<more::CodeRow>)], types: Option<i32>) {
    x.open("Tasks");
    let level = |t: &Rc<RefCell<mpxj::task::Task>>| t.borrow().get_outline_level().unwrap_or(0);
    let all: Vec<_> = file.get_tasks().iter().filter(|t| !t.borrow().get_null()).collect();
    // A project inserted here has its tasks in a file of its own: without them it is one activity, not an empty group.
    let groups: std::collections::BTreeSet<Option<i32>> = all.windows(2).filter(|w| level(w[1]) > level(w[0])).map(|w| w[0].borrow().get_unique_id()).collect();
    for t in file.get_tasks().iter() {
        let t = t.borrow();
        let Some(uid) = t.get_unique_id() else { continue };
        x.open("Task");
        x.el("UID", uid);
        x.some("ID", t.get_id());
        if t.get_null() {
            x.flag("IsNull", true);
            x.close("Task");
            continue;
        }
        x.some("Name", t.get_name());
        x.flag("Active", t.get_active());
        if t.get_task_mode() == Some(TaskMode::ManuallyScheduled) {
            x.flag("Manual", true);
            x.at("ManualStart", t.get_start());
            x.at("ManualFinish", t.get_finish());
            x.some("ManualDuration", units.iso(t.get_duration()));
        }
        x.some("Type", t.get_type().map(|kind| match kind { TaskType::FixedUnits => 0, TaskType::FixedDuration | TaskType::FixedDurationAndUnits => 1, TaskType::FixedWork => 2 }));
        x.some("WBS", t.get_wbs());
        x.some("OutlineNumber", t.get_outline_number());
        x.some("OutlineLevel", t.get_outline_level());
        x.at("Start", t.get_start());
        x.at("Finish", t.get_finish());
        let duration = t.get_duration();
        x.some("DurationFormat", duration.as_ref().map(|d| unit_code(d.get_units())));
        x.some("Duration", units.iso(duration));
        x.at("Resume", t.get_resume());
        x.flag("Milestone", t.get_milestone());
        let empty = types.is_some_and(|n| t.get_text(n).is_none_or(|v| v.is_empty())) && !t.get_milestone() && t.get_duration().is_none_or(|d| d.get_duration() == 0.) && t.get_predecessors().is_empty();
        x.flag("Summary", t.get_summary() && (uid == 0 || groups.contains(&Some(uid))) || empty);
        x.some("PercentComplete", t.get_percentage_complete().map(|n| n.round() as i64));
        x.some("PhysicalPercentComplete", t.get_physical_percent_complete().map(|n| n.round() as i64));
        x.at("ActualStart", t.get_actual_start());
        x.at("ActualFinish", t.get_actual_finish());
        x.some("RemainingDuration", units.iso(t.get_remaining_duration()));
        x.some("ConstraintType", t.get_constraint_type().map(|kind| match kind {
            ConstraintType::AsSoonAsPossible => 0, ConstraintType::AsLateAsPossible => 1, ConstraintType::MustStartOn | ConstraintType::StartOn => 2,
            ConstraintType::MustFinishOn | ConstraintType::FinishOn => 3, ConstraintType::StartNoEarlierThan => 4, ConstraintType::StartNoLaterThan => 5,
            ConstraintType::FinishNoEarlierThan => 6, ConstraintType::FinishNoLaterThan => 7,
        }));
        x.at("ConstraintDate", t.get_constraint_date());
        x.some("CalendarUID", t.get_calendar_unique_id());
        x.flag("IgnoreResourceCalendar", t.get_ignore_resource_calendar());
        for link in t.get_predecessors() {
            let link = link.borrow();
            let Some(before) = link.get_predecessor_task().and_then(|p| p.borrow().get_unique_id()) else { continue };
            let lag = link.get_lag();
            let percent = lag.as_ref().is_some_and(|d| matches!(d.get_units(), TimeUnit::Percent | TimeUnit::ElapsedPercent));
            x.open("PredecessorLink");
            x.el("PredecessorUID", before);
            x.el("Type", match link.get_type() { RelationType::FinishFinish => 0, RelationType::FinishStart => 1, RelationType::StartFinish => 2, RelationType::StartStart => 3 });
            // Tenths of a minute; a percent as it is.
            x.some("LinkLag", lag.as_ref().and_then(|d| plain((units.minutes(d) * if percent { 1. } else { 10. }).round())));
            x.el("LagFormat", lag.as_ref().map_or(7, |d| unit_code(d.get_units())));
            x.close("PredecessorLink");
        }
        x.some("Priority", t.get_priority().map(|p| p.get_value()));
        x.at("Deadline", t.get_deadline());
        x.flag("EffortDriven", t.get_effort_driven());
        x.some("FixedCost", cents(t.get_fixed_cost().filter(|n| *n != 0.)));
        x.some("Cost", cents(t.get_cost()));
        x.some("ActualCost", cents(t.get_actual_cost()));
        x.some("RemainingCost", cents(t.get_remaining_cost()));
        x.some("FixedCostAccrual", t.get_fixed_cost_accrual().map(accrual));
        x.some("Notes", noted(t.get(FieldKey::Task(TaskField::Notes))));
        for (name, value) in [("Contact", t.get_contact()), ("Hyperlink", t.get_hyperlink()), ("HyperlinkAddress", t.get_hyperlink_address()), ("HyperlinkSubAddress", t.get_hyperlink_sub_address())] {
            x.some(name, value.filter(|v| !v.trim().is_empty()));
        }
        custom_values(x, &t, units);
        for (field, rows) in codes {
            let Some(value) = more::custom(*field).and_then(|(_, n)| t.get_outline_code(n as i32)) else { continue };
            let Some(row) = code_row(rows, &value) else { continue };
            x.open("OutlineCode");
            x.el("FieldID", field);
            x.el("ValueID", &row.id);
            x.close("OutlineCode");
        }
        for n in 0..=10 {
            let (start, finish, duration, work, cost) = if n == 0 { (t.get_baseline_start(), t.get_baseline_finish(), t.get_baseline_duration(), t.get_baseline_work(), t.get_baseline_cost()) }
                else { (t.get_baseline_start_at(n), t.get_baseline_finish_at(n), t.get_baseline_duration_at(n), t.get_baseline_work_at(n), t.get_baseline_cost_at(n)) };
            baseline(x, units, n, start, finish, duration, work, cost);
        }
        x.close("Task");
    }
    x.close("Tasks");
}

fn resources(x: &mut Xml, file: &ProjectFile, p: &ProjectProperties, units: &Units, codes: &[(i64, Vec<more::CodeRow>)]) {
    x.open("Resources");
    for r in file.get_resources().iter() {
        let r = r.borrow();
        let Some(uid) = r.get_unique_id() else { continue };
        if r.get_null() { continue; }
        let material = matches!(r.get_type(), ResourceType::Material | ResourceType::Cost);
        // Every amount in the XML is for an hour; the format says what the person sees it for.
        let hourly = |rate: &Rate| if material { plain(rate.get_amount()) } else { plain(RateHelper::convert_to_hours(p, rate)) };
        let format = |rate: &Rate| if material { 8 } else {
            match rate.get_units() { TimeUnit::Minutes => 1, TimeUnit::Days => 3, TimeUnit::Weeks => 4, TimeUnit::Months => 5, TimeUnit::Years => 7, _ => 2 }
        };
        x.open("Resource");
        x.el("UID", uid);
        x.some("Name", r.get_name());
        // A cost resource is a material with a mark of its own.
        x.el("Type", match r.get_type() { ResourceType::Material | ResourceType::Cost => 0, _ => 1 });
        x.flag("IsCostResource", r.get_type() == ResourceType::Cost);
        x.flag("IsInactive", !r.get_active());
        for (name, value) in [("Initials", r.get_initials()), ("Group", r.get_group()), ("Code", r.get_code()), ("EmailAddress", r.get_email_address()), ("Notes", noted(Some(FieldValue::String(r.get_notes()))))] {
            x.some(name, value.filter(|v| !v.trim().is_empty()));
        }
        x.some("AccrueAt", r.get_accrue_at().map(accrual));
        x.flag("IsGeneric", r.get_generic());
        if r.get_type() == ResourceType::Material { x.some("MaterialLabel", r.get_material_label().filter(|l| !l.trim().is_empty())); }
        x.some("MaxUnits", r.get_max_units().and_then(|n| plain(n / 100.)));
        if let Some(rate) = r.get_standard_rate() {
            x.some("StandardRate", hourly(&rate).filter(|n| n != "0"));
            x.el("StandardRateFormat", format(&rate));
        }
        if let Some(rate) = r.get_overtime_rate() {
            x.some("OvertimeRate", hourly(&rate).filter(|n| n != "0"));
            x.el("OvertimeRateFormat", if material { 2 } else { format(&rate) });
        }
        x.some("CostPerUse", r.get_cost_per_use().and_then(|n| plain(n * 100.)).filter(|n| n != "0"));
        x.some("CalendarUID", r.get_calendar_unique_id());
        x.open("Rates");
        for table in 0..5 {
            let Some(rows) = r.get_cost_rate_table(table) else { continue };
            for (at, row) in rows.iter().enumerate() {
                // A price ends where the next begins; the reader ends it a minute earlier.
                let until = rows.iter().nth(at + 1).and_then(|next| next.get_start_date()).or_else(|| row.get_end_date());
                let (standard, overtime, use_cost) = (row.get_standard_rate(), row.get_overtime_rate(), row.get_cost_per_use().unwrap_or(0.));
                // One row for all time (1984 to 2049, the file's "no date") is no table: A's is the resource's own rate above, and the
                // others are there when somebody filled them in.
                let always = rows.len() == 1 && row.get_start_date().is_none_or(|at| at.year() <= 1984) && row.get_end_date().is_none_or(|at| at.year() >= 2049);
                if always && (table == 0 || standard.get_amount() == 0. && overtime.get_amount() == 0. && use_cost == 0.) { continue; }
                x.open("Rate");
                x.at("RatesFrom", row.get_start_date());
                x.at("RatesTo", until);
                x.el("RateTable", table);
                x.some("StandardRate", hourly(&standard));
                x.el("StandardRateFormat", format(&standard));
                x.some("OvertimeRate", hourly(&overtime));
                x.el("OvertimeRateFormat", if material { 2 } else { format(&overtime) });
                x.some("CostPerUse", plain(use_cost * 100.));
                x.close("Rate");
            }
        }
        x.close("Rates");
        let date = |at: Option<NaiveDateTime>| at.map(|at| at.format("%Y-%m-%dT%H:%M:%S").to_string());
        for (kind, at, field) in more::resource_fields() {
            let n = at as i32;
            let value = match kind {
                Kind::Text => r.get_text_at(n).filter(|v| !v.is_empty()),
                Kind::Number => r.get_number_at(n).filter(|v| *v != 0.).and_then(plain),
                Kind::Cost => cents(r.get_cost_at(n).filter(|v| *v != 0.)),
                Kind::Date => date(r.get_date_at(n)),
                Kind::Start => date(r.get_start_at(n)),
                Kind::Finish => date(r.get_finish_at(n)),
                Kind::Duration => units.iso(r.get_duration_at(n).filter(|d| d.get_duration() != 0.)),
                Kind::Flag => r.get_flag_at(n).then(|| "1".to_owned()),
                Kind::Code => None,
            };
            let Some(value) = value else { continue };
            x.open("ExtendedAttribute");
            x.el("FieldID", field);
            x.el("Value", value);
            x.close("ExtendedAttribute");
        }
        for (field, rows) in codes {
            let Some(row) = more::resource_custom(*field).and_then(|(_, n)| r.get_outline_code_at(n as i32)).and_then(|value| code_row(rows, &value)) else { continue };
            x.open("OutlineCode");
            x.el("FieldID", field);
            x.el("ValueID", &row.id);
            x.close("OutlineCode");
        }
        x.close("Resource");
    }
    x.close("Resources");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_keeps_the_files_own_hours() {
        let units = Units { day: 600., week: 3_000., month: 12_000. };
        let iso = |n: f64, unit| units.iso(Some(Duration::get_instance(n, unit))).unwrap();
        assert_eq!([iso(1., TimeUnit::Days), iso(0.5, TimeUnit::Weeks), iso(1., TimeUnit::ElapsedDays), iso(1.505, TimeUnit::Minutes)], ["PT10H0M0S", "PT25H0M0S", "PT24H0M0S", "PT0H1M30.30S"]);
        assert_eq!(units.iso(None), None);
    }

    #[test]
    fn what_is_no_mpp_says_so_and_a_cut_one_is_no_crash() {
        assert!(project(b"plain text").unwrap_err().contains("not an .mpp"));
        let mut cut = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        cut.extend_from_slice(&[0; 600]);
        assert!(project(&cut).unwrap_err().contains("could not read this .mpp file"));
        assert_eq!(without_place("A Task has no UID (byte 812)"), "A Task has no UID");
    }
}
