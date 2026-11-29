//! Read-only "in use" lists for the resource, finance and calendar dialogs: which records of one
//! project name a calendar, a cost account, a project funding source or a financial calendar or period, and each
//! calendar's weekly working hours. Nothing here writes; every change still goes through the dialog's own reviewed
//! command. The dialog names (Calendar Used By, Calendars in Use, Cost Account in Use, Funding Source in Use,
//! Calendar Weekly Hours) come from the standard help and are to be confirmed by the interface inventory.
use sam_domain::{
    cost_accounts::{AccountAssignment, recognized_rows as account_rows},
    finance::Record,
    schedule::{Calendar, ProjectSnapshot},
    workspace::ProjectDocument,
};

/// What kind of record holds the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UseKind {
    /// The project's default calendar (`input.calendar`).
    ProjectDefault,
    /// The project record's default for new activities or new expenses.
    NewItemDefault,
    Activity,
    Resource,
    /// A calendar based on this one.
    BasedOn,
    /// A child in the same hierarchy (cost account or funding source).
    Child,
    Expense,
    /// A resource assignment's cost-account link (activity and resource).
    Assignment,
    /// The project's funding row for a source.
    Funding,
    Period,
    Spending,
    Benefit,
    BudgetSpread,
    Performance,
    /// A resource's qualification in a role.
    Qualification,
    /// A resource's primary role.
    PrimaryRole,
    /// A resource filling a role on an activity.
    RoleLink,
    /// Hours asked of a role on an activity, no resource chosen yet.
    RoleDemand,
    /// A role's dated rates.
    RoleRates,
    /// A resource's own prices, capacity, shift or calendar.
    OwnRates,
}
impl UseKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ProjectDefault => "Project default calendar",
            Self::NewItemDefault => "Project default for new items",
            Self::Activity => "Activity",
            Self::Resource => "Resource",
            Self::BasedOn => "Calendar based on it",
            Self::Child => "Child",
            Self::Expense => "Expense",
            Self::Assignment => "Resource assignment",
            Self::Funding => "Project funding",
            Self::Period => "Financial period",
            Self::Spending => "Spending plan",
            Self::Benefit => "Benefit plan",
            Self::BudgetSpread => "Budget spread",
            Self::Performance => "Stored period performance",
            Self::Qualification => "Role held by resource",
            Self::PrimaryRole => "Primary role of resource",
            Self::RoleLink => "Role filled on activity",
            Self::RoleDemand => "Role requested on activity",
            Self::RoleRates => "Role rates",
            Self::OwnRates => "Resource's own rates and settings",
        }
    }
}

/// One record that names the item, in the order the dialog lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub kind: UseKind,
    /// The referring record's own ID (activity, resource, expense, child...).
    pub id: String,
    /// A short plain description, empty when the ID says enough.
    pub detail: String,
}
impl Use {
    pub(crate) fn new(kind: UseKind, id: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { kind, id: id.into(), detail: detail.into() }
    }
    /// One line for the dialog: "Activity A1000" or "Expense E1 (activity A1000)".
    pub fn line(&self) -> String {
        match (self.id.is_empty(), self.detail.is_empty()) {
            (true, _) => format!("{}: {}", self.kind.label(), self.detail),
            (false, true) => format!("{} {}", self.kind.label(), self.id),
            (false, false) => format!("{} {} ({})", self.kind.label(), self.id, self.detail),
        }
    }
}

/// Count of uses by kind, for a one-line summary such as "3 Activity, 1 Resource".
pub fn summary(uses: &[Use]) -> String {
    let mut counts: std::collections::BTreeMap<UseKind, usize> = Default::default();
    for u in uses {
        *counts.entry(u.kind).or_default() += 1;
    }
    if counts.is_empty() {
        return "Not in use".into();
    }
    counts.into_iter().map(|(k, n)| format!("{n} × {}", k.label())).collect::<Vec<_>>().join(", ")
}

/// Everything in the project that names calendar `id` (Calendar Used By). The project default, the project record's
/// default for new activities, activities, resources and calendars based on it, in that order.
pub fn calendar(doc: &ProjectDocument, id: &str) -> Vec<Use> {
    let mut out = Vec::new();
    if doc.input.calendar.id == id {
        out.push(Use::new(UseKind::ProjectDefault, "", "the project's own default calendar"));
    }
    if doc.project_record.as_ref().and_then(|r| r.defaults.calendar_id.as_deref()) == Some(id) {
        out.push(Use::new(UseKind::NewItemDefault, "", "new activities take this calendar"));
    }
    out.extend(doc.input.activities.iter().filter(|a| a.calendar == id).map(|a| Use::new(UseKind::Activity, &a.id, "")));
    out.extend(
        doc.resource_directory
.iter()
.filter(|r| r.calendar_id.as_deref() == Some(id))
.map(|r| Use::new(UseKind::Resource, &r.id, &r.name)),
);
    out.extend(sam_domain::calendars::dependents(&doc.input, id).into_iter().map(|c| Use::new(UseKind::BasedOn, c, "")));
    out
}

/// One row of the project's calendar list with its use counts (Calendars in Use).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarUse {
    pub id: String,
    pub project_default: bool,
    pub new_activity_default: bool,
    pub activities: usize,
    pub resources: usize,
    pub based_on_it: usize,
}
impl CalendarUse {
    pub fn in_use(&self) -> bool {
        self.project_default || self.new_activity_default || self.activities + self.resources + self.based_on_it > 0
    }
}

/// Every calendar of the project, in the project's own order, with how many records name it.
pub fn calendars_in_use(doc: &ProjectDocument) -> Vec<CalendarUse> {
    doc.input
.calendars()
.map(|c| {
            let uses = calendar(doc, &c.id);
            let n = |k: UseKind| uses.iter().filter(|u| u.kind == k).count();
            CalendarUse {
                id: c.id.clone(),
                project_default: n(UseKind::ProjectDefault) > 0,
                new_activity_default: n(UseKind::NewItemDefault) > 0,
                activities: n(UseKind::Activity),
                resources: n(UseKind::Resource),
                based_on_it: n(UseKind::BasedOn),
            }
        })
.collect()
}

/// Everything in the project that names cost account `id` (Cost Account in Use): child accounts, expenses, resource
/// assignment links and the project record's default for new expenses. An unreadable account, expense or link list
/// is reported, never guessed around.
pub fn cost_account(doc: &ProjectDocument, id: &str) -> Result<Vec<Use>, String> {
    let mut out: Vec<Use> = account_rows(doc)?
.into_iter()
.filter(|a| a.parent_id.as_deref() == Some(id))
.map(|a| Use::new(UseKind::Child, a.id, a.name))
.collect();
    for e in sam_domain::expenses::recognized_rows(doc)? {
        if matches!(&e.cost_account, Some(AccountAssignment::Account { id: a }) if a == id) {
            out.push(Use::new(UseKind::Expense, e.id, format!("activity {}", e.activity_id)));
        }
    }
    for l in sam_domain::resource_cost_accounts::read(doc)?.into_iter().filter(|l| l.account_id == id) {
        out.push(Use::new(UseKind::Assignment, "", format!("resource {} on activity {}", l.resource_id, l.activity_id)));
    }
    if doc.project_record.as_ref().and_then(|r| r.defaults.cost_account_id.as_deref()) == Some(id) {
        out.push(Use::new(UseKind::NewItemDefault, "", "new expenses take this account"));
    }
    Ok(out)
}

/// The project finance records that name the finance record with `key` (Funding Source in Use and the financial
/// calendar and period checks): `source:ID` (child sources and the source's funding row), `calendar:ID` (its periods
/// and budget spreads) and `period:ID` (spending and benefit rows, budget spreads that start or end on it, and its
/// stored performance). Other keys have no references and return none.
pub fn finance_record(records: &[Record], key: &str) -> Vec<Use> {
    let mut out = Vec::new();
    if let Some(id) = key.strip_prefix("source:") {
        for r in records {
            match r {
                Record::Source { id: child, parent_id: Some(p), name, .. } if p == id => out.push(Use::new(UseKind::Child, child, name)),
                Record::Funding { source_id, amount, .. } if source_id == id => {
                    out.push(Use::new(UseKind::Funding, "", format!("{} {}", amount.amount, amount.currency)))
                }
                _ => {}
            }
        }
    } else if let Some(id) = key.strip_prefix("calendar:") {
        for r in records {
            match r {
                Record::Period { id: period, calendar_id, name, .. } if calendar_id == id => out.push(Use::new(UseKind::Period, period, name)),
                Record::BudgetSpread { scope, calendar_id, .. } if calendar_id == id => {
                    out.push(Use::new(UseKind::BudgetSpread, "", format!("scope {}", scope.key())))
                }
                _ => {}
            }
        }
    } else if let Some(id) = key.strip_prefix("period:") {
        for r in records {
            match r {
                Record::Spending { id: row, period_id: Some(p), date, .. } if p == id => out.push(Use::new(UseKind::Spending, row, date)),
                Record::Benefit { id: row, period_id: Some(p), date, .. } if p == id => out.push(Use::new(UseKind::Benefit, row, date)),
                Record::BudgetSpread { scope, first_period, last_period, .. } if first_period == id || last_period == id => {
                    out.push(Use::new(UseKind::BudgetSpread, "", format!("scope {}", scope.key())))
                }
                Record::PeriodPerformance { period_id, data_date, .. } if period_id == id => {
                    out.push(Use::new(UseKind::Performance, "", format!("data date {data_date}")))
                }
                _ => {}
            }
        }
    }
    out
}

/// Working minutes on each ISO weekday (index 0 is Monday) after the base calendar is applied, and their sum
/// (Calendar Weekly Hours). Dated overrides are not counted: this is the standard week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeeklyHours {
    pub minutes: [u32; 7],
}
impl WeeklyHours {
    pub fn total_minutes(&self) -> u32 {
        self.minutes.iter().sum()
    }
}

/// Parse "HH:MM" (00:00 to 24:00) to minutes after midnight.
fn clock(text: &str) -> Result<u32, String> {
    let (h, m) = text.split_once(':').ok_or_else(|| format!("Time {text:?}: use HH:MM"))?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| format!("Time {text:?}: use HH:MM"))?, m.parse().map_err(|_| format!("Time {text:?}: use HH:MM"))?);
    if h > 24 || m > 59 || (h == 24 && m > 0) || text.len() != 5 {
        return Err(format!("Time {text:?}: use HH:MM from 00:00 to 24:00"));
    }
    Ok(h * 60 + m)
}

/// The standard week of `calendar` within `input` (its base applied). A shift that does not finish after it starts
/// is refused rather than counted, so a draft with an unfinished shift shows the problem instead of a wrong total.
pub fn weekly_hours(input: &ProjectSnapshot, calendar: &Calendar) -> Result<WeeklyHours, String> {
    let resolved = input.resolved(calendar)?;
    let mut minutes = [0u32; 7];
    for day in 1..=7u32 {
        if !resolved.working_weekdays.contains(&day) {
            continue;
        }
        let shifts = resolved.weekday_intervals.get(&day).unwrap_or(&resolved.work_intervals);
        for [start, finish] in shifts {
            let (s, f) = (clock(start)?, clock(finish)?);
            if f <= s {
                return Err(format!("Shift {start}-{finish} does not finish after it starts"));
            }
            minutes[day as usize - 1] += f - s;
        }
    }
    Ok(WeeklyHours { minutes })
}

/// Minutes as hours for display: "40", "37.5" or "7.25".
pub fn hours_text(minutes: u32) -> String {
    let whole = minutes / 60;
    match minutes % 60 {
        0 => whole.to_string(),
        part => {
            let text = format!("{:.2}", f64::from(whole) + f64::from(part) / 60.0);
            text.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    }
}
