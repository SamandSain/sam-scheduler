//! Project copy and project delete in a standalone workspace (STRUCTURE-015 part 1).
//!
//! `copy_state` and `inventory` destructure `ProjectState` and `ProjectDocument` exhaustively, with no
//! `..` and no `_` for a whole field. A later bundle that adds a root to either type therefore fails to
//! compile here until it says whether a copy carries the root and what a delete removes with it.
use super::{Connection, MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB, TransactionBehavior, Workspace, XER_SOURCE_SCHEMA, calendars, error, eps, params};
use sam_domain::{eps::Change, workspace::{ProjectDocument, ProjectState}};
use std::collections::BTreeSet;

/// Which optional groups of project data a copy carries. The schedule itself (activities, relationships,
/// WBS, calendars, settings, names, planned finishes, numbering, the project record and the retained
/// source) is always copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyOptions {
    /// Baseline snapshots and their slot assignments (kept as snapshots inherited from the source).
    pub baselines: bool,
    /// Resource directory and details, resource cost accounts and the activities' resource assignments.
    pub resources: bool,
    /// Finance records, cost accounts, expense categories and activity expenses.
    pub finance: bool,
    /// Activity code directory and assignments, and Text field definitions and values.
    pub codes_and_fields: bool,
    /// Activity steps, notebook records and weighted steps, templates and work products.
    pub notes_and_details: bool,
    /// Project issues.
    pub issues: bool,
}

impl CopyOptions {
    pub fn all() -> Self {
        Self { baselines: true, resources: true, finance: true, codes_and_fields: true, notes_and_details: true, issues: true }
    }
}

/// One line of what a copy did with a part of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub label: &'static str,
    pub count: usize,
    pub copied: bool,
    pub reason: &'static str,
}

fn part(label: &'static str, count: usize, copied: bool, reason: &'static str) -> Part {
    Part { label, count, copied, reason }
}

fn pick<T>(on: bool, value: Vec<T>) -> Vec<T> {
    if on { value } else { Vec::new() }
}

/// The copy of `source` under a new ID and name, and what it carries. The saved calculation is not
/// carried here (the caller rekeys and verifies it); nothing is stored.
pub fn copy_state(source: &ProjectState, new_id: &str, new_name: &str, options: CopyOptions) -> Result<(ProjectState, Vec<Part>), String> {
    if new_id.trim().is_empty() || new_id.trim() != new_id || new_name.trim().is_empty() {
        return Err("A copy needs a project ID and a name.".into());
    }
    if source.document.input.project.id == new_id {
        return Err("A copy needs a project ID different from the source project's.".into());
    }
    let ProjectState {
        compat_conversion_v2: _,
        activity_planned_finishes: state_planned_finishes, check_schedule, performance_inputs, activity_layouts,
        baselines, baseline_assignments, accepted_leveling, leveling_options, requires_leveling_options_review,
        summaries, reflections, document, calculation, prior_options_schedule_v1, file_dates_v1: _, last_schedule_v1: _,
    } = source.clone();
    let ProjectDocument {
        native_compat,
        global_changes, thresholds, finance, resource_cost_accounts, resource_details, activity_planned_finishes,
        activity_numbering, activity_udf_definitions, activity_udf_values, activity_code_assignments,
        activity_code_directory, structure_codes, subject_udfs, cost_accounts, expense_categories, activity_expenses,
        activity_steps, activity_notes, activity_details, project_issues, project_risks, top_down: _, project_record, resource_directory,
        schema_version, name: _, mut input, interproject_relationships, mut settings, activity_names, wbs_names, wbs_categories, wbs_details,
        activity_source_codes, activity_guids, source_xer, original_source_xer, wbs_source_codes, adopted_families, source_project_ids, assignment_pricing,
    } = document;

    let previous = input.project.id.clone();
    let assignments = input.activities.iter().filter(|a| !a.resources.is_empty()).count();
    let mut parts = vec![
        part("Activities", input.activities.len(), true, ""),
        part("Relationships", input.relationships.len(), true, ""),
        part("WBS elements", input.wbs.len(), true, ""),
        part("WBS category values", wbs_categories.len(), true, ""),
        part("Calendars", 1 + input.additional_calendars.len(), true, ""),
    ];
    input.project.id = new_id.to_owned();
    settings.default_project = new_id.to_owned();
    if !options.resources {
        for activity in &mut input.activities {
            activity.resources.clear();
        }
    }
    parts.push(part("Resource assignments (activities with any)", assignments, options.resources, "Resources option off"));
    parts.push(part("Resources in the directory", resource_directory.len(), options.resources, "Resources option off"));
    parts.push(part("Resource details", resource_details.len(), options.resources, "Resources option off"));
    parts.push(part("Resource cost accounts", resource_cost_accounts.len(), options.resources, "Resources option off"));
    parts.push(part("Finance records", finance.len(), options.finance, "Finance option off"));
    parts.push(part("Cost accounts", cost_accounts.len(), options.finance, "Finance option off"));
    parts.push(part("Expense categories", expense_categories.len(), options.finance, "Finance option off"));
    parts.push(part("Activity expenses", activity_expenses.len(), options.finance, "Finance option off"));
    parts.push(part("Activity code directory rows", activity_code_directory.len(), options.codes_and_fields, "Codes and fields option off"));
    parts.push(part("Activity code assignments", activity_code_assignments.len(), options.codes_and_fields, "Codes and fields option off"));
    parts.push(part("Text field definitions", activity_udf_definitions.len(), options.codes_and_fields, "Codes and fields option off"));
    parts.push(part("Text field values", activity_udf_values.len(), options.codes_and_fields, "Codes and fields option off"));
    parts.push(part("Activity steps", activity_steps.len(), options.notes_and_details, "Notes and details option off"));
    parts.push(part("Notebook records", activity_notes.len(), options.notes_and_details, "Notes and details option off"));
    parts.push(part("Weighted steps, templates and work products", activity_details.len(), options.notes_and_details, "Notes and details option off"));
    parts.push(part("Project issues", project_issues.len(), options.issues, "Issues option off"));
    parts.push(part("Project risks and scoring matrix", project_risks.len(), options.issues, "Issues option off"));
    parts.push(part("Baseline snapshots", baselines.len(), options.baselines, "Baselines option off"));
    // Records that belong to the source's own review history or to links with other projects stay with it.
    parts.push(part("Global Change rules and history", global_changes.len(), false, "Review history stays with the source project"));
    parts.push(part("Thresholds and their history", thresholds.len(), false, "Review history stays with the source project"));
    parts.push(part("Project, WBS and resource codes and project fields", structure_codes.len() + subject_udfs.len(), false, "Typed copy of these records is not built yet"));
    parts.push(part("Links to other projects", interproject_relationships.len(), false, "Links with other projects stay with the source"));
    parts.push(part("Stored summaries", summaries.len(), false, "Derived from the source's saved schedule"));
    parts.push(part("Reflection working copies", reflections.len(), false, "Review history stays with the source project"));
    parts.push(part("Accepted leveling", usize::from(accepted_leveling.is_some()), false, "Pinned to the source's saved schedule"));
    parts.push(part("Saved performance inputs", usize::from(performance_inputs.is_some()), false, "Pinned to the source's saved schedule"));
    let had_options = leveling_options.is_some() || requires_leveling_options_review;
    parts.push(part("Saved Level options", usize::from(had_options), false, "Set again for the copy before use"));
    parts.push(part("Saved schedule before an options change", usize::from(prior_options_schedule_v1.is_some() || calculation.is_some()), false, "The copy's schedule is verified or run again"));

    let (kept_baselines, kept_assignments) = if options.baselines {
        let inherited = baselines.into_iter().map(|(id, mut capsule)| {
            capsule.inherited_from.get_or_insert_with(|| previous.clone());
            (id, capsule)
        }).collect();
        (inherited, baseline_assignments)
    } else {
        (Default::default(), Default::default())
    };
    let copy = ProjectState {
        compat_conversion_v2: None,
        file_dates_v1: None,
        last_schedule_v1: None,
        activity_planned_finishes: state_planned_finishes,
        check_schedule,
        performance_inputs: None,
        activity_layouts,
        baselines: kept_baselines,
        baseline_assignments: kept_assignments,
        accepted_leveling: None,
        leveling_options: None,
        requires_leveling_options_review: had_options,
        summaries: Vec::new(),
        reflections: Vec::new(),
        document: ProjectDocument {
            native_compat,
            global_changes: Vec::new(),
            thresholds: Vec::new(),
            finance: pick(options.finance, finance),
            resource_cost_accounts: pick(options.resources, resource_cost_accounts),
            resource_details: pick(options.resources, resource_details),
            activity_planned_finishes,
            activity_numbering,
            activity_udf_definitions: pick(options.codes_and_fields, activity_udf_definitions),
            activity_udf_values: pick(options.codes_and_fields, activity_udf_values),
            activity_code_assignments: pick(options.codes_and_fields, activity_code_assignments),
            activity_code_directory: pick(options.codes_and_fields, activity_code_directory),
            structure_codes: Vec::new(),
            subject_udfs: Vec::new(),
            cost_accounts: pick(options.finance, cost_accounts),
            expense_categories: pick(options.finance, expense_categories),
            activity_expenses: pick(options.finance, activity_expenses),
            activity_steps: pick(options.notes_and_details, activity_steps),
            activity_notes: pick(options.notes_and_details, activity_notes),
            activity_details: pick(options.notes_and_details, activity_details),
            project_issues: pick(options.issues, project_issues),
            project_risks: if options.issues { sam_domain::risk::copy_records(project_risks, options.resources) } else { Vec::new() },
            top_down: Vec::new(),
            project_record,
            resource_directory: pick(options.resources, resource_directory),
            schema_version,
            name: new_name.to_owned(),
            input,
            interproject_relationships: Vec::new(),
            settings,
            activity_names,
            wbs_names,
            // The WBS category value travels with its WBS element.
            wbs_categories,
            // Status and anticipated dates travel with their WBS elements.
            wbs_details,
            activity_source_codes,
            // The copy keeps the source's file, so it reads that file's renamed WBS elements and projects as the
            // source does; the file's own project stays the source project.
            wbs_source_codes,
            adopted_families,
            source_project_ids,
            activity_guids,
            source_xer,
            original_source_xer,
            assignment_pricing,
        },
        calculation: None,
        prior_options_schedule_v1: None,
    };
    Ok((copy, parts))
}

/// What a delete removes with the project: every record family with its count (zero families omitted).
pub fn inventory(state: &ProjectState) -> Vec<(&'static str, usize)> {
    let ProjectState {
        compat_conversion_v2: _,
        activity_planned_finishes: state_planned_finishes, check_schedule, performance_inputs, activity_layouts,
        baselines, baseline_assignments, accepted_leveling, leveling_options, requires_leveling_options_review,
        summaries, reflections, document, calculation, prior_options_schedule_v1, file_dates_v1: _, last_schedule_v1: _,
    } = state;
    let ProjectDocument {
        native_compat: _,
        global_changes, thresholds, finance, resource_cost_accounts, resource_details, activity_planned_finishes,
        activity_numbering, activity_udf_definitions, activity_udf_values, activity_code_assignments,
        activity_code_directory, structure_codes, subject_udfs, cost_accounts, expense_categories, activity_expenses,
        activity_steps, activity_notes, activity_details, project_issues, project_risks, top_down: _, project_record, resource_directory,
        schema_version: _, name: _, input, interproject_relationships, settings: _, activity_names, wbs_names, wbs_categories, wbs_details,
        activity_source_codes, activity_guids, source_xer, original_source_xer, wbs_source_codes, adopted_families: _, source_project_ids, assignment_pricing: _,
    } = document;
    let _ = requires_leveling_options_review;
    let rows = [
        ("Activities", input.activities.len()),
        ("Relationships", input.relationships.len()),
        ("WBS elements", input.wbs.len()),
        ("Calendars", 1 + input.additional_calendars.len()),
        ("Activity names, source identities and WBS names", activity_names.len() + wbs_names.len() + activity_source_codes.len() + activity_guids.len()
            + wbs_source_codes.len() + source_project_ids.len()),
        ("WBS category values", wbs_categories.len()),
        ("WBS status and anticipated dates", wbs_details.as_ref().map_or(0, |m| m.len())),
        ("Planned finishes", activity_planned_finishes.len() + state_planned_finishes.len()),
        ("Activity numbering and project record", usize::from(activity_numbering.is_some()) + usize::from(project_record.is_some())),
        ("Retained source schedule files", usize::from(source_xer.is_some()) + usize::from(original_source_xer.is_some())),
        ("Resources, details and cost accounts", resource_directory.len() + resource_details.len() + resource_cost_accounts.len()),
        ("Finance, cost accounts, categories and expenses", finance.len() + cost_accounts.len() + expense_categories.len() + activity_expenses.len()),
        ("Activity codes and Text fields", activity_code_directory.len() + activity_code_assignments.len() + activity_udf_definitions.len() + activity_udf_values.len()),
        ("Project, WBS and resource codes and project fields", structure_codes.len() + subject_udfs.len()),
        ("Steps, notebook records and details", activity_steps.len() + activity_notes.len() + activity_details.len()),
        ("Project issues", project_issues.len()),
        ("Project risks and scoring matrix", project_risks.len()),
        ("Global Change and thresholds", global_changes.len() + thresholds.len()),
        ("Links to other projects", interproject_relationships.len()),
        ("Baseline snapshots", baselines.len() + baseline_assignments.len()),
        ("Layouts and Check Schedule settings", usize::from(!activity_layouts.is_empty()) + usize::from(check_schedule.is_some())),
        ("Leveling and saved performance inputs", usize::from(accepted_leveling.is_some()) + usize::from(leveling_options.is_some()) + usize::from(performance_inputs.is_some())),
        ("Summaries and reflections", summaries.len() + reflections.len()),
        ("Saved schedule", usize::from(calculation.is_some()) + usize::from(prior_options_schedule_v1.is_some())),
    ];
    rows.into_iter().filter(|(_, count)| *count > 0).collect()
}

/// Why a project cannot be deleted now, and what a delete would remove or leave alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeletePlan {
    pub revision: i64,
    pub name: String,
    /// Stored revisions of the project that go with it.
    pub history: usize,
    pub inventory: Vec<(&'static str, usize)>,
    /// Each reason the delete is refused; empty means it may proceed.
    pub refusals: Vec<String>,
    /// Baseline snapshots in other projects that were restored from this one. They hold their own copy of the data and stay.
    pub inherited_elsewhere: Vec<String>,
    pub placement: Option<String>,
    pub calendar_bindings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteReceipt {
    pub project: String,
    pub revisions_removed: usize,
    pub placement_removed: bool,
    pub calendar_bindings_released: usize,
}

impl Workspace {
    /// Store the copy and place it in the source's EPS node, all in one transaction. The source must still be at
    /// `source_revision`.
    pub fn create_project_copy(&mut self, source_id: &str, source_revision: i64, copy: &ProjectState) -> Result<i64, String> {
        if copy.document.input.project.id == source_id {
            return Err("A copy needs a project ID different from the source project's.".into());
        }
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if source_revision < 1 {
            return Err("The source project is not stored in this workspace.".into());
        }
        Self::require_revision(&tx, source_revision, source_id)
.map_err(|_| format!("Project {source_id} changed since the copy was reviewed. Review it again. Nothing was copied."))?;
        let saved = Self::save_in_transaction(&tx, 0, copy)
.map_err(|e| format!("The copy was refused ({e}). Nothing was copied."))?;
        let directory = eps::read(&tx)?;
        if let Some(node) = directory.placements.get(source_id) {
            Self::apply_eps_in_transaction(&tx, Change {
                expected_revision: directory.revision,
                nodes: Default::default(),
                placements: [(copy.document.input.project.id.clone(), node.clone())].into(),
                remove_nodes: Vec::new(),
                remove_placements: Vec::new(),
                order: None,
            })?;
        }
        tx.commit().map_err(error)?;
        Ok(saved)
    }

    /// What deleting `id` would do and whether it is allowed now.
    pub fn plan_project_delete(&self, id: &str) -> Result<DeletePlan, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let plan = Self::delete_plan(&tx, id)?;
        tx.commit().map_err(error)?;
        Ok(plan)
    }

    fn delete_plan(connection: &Connection, id: &str) -> Result<DeletePlan, String> {
        let record = Self::load_head(connection, id).map_err(|_| format!("Project {id} is not stored in this workspace."))?;
        let mut plan = DeletePlan {
            revision: record.revision,
            name: record.state.document.name.clone(),
            inventory: inventory(&record.state),
..DeletePlan::default()
        };
        plan.history = connection.query_row("SELECT COUNT(*) FROM revisions WHERE project_id=?1", [id], |r| r.get::<_, i64>(0))
.map_err(error)? as usize;
        if let Some(lock) = super::locks::read(connection, id)? {
            plan.refusals.push(format!("The project is {} by {}. Check it in or release it first.", if lock.kind.id() == "checked_out" { "checked out" } else { "held exclusively" }, lock.holder));
        }
        let mut others = connection.prepare("SELECT project_id FROM projects WHERE project_id<>?1 ORDER BY project_id").map_err(error)?;
        let ids = others.query_map([id], |r| r.get::<_, String>(0)).map_err(error)?.collect::<Result<Vec<_>, _>>().map_err(error)?;
        let mut linked = BTreeSet::new();
        for other in ids {
            if Self::project_is_baseline(connection, &other)? {
                continue;
            }
            let state = Self::load_head(connection, &other)?.state;
            if state.document.interproject_relationships.iter().any(|link| link.predecessor.project == id || link.successor.project == id) {
                linked.insert(other.clone());
            }
            for (baseline, capsule) in &state.baselines {
                if capsule.inherited_from.as_deref() == Some(id) {
                    plan.inherited_elsewhere.push(format!("{other}: {baseline}"));
                }
            }
        }
        if !linked.is_empty() {
            plan.refusals.push(format!(
                "Other projects have relationships with its activities ({}). Remove those relationships first.",
                linked.into_iter().collect::<Vec<_>>().join(", ")
));
        }
        plan.placement = eps::read(connection)?.placements.get(id).cloned();
        plan.calendar_bindings = calendars::bound_calendars(connection, id)?;
        Ok(plan)
    }

    pub(super) fn baseline_archives_exist(connection: &Connection) -> Result<bool, String> {
        connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='baseline_conversions')",
            [], |row| row.get(0),
).map_err(error)
    }

    pub(super) fn project_is_baseline(connection: &Connection, id: &str) -> Result<bool, String> {
        if !Self::baseline_archives_exist(connection)? {
            return Ok(false);
        }
        connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM baseline_conversions WHERE source_id=?1)",
            [id], |row| row.get(0),
).map_err(error)
    }

    pub(super) fn require_active_project(connection: &Connection, id: &str) -> Result<(), String> {
        if Self::project_is_baseline(connection, id)? {
            return Err(format!("Project {id} was converted to a baseline."));
        }
        Ok(())
    }

    /// stay reserved and their revisions are still available for recovery.
    pub fn save_baseline_conversion(
        &mut self, expected: i64, owner: &ProjectState, sources: &[BaselineConversionSource],
) -> Result<i64, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let owner_id = &owner.document.input.project.id;
        let directory = eps::read(&tx)?;
        let mut remove_placements = Vec::new();
        for source in sources {
            let plan = Self::delete_plan(&tx, &source.id)?;
            if source.id == *owner_id || plan.revision != source.revision || plan.placement != source.placement {
                return Err(format!("Project {} changed since Conversion Preview.", source.id));
            }
            if !plan.refusals.is_empty() {
                return Err(plan.refusals.join(" "));
            }
            if plan.placement.is_some() {
                remove_placements.push(source.id.clone());
            }
        }
        let revision = Self::save_in_transaction(&tx, expected, owner)?;
        if !remove_placements.is_empty() {
            Self::apply_eps_in_transaction(&tx, Change {
                expected_revision: directory.revision,
                nodes: Default::default(),
                placements: Default::default(),
                remove_nodes: Vec::new(),
                remove_placements,
                order: None,
            })?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS baseline_conversions (
            source_id TEXT PRIMARY KEY REFERENCES projects(project_id),
            owner_id TEXT NOT NULL,
            source_revision INTEGER NOT NULL,
            baseline_id TEXT NOT NULL,
            eps_node TEXT
) STRICT").map_err(error)?;
        for source in sources {
            tx.execute(
                "INSERT INTO baseline_conversions (source_id,owner_id,source_revision,baseline_id,eps_node) VALUES (?1,?2,?3,?4,?5)",
                params![source.id, owner_id, source.revision, source.capsule_id, source.placement],
).map_err(error)?;
        }
        let committed = Self::finish_commit(tx);
        self.confirmed(committed, &[(owner_id.clone(), expected, revision, owner)])?;
        Ok(revision)
    }

    /// Delete the project, its revisions, its EPS placement and its global-calendar bindings together, if
    /// the plan has no refusal and the project is still at `expected_revision`.
    pub fn delete_project(&mut self, id: &str, expected_revision: i64) -> Result<DeleteReceipt, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let plan = Self::delete_plan(&tx, id)?;
        if plan.revision != expected_revision {
            return Err(format!("Project {id} changed since the delete was reviewed (now revision {}). Review it again. Nothing was deleted.", plan.revision));
        }
        if !plan.refusals.is_empty() {
            return Err(format!("Project {id} was not deleted. {}", plan.refusals.join(" ")));
        }
        let released = calendars::release_project(&tx, id)?;
        let directory = eps::read(&tx)?;
        let placed = directory.placements.contains_key(id);
        if placed {
            Self::apply_eps_in_transaction(&tx, Change {
                expected_revision: directory.revision,
                nodes: Default::default(),
                placements: Default::default(),
                remove_nodes: Vec::new(),
                remove_placements: vec![id.to_owned()],
                order: None,
            })?;
        }
        tx.execute("DELETE FROM check_schedule_settings WHERE project_id=?1", params![id]).ok();
        let removed = tx.execute("DELETE FROM revisions WHERE project_id=?1", params![id]).map_err(error)?;
        let schema: i32 = tx.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(error)?;
        if schema >= XER_SOURCE_SCHEMA {
            tx.execute(
                "DELETE FROM xer_sources WHERE NOT EXISTS (SELECT 1 FROM revision_xer_sources WHERE sha256=xer_sources.sha256)",
                [],
).map_err(error)?;
        }
        // The project's stored export base goes with it.
        if schema >= crate::EXPORT_BASE_SCHEMA {
            tx.execute("DELETE FROM export_base WHERE project_id=?1", params![id]).map_err(error)?;
        }
        tx.execute("DELETE FROM projects WHERE project_id=?1", params![id]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(DeleteReceipt { project: id.to_owned(), revisions_removed: removed, placement_removed: placed, calendar_bindings_released: released })
    }
}

pub struct BaselineConversionSource {
    pub id: String,
    pub revision: i64,
    pub capsule_id: String,
    pub placement: Option<String>,
}

/// The validators every stored project passes, for a Preview to run on a copy before anything is stored.
pub fn check_copy(state: &ProjectState) -> Result<(), String> {
    sam_domain::workspace_sources::check_attachments(&state.document)?;
    sam_domain::expenses::validate(&state.document)?;
    sam_domain::activity_steps::validate_document(&state.document)?;
    sam_domain::activity_details::validate(&state.document)?;
    sam_domain::resource_details::validate(&state.document)?;
    sam_domain::resource_usage::validate_document(&state.document)?;
    sam_domain::resource_cost_accounts::validate(&state.document)?;
    sam_domain::finance::validate(&state.document)?;
    sam_domain::activity_codes::validate_document(&state.document)?;
    sam_domain::activity_udf::validate_document(&state.document)?;
    sam_domain::activity_notebook::validate_document(&state.document)?;
    sam_domain::project_issues::validate_document(&state.document)?;
    sam_domain::risk::validate_document(&state.document)?;
    sam_domain::project_record::validate_document(&state.document)?;
    sam_domain::wbs_category::validate_categories(&state.document)?;
    sam_domain::wbs_details::validate(&state.document)?;
    state.activity_layouts.validate()?;
    sam_domain::earned_value::validate_saved(state)?;
    state.validate_leveling_options()?;
    sam_domain::baselines::validate(state)?;
    sam_domain::baselines::require_readable_admission(state)?;
    let payload = serde_json::to_string(state).map_err(error)?;
    if payload.len().saturating_sub(state.document.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
        return Err(format!("The copy would exceed the {MAX_PROJECT_DATA_MIB} MiB project data limit."));
    }
    Ok(())
}
