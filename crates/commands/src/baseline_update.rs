//! Differences between the frozen baseline and the exact reviewed candidate.
use crate::{
    Session,
    baseline_match::{Match, Matcher},
};
use sam_domain::{
    baselines::{BaselineContent, BaselineSlot, MatchMode},
    layouts::{ActivityColumn, ActivityLayout, FilterCombine, NamedFilter},
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdatePreview {
    pub baseline_id: String,
    pub sections: BTreeMap<String, Vec<Difference>>,
    pub reassigned_slots: Vec<BaselineSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Membership>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub scope: ActivityScope,
    pub add_new: bool,
    pub delete_missing: bool,
    pub update_existing: bool,
    pub relationships: bool,
    pub assignments: bool,
    #[serde(default, skip_serializing_if = "MatchMode::is_default")]
    pub match_mode: MatchMode,
    /// UI-05 data types for matched activities (SAM's own specification from the standard help topic "Update Baseline
    /// before these fields existed updates everything as it did. `relationships` and `assignments` above are the
    /// relationship and resource data types. Name, type, duration type, percent complete type, status, calendar,
    /// physical % and auto compute actuals.
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub general: bool,
    /// Durations, actual, expected, resume and external dates, and the planned finish. The frozen project envelope
    /// (planned start, data date) keeps the baseline's own values, as the reviewed update always has.
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub dates: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub constraints: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub wbs: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub codes: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub udfs: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub notebooks: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub steps: bool,
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub expenses: bool,
}

fn on() -> bool {
    true
}

fn is_on(value: &bool) -> bool {
    *value
}

impl Default for Options {
    /// Every option on, all activities: the choices the dialog opens with.
    fn default() -> Self {
        Self {
            scope: ActivityScope::All,
            add_new: true,
            delete_missing: true,
            update_existing: true,
            relationships: true,
            assignments: true,
            match_mode: MatchMode::default(),
            general: true,
            dates: true,
            constraints: true,
            wbs: true,
            codes: true,
            udfs: true,
            notebooks: true,
            steps: true,
            expenses: true,
        }
    }
}

impl Options {
    /// The data types with SAM's labels, for a dialog (relationships and resource assignments included).
    pub fn data_types_mut(&mut self) -> [(&'static str, &mut bool); 11] {
        [
            ("General activity data (name, type, status, calendar)", &mut self.general),
            ("Durations and dates", &mut self.dates),
            ("Constraints", &mut self.constraints),
            ("WBS assignment", &mut self.wbs),
            ("Relationships", &mut self.relationships),
            ("Resource assignments", &mut self.assignments),
            ("Activity code assignments", &mut self.codes),
            ("Activity user field values", &mut self.udfs),
            ("Notebooks", &mut self.notebooks),
            ("Steps", &mut self.steps),
            ("Expenses", &mut self.expenses),
        ]
    }

    /// True when every activity field is taken, so a matched activity is replaced whole as before.
    fn whole_activity(&self) -> bool {
        self.general && self.dates && self.constraints && self.wbs
    }

    fn any_data_type(&self) -> bool {
        let mut copy = self.clone();
        copy.data_types_mut().iter().any(|(_, on)| **on)
    }
}

/// Copy the chosen data types of `from` onto `target`; everything else on `target` keeps its bytes.
fn apply(target: &mut sam_domain::schedule::Activity, from: &sam_domain::schedule::Activity, o: &Options) {
    if o.general {
        target.activity_type.clone_from(&from.activity_type);
        target.duration_type.clone_from(&from.duration_type);
        target.percent_complete_type.clone_from(&from.percent_complete_type);
        target.status.clone_from(&from.status);
        target.calendar.clone_from(&from.calendar);
        target.physical_percent_complete.clone_from(&from.physical_percent_complete);
        target.auto_compute_actuals = from.auto_compute_actuals;
        target.leveling_priority = from.leveling_priority;
    }
    if o.dates {
        target.duration_hours = from.duration_hours;
        target.remaining_duration_hours = from.remaining_duration_hours;
        target.actual_start.clone_from(&from.actual_start);
        target.actual_finish.clone_from(&from.actual_finish);
        target.expected_finish.clone_from(&from.expected_finish);
        target.resume_date.clone_from(&from.resume_date);
        target.external_early_start.clone_from(&from.external_early_start);
        target.external_late_finish.clone_from(&from.external_late_finish);
    }
    if o.constraints {
        target.constraints.clone_from(&from.constraints);
    }
    if o.wbs {
        target.wbs.clone_from(&from.wbs);
    }
    if o.assignments {
        target.resources.clone_from(&from.resources);
    }
}

/// The per-activity record lists of a document, by data type (codes, user fields, notebooks, steps, expenses).
fn per_activity_rows<'a>(
    next: &'a mut ProjectDocument, current: &'a ProjectDocument, o: &Options,
) -> [(bool, &'a mut Vec<Value>, &'a Vec<Value>); 5] {
    [
        (o.codes, &mut next.activity_code_assignments, &current.activity_code_assignments),
        (o.udfs, &mut next.activity_udf_values, &current.activity_udf_values),
        (o.notebooks, &mut next.activity_notes, &current.activity_notes),
        (o.steps, &mut next.activity_steps, &current.activity_steps),
        (o.expenses, &mut next.activity_expenses, &current.activity_expenses),
    ]
}

fn activity_row_id(row: &Value) -> Option<&str> {
    row.get("activity_id").and_then(Value::as_str)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityScope {
    All,
    Filters {
        combine: FilterCombine,
        filters: BTreeMap<String, NamedFilter>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Membership {
    pub current: BTreeSet<String>,
    pub baseline: BTreeSet<String>,
}

fn selected(session: &Session, scope: &ActivityScope) -> Result<BTreeSet<String>, String> {
    let ActivityScope::Filters { combine, filters } = scope else {
        return Ok(session
.document()
.input
.activities
.iter()
.map(|a| a.id.clone())
.collect());
    };
    if filters.is_empty() {
        return Err("Select at least one filter, or choose All Activities.".into());
    }
    let groups = filters
.values()
.map(|f| NamedFilter {
            highlight: false,
            highlight_color: None,
..f.clone()
        })
.collect();
    let mut layout = ActivityLayout {
        columns: vec![ActivityColumn::Id],
        filters: BTreeMap::from([(
            "Baseline Update".into(),
            NamedFilter {
                combine: *combine,
                groups,
..Default::default()
            },
)]),
        active_filter: Some("Baseline Update".into()),
..Default::default()
    };
    layout = layout.migrated();
    Ok(session
.activity_report_for_layout(Some(&layout))?
.rows
.into_iter()
.map(|row| row.activity_id)
.collect())
}

/// Keep the frozen project envelope and all records outside the selected activity set.
pub(crate) fn merge(
    session: &Session,
    baseline: &BaselineContent,
    options: &Options,
) -> Result<(ProjectDocument, Membership), String> {
    if !(options.add_new || options.delete_missing || options.update_existing) {
        return Err("Choose at least one of: add new activities, remove deleted activities, update existing activities".into());
    }
    if options.update_existing && !options.add_new && !options.delete_missing && !options.any_data_type() {
        return Err("Choose at least one data type to update".into());
    }
    let live = session.document();
    let mut frozen = Session::new(baseline.document.clone())?;
    // The ordinary layout predicate already verifies whether the calculation is usable.
    frozen.state.calculation = baseline
.calculation
.as_ref()
.filter(|calc| crate::current(&baseline.document, calc).unwrap_or(false))
.cloned();
    let membership = Membership {
        current: selected(session, &options.scope)?,
        baseline: selected(&frozen, &options.scope)?,
    };
    let current_to_baseline = Matcher::new(live, &baseline.document, options.match_mode);
    let baseline_to_current = Matcher::new(&baseline.document, live, options.match_mode);
    let mut next = baseline.document.clone();
    let live_rows: BTreeMap<_, _> = live
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
    if options.delete_missing {
        for id in &membership.baseline {
            match baseline_to_current.get(id) {
                Match::Matched(_) => continue,
                Match::MissingGuid | Match::AmbiguousGuid => {
                    return Err(format!(
                        "Baseline activity {id} needs a unique GUID to review deletion."
));
                }
                _ => {}
            }
            if next.interproject_relationships.iter().any(|link| {
                [&link.predecessor, &link.successor]
.into_iter()
.any(|end| end.project == next.input.project.id && end.activity == *id)
            }) {
                return Err(format!(
                    "Activity {id} has an external relationship. Review it before deleting the baseline activity."
));
            }
            let row = next
.input
.activities
.iter_mut()
.find(|a| a.id == *id)
.unwrap();
            require_known_assignments(row)?;
            row.resources.clear();
            crate::change(&mut next, crate::Command::DeleteActivity { id: id.clone() })?;
        }
    }
    let baseline_ids: BTreeSet<&str> = baseline.document.input.activities.iter().map(|a| a.id.as_str()).collect();
    let mut changed = BTreeSet::new();
    let mut live_to_target = BTreeMap::new();
    for id in &membership.current {
        let row = live_rows[id.as_str()];
        let target = match current_to_baseline.get(id) {
            Match::Matched(target) if options.update_existing => {
                let old = next
.input
.activities
.iter_mut()
.find(|activity| activity.id == target)
.ok_or("Matched baseline activity is unavailable")?;
                if options.assignments {
                    require_known_assignments(old)?;
                    require_known_assignments(row)?;
                }
                let mut replacement = if options.whole_activity() {
                    let mut whole = row.clone();
                    whole.id.clone_from(&old.id);
                    whole
                } else {
                    // Only the chosen data types come from the project; the rest keeps the baseline's bytes.
                    let mut partial = old.clone();
                    apply(&mut partial, row, options);
                    partial
                };
                if !options.assignments {
                    replacement.resources.clone_from(&old.resources);
                }
                *old = replacement;
                target
            }
            Match::NoMatch if options.add_new => {
                if next.activity_names.contains_key(id) {
                    return Err(format!(
                        "Activity ID {id} is already used by a different baseline activity."
));
                }
                let mut new = row.clone();
                if options.assignments {
                    require_known_assignments(row)?;
                } else {
                    new.resources.clear();
                }
                next.input.activities.push(new);
                if let Some(guid) = live.activity_guids.get(id) {
                    next.activity_guids.insert(id.clone(), guid.clone());
                }
                id
            }
            Match::MissingGuid | Match::AmbiguousGuid
                if options.add_new || options.update_existing =>
            {
                return Err(format!(
                    "Current activity {id} needs a unique GUID to review addition or update."
));
            }
            _ => continue,
        };
        live_to_target.insert(id.as_str(), target);
        changed.insert(target.to_owned());
        let is_new = target == id.as_str() && !baseline_ids.contains(id.as_str());
        if is_new || options.general {
            next.activity_names
.insert(target.into(), live.activity_names[id].clone());
        }
        if is_new || options.dates {
            next.activity_planned_finishes.remove(target);
            if let Some(date) = live.activity_planned_finishes.get(id) {
                next.activity_planned_finishes
.insert(target.into(), date.clone());
            }
        }
    }
    if options.relationships {
        let selected = |a: &str, b: &str| changed.contains(a) && changed.contains(b);
        next.input
.relationships
.retain(|link| !selected(&link.predecessor, &link.successor));
        next.input
.relationships
.extend(live.input.relationships.iter().filter_map(|link| {
                let predecessor = live_to_target.get(link.predecessor.as_str())?;
                let successor = live_to_target.get(link.successor.as_str())?;
                Some(sam_domain::schedule::Relationship {
                    predecessor: (*predecessor).into(),
                    successor: (*successor).into(),
..link.clone()
                })
            }));
    }
    // Per-activity records of the chosen data types (codes, user fields, notebooks, steps, expenses): the rows of every
    // selected updated or added activity are replaced by the project's, keyed to the baseline's activity ID. Rows of
    // activities the options do not reach keep the baseline's bytes.
    for (chosen, take, give) in per_activity_rows(&mut next, live, options) {
        if !chosen {
            continue;
        }
        take.retain(|row| activity_row_id(row).is_none_or(|id| !changed.contains(id)));
        for row in give {
            let Some(target) = activity_row_id(row).and_then(|id| live_to_target.get(id)) else { continue };
            let mut row = row.clone();
            if let Some(object) = row.as_object_mut() {
                object.insert("activity_id".into(), Value::String((*target).into()));
            }
            take.push(row);
        }
    }
    // Definitions follow the values that name them, so the carried rows resolve.
    if options.codes && !live_to_target.is_empty() {
        next.activity_code_directory.clone_from(&live.activity_code_directory);
    }
    if options.udfs && !live_to_target.is_empty() {
        next.activity_udf_definitions.clone_from(&live.activity_udf_definitions);
    }
    if options.expenses && !live_to_target.is_empty() {
        next.expense_categories.clone_from(&live.expense_categories);
        next.cost_accounts.clone_from(&live.cost_accounts);
    }
    // Carry newly required WBS ancestry and calendars. Reuse frozen definitions
    // when another activity already refers to the same ID.
    for row in next
.input
.activities
.iter()
.filter(|a| changed.contains(&a.id))
    {
        let mut wbs_id = row.wbs.as_str();
        while !next.input.wbs.iter().any(|wbs| wbs.id == wbs_id) {
            let wbs = live
.input
.wbs
.iter()
.find(|wbs| wbs.id == wbs_id)
.ok_or("Updated activity's WBS is unavailable")?;
            next.wbs_names
.insert(wbs.id.clone(), live.wbs_names[&wbs.id].clone());
            if let Some(value) = live.wbs_categories.get(&wbs.id) {
                next.wbs_categories.insert(wbs.id.clone(), value.clone());
            }
            if let Some(value) = live.wbs_details.as_ref().and_then(|m| m.get(&wbs.id)) {
                next.wbs_details.get_or_insert_with(Default::default).insert(wbs.id.clone(), value.clone());
            }
            next.input.wbs.push(wbs.clone());
            let Some(parent) = wbs.parent.as_deref() else {
                break;
            };
            wbs_id = parent;
        }
    }
    let required = next
.input
.activities
.iter()
.filter(|a| changed.contains(&a.id))
.map(|a| a.calendar.clone())
.collect::<BTreeSet<_>>();
    for calendar in &required {
        add_calendar(&mut next, live, calendar)?;
    }
    if options.assignments {
        let required = next
.input
.activities
.iter()
.filter(|a| changed.contains(&a.id))
.flat_map(|a| &a.resources)
.filter_map(|value| {
                value
.get("resource_id")
.and_then(Value::as_str)
.map(str::to_owned)
            })
.collect::<BTreeSet<_>>();
        for resource in &required {
            let mut resource_id = resource.as_str();
            while !next.resource_directory.iter().any(|r| r.id == resource_id) {
                let row = live
.resource_directory
.iter()
.find(|row| row.id == resource_id)
.ok_or_else(|| format!("Baseline update needs resource {resource_id}."))?;
                if let Some(calendar) = &row.calendar_id {
                    add_calendar(&mut next, live, calendar)?;
                }
                next.resource_directory.push(row.clone());
                let Some(parent) = row.parent_id.as_deref() else {
                    break;
                };
                resource_id = parent;
            }
        }
    }
    crate::validate(&next)?;
    Ok((next, membership))
}

fn add_calendar<'a>(
    next: &mut ProjectDocument,
    live: &'a ProjectDocument,
    mut id: &'a str,
) -> Result<(), String> {
    while next.input.calendar_by_id(id).is_none() {
        let calendar = live
.input
.calendar_by_id(id)
.ok_or("Updated activity's calendar is unavailable")?;
        next.input.additional_calendars.push(calendar.clone());
        let Some(base) = calendar.base_calendar_id.as_deref() else {
            break;
        };
        id = base;
    }
    Ok(())
}

fn require_known_assignments(activity: &sam_domain::schedule::Activity) -> Result<(), String> {
    for row in &activity.resources {
        sam_domain::assignments::ResourceAssignment::read(row)
.map_err(|_| format!("Activity {} has an opaque assignment. Its original baseline records were retained.", activity.id))?;
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Difference {
    pub record: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

fn difference(
    sections: &mut BTreeMap<String, Vec<Difference>>,
    section: &str,
    record: &str,
    before: Option<&Value>,
    after: Option<&Value>,
) {
    if before != after {
        sections
.entry(section.into())
.or_default()
.push(Difference {
                record: record.into(),
                before: before.map(preview_value),
                after: after.map(preview_value),
            });
    }
}

fn preview_value(value: &Value) -> Value {
    let bytes = value.to_string();
    if bytes.len() <= 4096 {
        value.clone()
    } else {
        json!({"bytes": bytes.len(), "sha256": sam_domain::sha256(bytes.as_bytes())})
    }
}

fn compare_records(
    sections: &mut BTreeMap<String, Vec<Difference>>,
    section: &str,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
) {
    for key in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
        difference(sections, section, key, before.get(key), after.get(key));
    }
}

fn keyed(rows: &mut Value, key: impl Fn(&Value) -> String) -> Map<String, Value> {
    let mut by_id: Map<String, Value> = Map::new();
    if let Value::Array(rows) = rows.take() {
        for row in rows {
            let key = key(&row);
            match by_id.entry(key).or_insert_with(|| Value::Array(Vec::new())) {
                Value::Array(records) => records.push(row),
                _ => unreachable!(),
            }
        }
    }
    by_id
}

pub(crate) fn differences(
    id: &str,
    before: &BaselineContent,
    after: &BaselineContent,
    reassigned_slots: Vec<BaselineSlot>,
) -> Result<UpdatePreview, String> {
    let mut old = serde_json::to_value(&before.document).map_err(|e| e.to_string())?;
    let mut new = serde_json::to_value(&after.document).map_err(|e| e.to_string())?;
    let mut sections = BTreeMap::new();
    // Split assignments from activity data so resource edits are independently visible.
    let activities = |doc: &mut Value| {
        let mut activities = keyed(&mut doc["input"]["activities"], |row| {
            row["id"].as_str().unwrap_or_default().into()
        });
        let mut assignments = Map::new();
        for (id, rows) in &mut activities {
            if let Some(rows) = rows.as_array_mut() {
                let mut resources = rows[0]["resources"].take();
                let by_resource = keyed(&mut resources, |r| {
                    r.get("assignment_id")
.or_else(|| r.get("id"))
.or_else(|| r.get("resource_id"))
.unwrap_or(r)
.to_string()
                });
                for (key, value) in by_resource {
                    assignments.insert(format!("{id} / {key}"), value);
                }
                for field in [
                    "activity_names",
                    "activity_planned_finishes",
                    "activity_source_codes",
                    "activity_guids",
                ] {
                    if let Some(value) = doc
.get_mut(field)
.and_then(Value::as_object_mut)
.and_then(|map| map.remove(id))
                    {
                        rows[0][field] = value;
                    }
                }
            }
        }
        (activities, assignments)
    };
    let (old_activities, old_assignments) = activities(&mut old);
    let (new_activities, new_assignments) = activities(&mut new);
    compare_records(
        &mut sections,
        "Activities",
        &old_activities,
        &new_activities,
);
    compare_records(
        &mut sections,
        "Assignments",
        &old_assignments,
        &new_assignments,
);

    let relationship_key = |row: &Value| {
        format!(
            "{} → {} ({})",
            row["predecessor"], row["successor"], row["type"]
)
    };
    let old_links = keyed(&mut old["input"]["relationships"], relationship_key);
    let new_links = keyed(&mut new["input"]["relationships"], relationship_key);
    compare_records(&mut sections, "Relationships", &old_links, &new_links);
    for (path, label) in [
        ("wbs", "WBS"),
        ("additional_calendars", "Additional calendars"),
    ] {
        let mut old_rows = old["input"]
.as_object_mut()
.unwrap()
.remove(path)
.unwrap_or_default();
        let mut new_rows = new["input"]
.as_object_mut()
.unwrap()
.remove(path)
.unwrap_or_default();
        let row_key = |row: &Value| row["id"].as_str().unwrap_or_default().to_owned();
        compare_records(
            &mut sections,
            label,
            &keyed(&mut old_rows, row_key),
            &keyed(&mut new_rows, row_key),
);
    }
    let resource_key = |row: &Value| row["id"].as_str().unwrap_or_default().to_owned();
    let mut old_resources = old
.as_object_mut()
.unwrap()
.remove("resource_directory")
.unwrap_or_default();
    let mut new_resources = new
.as_object_mut()
.unwrap()
.remove("resource_directory")
.unwrap_or_default();
    compare_records(
        &mut sections,
        "Resource directory",
        &keyed(&mut old_resources, resource_key),
        &keyed(&mut new_resources, resource_key),
);
    let old_input = old.as_object_mut().unwrap().remove("input").unwrap();
    let new_input = new.as_object_mut().unwrap().remove("input").unwrap();
    compare_records(
        &mut sections,
        "Schedule input",
        old_input.as_object().unwrap(),
        new_input.as_object().unwrap(),
);
    compare_records(
        &mut sections,
        "Project and supporting data",
        old.as_object().unwrap(),
        new.as_object().unwrap(),
);
    let old_calc = serde_json::to_value(&before.calculation).map_err(|e| e.to_string())?;
    let new_calc = serde_json::to_value(&after.calculation).map_err(|e| e.to_string())?;
    difference(
        &mut sections,
        "Saved calculation",
        "CPM result",
        Some(&old_calc),
        Some(&new_calc),
);
    Ok(UpdatePreview {
        baseline_id: id.into(),
        sections,
        reassigned_slots,
        selection: None,
    })
}

/// A baseline the retained source carries, and whether a baseline of that name is already in the project
/// (UI-05 Baselines to Import).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceBaseline {
    pub name: String,
    pub exists: bool,
}

impl Session {
    /// Add New Baseline from another project (UI-05): a copy of that project's committed document becomes a baseline
    /// of this project under `label`. SAM's choice: the other project is left as it is (the standard behaviour converts it, removing it
    /// from the project list); delete it separately if wanted. Its saved schedule is not kept, since it was calculated
    /// for the other project's identity. Commit saves the baseline.
    pub fn add_baseline_from_project(&mut self, label: &str, other: &ProjectDocument) -> Result<String, String> {
        self.require_whole()?;
        self.add_baseline_from_project_with(label, other, sam_domain::baselines::BaselineMeta::default())
    }
    /// `add_baseline_from_project` with the standard details kept beside the snapshot.
    pub fn add_baseline_from_project_with(
        &mut self, label: &str, other: &ProjectDocument, meta: sam_domain::baselines::BaselineMeta,
) -> Result<String, String> {
        use sam_domain::baselines::{Baseline, BaselineContent, BaselineKind};
        meta.validate()?;
        crate::name(label)?;
        let label = label.trim();
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before adding a baseline".into());
        }
        let owner = self.document().input.project.id.clone();
        let source = other.input.project.id.clone();
        if source == owner {
            return Err("Choose a different project; use a copy of this project to capture it".into());
        }
        if self.state.baselines.values().any(|b| b.raw_name().is_some_and(|n| n.trim() == label)) {
            return Err("Baseline name already exists; choose a new name".into());
        }
        let mut document = other.clone();
        document.input.project.id.clone_from(&owner);
        document.settings.default_project.clone_from(&owner);
        for link in &mut document.interproject_relationships {
            link.rekey_project(&source, &owner);
        }
        crate::validate(&document).map_err(|e| format!("Project {source} cannot become a baseline: {e}"))?;
        let baseline = Baseline::capture(&BaselineContent {
            kind: BaselineKind::Snapshot,
            name: label.into(),
            source_revision: self.revision(),
            document,
            calculation: None,
            leveled: None,
        })?
.with_meta(meta);
        let id = baseline.id();
        baseline.read(&id, &owner).map_err(|e| format!("The new baseline could not be read back; nothing was staged: {e}"))?;
        let mut next = self.state.clone();
        if next.baselines.insert(id.clone(), baseline).is_some() {
            return Err("This baseline snapshot already exists".into());
        }
        crate::baselines::validate_saved(&next)?;
        if crate::json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("Baseline would exceed the 16 MiB workspace payload safety bound; no changes staged".into());
        }
        self.replace(next);
        Ok(id)
    }

    /// The baselines the retained source carries for this project (Baselines to Import), read only.
    pub fn source_baselines(&self) -> Result<Vec<SourceBaseline>, String> {
        let context = sam_exchange::project_import::ImportContext::from_settings(&self.document().settings);
        let found = sam_exchange::baseline_import::from_document(self.document(), context)?;
        Ok(found
.into_iter()
.map(|(name, _, _)| {
                let exists = self.state.baselines.values().any(|b| b.raw_name().is_some_and(|n| n.trim() == name.trim()));
                SourceBaseline { name, exists }
            })
.collect())
    }
}
