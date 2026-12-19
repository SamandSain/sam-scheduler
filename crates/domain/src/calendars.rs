//! Calendar types (Global, Project, Resource) and base-calendar inheritance.
//!
//! SAM's own specification of 22.12 release's calendar classification, kept inside the
//! calendar serves the project's activities and a Resource calendar serves
//! resources. A Project or Resource calendar may be based on a Global calendar of
//! the same snapshot and then inherits every weekday and dated exception it does
//! not set itself. A calendar with no type is a legacy, unclassified calendar:
//! no type rules apply to it.
use crate::schedule::{Calendar, DatedCalendarOverride, ProjectSnapshot};
use crate::workspace::{ProjectDocument, ResourceType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CalendarType {
    Global,
    Project,
    Resource,
}
/// The name of a calendar as a person reads it. An imported calendar's ID is "Calendar <n>: <name>" (SAM's own ID,
/// kept in storage and in every file format that needs it); this is the name alone. Only a number before the colon
/// marks an imported ID, so a planner's own "Calendar for crew: night" stays whole.
pub fn display_name(id: &str) -> &str {
    ["Source calendar ", "Calendar "]
.iter()
.find_map(|prefix| id.strip_prefix(prefix))
.and_then(|rest| rest.split_once(": "))
.filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
.map_or(id, |(_, name)| name)
}

/// The calendar's name for people in one project: `display_name`, with the ID in brackets only when another calendar
/// of the project would show the same name.
pub fn display_label(input: &ProjectSnapshot, id: &str) -> String {
    let name = display_name(id);
    if input.calendars().any(|c| c.id != id && display_name(&c.id) == name) {
        format!("{name} [{id}]")
    } else {
        name.to_owned()
    }
}

impl CalendarType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::Project => "Project",
            Self::Resource => "Resource",
        }
    }
}

fn label(c: &Calendar) -> &'static str {
    c.calendar_type.map_or("Unclassified", CalendarType::label)
}

/// Shape of the type and base references of every calendar in a snapshot.
/// The only legal base is a Global calendar that has no base itself, so a chain
/// is at most one step and a cycle is impossible by construction.
pub fn validate_links(input: &ProjectSnapshot) -> Result<(), String> {
    for c in input.calendars() {
        let Some(base_id) = &c.base_calendar_id else { continue };
        let kind = c.calendar_type.ok_or_else(|| {
            format!("Calendar {:?}: a base calendar needs a calendar type (Project or Resource)", c.id)
        })?;
        if kind == CalendarType::Global {
            return Err(format!("Calendar {:?}: a Global calendar cannot have a base calendar", c.id));
        }
        if *base_id == c.id {
            return Err(format!("Calendar {:?} cannot be its own base", c.id));
        }
        let base = input
.calendar_by_id(base_id)
.ok_or_else(|| format!("Calendar {:?} is based on unknown calendar {base_id:?}", c.id))?;
        if base.calendar_type != Some(CalendarType::Global) {
            return Err(format!(
                "Calendar {:?}: base calendar {base_id:?} is {}; only a Global calendar can be a base",
                c.id,
                label(base)
));
        }
    }
    Ok(())
}

/// Which calendars each user may select. A typed Project calendar serves
/// activities only; a typed Resource calendar serves resources only; Global
/// calendars serve both. Unclassified calendars keep their earlier freedom.
pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    validate_links(&doc.input)?;
    for calendar in doc.input.calendars().filter(|calendar| !calendar.mspdi_exceptions.is_empty()) {
        crate::mspdi::recurring_days(calendar).map_err(|err| format!("Calendar {}: {err}", calendar.id))?;
    }
    for a in &doc.input.activities {
        if let Some(c) = doc.input.calendar_by_id(&a.calendar) {
            if c.calendar_type == Some(CalendarType::Resource) {
                return Err(format!(
                    "Activity {}: Resource calendar {:?} cannot be an activity calendar; choose a Global or Project calendar",
                    a.id, c.id
));
            }
        }
    }
    if doc.input.calendar.calendar_type == Some(CalendarType::Resource) {
        return Err("The default project calendar cannot be a Resource calendar".into());
    }
    // A personal calendar (rsrc_private) is a Resource calendar that at most one resource uses.
    for c in doc.input.calendars().filter(|c| c.personal) {
        if c.calendar_type != Some(CalendarType::Resource) {
            return Err(format!("Calendar {:?}: only a Resource calendar can be a personal calendar", c.id));
        }
        let users: Vec<&str> = doc.resource_directory.iter()
.filter(|r| r.calendar_id.as_deref() == Some(c.id.as_str()))
.map(|r| r.id.as_str())
.collect();
        if users.len() > 1 {
            return Err(format!(
                "Personal calendar {:?} belongs to one resource, but {} use it; give the others a shared calendar",
                c.id,
                users.join(", ")
));
        }
    }
    for r in &doc.resource_directory {
        let Some(id) = &r.calendar_id else { continue };
        if r.resource_type == ResourceType::Material {
            continue; // refused by the resource check with its own message
        }
        if let Some(c) = doc.input.calendar_by_id(id) {
            if c.calendar_type == Some(CalendarType::Project) {
                return Err(format!(
                    "Resource {}: Project calendar {id:?} cannot be a resource calendar; choose a Global or Resource calendar",
                    r.id
));
            }
        }
    }
    Ok(())
}

/// Calendars that name `id` as their base, for a friendly delete refusal.
pub fn dependents<'a>(input: &'a ProjectSnapshot, id: &str) -> Vec<&'a str> {
    input
.calendars()
.filter(|c| c.base_calendar_id.as_deref() == Some(id))
.map(|c| c.id.as_str())
.collect()
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Uses<'a> {
    pub project_default: bool,
    pub activities: Vec<&'a str>,
    pub resources: Vec<&'a str>,
    pub base_of: Vec<&'a str>,
}

/// References to the materialized calendar in one project, whether bound or local.
pub fn uses<'a>(
    input: &'a ProjectSnapshot,
    resources: &'a [crate::workspace::LocalResource],
    id: &str,
) -> Uses<'a> {
    Uses {
        project_default: input.calendar.id == id,
        activities: input.activities.iter().filter(|a| a.calendar == id).map(|a| a.id.as_str()).collect(),
        resources: resources.iter().filter(|r| r.calendar_id.as_deref() == Some(id)).map(|r| r.id.as_str()).collect(),
        base_of: dependents(input, id),
    }
}

impl ProjectSnapshot {
    /// Every calendar with its base applied, in `calendars` order. A calendar
    /// without a base is returned unchanged.
    pub fn resolved_calendars(&self) -> Result<Vec<Calendar>, String> {
        self.calendars().map(|c| self.resolved(c)).collect()
    }
    /// One calendar with its base applied.
    pub fn resolved(&self, c: &Calendar) -> Result<Calendar, String> {
        match &c.base_calendar_id {
            None => Ok(c.clone()),
            Some(base) => {
                validate_links(self)?;
                resolve(c, self.calendar_by_id(base).ok_or("Unknown base calendar")?)
            }
        }
    }
}

/// `derived` with the weekdays and dated exceptions it does not set taken from
/// `base`. A weekday is the derived calendar's own when it is a working weekday
/// or has a `weekday_intervals` entry (an empty entry is an explicit day off);
/// otherwise it follows the base. A base dated exception applies on every date
/// the derived calendar has no recognized exception of its own. The conversions
/// (hours per day/week/month/year) are always the derived calendar's own.
pub fn resolve(derived: &Calendar, base: &Calendar) -> Result<Calendar, String> {
    let own_day = |d: u32| derived.working_weekdays.contains(&d) || derived.weekday_intervals.contains_key(&d);
    let mut out = derived.clone();
    out.base_calendar_id = None;
    out.working_weekdays.clear();
    out.weekday_intervals.clear();
    for d in 1..=7u32 {
        let shifts = if own_day(d) {
            derived.weekday_intervals.get(&d).unwrap_or(&derived.work_intervals)
        } else if base.working_weekdays.contains(&d) {
            base.weekday_intervals.get(&d).unwrap_or(&base.work_intervals)
        } else {
            continue;
        };
        if !shifts.is_empty() {
            out.working_weekdays.push(d);
            out.weekday_intervals.insert(d, shifts.clone());
        }
    }
    let own: BTreeSet<String> = derived
.exceptions
.iter()
.filter_map(|v| DatedCalendarOverride::read(v).ok())
.map(|o| o.date)
.collect();
    for v in &base.exceptions {
        let item = DatedCalendarOverride::read(v)
.map_err(|_| format!("Base calendar {:?} has an unrecognized exception record", base.id))?;
        if !own.contains(&item.date) {
            out.exceptions.push(v.clone());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod display_tests {
    use super::*;

    #[test]
    fn an_imported_calendar_shows_its_name_and_keeps_its_id() {
        assert_eq!(display_name("Calendar 1001: STANDARD-5D"), "STANDARD-5D");
        assert_eq!(display_name("Source calendar 7: Night"), "Night");
        assert_eq!(display_name("Calendar for crew: night"), "Calendar for crew: night");
        assert_eq!(display_name("Standard"), "Standard");
    }
}
