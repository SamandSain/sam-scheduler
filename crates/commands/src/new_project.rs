//! Stage the native project created by the wizard and command line.
use crate::{Session, new_document, project_record};
use sam_domain::{new_project::Request, workspace::ProjectState};

pub fn state(request: &Request) -> Result<ProjectState, String> {
    if request.planned_start != request.confirmed_start {
        return Err("Confirm the displayed Planned Start before reviewing the project.".into());
    }
    let mut document = new_document(&request.id, &request.name, &request.planned_start)?;
    if sam_lang::spoken() == "fa" { document.input.calendar = iranian_calendar(&request.planned_start); }
    let mut details = project_record::Details::of(&document);
    details.must_finish_by = request.must_finish_by.clone();
    details.record.default_rate_type = (request.rate_type != 1).then_some(request.rate_type);
    if let Some(manager) = &request.manager {
        details.record.responsible_managers.insert("project".into(), manager.clone());
    }
    project_record::apply(&mut document, details)?;
    Ok(Session::new(document)?.state().clone())
}

/// The calendar a project begins with when SAM speaks Persian: Saturday to Wednesday eight hours, Thursday until noon (the 44 hours of
/// Iran's labour law), Friday off, and the public holidays that stand on a fixed day of the Persian year, for ten years from the
/// project's start. The religious holidays follow the moon and are announced each year: the planner adds them.
pub fn iranian_calendar(start: &str) -> sam_domain::schedule::Calendar {
    use chrono::NaiveDate;
    use sam_domain::{persian, schedule::DatedCalendarOverride, work_time::Hours};
    // Nowruz (four days), Islamic Republic Day, Nature Day, 14 and 15 Khordad, 22 Bahman, the day oil became the nation's.
    const FIXED: [(u32, u32); 10] = [(1, 1), (1, 2), (1, 3), (1, 4), (1, 12), (1, 13), (3, 14), (3, 15), (11, 22), (12, 29)];
    let year = start.get(..10).and_then(|d| d.parse::<NaiveDate>().ok()).and_then(persian::of).map_or(1405, |(year, _, _)| year);
    let day: Vec<[String; 2]> = [["08:00", "12:00"], ["13:00", "17:00"]].map(|shift| shift.map(str::to_owned)).to_vec();
    let exceptions = (year..year + 10).flat_map(|y| FIXED.iter().filter_map(move |&(m, d)| persian::day(y, m, d)))
.filter_map(|date| serde_json::to_value(DatedCalendarOverride::new(date.to_string(), Vec::new())).ok()).collect();
    sam_domain::schedule::Calendar {
        id: "IRAN-44H".into(), working_weekdays: vec![1, 2, 3, 4, 6, 7], weekday_intervals: [(4, day[..1].to_vec())].into(), work_intervals: day, exceptions,
        hours_per_day: Hours::from_whole(8), hours_per_week: Hours::from_whole(44), hours_per_month: Hours::from_whole(190), hours_per_year: Hours::from_whole(2288),
        calendar_type: None, base_calendar_id: None, personal: false, mspdi_exceptions: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_begun_in_persian_has_the_iranian_week_and_holidays() {
        let request = Request { id: "IR".into(), name: "پروژه".into(), planned_start: "2027-03-14 08:00".into(), confirmed_start: "2027-03-14 08:00".into(), must_finish_by: None, placement: None, manager: None, rate_type: 1 };
        assert_eq!(state(&request).unwrap().document.input.calendar.id, "STANDARD-5D");
        sam_lang::speak("fa");
        let made = state(&request);
        sam_lang::speak("en");
        let mut session = Session::new(made.unwrap().document).unwrap();
        assert_eq!(session.document().input.calendar.id, "IRAN-44H");
        // Sunday 23 Esfand 1405, 60 hours: 8 h on Sunday to Wednesday, 4 h on Thursday, none on Friday, and 29 Esfand (Saturday), 1 to 4
        // Farvardin (Sunday to Wednesday) closed: 36 h by Thursday 27 Esfand, 4 h on Thursday 5 Farvardin, 8 h on Saturday, Sunday and 4 of Monday.
        session.execute(serde_json::from_value(serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": "A", "name": "الف", "wbs": "ROOT", "duration_hours": 60})).unwrap()).unwrap();
        session.schedule().unwrap();
        assert_eq!(session.scheduled_finish().map(|t| t[..10].to_owned()).as_deref(), Some("2027-03-29"));
    }
}
