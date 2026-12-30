//! One reviewed step for the desktop working copy.
//!
//! A desktop dialog whose Apply changes reviewed data stages that change on a copy of the
//! open working copy, through the same reviewed command authority the CLI route
//! (`resource_network::stage`, or the family's own staging) uses. The copy yields a list of
//! exact before and after values. Nothing in the real Session changes until the exact
//! Preview is confirmed. The private fields keep a caller from changing what was reviewed,
//! and a Preview made against an older state refuses.
use crate::{Command, Result, Session, json, resource_network, reviewed_families};
use serde_json::Value;
use sam_domain::workspace::{ClosedProjectLink, ProjectState};

/// One exact changed value, as shown in the Preview.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReviewLine {
    pub subject: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

/// What a reviewed Apply produced. `Direct` means the command needs no review.
#[derive(Debug)]
pub enum ReviewRoute {
    Direct,
    Review(ReviewPreview),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Authority {
    /// Resource, price, capacity, assignment, expense, cost account and work-type edits.
    Resource,
    Distribution,
    /// An enforced reviewed family (WBS, calendar definitions, funding, global-change rules).
    Family,
    /// A command with no reviewed route of its own, staged on the copy through the ordinary route (`execute`), so
    /// an agent's generic edit still reviews it.
    Ordinary,
}

#[derive(Clone, Debug)]
enum Operation {
    Command(Command, Authority),
    /// A Schedule and any closed-peer events read at Preview.
    Schedule(String, Option<Vec<ClosedProjectLink>>),
    /// The reviewed move of a native project to the rules (the options that change, then a
    /// Schedule under the rules).
    ConvertToCompatRules,
    /// The reviewed Apply Actuals up to a Data Date (progress, then a Schedule).
    ApplyActuals(String),
    /// The reviewed Update Progress up to a Data Date for the chosen activities (all when `None`).
    UpdateProgress(String, Option<Vec<String>>),
}

/// A validated proposal tied to the exact working-copy state it was made against.
#[derive(Debug)]
pub struct ReviewPreview {
    revision: i64,
    base_hash: String,
    after_hash: String,
    operations: Vec<Operation>,
    lines: Vec<ReviewLine>,
    progress_warnings: Vec<String>,
    clears_calculation: bool,
    /// A Schedule Preview keeps the working copy it staged: applying that Preview to the very state it was
    /// made from adopts the staged result instead of calculating the same Schedule a second time. Every check
    /// (revision and the state the Preview was made on) still runs first.
    staged: Option<StagedResult>,
    /// What a Schedule does to the dates on the screen, for the window to say first.
    moves: Option<crate::schedule_moves::Moves>,
}

/// What a staged Schedule left in its working copy.
#[derive(Debug)]
struct StagedResult {
    state: ProjectState,
    notices: Vec<String>,
    pending_leveling_cleanup: bool,
}

impl ReviewPreview {
    pub fn preview_sha256(&self) -> Result<String> {
        Ok(sam_domain::sha256(&json(&(self.revision, &self.base_hash, &self.after_hash))?))
    }

    pub fn lines(&self) -> &[ReviewLine] {
        &self.lines
    }
    pub fn progress_warnings(&self) -> &[String] {
        &self.progress_warnings
    }
    /// Only for a Schedule: the project's finish and the activities that move.
    pub fn moves(&self) -> Option<&crate::schedule_moves::Moves> { self.moves.as_ref() }
    /// True when the change discards the working copy's calculated dates.
    pub fn clears_calculation(&self) -> bool {
        self.clears_calculation
    }

    pub fn is_persisted_conversion(&self) -> bool {
        self.revision > 0 && matches!(self.operations.as_slice(), [Operation::ConvertToCompatRules])
    }

    /// A new Project ID of a saved project: Confirm writes it at once, as the standard behaviour writes Project Details.
    pub fn is_project_rename(&self) -> bool {
        self.revision > 0 && matches!(self.operations.as_slice(), [Operation::Command(Command::RenameProject { .. }, _)])
    }

    /// Rows the caller adds to the shown list (what follows in the workspace outside the project). They are shown
    /// only: the Preview's identity is the exact before and after state of the project.
    pub fn extend_lines(&mut self, lines: Vec<ReviewLine>) {
        self.lines.extend(lines);
    }
}

pub fn manual_status_activity(command: &Command) -> Option<&str> {
    match command {
        Command::ActivityProgress { id, .. } | Command::RepairActivityProgress { id, .. }
        | Command::AssignedActivityProgress { id, .. }
        | Command::ActivityProgressDetails { id, actual_duration_hours: Some(_), .. } => Some(id),
        _ => None,
    }
}

fn progress_warnings(before: &Session, staged: &Session, operations: &[Operation]) -> Vec<String> {
    let doc = staged.document();
    let candidates: std::collections::BTreeSet<_> = operations.iter().filter_map(|operation| match operation {
        Operation::Command(command, _) => manual_status_activity(command),
        _ => None,
    }).collect();
    if candidates.is_empty() { return Vec::new(); }
    let current: std::collections::BTreeMap<_, _> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let old: std::collections::BTreeMap<_, _> = before.document().input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut warnings = Vec::new();
    for link in &doc.input.relationships {
        let (predecessor, successor) = (link.predecessor.as_str(), link.successor.as_str());
        if !candidates.contains(predecessor) && !candidates.contains(successor) { continue; }
        let (Some(old_p), Some(p), Some(old_q), Some(q)) = (old.get(predecessor), current.get(predecessor), old.get(successor), current.get(successor)) else { continue };
        let label = format!("{} / {} → {} ({}, {} h lag)", doc.input.project.id, p.id, q.id, link.relationship_type, link.lag_hours);
        match sam_engine::compat::manual_progress_out_of_sequence(&doc.input, &doc.settings, link, (old_p, p), (old_q, q)) {
            Ok(true) => warnings.push(label),
            Ok(false) => {}
            Err(error) => warnings.push(format!("Could not check {label}. {error}")),
        }
    }
    warnings.sort();
    warnings
}

pub(crate) fn hash_state(session: &Session) -> Result<String> {
    // The identity of a state is worked out once per change stamp (r30-speed): a Preview, its Apply and the checks
    // after it ask for the same state's identity several times, and each was a whole serialisation plus a hash.
    if let Ok(held) = session.state_hash.lock()
        && let Some((stamp, hash)) = held.as_ref()
        && *stamp == session.change_stamp
    {
        return Ok(hash.clone());
    }
    let hash = hash_state_now(session)?;
    if let Ok(mut held) = session.state_hash.lock() {
        *held = Some((session.change_stamp, hash.clone()));
    }
    Ok(hash)
}

fn hash_state_now(session: &Session) -> Result<String> {
    // N19: an Apply reruns the reviewed command, which records who changed a constraint description and when
    // again; the review identity leaves those two out. A project without descriptions hashes exactly as before.
    let described = session.state.document.activity_details.iter().any(|row| {
        row.get("kind").and_then(serde_json::Value::as_str) == Some(sam_domain::activity_details::CONSTRAINT_DESCRIPTION_KIND)
    });
    if !described {
        return sam_domain::sha256_of_json(&session.state).map_err(|e| e.to_string());
    }
    let mut value = serde_json::to_value(&session.state).map_err(|e| e.to_string())?;
    if let Some(document) = value.get_mut("document") {
        sam_domain::activity_details::neutral_audit(document);
    }
    Ok(sam_domain::sha256(&serde_json::to_vec(&value).map_err(|e| e.to_string())?))
}

/// The commands a CLI Preview and Commit route accepts: the resource route's `Change` set and
/// the activity-network route's `Change` set (both stage through `execute_resource_review`).
fn is_resource_change(command: &Command) -> bool {
    if reviewed_families::is_activity_family_command(command) { return true; }
    // Top-down Apply writes the activities' local hour assignments (CONTROLS-015); a weight or a saved estimate does not.
    if matches!(command, Command::TopDown { op } if crate::top_down_network::writes_assignments(op)) { return true; }
    // A new WBS element is reviewed as WBS work here; the activity-network route takes one only for Indent.
    if matches!(command, Command::AddWbs { .. }) { return false; }
    let Ok(value) = serde_json::to_value(command) else { return false };
    serde_json::from_value::<resource_network::Change>(value.clone()).is_ok()
        || serde_json::from_value::<crate::activity_network::Change>(value).is_ok()
}

fn authority_of(command: &Command) -> Option<Authority> {
    if is_resource_change(command) {
        Some(Authority::Resource)
    } else if !reviewed_families::families_of(command).is_empty()
        && !matches!(command, Command::GlobalNames { .. })
    {
        Some(Authority::Family)
    } else {
        None
    }
}

impl Session {
    /// Copy for staging. It carries no Undo history and is never saved.
    pub(crate) fn staging_copy(&self) -> Session {
        Session {
            id_lengths: self.id_lengths.clone(),
            currency_dictionary: self.currency_dictionary.clone(),
            workspace_step_templates: self.workspace_step_templates.clone(),
            baseline_match_mode: self.baseline_match_mode,
            resource_schedule_review: false,
            local_resource_review: false,
            family_authority: reviewed_families::FamilySet::NONE,
            direct_family_editing: self.direct_family_editing,
            pending_leveling_cleanup: self.pending_leveling_cleanup,
            schedule_peers: None,
            calculation_check_deferred: false,
            deferral: None,
            notices: self.notices.clone(),
            state: self.state.clone(),
            revision: self.revision,
            saved_bytes: self.saved_bytes.clone(),
            state_hash: Default::default(),
            current_memo: Default::default(),
            dirty: self.dirty,
            undo: vec![],
            redo: vec![],
            last_renames: vec![],
            change_stamp: crate::next_change_stamp(),
            stored_id: self.stored_id.clone(),
        }
    }

    fn run_operation(&mut self, operation: &Operation) -> Result<()> {
        match operation {
            Operation::Command(command, Authority::Resource) => self.execute_resource_review(command.clone(), crate::resource_distribution::is_curve_template(command)),
            Operation::Command(command, Authority::Distribution) => self.execute_resource_review(command.clone(), true),
            Operation::Command(command, Authority::Family) => self.execute_reviewed(command.clone()),
            Operation::Command(command, Authority::Ordinary) => self.execute(command.clone()),
            Operation::Schedule(date, Some(links)) => self.schedule_with_peer_events(Some(date), |_| Ok(links.clone())),
            Operation::Schedule(date, None) => self.schedule_at(date),
            Operation::ConvertToCompatRules => self.convert_to_compat_rules(),
            Operation::ApplyActuals(date) => self.apply_actuals(date),
            Operation::UpdateProgress(date, ids) => self.update_progress(date, ids.as_deref()),
        }
    }

    /// Exact values the staged copy changes, for the Preview.
    pub(crate) fn review_lines(&self, staged: &Session) -> Result<(Vec<ReviewLine>, bool)> {
        let (before, after) = review_values(self.document(), staged.document())?;
        let mut lines = vec![];
        diff(&mut vec![], Some(&before), Some(&after), &mut lines);
        // Relationships read as predecessor, successor, type and lag, not as numbered rows.
        lines.retain(|l| !l.subject.starts_with("input \u{203a} relationships"));
        lines.extend(relationship_lines(&before["input"]["relationships"], &after["input"]["relationships"], &[]));
        // Finance records are named by their own keys (a funding source, a period, a budget scope),
        // not as numbered rows that shift when one is removed.
        lines.retain(|l| !l.subject.starts_with("finance"));
        lines.extend(finance_lines(&before["finance"], &after["finance"]));
        // The retained file is not reviewed as text: one line says what happened to it.
        let file = |l: &ReviewLine| l.subject == "source xer" || l.subject == "original source xer";
        if lines.iter().any(file) {
            lines.retain(|l| !file(l));
            lines.push(ReviewLine {
                subject: "Original source file".into(),
                field: "Working copy".into(),
                before: "As it was".into(),
                after: "Changed; the original file is kept byte for byte".into(),
            });
        }
        lines = lines.into_iter().map(family_words).collect();
        lines.extend(step_order_lines(&before["activity_steps"], &after["activity_steps"]));
        // A record's schema tag ("sam_..._v1") is storage detail, not something to review.
        lines.retain(|l| !(l.field.rsplit(" \u{203a} ").next() == Some("kind")
            && [&l.before, &l.after].iter().all(|v| v.as_str() == "(none)" || v.starts_with("sam_"))));
        // Options saved on their own keep the last results; they are not cleared.
        let kept = self.state.calculation.is_some() && staged.state.calculation.is_none()
            && staged.state.prior_options_schedule_v1.is_some()
            && crate::json_same(&self.state.document.input, &staged.state.document.input)?;
        if kept {
            lines.push(ReviewLine {
                subject: "Calculated Dates".into(),
                field: "Results".into(),
                before: "Shown from the last Schedule".into(),
                after: "Kept; not recalculated".into(),
            });
        } else {
            calculation_lines(self, staged, &mut lines)?;
        }
        Ok((lines, self.state.calculation.is_some() && staged.state.calculation.is_none() && !kept))
    }

    fn finish_preview(&self, staged: &Session, operations: Vec<Operation>, warn_progress: bool) -> Result<ReviewRoute> {
        let (mut lines, clears_calculation) = self.review_lines(staged)?;
        if let [Operation::Command(command @ (Command::PasteActivities { .. } | Command::RenumberActivities { .. }), _)] = operations.as_slice() {
            lines = activity_move_lines(self, staged, command, lines);
        }
        // A change that re-enters current values (or a Schedule that reproduces the saved results) is accepted
        // silently, as the standard behaviour does nothing then: its Preview has no lines, and applying it adds no Undo step and no
        // revision (`apply_review_preview`: after_hash equals base_hash). It is never refused.
        Ok(ReviewRoute::Review(ReviewPreview {
            revision: self.revision,
            base_hash: hash_state(self)?,
            after_hash: hash_state(staged)?,
            progress_warnings: if warn_progress { progress_warnings(self, staged, &operations) } else { Vec::new() },
            operations,
            lines,
            clears_calculation,
            staged: None,
            moves: None,
        }))
    }

    /// Preview the exact Schedule before a working copy or workspace is changed.
    #[cfg(feature = "local-store")]
    pub fn preview_schedule(&self, workspace: Option<&sam_storage::Workspace>, data_date: Option<&str>) -> Result<ReviewPreview> {
        crate::compat_conversion::require_scheduling(self.document())?;
        let date = data_date.unwrap_or(&self.document().input.project.data_date).to_owned();
        let links = if self.document().interproject_relationships.is_empty() {
            None
        } else {
            Some(crate::closed_project::capture(self.document(), workspace)?)
        };
        self.preview_schedule_operation(Operation::Schedule(date, links))
    }

    /// `preview_schedule` with no workspace (the browser): a link to another project uses the dates the project keeps
    /// for it, as a Schedule with no workspace does (19 Dec 2026: the browser try-out's Schedule refused).
    pub fn preview_schedule_standalone(&self, data_date: Option<&str>) -> Result<ReviewPreview> {
        crate::compat_conversion::require_scheduling(self.document())?;
        let date = data_date.unwrap_or(&self.document().input.project.data_date).to_owned();
        let links = if self.document().interproject_relationships.is_empty() {
            None
        } else {
            Some(crate::closed_project::capture_standalone(self.document())?)
        };
        self.preview_schedule_operation(Operation::Schedule(date, links))
    }

    fn preview_schedule_operation(&self, operation: Operation) -> Result<ReviewPreview> {
        let mut staged = self.staging_copy();
        staged.run_operation(&operation)?;
        match self.finish_preview(&staged, vec![operation], false)? {
            ReviewRoute::Review(mut preview) => {
                preview.moves = Some(crate::schedule_moves::between(self.state(), &staged.state));
                preview.staged = Some(StagedResult {
                    state: staged.state,
                    notices: staged.notices,
                    pending_leveling_cleanup: staged.pending_leveling_cleanup,
                });
                Ok(preview)
            }
            ReviewRoute::Direct => unreachable!("finish_preview always returns a review"),
        }
    }

    /// The Schedule preview of a project held in memory with no workspace (the browser try-out): the same review as
    /// `preview_schedule`, a link to another project taking the saved dates the project retains.
    pub fn preview_schedule_in_memory(&self, data_date: Option<&str>) -> Result<ReviewPreview> {
        crate::compat_conversion::require_scheduling(self.document())?;
        let date = data_date.unwrap_or(&self.document().input.project.data_date).to_owned();
        let links = if self.document().interproject_relationships.is_empty() {
            None
        } else {
            Some(crate::closed_project::capture_standalone(self.document())?)
        };
        self.preview_schedule_operation(Operation::Schedule(date, links))
    }

    #[cfg(feature = "local-store")]
    pub fn route_schedule_for_review(&self, workspace: Option<&sam_storage::Workspace>, data_date: Option<&str>) -> Result<ReviewRoute> {
        self.preview_schedule(workspace, data_date).map(ReviewRoute::Review)
    }

    /// Decide how one desktop Apply proceeds, without changing this Session. A command the
    /// ordinary route accepts is `Direct`. A command the ordinary route refuses for want of
    /// review, and that has a reviewed route, becomes a Preview. Anything else keeps its
    /// own refusal.
    pub fn route_for_review(&self, command: Command) -> Result<ReviewRoute> {
        self.route_for_review_with_progress_warning(command, false)
    }

    pub fn route_for_review_with_progress_warning(&self, command: Command, warn_progress: bool) -> Result<ReviewRoute> {
        // Schedule automatically: decided HERE, once, for every edit the desktop routes, so an
        // ordinary edit gets the same follow-up Schedule in its Preview as the CLI and LAN routes give it.
        let affects = crate::activity_network::command_affects_dates(&command);
        // A1: company code and UDF edits are always reviewed under their family authority.
        if matches!(command, Command::EditStructureCodes { .. } | Command::EditSubjectUdfs { .. }) {
            let operation = Operation::Command(command, Authority::Family);
            let mut staged = self.staging_copy();
            staged.run_operation(&operation)?;
            return self.finish_preview(&staged, vec![operation], false);
        }
        if matches!(command, Command::EditResourceDistribution { .. }) {
            if !self.document().interproject_relationships.is_empty() {
                return Err("Distribution editing of linked projects requires a reviewed group workflow".into());
            }
            let operation = Operation::Command(command, Authority::Distribution);
            let mut staged = self.staging_copy();
            staged.run_operation(&operation)?;
            return self.finish_preview(&staged, vec![operation], false);
        }
        if matches!(command, Command::ConvertToCompatRules) {
            return self.route_conversion_for_review();
        }
        // A new Project ID is always reviewed: the Preview lists the project's own records that follow.
        if matches!(command, Command::RenameProject { .. }) {
            let operation = Operation::Command(command, Authority::Family);
            let mut staged = self.staging_copy();
            let known = staged.notices.len();
            staged.run_operation(&operation)?;
            // What the rename sets aside (saved results it could not carry, an accepted leveling scenario).
            let notes: Vec<ReviewLine> = staged.notices[known.min(staged.notices.len())..].iter().map(|note| ReviewLine {
                subject: "Project ID".into(), field: "Note".into(), before: String::new(), after: note.clone(),
            }).collect();
            let mut route = self.finish_preview(&staged, vec![operation], false)?;
            if let ReviewRoute::Review(preview) = &mut route {
                preview.lines.extend(notes);
            }
            return Ok(route);
        }
        if let Command::UpdateProgress { data_date, activity_ids } = &command {
            if !self.document().interproject_relationships.is_empty() {
                return Err("Activity-network editing of linked projects requires a reviewed group workflow.".into());
            }
            let operation = Operation::UpdateProgress(data_date.clone(), activity_ids.clone());
            let mut staged = self.staging_copy();
            staged.run_operation(&operation)?;
            return self.finish_preview(&staged, vec![operation], false);
        }
        if let Command::ApplyActuals { data_date } = &command {
            if !self.document().interproject_relationships.is_empty() {
                return Err("Activity-network editing of linked projects requires a reviewed group workflow.".into());
            }
            let operation = Operation::ApplyActuals(data_date.clone());
            let mut staged = self.staging_copy();
            staged.run_operation(&operation)?;
            return self.finish_preview(&staged, vec![operation], false);
        }
        // A progress edit is always reviewed, even in a working copy that edits directly.
        // So is a delete with replacement or a merge (UI-03): its Preview lists every reference that moves.
        let plain = if reviewed_families::is_progress_edit(&command) || reviewed_families::is_options_save(&command)
            || reviewed_families::families_of(&command).contains(reviewed_families::Family::NetworkRelationships)
            || crate::replacement::is_replacement(&command) {
            Err("This change is shown in Review Changes first.".to_string())
        } else {
            self.staging_copy().execute(command.clone())
        };
        let plain_error = match plain {
            Ok(()) if affects && crate::activity_network::automatic_due(self, true) => {
                if !self.document().interproject_relationships.is_empty() {
                    return Err("Automatic scheduling of linked projects requires a reviewed group workflow.".into());
                }
                let operation = Operation::Command(command, Authority::Ordinary);
                let mut staged = self.staging_copy();
                staged.run_operation(&operation)?;
                let schedule = Operation::Schedule(staged.document().input.project.data_date.clone(), None);
                staged.run_operation(&schedule)?;
                return self.finish_preview(&staged, vec![operation, schedule], warn_progress);
            }
            Ok(()) => return Ok(ReviewRoute::Direct),
            Err(e) => e,
        };
        let Some(authority) = authority_of(&command) else {
            return Err(plain_error);
        };
        if !self.document().interproject_relationships.is_empty() && !matches!(command, Command::UnlinkActivities { .. }) {
            return Err("Resource editing of linked projects requires a reviewed group workflow".into());
        }
        let operation = Operation::Command(command, authority);
        let mut staged = self.staging_copy();
        staged.run_operation(&operation)?;
        let mut operations = vec![operation];
        if affects && hash_state(&staged)? != hash_state(self)? && crate::activity_network::automatic_due(&staged, true) {
            if !staged.document().interproject_relationships.is_empty() {
                return Err("Automatic scheduling of linked projects requires a reviewed group workflow.".into());
            }
            let schedule = Operation::Schedule(staged.document().input.project.data_date.clone(), None);
            staged.run_operation(&schedule)?;
            operations.push(schedule);
        }
        self.finish_preview(&staged, operations, warn_progress)
    }

    /// Paste, a pasted resource with its calendar and parent, a dialog's OK that sends several commands). Each command
    /// is routed exactly as `route_for_review` routes it, on the copy that already holds the commands before it. When
    /// every one is `Direct`, the answer is `Direct` and the caller runs them with `execute_all` (one Undo step);
    /// when any needs review, the answer is ONE Preview holding all of them, which `apply_review_preview` applies as
    /// one Undo step. A refusal of any command refuses the whole action and nothing is staged.
    pub fn route_all_for_review(&self, commands: Vec<Command>, warn_progress: bool) -> Result<ReviewRoute> {
        if commands.len() == 1 {
            let command = commands.into_iter().next().expect("one command");
            return self.route_for_review_with_progress_warning(command, warn_progress);
        }
        if commands.is_empty() {
            return Err("Enter at least one change".into());
        }
        let mut staged = self.staging_copy();
        let mut operations = Vec::new();
        let mut reviewed = false;
        for command in commands {
            match staged.route_for_review_with_progress_warning(command.clone(), false)? {
                ReviewRoute::Direct => {
                    staged.execute(command.clone())?;
                    operations.push(Operation::Command(command, Authority::Ordinary));
                }
                ReviewRoute::Review(preview) => {
                    reviewed = true;
                    for operation in &preview.operations {
                        staged.run_operation(operation)?;
                    }
                    operations.extend(preview.operations);
                }
            }
        }
        if !reviewed {
            return Ok(ReviewRoute::Direct);
        }
        self.finish_preview(&staged, operations, warn_progress)
    }

    /// Stage the related fields of one resource edit as one undoable proposal.
    pub fn review_resource_changes(&self, changes: Vec<crate::resource_network::Change>) -> Result<ReviewRoute> {
        if changes.is_empty() {
            return Err("Enter at least one resource change".into());
        }
        let mut staged = self.staging_copy();
        let operations = changes.into_iter().map(|change| {
            let command: Command = serde_json::from_value(serde_json::to_value(change).map_err(|e| e.to_string())?)
.map_err(|e| e.to_string())?;
            let authority = authority_of(&command).ok_or("Resource change requires reviewed authority")?;
            Ok(Operation::Command(command, authority))
        }).collect::<Result<Vec<_>>>()?;
        if !self.document().interproject_relationships.is_empty() {
            return Err("Resource editing of linked projects requires a reviewed group workflow".into());
        }
        for operation in &operations {
            staged.run_operation(operation)?;
        }
        self.finish_preview(&staged, operations, false)
    }

    /// Stage several reviewed edits of one form as one undoable proposal, each under the authority its own Review
    /// would hold: the Edit WBS dialog's new WBS Code with its name and parent, as the standard WBS Details
    /// applies them together.
    pub fn review_commands(&self, commands: Vec<Command>) -> Result<ReviewRoute> {
        if commands.is_empty() {
            return Err("Enter at least one change".into());
        }
        if !self.document().interproject_relationships.is_empty() {
            return Err("Editing linked projects requires a reviewed group workflow".into());
        }
        let operations = commands.into_iter().map(|command| {
            let authority = authority_of(&command).ok_or("This change has no reviewed route to stage it with")?;
            Ok(Operation::Command(command, authority))
        }).collect::<Result<Vec<_>>>()?;
        let mut staged = self.staging_copy();
        for operation in &operations {
            staged.run_operation(operation)?;
        }
        self.finish_preview(&staged, operations, false)
    }

    /// the unbound `workspace apply`). Every command is staged on a copy, each under the authority its own Review
    /// would hold, or through the ordinary route when it has no reviewed route, and the whole list becomes one
    /// Preview of exact before and after values. A single command takes exactly the desktop's route first, so its
    /// special Reviews (Update Progress, Apply Actuals, a new Project ID, codes and fields) read the same. Nothing
    /// changes in this Session; `apply_review_preview` applies exactly the Preview, as for any other Review.
    pub fn review_agent_commands(&self, commands: Vec<Command>) -> Result<ReviewPreview> {
        if let [command] = commands.as_slice() {
            if let ReviewRoute::Review(preview) = self.route_for_review_with_progress_warning(command.clone(), true)? {
                return Ok(preview);
            }
        }
        if commands.is_empty() {
            return Err("Enter at least one change".into());
        }
        if !self.document().interproject_relationships.is_empty() {
            return Err("Editing linked projects requires a reviewed group workflow".into());
        }
        let operations: Vec<_> = commands.into_iter().map(|command| {
            let authority = authority_of(&command).unwrap_or(Authority::Ordinary);
            Operation::Command(command, authority)
        }).collect();
        let mut staged = self.staging_copy();
        for operation in &operations {
            staged.run_operation(operation)?;
        }
        match self.finish_preview(&staged, operations, true)? {
            ReviewRoute::Review(preview) => Ok(preview),
            ReviewRoute::Direct => unreachable!("finish_preview always returns a review"),
        }
    }

    /// Stage the wizard's new activity, assignments and links as one undoable proposal. `extra` are the commands
    /// the wizard's later pages send after the activity exists (Duration Type, expenses, activity codes, work
    /// products and documents), each through its own window's command and review authority, so Finish is one
    /// reviewed change and one Undo step as in the standard behaviour (wizard2).
    pub fn review_new_activity(&self, changes: &[crate::activity_network::Change], extra: &[(String, Command)]) -> Result<ReviewRoute> {
        self.review_new_activity_labelled(changes, extra.to_vec())
    }

    /// Rows pasted from a table (pasted_rows.rs): the new activities with their links and start dates and, with `schedule`, the
    /// dates they get, as one proposal and one Undo step.
    pub fn review_pasted_rows(&self, change: crate::activity_network::Change, schedule: bool) -> Result<ReviewPreview> {
        if !self.document().interproject_relationships.is_empty() {
            return Err("Activity-network editing of linked projects requires a reviewed group workflow.".into());
        }
        if !matches!(change, crate::activity_network::Change::AddActivities { .. }) { return Err("Pasted rows can only add activities.".into()); }
        let mut staged = self.staging_copy();
        let mut operations = vec![Operation::Command(change.into(), Authority::Resource)];
        staged.run_operation(&operations[0])?;
        if schedule || crate::activity_network::automatic_due(self, true) {
            let schedule = Operation::Schedule(staged.document().input.project.data_date.clone(), None);
            staged.run_operation(&schedule)?;
            operations.push(schedule);
        }
        match self.finish_preview(&staged, operations, false)? {
            ReviewRoute::Review(preview) => Ok(preview),
            ReviewRoute::Direct => Err("These rows change nothing.".into()),
        }
    }

    fn review_new_activity_labelled(&self, changes: &[crate::activity_network::Change], then: Vec<(String, Command)>) -> Result<ReviewRoute> {
        use crate::activity_network::Change;
        if !self.document().interproject_relationships.is_empty() {
            return Err("Activity-network editing of linked projects requires a reviewed group workflow.".into());
        }
        if !matches!(changes.first(), Some(Change::UpsertActivityPrecise { previous_id: None, .. }))
            || changes[1..].iter().any(|change| !matches!(change,
                Change::AddRelationship { .. } | Change::AssignActivityCalendar { .. } | Change::AddResourceAssignment { .. })) {
            return Err("The wizard can only create an activity and its calendar, assignments and links.".into());
        }
        let mut staged = self.staging_copy();
        let mut operations: Vec<_> = changes.iter().cloned()
.map(|change| Operation::Command(change.into(), Authority::Resource)).collect();
        for operation in &operations { staged.run_operation(operation)?; }
        for (what, command) in then {
            let label = |error: String| if what.is_empty() { error } else { format!("{what}: {error}") };
            match staged.route_for_review(command.clone()).map_err(&label)? {
                ReviewRoute::Direct => {
                    staged.execute(command.clone()).map_err(&label)?;
                    operations.push(Operation::Command(command, Authority::Ordinary));
                }
                ReviewRoute::Review(preview) => {
                    for operation in &preview.operations {
                        staged.run_operation(operation).map_err(&label)?;
                    }
                    operations.extend(preview.operations);
                }
            }
        }
        if crate::activity_network::automatic_due(&staged, true) {
            let schedule = Operation::Schedule(staged.document().input.project.data_date.clone(), None);
            staged.run_operation(&schedule)?;
            operations.push(schedule);
        }
        self.finish_preview(&staged, operations, false)
    }

    /// The standalone desktop's move of a native project to the rules: the same reviewed
    /// change as the CLI's `convert_to_compat_rules`, staged on a copy. The Preview lists the options
    /// that change and every calculated value the rules give differently; Confirm applies
    /// exactly that. An ineligible project is refused in plain words and nothing changes.
    pub fn route_conversion_for_review(&self) -> Result<ReviewRoute> {
        let operation = Operation::ConvertToCompatRules;
        let mut staged = self.staging_copy();
        staged.run_operation(&operation)?;
        self.conversion_preview(&staged, vec![operation])
    }

    /// Commit the persisted desktop conversion against the exact reviewed head.
    #[cfg(feature = "local-store")]
    pub fn commit_conversion_preview(&mut self, store: &mut sam_storage::Workspace, preview: ReviewPreview) -> Result<i64> {
        if !preview.is_persisted_conversion() {
            return Err("Preview a saved project's conversion before committing.".into());
        }
        let mut staged = self.staging_copy();
        staged.apply_review_preview(preview)?;
        let revision = staged.save(store)?;
        *self = staged;
        self.undo.clear();
        self.redo.clear();
        Ok(revision)
    }

    /// Commit the reviewed new Project ID of a saved project at once: the project, its history and every
    /// record naming it move in one workspace transaction. It is one Undo step: Undo stages the old ID again, and
    /// Commit writes that back the same way. The working copy must hold no other unsaved change, so the commit is
    /// exactly the reviewed rename.
    #[cfg(feature = "local-store")]
    pub fn commit_project_rename_preview(&mut self, store: &mut sam_storage::Workspace, preview: ReviewPreview) -> Result<i64> {
        if !preview.is_project_rename() {
            return Err("Preview a saved project's new Project ID before committing it.".into());
        }
        if self.dirty() {
            return Err("Commit or undo the other changes first: a new Project ID is written at once, on its own. Nothing was changed.".into());
        }
        let before = (self.state.clone(), self.notices.clone(), self.pending_leveling_cleanup);
        let mut staged = self.staging_copy();
        staged.apply_review_preview(preview)?;
        let revision = staged.save(store)?;
        let mut undo = std::mem::take(&mut self.undo);
        if undo.len() == 50 {
            undo.remove(0);
        }
        undo.push(crate::snapshot(before.0, before.1, before.2, &staged.state));
        *self = staged;
        self.undo = undo;
        self.redo.clear();
        Ok(revision)
    }

    /// The Preview of a conversion: its own record of the changes, in the dialog's words.
    fn conversion_preview(&self, staged: &Session, operations: Vec<Operation>) -> Result<ReviewRoute> {
        let current = staged.state.compat_conversion_v2.as_ref();
        let report = current.or_else(|| staged.state.calculation.as_ref().and_then(|c| c.compat_conversion_v1.as_ref()))
.ok_or("The conversion produced no record of its changes. Nothing was changed.")?;
        let mut lines = Vec::new();
        if current.is_none() {
            lines.push(ReviewLine {
                subject: "Schedule Options".into(),
                field: "Scheduling rules".into(),
                before: "SAM's built-in rules".into(),
                after: "Source rules".into(),
            });
        }
        for option in &report.options {
            lines.push(ReviewLine { subject: "Schedule Options".into(), field: option.option.clone(), before: option.before.clone(), after: option.after.clone() });
        }
        // The driving predecessors are saved joined by a tab; the review names them in a list.
        fn shown(field: &str, value: &str) -> String {
            use sam_engine::compat::driving_flag::{DRIVING_PREDS_KEY, driving_predecessors};
            if field != DRIVING_PREDS_KEY || value == "(none)" {
                return value.to_string();
            }
            let ids = driving_predecessors(value);
            if ids.is_empty() { "no driving predecessor".to_string() } else { ids.join(", ") }
        }
        for date in &report.dates {
            lines.push(ReviewLine {
                subject: format!("Calculated {}", date.activity),
                field: calculated_label(&date.field),
                before: shown(&date.field, &date.before),
                after: shown(&date.field, &date.after),
            });
        }
        lines.extend(report.disposition.iter().map(|disposition| ReviewLine {
            subject: "Conversion".into(),
            field: "Disposition".into(),
            before: String::new(),
            after: disposition.clone(),
        }));
        Ok(ReviewRoute::Review(ReviewPreview {
            revision: self.revision,
            base_hash: hash_state(self)?,
            after_hash: hash_state(staged)?,
            progress_warnings: Vec::new(),
            operations,
            lines,
            clears_calculation: false,
            staged: None,
            moves: None,
        }))
    }

    /// The shared (LAN) desktop: the server staged `commands` through the activity-network
    /// route and returned the resulting state. This lists the exact before and after values
    /// of that server state against this working copy, with the same rows, labels and
    /// wording as a standalone Apply. It never changes this Session, and the Preview is
    /// not applied here: Confirm commits the server's Preview instead.
    pub fn review_server_preview(&self, staged: &Session, commands: Vec<Command>) -> Result<ReviewPreview> {
        self.review_server_preview_with_progress_warning(staged, commands, false)
    }

    pub fn review_server_preview_with_progress_warning(&self, staged: &Session, commands: Vec<Command>, warn_progress: bool) -> Result<ReviewPreview> {
        let converting = matches!(commands.as_slice(), [Command::ConvertToCompatRules]);
        let operations = commands.into_iter().map(|command| Operation::Command(command, Authority::Resource)).collect();
        let route = if converting { self.conversion_preview(staged, operations)? } else { self.finish_preview(staged, operations, warn_progress)? };
        match route {
            ReviewRoute::Review(preview) => Ok(preview),
            ReviewRoute::Direct => unreachable!("finish_preview always returns a review"),
        }
    }

    /// Preview changes (a resource's code or field, a code type, a Global or EPS activity code): Commit makes the same
    /// change in each of them, in the same transaction. Empty when the Preview changes no shared record. Only a code or
    /// field edit is staged again to find out; a Schedule or any other edit lists nothing more.
    #[cfg(feature = "local-store")]
    pub fn shared_review_lines(&self, store: &sam_storage::Workspace, preview: &ReviewPreview) -> Result<Vec<ReviewLine>> {
        let shares = preview.operations.iter().any(|operation| matches!(operation, Operation::Command(
            Command::EditStructureCodes { .. } | Command::EditSubjectUdfs { .. } | Command::SaveActivityCodeDefinition { .. }
                | Command::SaveActivityCodeDirectoryEntry { .. } | Command::RemoveActivityCodeDefinition { .. }
                | Command::SaveActivityCodeValue { .. } | Command::SetActivityCodeValueParent { .. } | Command::RemoveActivityCodeValue { .. }
                | Command::MoveActivityCodeValue { .. } | Command::SetActivityCodeSecure { .. } | Command::SetActivityCodeValueColor { .. }
                | Command::EditResource { .. } | Command::SetResourceGeneral { .. } | Command::SetResourcePrice { .. } | Command::SetDatedResourcePrices { .. }
                | Command::SetResourceCapacity { .. } | Command::SetDatedResourceCapacities { .. } | Command::SetResourceParent { .. }
                | Command::AssignResourceCalendar { .. } | Command::EditResourceDetails { .. },
            _,
)));
        if !shares || self.revision <= 0 || !crate::adopt::eligible(self.document()) {
            return Ok(Vec::new());
        }
        let mut staged = self.staging_copy();
        for operation in &preview.operations {
            staged.run_operation(operation)?;
        }
        let followers = crate::enterprise_sharing::followers_over(store, &self.state, &staged.state, &[self.stored_id.as_str()])?;
        Ok(crate::enterprise_sharing::review_lines(&followers))
    }

    /// Apply exactly the confirmed Preview to this working copy as one Undo step.
    /// Refuses, changing nothing, when the working copy is no longer the state it was
    /// previewed on or the result differs from the Preview. Commit still saves separately.
    pub fn apply_review_preview(&mut self, mut preview: ReviewPreview) -> Result<()> {
        self.require_whole()?;
        if self.revision != preview.revision || hash_state(self)? != preview.base_hash {
            return Err("Project changed since preview; preview the change again.".into());
        }
        if let Some(staged) = preview.staged.take() {
            // The state is the one the Preview was staged from (checked above), so the staged result is the result the
            // same Schedule gives here; its hash is the Preview's own after_hash.
            let StagedResult { state, notices, pending_leveling_cleanup } = staged;
            let previous_state = std::mem::replace(&mut self.state, state);
            let previous_notices = std::mem::replace(&mut self.notices, notices);
            let previous_pending = std::mem::replace(&mut self.pending_leveling_cleanup, pending_leveling_cleanup);
            self.last_renames = vec![];
            // Nothing differs (a Schedule that reproduces the saved results): no Undo step.
            if preview.after_hash != preview.base_hash {
                if self.undo.len() == 50 {
                    self.undo.remove(0);
                }
                self.undo.push(crate::snapshot(previous_state, previous_notices, previous_pending, &self.state));
                self.redo.clear();
            }
            self.update_dirty();
            // The state now is exactly the staged one, whose identity the Preview carries (r30-speed).
            if let Ok(mut held) = self.state_hash.lock() {
                *held = Some((self.change_stamp, preview.after_hash.clone()));
            }
            return Ok(());
        }
        let state = self.state.clone();
        let notices = self.notices.clone();
        let pending = self.pending_leveling_cleanup;
        // The steps are set aside, not copied (r30-speed): every branch below puts them back, and a copy of fifty whole
        // states was made for each reviewed edit.
        let undo = std::mem::take(&mut self.undo);
        let redo = std::mem::take(&mut self.redo);
        let renames = self.last_renames.clone();
        let mut outcome = Ok(());
        for operation in &preview.operations {
            if let Err(e) = self.run_operation(operation) {
                outcome = Err(e);
                break;
            }
        }
        if outcome.is_ok() && hash_state(self)? != preview.after_hash {
            outcome = Err("The result differs from the Preview; nothing was changed.".into());
        }
        match outcome {
            Err(e) => {
                self.state = state;
                self.notices = notices;
                self.pending_leveling_cleanup = pending;
                self.undo = undo;
                self.redo = redo;
                self.last_renames = renames;
                self.update_dirty();
                Err(e)
            }
            Ok(()) if hash_state(self)? == preview.base_hash => {
                // Nothing differs (a Schedule that reproduces the saved results): no Undo step.
                self.undo = undo;
                self.redo = redo;
                self.update_dirty();
                Ok(())
            }
            Ok(()) => {
                self.undo = undo;
                if self.undo.len() == 50 {
                    self.undo.remove(0);
                }
                self.undo.push(crate::snapshot(state, notices, pending, &self.state));
                self.redo.clear();
                self.update_dirty();
                Ok(())
            }
        }
    }
}

// ---- exact value listing ------------------------------------------------------------

fn calculation_lines(before: &Session, after: &Session, out: &mut Vec<ReviewLine>) -> Result<()> {
    // Read in place (r30-speed): the results of a large project were copied into two maps of maps of text just to be compared,
    // and almost every activity is unchanged. The listing is the same: the activities of the first Schedule in ID order, then
    // those only in the second, each with its changed values in key order; a later row of a repeated ID stands for the ID.
    type Rows<'a> = std::collections::BTreeMap<&'a str, &'a std::collections::BTreeMap<String, String>>;
    fn rows(session: &Session) -> Rows<'_> {
        session.state.calculation.as_ref().map(|c| {
            c.activities.iter().map(|a| (a.key.activity.as_str(), &a.values)).collect()
        }).unwrap_or_default()
    }
    // Values that carry no result for the planner (the engine's own working fields) are not listed.
    let listed = |k: &str| !k.starts_with("sam_") || matches!(k,
        sam_domain::assignments::RESULT_FIELD | sam_domain::assignments::LATE_WINDOW_FIELD
        | sam_domain::costs::RESULT_FIELD | sam_engine::SCHEDULE_COMPATIBILITY_FIELD);
    let (old, new) = (rows(before), rows(after));
    let empty = Default::default();
    for id in old.keys().chain(new.keys().filter(|k| !old.contains_key(*k))) {
        let (a, b) = (old.get(id).copied().unwrap_or(&empty), new.get(id).copied().unwrap_or(&empty));
        // Whole maps equal: so are the listed values.
        if a == b {
            continue;
        }
        for key in a.keys().filter(|k| listed(k)).chain(b.keys().filter(|k| listed(k) && !a.contains_key(*k))) {
            if a.get(key) != b.get(key) {
                out.push(ReviewLine {
                    subject: format!("Calculated {id}"),
                    field: calculated_label(key),
                    before: a.get(key).cloned().unwrap_or_else(|| "(none)".into()),
                    after: b.get(key).cloned().unwrap_or_else(|| "(none)".into()),
                });
            }
        }
    }
    Ok(())
}

/// A Paste or Renumber reads as whole activities: each new or renumbered activity shows its
/// Activity ID, name and WBS, and every assignment it carries shows its resource, units and
/// cost. The generic leaf values of an activity that is a faithful copy of its source (only
/// the ID, WBS and assignments differ) are replaced by one line saying so; any other changed
/// value stays listed exactly as the generic comparison found it.
fn activity_move_lines(before: &Session, after: &Session, command: &Command, generic: Vec<ReviewLine>) -> Vec<ReviewLine> {
    // (source id, new id, the source stays or moves in place)
    let pairs: Vec<(String, String, bool)> = match command {
        Command::RenumberActivities { rows } => rows.iter().map(|r| (r.original.clone(), r.proposed.clone(), true)).collect(),
        Command::PasteActivities { rows, cut, .. } => rows.iter().map(|r| (r.original.clone(), r.proposed.clone(), *cut)).collect(),
        _ => return generic,
    };
    let (old_doc, new_doc) = (before.document(), after.document());
    let (Ok(old_json), Ok(new_json)) = (serde_json::to_value(old_doc), serde_json::to_value(new_doc)) else { return generic };
    let record = |doc: &Value, id: &str| doc["input"]["activities"].as_array().and_then(|a| a.iter().find(|v| v["id"] == id)).cloned();
    let name = |doc: &Value, id: &str| doc["activity_names"][id].as_str().map(str::to_string);
    let plain = |value: Option<&Value>| show(value);
    let mut lines = vec![];
    let mut covered: Vec<String> = vec![];
    let mut names: Vec<String> = vec![];
    for (source, new, existed) in &pairs {
        let (Some(old_rec), Some(new_rec)) = (record(&old_json, source), record(&new_json, new)) else { continue };
        let subject = format!("Activity {new}");
        let was = |v: String| if *existed { v } else { "(none)".to_string() };
        // The ID, name and WBS always show, so a renumber lists what the activity is called and
        // where it sits even when only the ID changes.
        let mut push_line = |field: &str, b: String, a: String| {
            if b != a || matches!(field, "Name" | "WBS") {
                lines.push(ReviewLine { subject: subject.clone(), field: field.to_string(), before: b, after: a });
            }
        };
        push_line("Activity ID", was(source.clone()), new.clone());
        push_line("Name", was(name(&old_json, source).unwrap_or_else(|| "(none)".into())), name(&new_json, new).unwrap_or_else(|| "(none)".into()));
        push_line("WBS", was(plain(old_rec.get("wbs"))), plain(new_rec.get("wbs")));
        if !*existed {
            push_line("Duration hours", "(none)".into(), plain(new_rec.get("duration_hours")));
        }
        // Everything but the ID, WBS and assignments, compared with the source record.
        let strip = |mut v: Value| {
            if let Some(o) = v.as_object_mut() {
                for key in ["id", "wbs", "resources"] {
                    o.remove(key);
                }
            }
            v
        };
        let faithful = strip(old_rec.clone()) == strip(new_rec.clone());
        if faithful {
            covered.push(new.clone());
            if *existed {
                covered.push(source.clone());
            }
            names.push(new.clone());
            names.push(source.clone());
            if !*existed {
                push_line("Other fields", "(none)".into(), format!("copied unchanged from {source}"));
            }
        }
        // Each assignment the activity carries after the move.
        let old_assignments = old_rec["resources"].as_array().cloned().unwrap_or_default();
        for resource in new_rec["resources"].as_array().cloned().unwrap_or_default() {
            let Some(rid) = resource["resource_id"].as_str() else { continue };
            let prior = old_assignments.iter().find(|r| r["resource_id"] == rid);
            let sub = format!("Activity {new} \u{203a} Resource {rid}");
            let mut field = |label: &str, key: &str| {
                let before_text = if *existed { show(prior.and_then(|p| p.get(key))) } else { "(none)".to_string() };
                lines.push(ReviewLine { subject: sub.clone(), field: label.to_string(), before: before_text, after: show(resource.get(key)) });
            };
            field("Planned units (h)", "planned_units_hours");
            field("Remaining units (h)", "remaining_units_hours");
            if resource.get("actual_units_hours").is_some() || prior.is_some_and(|p| p.get("actual_units_hours").is_some()) {
                field("Actual units (h)", "actual_units_hours");
            }
            if resource.get("actual_cost").is_some() || prior.is_some_and(|p| p.get("actual_cost").is_some()) {
                field("Actual cost", "actual_cost");
            }
        }
    }
    // A relationship that only follows a renumbered or cut Activity ID reads as a change of
    // predecessor or successor; the others read as ordinary added, removed or changed links.
    let moved: Vec<(String, String)> = pairs.iter().filter(|(a, b, existed)| *existed && a != b).map(|(a, b, _)| (a.clone(), b.clone())).collect();
    lines.extend(relationship_lines(&old_json["input"]["relationships"], &new_json["input"]["relationships"], &moved));
    // Keep every other changed value, dropping only what the lines above already say.
    let drops = |l: &ReviewLine| {
        l.subject.starts_with("input \u{203a} relationships") || l.subject.starts_with("Relationship ") ||
        covered.iter().any(|id| {
            let base = format!("input \u{203a} activities \u{203a} {id}");
            l.subject == base || l.subject.starts_with(&format!("{base} \u{203a} "))
        }) || (l.field == "Name" && names.iter().any(|n| l.subject == format!("Activity {n}")))
    };
    lines.extend(generic.into_iter().filter(|l| !drops(l)));
    lines
}

fn relationship_type_words(code: &str) -> String {
    match code {
        "FS" => "Finish to Start", "SS" => "Start to Start", "FF" => "Finish to Finish", "SF" => "Start to Finish", other => other,
    }.to_string()
}

/// Relationship rows in the desktop's words. `moved` maps an old Activity ID to its new one;
/// a link that exists after the move with the same type and lag between the mapped ends is
/// listed once as a changed predecessor and successor rather than as a removal and an addition.
fn relationship_lines(before: &Value, after: &Value, moved: &[(String, String)]) -> Vec<ReviewLine> {
    type Link = (String, String, String, String);
    let read = |v: &Value| -> Vec<Link> {
        v.as_array().map(|rows| rows.iter().filter_map(|r| Some((
            r["predecessor"].as_str()?.to_string(), r["successor"].as_str()?.to_string(),
            r["type"].as_str()?.to_string(), show(r.get("lag_hours")),
))).collect()).unwrap_or_default()
    };
    let (mut old, mut new) = (read(before), read(after));
    let end = |id: &str| moved.iter().find(|(a, _)| a == id).map_or(id.to_string(), |(_, b)| b.clone());
    let mut lines = vec![];
    // Unchanged links dominate a large selected-set removal. Compare them by sorted row value.
    let old_rows: std::collections::BTreeSet<_> = old.into_iter().collect();
    let new_rows: std::collections::BTreeSet<_> = new.into_iter().collect();
    old = old_rows.difference(&new_rows).cloned().collect();
    new = new_rows.difference(&old_rows).cloned().collect();
    // Links whose ends were renumbered: same type and lag.
    let mut i = 0;
    while i < old.len() {
        let (p, s, t, l) = old[i].clone();
        let target = (end(&p), end(&s), t.clone(), l.clone());
        let found = if target.0 != p || target.1 != s { new.iter().position(|n| *n == target) } else { None };
        if let Some(j) = found {
            let subject = format!("Relationship {} \u{203a} {}", target.0, target.1);
            if p != target.0 { lines.push(ReviewLine { subject: subject.clone(), field: "Predecessor".into(), before: p, after: target.0.clone() }); }
            if s != target.1 { lines.push(ReviewLine { subject, field: "Successor".into(), before: s, after: target.1.clone() }); }
            old.remove(i); new.remove(j);
        } else { i += 1; }
    }
    // The same two activities with a different type or lag.
    let mut i = 0;
    while i < old.len() {
        let (p, s, t, l) = old[i].clone();
        if let Some(j) = new.iter().position(|n| n.0 == p && n.1 == s) {
            let subject = format!("Relationship {p} \u{203a} {s}");
            if new[j].2 != t { lines.push(ReviewLine { subject: subject.clone(), field: "Relationship Type".into(), before: relationship_type_words(&t), after: relationship_type_words(&new[j].2) }); }
            if new[j].3 != l { lines.push(ReviewLine { subject, field: "Lag (hours)".into(), before: l, after: new[j].3.clone() }); }
            old.remove(i); new.remove(j);
        } else { i += 1; }
    }
    let describe = |t: &str, l: &str| format!("{}, lag {l} h", relationship_type_words(t));
    for (p, s, t, l) in old {
        lines.push(ReviewLine { subject: format!("Relationship {p} \u{203a} {s}"), field: "Relationship".into(), before: describe(&t, &l), after: "(none)".into() });
    }
    for (p, s, t, l) in new {
        lines.push(ReviewLine { subject: format!("Relationship {p} \u{203a} {s}"), field: "Relationship".into(), before: "(none)".into(), after: describe(&t, &l) });
    }
    lines
}

/// One record of the project's finance list as the Preview names it: its subject, and its
/// fields in the Finance dialogs' own words.
/// A list of stored rows as "N rows" with a short checksum, so a change to their contents is a visible change.
fn counted(rows: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let count = rows.as_array().map_or(0, Vec::len);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    rows.to_string().hash(&mut hasher);
    format!("{count} row(s), checksum {:08x}", hasher.finish() as u32)
}

fn finance_record(value: &Value) -> Option<(String, String, Vec<(&'static str, String)>)> {
    let text = |key: &str| value[key].as_str().unwrap_or("").to_string();
    let money = |key: &str| if value[key].is_null() { "(none)".to_string() } else { show(Some(&value[key])) };
    let scope = |v: &Value| match v["kind"].as_str() {
        Some("wbs") => format!("WBS {}", v["id"].as_str().unwrap_or("")),
        _ => "Project".to_string(),
    };
    Some(match value["kind"].as_str()? {
        "sam_funding_source_v1" => (
            format!("source:{}", text("id")),
            format!("Funding source {}", text("id")),
            vec![
                ("Name", text("name")),
                ("Parent source", value["parent_id"].as_str().unwrap_or("(none)").to_string()),
                ("Enterprise source", value["enterprise_id"].as_str().unwrap_or("(none)").to_string()),
            ],
),
        "sam_project_funding_v1" => (
            format!("funding:{}", text("source_id")),
            format!("Funding allocation {}", text("source_id")),
            vec![("Amount", money("amount")), ("Share (%)", value["share_percent"].as_str().unwrap_or("(none)").to_string())],
),
        "sam_budget_v1" => {
            let name = scope(&value["scope"]);
            (format!("budget:{name}"), format!("Budget {name}"), vec![("Original budget", money("original")), ("Current budget", money("current"))])
        }
        "sam_spending_plan_v1" => (
            format!("spending:{}", text("id")),
            format!("Spending {}", text("id")),
            vec![
                ("Scope", scope(&value["scope"])),
                ("Date", text("date")),
                ("Amount", money("amount")),
                ("Financial period", value["period_id"].as_str().unwrap_or("(none)").to_string()),
            ],
),
        "sam_financial_calendar_v1" => (
            format!("calendar:{}", text("id")),
            format!("Financial calendar {}", text("id")),
            vec![("Name", text("name"))],
),
        "sam_financial_period_v1" => (
            format!("period:{}", text("id")),
            format!("Financial period {}", text("id")),
            vec![("Calendar", text("calendar_id")), ("Name", text("name")), ("Start", text("start")), ("End", text("end"))],
),
        "sam_benefit_plan_v1" => (
            format!("benefit:{}", text("id")),
            format!("Benefit {}", text("id")),
            vec![
                ("Scope", scope(&value["scope"])),
                ("Date", text("date")),
                ("Amount", money("amount")),
                ("Financial period", value["period_id"].as_str().unwrap_or("(none)").to_string()),
            ],
),
        "sam_budget_log_v1" => (
            format!("budget_log:{}", text("id")),
            format!("Budget log entry {}", text("id")),
            vec![
                ("Scope", scope(&value["scope"])),
                ("Date", text("date")),
                ("Currency", text("currency")),
                ("Amount", text("amount")),
                ("Status", value["status"].as_str().map_or_else(|| value["status"].to_string(), str::to_string)),
                ("Responsible", value["responsible"].as_str().unwrap_or("(none)").to_string()),
                ("Reason", value["reason"].as_str().unwrap_or("(none)").to_string()),
            ],
),
        "sam_budget_spread_v1" => {
            let name = scope(&value["scope"]);
            (format!("spread:{name}"), format!("Budget spread {name}"), vec![
                ("Financial calendar", text("calendar_id")),
                ("First period", text("first_period")),
                ("Last period", text("last_period")),
            ])
        }
        "sam_period_performance_v1" => (
            format!("performance:{}", text("period_id")),
            format!("Stored performance of period {}", text("period_id")),
            vec![
                ("Data Date", text("data_date")),
                ("Period rows", counted(&value["rows"])),
                ("Activity rows", counted(&value["activities"])),
            ],
),
        "sam_wbs_milestone_v1" => (
            format!("milestone:{}", text("id")),
            format!("WBS milestone {}", text("id")),
            vec![
                ("WBS", text("wbs_id")),
                ("Name", text("name")),
                ("Weight", value["weight"].to_string()),
                ("Activity", value["activity_id"].as_str().unwrap_or("(none)").to_string()),
            ],
),
        "sam_wbs_resource_qty_v1" => {
            let who = value["resource_id"].as_str().or_else(|| value["role_id"].as_str()).unwrap_or("").to_string();
            (format!("wbs_qty:{}:{who}", text("wbs_id")), format!("WBS {} quantity of {who}", text("wbs_id")), vec![("Buckets", counted(&value["rows"]))])
        }
        "sam_wbs_ev_technique_v1" => (
            format!("technique:{}", text("wbs_id")),
            format!("WBS technique {}", text("wbs_id")),
            vec![
                ("Percent complete technique", value["technique"].to_string()),
                ("Estimate to complete technique", value.get("etc").map_or_else(|| "Remaining cost and units".into(), Value::to_string)),
            ],
),
        "sam_independent_etc_v1" => {
            let name = scope(&value["scope"]);
            (format!("independent_etc:{name}"), format!("Independent ETC for {name}"), vec![
                ("Labor hours", value["labor_hours"].as_str().unwrap_or("(none)").to_owned()),
                ("Total cost", money("cost")),
            ])
        }
        _ => return None,
    })
}

/// Exact before and after values of the project's finance records, one row per changed field.
fn finance_lines(before: &Value, after: &Value) -> Vec<ReviewLine> {
    let rows = |v: &Value| v.as_array().map(|a| a.iter().filter_map(finance_record).collect::<Vec<_>>()).unwrap_or_default();
    let (old, new) = (rows(before), rows(after));
    let mut keys: Vec<&String> = new.iter().map(|r| &r.0).collect();
    for r in &old {
        if !keys.contains(&&r.0) {
            keys.push(&r.0);
        }
    }
    let mut lines = vec![];
    for key in keys {
        let (a, b) = (old.iter().find(|r| &r.0 == key), new.iter().find(|r| &r.0 == key));
        let subject = b.or(a).map(|r| r.1.clone()).unwrap_or_default();
        let fields = b.or(a).map(|r| r.2.iter().map(|f| f.0).collect::<Vec<_>>()).unwrap_or_default();
        let whole = a.is_none() || b.is_none();
        let mut listed = 0;
        for (i, field) in fields.iter().enumerate() {
            let was = a.map_or_else(|| "(none)".to_string(), |r| r.2[i].1.clone());
            let now = b.map_or_else(|| "(none)".to_string(), |r| r.2[i].1.clone());
            // An added or removed record lists its fields that hold a value; an edit lists what changed.
            let shown = if whole { was != "(none)" || now != "(none)" } else { was != now };
            if shown {
                listed += 1;
                lines.push(ReviewLine { subject: subject.clone(), field: (*field).into(), before: was, after: now });
            }
        }
        // A record with no value at all (a budget with neither amount) still appears once.
        if whole && listed == 0 {
            if let Some(field) = fields.first() {
                lines.push(ReviewLine { subject: subject.clone(), field: (*field).into(), before: "(none)".into(), after: "(none)".into() });
            }
        }
    }
    lines
}

/// The dialogs' own words for the activity-keyed collections.
fn family_words(mut line: ReviewLine) -> ReviewLine {
    // The project's own ID reads as Project Details names it.
    if line.subject == "input \u{203a} project" && line.field == "id" {
        line.subject = "Project".into();
        line.field = "Project ID".into();
        return line;
    }
    // What the retained file calls a renamed project or WBS element.
    if line.subject == "source project ids" {
        line.subject = "Original source file".into();
        line.field = format!("Project {} read as", line.field);
        return line;
    }
    if line.subject == "wbs source codes" {
        line.subject = format!("WBS {}", line.field);
        line.field = "Code in the original source file".into();
        return line;
    }
    // Schedule Options read as the Options dialog names them.
    if line.subject == "settings" {
        if let Some((key, label)) = crate::schedule_options::LABELS.iter().find(|(key, _)| key.replace('_', " ") == line.field) {
            let words = |text: &str| -> String {
                match text {
                    "true" => "Selected".to_string(),
                    "false" => "Not selected".to_string(),
                    other => crate::schedule_options::value_words(key, &serde_json::from_str(other).unwrap_or_else(|_| Value::String(other.to_string()))),
                }
            };
            line.subject = "Schedule Options".into();
            line.field = (*label).into();
            line.before = words(&line.before);
            line.after = words(&line.after);
        } else if line.field == "origin" || line.field == "default project" || line.field == "calculation rules" {
            line.subject = "Schedule Options".into();
        }
        return line;
    }
    if line.subject == "activity names" {
        line.subject = format!("Activity {}", line.field);
        line.field = "Name".into();
        return line;
    }
    for (stored, words) in [("activity notes", "Notes"), ("activity steps", "Steps"), ("activity details", "Activity details"), ("project issues", "Issues"), ("thresholds", "Thresholds")] {
        if line.subject == stored || line.subject.starts_with(&format!("{stored} \u{203a} ")) {
            line.subject = format!("{words}{}", &line.subject[stored.len()..]);
            break;
        }
    }
    line
}

fn identity(value: &Value) -> Option<String> {
    let object = value.as_object()?;
    // A note is named by its activity and topic, a step by its activity and step.
    if let (Some(Value::String(a)), Some(Value::String(t))) = (object.get("activity_id"), object.get("topic_id")) {
        return Some(format!("{a} / {t}"));
    }
    if let (Some(Value::String(a)), Some(Value::String(i)), true) = (object.get("activity_id"), object.get("id"), object.contains_key("completed")) {
        return Some(format!("{a} / {i}"));
    }
    for key in ["id", "resource_id", "activity_id", "code", "effective", "effective_date", "date", "start"] {
        if let Some(Value::String(s)) = object.get(key) {
            return Some(s.clone());
        }
    }
    None
}

/// A calculated value reads as the desktop's own columns and Status page name it, never as
/// its stored field id. A value the desktop has no column for reads in plain words.
pub fn calculated_label(key: &str) -> String {
    match key {
        "early_start_date" => "early start".to_string(),
        "early_end_date" => "early finish".to_string(),
        "late_start_date" => "late start".to_string(),
        "late_end_date" => "late finish".to_string(),
        "act_start_date" => "actual start".to_string(),
        "act_end_date" => "actual finish".to_string(),
        "total_float_hr_cnt" => "total float".to_string(),
        "free_float_hr_cnt" => "free float".to_string(),
        "remain_drtn_hr_cnt" => "remaining duration".to_string(),
        // SAM's own result names the conversion review lists (compat_conversion::REVIEWED_SAM_FIELDS).
        "sam_longest_path_v1" => "longest path".to_string(),
        "sam_longest_path_reason_v1" => "longest path not calculated because".to_string(),
        sam_engine::compat::driving_flag::DRIVING_PREDS_KEY => "driving predecessors".to_string(),
        other => {
            let words: Vec<&str> = other
.split('_')
.filter(|w| !w.is_empty())
.map(|w| match w {
                    "drtn" => "duration",
                    "hr" => "hours",
                    "cnt" => "count",
                    "qty" => "quantity",
                    "end" => "finish",
                    "act" => "actual",
                    "remain" => "remaining",
                    "target" => "planned",
                    "cost" => "cost",
                    w => w,
                })
.collect();
            words.join(" ")
        }
    }
}

fn readable(key: &str) -> String {
    key.replace('_', " ")
}

fn show(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "(none)".into(),
        Some(Value::String(s)) => {
            if s.is_empty() { "(empty)".into() } else { s.clone() }
        }
        Some(Value::Object(o)) if is_money(value) => {
            format!("{} {}", show(o.get("amount")), show(o.get("currency")))
        }
        Some(other) => other.to_string(),
    }
}

fn is_money(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Object(o)) if o.len() == 2 && o.contains_key("amount") && o.contains_key("currency"))
}

fn is_empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(o)) => o.is_empty(),
        _ => false,
    }
}

fn push(path: &[(String, bool)], before: Option<&Value>, after: Option<&Value>, out: &mut Vec<ReviewLine>) {
    let split = path.iter().rposition(|(_, keyed)| *keyed).map_or(0, |i| i + 1);
    let join = |segments: &[(String, bool)]| segments.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>().join(" \u{203a} ");
    let (subject, field) = if split == 0 {
        (join(&path[..path.len().saturating_sub(1)]), path.last().map(|(s, _)| s.clone()).unwrap_or_default())
    } else {
        (join(&path[..split]), join(&path[split..]))
    };
    out.push(ReviewLine { subject, field, before: show(before), after: show(after) });
}

/// Lists every leaf value that differs, naming rows by their identity.
/// The two documents as the values the listing compares (r30-speed). Building the whole value tree of a large project twice
/// cost most of a Schedule Preview, and nearly all of it is the same on both sides, so a part whose text is the same on
/// both sides (a top-level part, or a part of `input`) is left out of both trees: the listing never reads a part that is
/// equal on both sides (`diff` lists nothing for equal values, and an absent part reads as empty to the helpers that index
/// into `input` and `finance`). A part that differs is built whole, exactly as `serde_json::to_value` builds it.
fn review_values(before: &sam_domain::workspace::ProjectDocument, after: &sam_domain::workspace::ProjectDocument) -> Result<(Value, Value)> {
    use serde_json::{Map, value::RawValue};
    use std::collections::BTreeMap;
    let whole = || -> Result<(Value, Value)> {
        Ok((serde_json::to_value(before).map_err(crate::error)?, serde_json::to_value(after).map_err(crate::error)?))
    };
    let (Ok(b_text), Ok(a_text)) = (serde_json::to_string(before), serde_json::to_string(after)) else { return whole() };
    type Parts<'a> = BTreeMap<String, &'a RawValue>;
    fn parts(text: &str) -> Option<Parts<'_>> {
        serde_json::from_str::<Parts<'_>>(text).ok()
    }
    fn built(raw: Option<&&RawValue>) -> Option<Value> {
        raw.map(|raw| serde_json::from_str::<Value>(raw.get()).unwrap_or(Value::Null))
    }
    let (Some(b_parts), Some(a_parts)) = (parts(&b_text), parts(&a_text)) else { return whole() };
    let (mut left, mut right) = (Map::new(), Map::new());
    for key in b_parts.keys().chain(a_parts.keys().filter(|k| !b_parts.contains_key(*k))) {
        let (x, y) = (b_parts.get(key), a_parts.get(key));
        if let (Some(x), Some(y)) = (x, y) {
            if x.get() == y.get() {
                continue;
            }
            if key == "input" {
                if let (Some(xi), Some(yi)) = (parts(x.get()), parts(y.get())) {
                    let (mut li, mut ri) = (Map::new(), Map::new());
                    for inner in xi.keys().chain(yi.keys().filter(|k| !xi.contains_key(*k))) {
                        let (p, q) = (xi.get(inner), yi.get(inner));
                        if let (Some(p), Some(q)) = (p, q) && p.get() == q.get() {
                            continue;
                        }
                        if let Some(v) = built(p) { li.insert(inner.clone(), v); }
                        if let Some(v) = built(q) { ri.insert(inner.clone(), v); }
                    }
                    left.insert(key.clone(), Value::Object(li));
                    right.insert(key.clone(), Value::Object(ri));
                    continue;
                }
            }
        }
        if let Some(v) = built(x) { left.insert(key.clone(), v); }
        if let Some(v) = built(y) { right.insert(key.clone(), v); }
    }
    Ok((Value::Object(left), Value::Object(right)))
}

fn diff(path: &mut Vec<(String, bool)>, before: Option<&Value>, after: Option<&Value>, out: &mut Vec<ReviewLine>) {
    if is_empty(before) && is_empty(after) {
        return;
    }
    // the unchanged ones are not walked one value at a time).
    if before == after {
        return;
    }
    match (before, after) {
        (Some(Value::Object(a)), Some(Value::Object(b)))
            if !(is_money(before) && is_money(after)) =>
        {
            let mut keys: Vec<&String> = a.keys().collect();
            for k in b.keys() {
                if !a.contains_key(k) {
                    keys.push(k);
                }
            }
            for key in keys {
                path.push((readable(key), false));
                diff(path, a.get(key), b.get(key), out);
                path.pop();
            }
        }
        (Some(Value::Object(a)), None | Some(Value::Null)) if !is_money(before) => {
            for (key, value) in a {
                path.push((readable(key), false));
                diff(path, Some(value), None, out);
                path.pop();
            }
        }
        (None | Some(Value::Null), Some(Value::Object(b))) if !is_money(after) => {
            for (key, value) in b {
                path.push((readable(key), false));
                diff(path, None, Some(value), out);
                path.pop();
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => diff_arrays(path, a, b, out),
        (Some(Value::Array(a)), None | Some(Value::Null)) => diff_arrays(path, a, &[], out),
        (None | Some(Value::Null), Some(Value::Array(b))) => diff_arrays(path, &[], b, out),
        (a, b) => {
            if a != b {
                push(path, a, b, out);
            }
        }
    }
}

/// 1-based place of a code value (parent key `parent_id`) or a WBS node (`parent`) among the rows with the same
/// parent, in saved order.
fn sibling_place(values: &[Value], value: &Value, parent_key: &str) -> usize {
    let parent = value.get(parent_key);
    values.iter().filter(|other| other.get(parent_key) == parent)
.position(|other| other.get("id") == value.get("id")).map_or(0, |index| index + 1)
}

fn diff_arrays(path: &mut Vec<(String, bool)>, a: &[Value], b: &[Value], out: &mut Vec<ReviewLine>) {
    // made a Schedule Preview of 50,000 activities quadratic). The listing is unchanged: every
    // identity of `a` in order (a repeated one once per occurrence), then those only in `b`, each
    // compared with the first row of that identity on either side.
    let a_ids: Vec<Option<String>> = a.iter().map(identity).collect();
    let b_ids: Vec<Option<String>> = b.iter().map(identity).collect();
    let keyed = a_ids.iter().chain(&b_ids).all(Option::is_some);
    if keyed {
        fn first(values: &[Option<String>]) -> std::collections::HashMap<&str, usize> {
            let mut map = std::collections::HashMap::with_capacity(values.len());
            for (index, id) in values.iter().enumerate() {
                map.entry(id.as_deref().unwrap_or_default()).or_insert(index);
            }
            map
        }
        let (first_a, first_b) = (first(&a_ids), first(&b_ids));
        let mut ids: Vec<&str> = a_ids.iter().map(|id| id.as_deref().unwrap_or_default()).collect();
        let mut listed: std::collections::HashSet<&str> = ids.iter().copied().collect();
        for id in b_ids.iter().map(|id| id.as_deref().unwrap_or_default()) {
            if listed.insert(id) {
                ids.push(id);
            }
        }
        for id in ids {
            let old = first_a.get(id).map(|&index| &a[index]);
            let new = first_b.get(id).map(|&index| &b[index]);
            path.push((id.to_owned(), true));
            diff(path, old, new, out);
            // The order of activity code values and of WBS nodes among their siblings is saved data (the standard
            // seq_num), but a keyed diff cannot see a reorder: name each row whose place among its siblings
            // changed. Without it a WBS Move Up or Down reviewed as "no difference".
            let parent_key = if path.len() >= 2 && path[path.len() - 2].0 == "values" && path[0].0 == "activity code directory" {
                Some("parent_id")
            } else if path.len() == 3 && path[1].0 == "wbs" && path[0].0 == "input" {
                Some("parent")
            } else {
                None
            };
            if let (Some(old), Some(new), Some(parent_key)) = (old, new, parent_key) {
                let (before, after) = (sibling_place(a, old, parent_key), sibling_place(b, new, parent_key));
                if before != after {
                    path.push(("position".into(), false));
                    push(path, Some(&Value::from(before)), Some(&Value::from(after)), out);
                    path.pop();
                }
            }
            path.pop();
        }
    } else if a.iter().chain(b.iter()).all(Value::is_object) {
        // Rows without an identity are compared by position and named "row N".
        for index in 0..a.len().max(b.len()) {
            path.push((format!("row {}", index + 1), true));
            diff(path, a.get(index), b.get(index), out);
            path.pop();
        }
    } else if a != b {
        // A plain list of values: the whole list is the value.
        push(path, Some(&Value::Array(a.to_vec())), Some(&Value::Array(b.to_vec())), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn money_is_one_value_and_rows_are_named() {
        let before = json!({"resource_directory":[{"id":"R1","name":"A","flat_price_per_hour":{"amount":"10.00","currency":"USD"}}]});
        let after = json!({"resource_directory":[{"id":"R1","name":"A","flat_price_per_hour":{"amount":"12.50","currency":"USD"}},{"id":"R2","name":"B"}]});
        let mut lines = vec![];
        diff(&mut vec![], Some(&before), Some(&after), &mut lines);
        assert!(lines.iter().any(|l| l.subject.ends_with("R1") && l.field == "flat price per hour"
            && l.before == "10.00 USD" && l.after == "12.50 USD"), "{lines:?}");
        assert!(lines.iter().any(|l| l.subject.ends_with("R2") && l.field == "name" && l.before == "(none)" && l.after == "B"));
        assert!(!lines.iter().any(|l| l.field == "name" && l.subject.ends_with("R1")));
    }

    #[test]
    fn calculated_rows_read_as_the_desktop_columns_and_never_as_field_ids() {
        for (key, label) in [
            ("early_start_date", "early start"), ("early_end_date", "early finish"),
            ("late_start_date", "late start"), ("late_end_date", "late finish"),
            ("act_start_date", "actual start"), ("act_end_date", "actual finish"),
            ("total_float_hr_cnt", "total float"), ("free_float_hr_cnt", "free float"),
            ("remain_drtn_hr_cnt", "remaining duration"),
            ("sam_longest_path_v1", "longest path"), ("sam_driving_preds_v1", "driving predecessors"),
            ("sam_longest_path_reason_v1", "longest path not calculated because"),
        ] {
            assert_eq!(calculated_label(key), label);
        }
        // A key with no desktop column reads in plain words, never as the stored field id.
        let other = calculated_label("target_drtn_hr_cnt");
        assert_eq!(other, "planned duration hours count");
        assert!(!other.contains('_'));
    }
}

/// Moving a step changes only its place in the activity's list, which the per-record rows
/// do not show: one row per activity whose remaining steps changed order.
fn step_order_lines(before: &serde_json::Value, after: &serde_json::Value) -> Vec<ReviewLine> {
    fn per_activity(v: &serde_json::Value) -> std::collections::BTreeMap<String, Vec<String>> {
        let mut map: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for step in v.as_array().into_iter().flatten() {
            if let (Some(a), Some(i)) = (step["activity_id"].as_str(), step["id"].as_str()) {
                map.entry(a.to_owned()).or_default().push(i.to_owned());
            }
        }
        map
    }
    let (b, a) = (per_activity(before), per_activity(after));
    let mut out = vec![];
    for (activity, old) in &b {
        let Some(new) = a.get(activity) else { continue };
        let common_old: Vec<_> = old.iter().filter(|i| new.contains(i)).collect();
        let common_new: Vec<_> = new.iter().filter(|i| old.contains(i)).collect();
        if common_old != common_new {
            out.push(ReviewLine {
                subject: format!("Steps \u{203a} {activity}"),
                field: "Order".into(),
                before: old.join(", "),
                after: new.join(", "),
            });
        }
    }
    out
}

