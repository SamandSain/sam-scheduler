//! Named table layouts and Global Change specifications scoped to a planner or everyone.
use crate::{global_change::Rule, layouts::FilterOperator, page_setup::{PageSetup, Part}, plf::check_name};
use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Projects,
    Wbs,
    Assignments,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    Id, Name, Eps, PlannedStart, DataDate, MustFinishBy, Parent, Activity, Resource, PlannedUnits, RemainingUnits,
    ProjectCount, AddedBy, DateAdded, EpsId, EpsName, Wbs,
    /// that SAM holds data for.
    Status, Manager, Start, Finish, ActivityName, ActualUnits,
    /// column per project code type (the code type's name; the cell shows the project's code value).
    CheckoutStatus, LevelingPriority,
    ResourceName, Role,
    /// The Projects window's Total Activities: the number of activities in the project (the standard Number of Activities group).
    TotalActivities,
    /// The WBS window's Est Weight (PROJWBS.est_wt): the element's top-down estimation weight, 1 unless one was set
    ///. Top Down Estimation spreads a parent's units over its child elements by it.
    EstWeight,
    Code(CodeName),
}

/// A project code type's name as a Copy column key. Names are interned (kept for the life of the process; a
/// workspace has a handful of code types), so `Column` stays `Copy` and `Ord`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodeName(&'static str);

impl CodeName {
    pub fn new(name: &str) -> Self {
        use std::sync::{Mutex, OnceLock};
        static NAMES: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
        let mut names = NAMES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = names.get(name) { return Self(known); }
        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.insert(leaked);
        Self(leaked)
    }
    pub fn as_str(self) -> &'static str { self.0 }
}

impl Serialize for CodeName {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> { serializer.serialize_str(self.0) }
}

impl<'de> Deserialize<'de> for CodeName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::new(&String::deserialize(deserializer)?))
    }
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            Self::Projects => "Projects", Self::Wbs => "WBS", Self::Assignments => "Resource Assignments",
        }
    }
    /// Every column the view offers.
    pub fn columns(self) -> &'static [Column] {
        use Column::*;
        match self {
            Self::Projects => &[Id, Name, Eps, Status, Manager, PlannedStart, Start, Finish, DataDate, MustFinishBy, CheckoutStatus, LevelingPriority, TotalActivities, ProjectCount],
            Self::Wbs => &[Id, Name, Parent, Manager, Start, Finish, EstWeight],
            Self::Assignments => &[Activity, ActivityName, Resource, ResourceName, Role, Start, Finish, PlannedUnits, ActualUnits, RemainingUnits, Wbs],
        }
    }
    /// The columns of the Standard layout (unchanged since U3, so saved layouts and their tests keep their meaning).
    pub fn standard_columns(self) -> &'static [Column] {
        use Column::*;
        match self {
            Self::Projects => &[Id, Name, Eps, PlannedStart, DataDate, MustFinishBy],
            Self::Wbs => &[Id, Name, Parent],
            Self::Assignments => &[Activity, Resource, PlannedUnits, RemainingUnits, Wbs],
        }
    }
    /// A column the view can hold: one of its own, or a project code column in the Projects window.
    pub fn offers(self, column: Column) -> bool {
        self.columns().contains(&column) || (self == Self::Projects && column.is_code())
    }
    pub const ALL: [View; 3] = [View::Projects, View::Wbs, View::Assignments];
}

impl Column {
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "ID", Self::Name => "Name", Self::Eps => "EPS", Self::Parent => "Parent WBS",
            Self::PlannedStart => "Planned Start", Self::DataDate => "Data Date", Self::MustFinishBy => "Must Finish By",
            Self::Activity => "Activity", Self::Resource => "Resource", Self::Wbs => "WBS",
            Self::PlannedUnits => "Planned Units (h)", Self::RemainingUnits => "Remaining Units (h)",
            Self::ProjectCount => "Project Count", Self::AddedBy => "Added By",
            Self::DateAdded => "Date Added", Self::EpsId => "EPS ID", Self::EpsName => "EPS Name",
            Self::Status => "Status", Self::Manager => "Responsible Manager", Self::Start => "Start",
            Self::Finish => "Finish", Self::ActivityName => "Activity Name", Self::ActualUnits => "Actual Units (h)",
            Self::CheckoutStatus => "Check-out Status", Self::LevelingPriority => "Project Leveling Priority",
            Self::ResourceName => "Resource Name", Self::Role => "Role",
            Self::TotalActivities => "Total Activities",
            Self::EstWeight => "Est Weight",
            Self::Code(name) => name.as_str(),
        }
    }
    /// Columns whose values are hours, summed in group headings and compared as numbers.
    /// Project Leveling Priority is a number: it sorts and groups as one (2 before 10).
    pub fn is_number(self) -> bool { matches!(self, Self::LevelingPriority | Self::TotalActivities | Self::EstWeight) }
    /// The Projects window's project code columns are offered for every code type the workspace's projects have.
    pub fn is_code(self) -> bool { matches!(self, Self::Code(_)) }
    pub fn is_units(self) -> bool {
        matches!(self, Self::PlannedUnits | Self::RemainingUnits | Self::ActualUnits)
    }
}

/// One further sort key after `Layout::sort`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortKey {
    pub column: Column,
    #[serde(default)]
    pub descending: bool,
}

/// The most sort keys a table layout keeps (the standard Group and Sort lists several; SAM's choice, unverified).
pub const MAX_SORT_KEYS: usize = 8;

pub const PROJECT_FILTER_FIELDS: [Column; 4] = [Column::AddedBy, Column::DateAdded, Column::EpsId, Column::EpsName];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectCreation {
    pub added_by: Option<String>,
    #[serde(with = "creation_date_option")]
    pub date_added: Option<NaiveDateTime>,
}

mod creation_date_option {
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(date: &Option<NaiveDateTime>, serializer: S) -> Result<S::Ok, S::Error> {
        date.map(|date| date.format("%Y-%m-%dT%H:%M:%S%.f").to_string()).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<NaiveDateTime>, D::Error> {
        Option::<String>::deserialize(deserializer)?.map(|date| {
            NaiveDateTime::parse_from_str(&date, "%Y-%m-%dT%H:%M:%S%.f").map_err(serde::de::Error::custom)
        }).transpose()
    }
}

impl ProjectCreation {
    pub fn from_source(user: Option<&str>, date: Option<&str>) -> Self {
        let added_by = user.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let date_added = date.and_then(|s| {
            ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"]
.iter().find_map(|format| NaiveDateTime::parse_from_str(s.trim(), format).ok())
.or_else(|| chrono::DateTime::parse_from_rfc3339(s.trim()).ok().map(|date| date.naive_local()))
.or_else(|| civil_date(s.trim()).and_then(|date| date.and_hms_opt(0, 0, 0)))
        });
        Self { added_by, date_added }
    }
}

fn civil_date(input: &str) -> Option<NaiveDate> {
    (input.len() == 10).then(|| NaiveDate::parse_from_str(input, "%Y-%m-%d").ok()).flatten()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFilter {
    pub field: Column,
    pub operator: FilterOperator,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub high_value: String,
}

impl ProjectFilter {
    pub fn operators(field: Column) -> Vec<FilterOperator> {
        use crate::layouts::ColumnKind;
        FilterOperator::offered_for(if field == Column::DateAdded { ColumnKind::Date } else { ColumnKind::Text })
    }

    fn validate(&self) -> Result<(), String> {
        if !PROJECT_FILTER_FIELDS.contains(&self.field) || !Self::operators(self.field).contains(&self.operator) {
            return Err("Choose a supported Projects filter field and operator.".into());
        }
        if [&self.value, &self.high_value].iter().any(|v| v.len() > 256 || v.chars().any(char::is_control))
            || (self.operator.takes_value() && self.value.trim().is_empty())
            || (!self.operator.takes_value() && !self.value.is_empty())
            || (!self.operator.takes_high_value() && !self.high_value.is_empty())
        {
            return Err("Supply only the values required by the Projects filter operator.".into());
        }
        if self.field == Column::DateAdded && self.operator.takes_value() {
            let low = civil_date(&self.value).ok_or("Use YYYY-MM-DD for Date Added.")?;
            if self.operator.takes_high_value() && civil_date(&self.high_value).is_none_or(|high| high < low) {
                return Err("Enter a Date Added end date on or after the start date.".into());
            }
        }
        Ok(())
    }

    pub fn matches(&self, creation: &ProjectCreation, eps_id: Option<&str>, eps_name: Option<&str>) -> bool {
        use FilterOperator::*;
        if self.field == Column::DateAdded {
            let date = creation.date_added.map(|date| date.date());
            return match (self.operator, date) {
                (IsBlank, _) => date.is_none(),
                (IsNotBlank, _) => date.is_some(),
                (op, Some(date)) => civil_date(&self.value).is_some_and(|low| match op {
                    Equals => date == low,
                    NotEquals => date != low,
                    LessThan => date < low,
                    LessOrEqual => date <= low,
                    GreaterThan => date > low,
                    GreaterOrEqual => date >= low,
                    IsBetween => date >= low && civil_date(&self.high_value).is_some_and(|high| date <= high),
                    IsNotBetween => civil_date(&self.high_value).is_some_and(|high| date < low || date > high),
                    _ => false,
                }),
                _ => false,
            };
        }
        let value = match self.field {
            Column::AddedBy => creation.added_by.as_deref(),
            Column::EpsId => eps_id,
            Column::EpsName => eps_name,
            _ => return false,
        };
        crate::layouts::FilterRule::new(crate::layouts::ActivityColumn::Name, self.operator, self.value.as_str()).matches(value)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub columns: Vec<Column>,
    pub sort: Option<Column>,
    pub descending: bool,
    /// Further sort keys, applied in order after `sort`. Older layouts omit them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort_then: Vec<SortKey>,
    pub group: Option<Column>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_then: Vec<Column>,
    #[serde(default)]
    pub group_totals: bool,
    #[serde(default)]
    pub grand_totals: bool,
    pub filter_column: Option<Column>,
    pub filter: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_filters: BTreeMap<String, ProjectFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_project_filter: Option<String>,
    pub page: PageSetup,
    /// The Projects window's bar chart (View > Bars, its Options... and View > Time Scale, which the standard behaviour opens with no
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<crate::projects_chart::ProjectsChart>,
}

impl Layout {
    pub fn standard(view: View) -> Self {
        let page = PageSetup { part: Part::TableOnly, ..PageSetup::default() };
        Self {
            columns: view.standard_columns().to_vec(),
            sort: None, descending: false, sort_then: Vec::new(), group: None, group_then: Vec::new(), group_totals: true,
            grand_totals: false, filter_column: None, filter: String::new(), project_filters: BTreeMap::new(),
            active_project_filter: None, page, chart: None,
        }
    }

    /// The window's layout when none is saved: The 25.12 release's default Projects layout (Project ID, Project Name, Total
    /// so they cannot differ. (the standard fourth default column, Strategic Priority, is not a planner column yet.)
    pub fn window_default(view: View) -> Self {
        let mut layout = Self::standard(view);
        if view == View::Projects {
            layout.columns = vec![Column::Id, Column::Name, Column::TotalActivities];
            layout.group = Some(Column::Eps);
            layout.page = PageSetup::default();
        }
        layout
    }

    pub fn groups(&self) -> impl Iterator<Item = Column> + '_ {
        self.group.iter().chain(&self.group_then).copied()
    }

    /// Every sort key in order: `sort` with `descending`, then `sort_then`.
    pub fn sort_keys(&self) -> impl Iterator<Item = SortKey> + '_ {
        self.sort.map(|column| SortKey { column, descending: self.descending }).into_iter().chain(self.sort_then.iter().copied())
    }

    pub fn validate(&self, view: View) -> Result<(), String> {
        let unique: BTreeSet<_> = self.columns.iter().collect();
        if self.columns.is_empty() || unique.len() != self.columns.len()
            || self.columns.iter().any(|column| !view.offers(*column))
            || self.sort_keys().map(|key| key.column).chain(self.filter_column.iter().copied()).chain(self.groups())
.any(|column| column == Column::ProjectCount || !view.offers(column))
        {
            return Err(format!("Choose distinct columns available in {}.", view.label()));
        }
        let groups: BTreeSet<_> = self.groups().collect();
        if groups.len() != self.groups().count() || groups.len() > crate::layouts::MAX_GROUP_LEVELS
            || (!self.group_then.is_empty() && self.group.is_none())
        {
            return Err(format!("Choose distinct {} grouping levels after Group By.", view.label()));
        }
        let sorts: BTreeSet<_> = self.sort_keys().map(|key| key.column).collect();
        if sorts.len() != self.sort_keys().count() || sorts.len() > MAX_SORT_KEYS
            || (!self.sort_then.is_empty() && self.sort.is_none())
        {
            return Err(format!("Choose up to {MAX_SORT_KEYS} distinct sort columns, the first in Sort By."));
        }
        if (!self.project_filters.is_empty() || self.active_project_filter.is_some()) && view != View::Projects {
            return Err("These filters apply to Projects.".into());
        }
        if self.project_filters.len() > crate::layouts::MAX_FILTERS
            || self.active_project_filter.as_ref().is_some_and(|name| !self.project_filters.contains_key(name))
        {
            return Err("Choose a defined Projects filter and keep at most 16 definitions.".into());
        }
        for (name, filter) in &self.project_filters {
            check_name(name)?;
            filter.validate()?;
        }
        if self.filter.len() > 256 || self.filter.chars().any(char::is_control) {
            return Err("The filter must be at most 256 bytes and contain no control characters.".into());
        }
        if self.page.part != Part::TableOnly {
            return Err("This layout prints a table.".into());
        }
        if let Some(chart) = &self.chart {
            if view != View::Projects {
                return Err("Only the Projects window keeps its own bar chart here.".into());
            }
            chart.validate()?;
        }
        self.page.validate()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope { CurrentUser, Everyone }

impl Scope {
    pub fn label(self) -> &'static str {
        match self { Self::CurrentUser => "Current User", Self::Everyone => "All Users" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub scope: Scope,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecificationPin {
    pub selection: Selection,
    pub expected_revision: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Book {
    pub revision: i64,
    pub layouts: BTreeMap<View, BTreeMap<String, Layout>>,
    pub rules: BTreeMap<String, Rule>,
    pub defaults: BTreeMap<View, Selection>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub personal: Book,
    pub everyone: Book,
}

impl Listing {
    pub fn book(&self, scope: Scope) -> &Book {
        match scope { Scope::CurrentUser => &self.personal, Scope::Everyone => &self.everyone }
    }

    pub fn layout(&self, view: View, selection: &Selection) -> Option<&Layout> {
        self.book(selection.scope).layouts.get(&view)?.get(&selection.name)
    }

    pub fn rule(&self, id: &str) -> Option<&Rule> {
        let key = id.to_ascii_lowercase();
        self.personal.rules.get(&key).or_else(|| self.everyone.rules.get(&key))
    }

    pub fn scoped_rule(&self, selection: &Selection) -> Option<&Rule> {
        self.book(selection.scope).rules.get(&selection.name.to_ascii_lowercase())
    }

    pub fn check_specifications(&self, pins: &[(&SpecificationPin, &Rule)]) -> Result<(), String> {
        for (pin, rule) in pins {
            if self.book(pin.selection.scope).revision != pin.expected_revision
                || self.scoped_rule(&pin.selection) != Some(*rule)
            {
                return Err("The saved Global Change specification changed. Read the rules and preview again.".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub scope: Scope,
    pub expected_revision: i64,
    pub change: Change,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    SaveLayout { view: View, name: String, layout: Layout, replace: bool },
    CopyLayout { view: View, from: Selection, name: String },
    RenameLayout { view: View, from: String, name: String },
    DeleteLayout { view: View, name: String },
    SetDefault { view: View, selection: Option<Selection> },
    SaveRules { rules: Vec<Rule>, replace: bool },
    CopyRule { from: Selection, id: String },
    DeleteRule { id: String },
}

impl Change {
    pub fn global_privilege(&self) -> &'static str {
        match self {
            Self::SaveRules { .. } | Self::CopyRule { .. } | Self::DeleteRule { .. } => "edit_global_change_specifications",
            _ => "edit_global_layouts",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub scope: Scope,
    pub lines: Vec<String>,
    pub after: Book,
    pub preview_sha256: String,
}

fn save_layout(book: &mut Book, view: View, name: &str, layout: &Layout, replace: bool) -> Result<(), String> {
    check_name(name)?;
    layout.validate(view)?;
    let layouts = book.layouts.entry(view).or_default();
    if layouts.contains_key(name) != replace {
        return Err("Choose a new name or explicitly save changes to an existing layout.".into());
    }
    if layouts.len() >= crate::plf::MAX_LAYOUTS && !replace {
        return Err("This window has reached its saved-layout limit for that scope.".into());
    }
    layouts.insert(name.into(), layout.clone());
    Ok(())
}

fn layout_review_lines(view: View, name: &str, layout: &Layout) -> Vec<String> {
    let mut lines = vec![format!("Save {name} in {}", view.label())];
    lines.push(format!("Columns · {}", layout.columns.iter().map(|column| column.label()).collect::<Vec<_>>().join(", ")));
    let groups = layout.groups().map(Column::label).collect::<Vec<_>>();
    if !groups.is_empty() { lines.push(format!("Group By · {}", groups.join(" → "))); }
    let sorts = layout.sort_keys()
.map(|key| format!("{}{}", key.column.label(), if key.descending { " (descending)" } else { "" }))
.collect::<Vec<_>>();
    if !sorts.is_empty() { lines.push(format!("Sort By · {}", sorts.join(", "))); }
    if view == View::Projects {
        for (name, filter) in &layout.project_filters {
            let active = if layout.active_project_filter.as_ref() == Some(name) { " (applied)" } else { "" };
            let predicate = [filter.field.label(), filter.operator.label(), &filter.value, &filter.high_value]
.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ");
            lines.push(format!("{name}{active} · {predicate}"));
        }
    }
    lines
}

fn save_rules(book: &mut Book, rules: &[Rule], replace: bool) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    if rules.is_empty() || rules.len() > crate::global_change::MAX_RULES {
        return Err("Supply a bounded, nonempty set of specifications.".into());
    }
    for rule in rules {
        rule.validate()?;
        let key = rule.id.to_ascii_lowercase();
        if !seen.insert(key.clone()) || (!replace && book.rules.contains_key(&key)) {
            return Err(format!("Specification {} is already present.", rule.id));
        }
        book.rules.insert(key, rule.clone());
    }
    if book.rules.len() > crate::global_change::MAX_RULES {
        return Err("This scope has reached its saved-specification limit.".into());
    }
    Ok(rules.iter().map(|rule| format!("Save specification {} · {}", rule.id, rule.name)).collect())
}

pub fn preview(listing: &Listing, actor: &str, can_publish: bool, request: &Request) -> Result<Preview, String> {
    if request.scope == Scope::Everyone && !can_publish {
        return Err("You do not have the privilege to change specifications or layouts for all users.".into());
    }
    let before = listing.book(request.scope);
    if request.expected_revision != before.revision {
        return Err(format!("Expected scope revision {}, current revision {}.", request.expected_revision, before.revision));
    }
    let mut after = before.clone();
    let lines = match &request.change {
        Change::SaveLayout { view, name, layout, replace } => {
            save_layout(&mut after, *view, name, layout, *replace)?;
            layout_review_lines(*view, name, layout)
        }
        Change::CopyLayout { view, from, name } => {
            let layout = listing.layout(*view, from).ok_or("The source layout is missing.")?;
            save_layout(&mut after, *view, name, layout, false)?;
            vec![format!("Copy {} from {} to {name} in {}", from.name, from.scope.label(), view.label())]
        }
        Change::RenameLayout { view, from, name } => {
            let layout = after.layouts.entry(*view).or_default().remove(from).ok_or("The layout is missing.")?;
            if from == name { return Err("Choose a different name.".into()); }
            save_layout(&mut after, *view, name, &layout, false)?;
            if let Some(selection) = after.defaults.get_mut(view).filter(|s| s.scope == request.scope && s.name == *from) {
                selection.name = name.clone();
            }
            vec![format!("Rename {from} to {name} in {}", view.label())]
        }
        Change::DeleteLayout { view, name } => {
            after.layouts.entry(*view).or_default().remove(name).ok_or("The layout is missing.")?;
            if after.defaults.get(view).is_some_and(|s| s.scope == request.scope && s.name == *name) {
                after.defaults.remove(view);
            }
            vec![format!("Delete {name} in {}", view.label())]
        }
        Change::SetDefault { view, selection } => {
            if request.scope != Scope::CurrentUser {
                return Err("Startup layouts are defined per user.".into());
            }
            match selection {
                Some(selection) => {
                    listing.layout(*view, selection).ok_or("The selected layout is missing.")?;
                    after.defaults.insert(*view, selection.clone());
                    vec![format!("Open {} by default in {}", selection.name, view.label())]
                }
                None => {
                    after.defaults.remove(view);
                    vec![format!("Restore the standard startup layout in {}", view.label())]
                }
            }
        }
        Change::SaveRules { rules, replace } => save_rules(&mut after, rules, *replace)?,
        Change::CopyRule { from, id } => {
            let mut rule = listing.book(from.scope).rules.get(&from.name.to_ascii_lowercase())
.ok_or("The source specification is missing.")?.clone();
            rule.id = id.clone();
            save_rules(&mut after, &[rule], false)?
        }
        Change::DeleteRule { id } => {
            after.rules.remove(&id.to_ascii_lowercase()).ok_or("The specification is missing.")?;
            vec![format!("Delete specification {id}")]
        }
    };
    if after == *before { return Err("There are no changes to save.".into()); }
    after.revision = before.revision.checked_add(1).ok_or("Scope revision limit reached.")?;
    let mut input = serde_json::to_value(("sam-planner-profiles-v1", actor, listing, request, &after, &lines))
.map_err(|e| e.to_string())?;
    input.sort_all_objects();
    let preview_sha256 = crate::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?);
    Ok(Preview { scope: request.scope, lines, after, preview_sha256 })
}

#[cfg(test)]
mod negative_filter_tests {
    use super::*;

    #[test]
    fn projects_filters_offer_is_not_between_and_does_not_contain() {
        let added = |d: &str| ProjectCreation {
            added_by: Some("Alice".into()),
            date_added: Some(NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap().and_hms_opt(9, 0, 0).unwrap()),
        };
        let between = ProjectFilter {
            field: Column::DateAdded,
            operator: FilterOperator::IsNotBetween,
            value: "2026-10-01".into(),
            high_value: "2026-10-31".into(),
        };
        assert!(between.validate().is_ok());
        assert!(between.matches(&added("2026-11-02"), None, None));
        assert!(!between.matches(&added("2026-10-31"), None, None));
        assert!(!between.matches(&ProjectCreation { added_by: None, date_added: None }, None, None));
        let text = ProjectFilter {
            field: Column::AddedBy,
            operator: FilterOperator::DoesNotContain,
            value: "ali".into(),
            high_value: String::new(),
        };
        assert!(text.validate().is_ok());
        assert!(!text.matches(&added("2026-10-01"), None, None));
        let stray = ProjectFilter { high_value: "x".into(), ..text };
        assert!(stray.validate().is_err());
    }
}

#[cfg(test)]
mod table_layout_tests {
    use super::*;

    #[test]
    fn every_view_takes_group_levels_and_sort_keys() {
        let mut wbs = Layout::standard(View::Wbs);
        wbs.columns.extend([Column::Manager, Column::Start, Column::Finish]);
        wbs.group = Some(Column::Manager);
        wbs.group_then = vec![Column::Parent];
        wbs.sort = Some(Column::Start);
        wbs.sort_then = vec![SortKey { column: Column::Finish, descending: true }];
        assert!(wbs.validate(View::Wbs).is_ok());
        let keys: Vec<_> = wbs.sort_keys().collect();
        assert_eq!(keys, vec![SortKey { column: Column::Start, descending: false }, SortKey { column: Column::Finish, descending: true }]);
        let mut assignments = Layout::standard(View::Assignments);
        assignments.group = Some(Column::Resource);
        assignments.group_then = vec![Column::Wbs];
        assert!(assignments.validate(View::Assignments).is_ok());
    }

    #[test]
    fn repeated_or_headless_sort_keys_and_foreign_columns_are_refused() {
        let mut layout = Layout::standard(View::Projects);
        layout.sort_then = vec![SortKey { column: Column::Name, descending: false }];
        assert!(layout.validate(View::Projects).is_err(), "a further key needs Sort By");
        layout.sort = Some(Column::Name);
        assert!(layout.validate(View::Projects).is_err(), "the same column twice");
        layout.sort_then = vec![SortKey { column: Column::Status, descending: false }];
        assert!(layout.validate(View::Projects).is_ok());
        let mut wbs = Layout::standard(View::Wbs);
        wbs.group = Some(Column::Status);
        assert!(wbs.validate(View::Wbs).is_err(), "SAM keeps no WBS status");
    }

    #[test]
    fn a_layout_saved_before_sort_keys_reads_unchanged() {
        let old = serde_json::json!({
            "columns": ["id", "name"], "sort": "name", "descending": true, "group": null,
            "filter_column": null, "filter": "", "page": PageSetup { part: Part::TableOnly, ..PageSetup::default() },
        });
        let layout: Layout = serde_json::from_value(old).unwrap();
        assert!(layout.sort_then.is_empty());
        assert!(serde_json::to_value(&layout).unwrap().get("sort_then").is_none());
    }
}
