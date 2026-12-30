//!
//! 1. Route: a change goes through `App::apply` / `App::apply_all` (Review Changes locally, the server's own Preview in
//!    a shared project) or a Session method that is its own reviewed route; the desktop never edits the document
//!    itself (it has no mutable access to it).
//! 2. One Undo step per user action: an action that sends several commands sends them through `apply_all` (or
//!    gathers them with `apply_as_one`), which makes them one Preview or one direct step (`Session::route_all_for_review`,
//!    `Session::execute_all`), all or nothing.
//! 3. Dirty and saved: the Session marks itself changed; Commit saves it (unchanged here).
//! 4. Every open view follows at once: `follow_session_changes` runs each frame and reads the rows, the layout and the
//!    other views again whenever any open session's change stamp moved, whichever path changed it.
//! 5. Read-only where SAM must be read-only: a shared project without Editor access (or with its access to be checked
//!    again) and a local project checked out or open exclusively by someone else refuse every edit, at the edit, not
//!    only at Commit (`require_project_editable`, `can_edit_project`, `read_only_reason`).
use crate::app::App;
use sam_commands::Command;

/// Which shared (LAN) route a command goes to, in the order `App::apply` tries them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SharedRoute {
    Issue,
    Risk,
    ProjectRecord,
    Threshold,
    Codes,
    StructureCodes,
    Calendars,
    Udfs,
    Resource,
    Wbs,
    Finance,
    Network,
    /// No shared route carries it; the words say why.
    Refused(&'static str),
}

/// The shared route of one command (the single list `App::apply` and `App::apply_all` both read).
pub(crate) fn shared_route(command: &Command) -> SharedRoute {
    if matches!(command, Command::SaveIssue { .. } | Command::RemoveIssue { .. }) {
        return SharedRoute::Issue;
    }
    if matches!(command, Command::SaveRisk { .. } | Command::RemoveRisk { .. } | Command::SaveRiskMatrix { .. }) {
        return SharedRoute::Risk;
    }
    // Project Details (with its responsible managers) go to the project-record route's own Preview.
    if crate::lan::project_record::change_of(command).is_ok() {
        return SharedRoute::ProjectRecord;
    }
    // Thresholds, their checks and their undo go to the thresholds route's own Preview.
    if crate::lan::thresholds::change_of(command).is_ok() {
        return SharedRoute::Threshold;
    }
    // Activity Codes definitions, values, order and colors go to the activity-codes route.
    if crate::lan::codes::change_of(command).is_ok() {
        return SharedRoute::Codes;
    }
    // Project, resource, role and assignment codes go to the codes route (CODES-3).
    if crate::lan::structure_codes::change_of(command).is_ok() {
        return SharedRoute::StructureCodes;
    }
    // Project calendars and activity calendar assignment go to the calendars route (B27).
    if crate::lan::calendars::change_of(command).is_ok() {
        return SharedRoute::Calendars;
    }
    // User Defined Fields: Activities definitions and values to the activity-fields route, the other subject areas to
    // the fields route (UDF-3).
    if crate::lan::udfs::route_of(command).is_ok() {
        return SharedRoute::Udfs;
    }
    // Several links at once (Link Activities, Assign Predecessors and Successors): the network route sends them as one change
    // each in one Preview (lan/network.rs `changes_of`). Up to 0.5.4 they were refused here, with the menu items on.
    if matches!(command, Command::AddRelationships { .. }) {
        return SharedRoute::Network;
    }
    if crate::lan::change_of(command).is_err() {
        // Resource, assignment and cost changes go to the resource route's own Preview.
        if crate::lan::resources::change_of(command).is_ok() {
            return SharedRoute::Resource;
        }
        // WBS add, edit, delete, move and paste go to the WBS route's own Preview.
        if crate::lan::wbs::change_of(command).is_ok() {
            return SharedRoute::Wbs;
        }
        // Financial period, funding, budget and spending changes go to the finance route's own Preview.
        if crate::lan::finance::change_of(command).is_ok() {
            return SharedRoute::Finance;
        }
        return SharedRoute::Refused(if matches!(command, Command::UpsertActivity { .. } | Command::UpsertTypedActivity { .. }) {
            "Use Edit Activity to change a shared original duration."
        } else {
            "This change is unavailable for a shared project. Nothing was saved."
        });
    }
    // Activity, relationship and constraint changes go to the server for a Preview (`drive_shared_change`) and its
    // Review Changes window.
    SharedRoute::Network
}

/// The changes of other routes that the activity-network route takes too, when one action needs both: the progress sheet's data
/// date, the summary Indent makes, and an activity's calendar and duration type from its window. The server asks the same rights
/// for them there.
fn joins_network(command: &Command) -> bool {
    matches!(command, Command::ProjectDetails { .. } | Command::AddWbs { .. } | Command::AssignActivityCalendar { .. } | Command::SetActivityWorkType { .. })
}

impl App {
    /// Several commands made by ONE user action (rule 2): one Preview when any of them needs review, else one direct
    /// step; one Undo step either way, and nothing at all when one is refused. In a shared project they go to the
    /// server as one Preview when one route carries them all.
    pub(crate) fn apply_all(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if commands.len() <= 1 {
            return commands.into_iter().next().map_or(Ok(()), |command| self.apply(command));
        }
        if self.lan.busy() {
            return Err("A shared workspace request is still running.".into());
        }
        if let Some(group) = self.edit_group.as_mut() {
            group.extend(commands);
            return Ok(());
        }
        if self.lan.active() {
            return self.queue_shared_batch(commands);
        }
        self.apply_local(commands)
    }

    /// Runs `action`, gathering every command it sends through `apply` / `apply_all`, and then applies them all as one
    /// change (rule 2): Fill Down, Range Paste and any path that sends one command per row. Nothing is applied when the
    /// action returns an error. A nested call joins the outer action.
    pub(crate) fn apply_as_one<T>(&mut self, action: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.edit_group.is_some() {
            return action(self);
        }
        self.edit_group = Some(Vec::new());
        let result = action(self);
        let commands = self.edit_group.take().unwrap_or_default();
        let value = result?;
        self.apply_all(commands)?;
        Ok(value)
    }

    /// What a window says once its change is applied. In a shared project the change has only been sent for the server's Preview:
    /// nothing is done yet, and the selection stays.
    pub(crate) fn once_done(&mut self, done: impl FnOnce(&mut Self) -> String) -> String {
        if self.lan.active() { "Reading the server's Preview...".into() } else { done(self) }
    }

    /// Whether the action being gathered already sends exactly this command (a shared prerequisite, such as a workspace
    /// cost account two rows both need, is sent once).
    pub(crate) fn group_holds(&self, command: &Command) -> bool {
        let Some(group) = &self.edit_group else { return false };
        let Ok(value) = serde_json::to_value(command) else { return false };
        group.iter().any(|held| serde_json::to_value(held).is_ok_and(|v| v == value))
    }

    /// The commands of one shared action as one Preview (rule 2 in a shared project).
    fn queue_shared_batch(&mut self, commands: Vec<Command>) -> Result<(), String> {
        let mut routes: Vec<SharedRoute> = commands.iter().map(shared_route).collect();
        if let Some(refused @ SharedRoute::Refused(_)) = routes.iter().find(|r| matches!(r, SharedRoute::Refused(_))) {
            return self.queue_shared(*refused, commands);
        }
        // Changes that belong to one action on activities ride with it on the activity-network route.
        if routes.contains(&SharedRoute::Network) || routes.iter().any(|r| *r != routes[0]) {
            for (route, command) in routes.iter_mut().zip(&commands) {
                if joins_network(command) {
                    *route = SharedRoute::Network;
                }
            }
        }
        if routes.iter().any(|r| *r != routes[0]) {
            return Err("This action's changes go to different shared Previews: make them one at a time. Nothing was sent.".into());
        }
        self.queue_shared(routes[0], commands)
    }

    /// One action's commands, all of one route, waiting for that route's Preview. Up to 0.5.4 only activity and resource
    /// changes went several at a time: Fill Down over a code, a field or a calendar was refused.
    pub(crate) fn queue_shared(&mut self, route: SharedRoute, commands: Vec<Command>) -> Result<(), String> {
        use SharedRoute as R;
        match route {
            R::Issue => self.queue_shared_issue(commands),
            R::Risk => self.queue_shared_risk(commands),
            R::ProjectRecord => self.queue_shared_project_record(commands),
            R::Threshold => self.queue_shared_threshold(commands),
            R::Codes => self.queue_shared_codes(commands),
            R::StructureCodes => self.queue_shared_structure_codes(commands),
            R::Calendars => self.queue_shared_calendars(commands),
            R::Udfs => self.queue_shared_udfs(commands),
            R::Resource => self.queue_shared_resource_changes(commands),
            R::Wbs => self.queue_shared_wbs(commands),
            R::Finance => self.queue_shared_finance(commands),
            R::Network => {
                let mut changes = Vec::new();
                for command in &commands {
                    changes.extend(crate::lan::network::changes_of(command)?);
                }
                self.queue_shared_network_changes(changes, None)
            }
            R::Refused(why) => Err(why.into()),
        }
    }

    /// The standalone half of `apply` and `apply_all`: the drafts and currencies are checked, then the commands are
    /// staged for Review Changes (any of them reviewed) or executed as one step, and every view follows.
    pub(crate) fn apply_local(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if commands.is_empty() {
            return Ok(());
        }
        crate::problem_report::log_changes(&commands);
        self.require_modal_drafts_saved()?;
        self.require_project_editable()?;
        if self.review_staged.is_some() {
            // A second staged change would replace the first unseen.
            return Err("Confirm or cancel the change waiting in Review Changes first. Nothing was changed.".into());
        }
        let changes_activities = commands.iter().any(|command| matches!(command,
            Command::GlobalNames { .. } | Command::DeleteActivity { .. } | Command::DeleteWbs { .. }
            | Command::UpsertActivity { .. } | Command::UpsertTypedActivity { .. } | Command::UpsertActivityPrecise { .. }));
        if self.notebook_draft.has_changes() && changes_activities {
            return Err("Save or discard the notebook entry you are editing before changing activities.".into());
        }
        if self.step_draft.has_changes() && changes_activities {
            return Err("Save or discard the step you are editing before changing activities.".into());
        }
        let deletes_activity = commands.iter().any(|command| matches!(command, Command::DeleteActivity { .. }));
        let dictionary = self.currency_dictionary();
        let warn_progress = commands.iter().any(|command| sam_commands::manual_status_activity(command).is_some())
            && self.store.as_ref().and_then(|store| store.user_preferences().ok())
.is_some_and(|saved| saved.settings.assistance.warn_out_of_sequence);
        let session = self.session.as_mut().ok_or("No project is open")?;
        if let Some(dictionary) = &dictionary {
            for command in &commands {
                sam_commands::require_command_currencies(command, dictionary)?;
                if let Command::EditResourceDetails { edit } = command {
                    sam_commands::apply_resource_detail_with_dictionary(&mut session.document().clone(), edit.clone(), dictionary)?;
                }
            }
        }
        let route = if commands.len() == 1 {
            session.route_for_review_with_progress_warning(commands[0].clone(), warn_progress)?
        } else {
            session.route_all_for_review(commands.clone(), warn_progress)?
        };
        if let sam_commands::ReviewRoute::Review(preview) = route {
            // Reviewed data: stage it for the Preview dialog; the working copy is untouched.
            self.review_staged = Some(crate::review::Staged { preview, done: None, follow: None, shared: false });
            return Ok(());
        }
        if commands.len() == 1 {
            let command = commands.into_iter().next().expect("one command");
            match &dictionary {
                Some(d) => session.execute_with_dictionary(command, d)?,
                None => session.execute(command)?,
            }
        } else {
            session.execute_all(commands)?;
        }
        if deletes_activity {
            self.step_draft = Default::default();
            self.notebook_draft = Default::default();
        }
        self.refresh_rows();
        Ok(())
    }

    /// Why the open project cannot be changed here right now, read from the workspace at the edit (rule 5): a local
    /// project checked out, or open exclusively by someone else. A shared project's own routes check its access.
    pub(crate) fn require_project_editable(&self) -> Result<(), String> {
        match self.local_lock_note() {
            Some(note) => Err(format!("{note} Nothing was changed.")),
            None => Ok(()),
        }
    }

    /// The workspace's lock on the open local project, in the words its Commit refusal uses (None: it can be
    /// changed). Read from the workspace each time it is asked.
    pub(crate) fn local_lock_note(&self) -> Option<String> {
        if self.lan.active() {
            return None;
        }
        let (store, session) = (self.store.as_ref()?, self.session.as_ref()?);
        // A project never saved has no lock.
        if session.revision() == 0 {
            return None;
        }
        store.require_local_project_writable(session.stored_project_id()).err()
    }

    /// Whether the open project's data can be edited here (rule 5), for the tabs and windows that grey their
    /// controls: Editor access in a shared project, no check-out or other holder's exclusive access locally.
    pub(crate) fn can_edit_project(&self) -> bool {
        if self.lan.active() {
            self.lan.can_edit()
        } else {
            self.project_lock_note.is_none()
        }
    }

    /// The read-only reason the cells and tabs show (rule 5), or None when the project can be edited.
    pub(crate) fn read_only_reason(&self) -> Option<String> {
        if self.lan.looking_at().is_some() {
            return Some("This is an older version, open to look at only.".to_owned());
        }
        if self.lan.active() {
            return (!self.lan.can_edit()).then(|| "This shared project is open read-only.".to_owned());
        }
        self.project_lock_note.clone()
    }

    /// A number that moves whenever any open project's state changes (rule 4).
    pub(crate) fn sessions_stamp(&self) -> u64 {
        let active = self.session.as_ref().map_or(0, sam_commands::Session::change_stamp);
        self.open_projects.other.values()
.fold(active, |stamp, session| stamp.wrapping_mul(31).wrapping_add(session.change_stamp()))
    }

    /// Rule 4, at one place for every edit path: when an open project changed since the views last read it (an edit, a
    /// confirmed Preview, Undo, Redo, a restore, a refreshed shared revision), read the rows, the layout and the other
    /// views again now. Paths that already called `refresh_rows` leave nothing to do here.
    pub(crate) fn follow_session_changes(&mut self, ctx: &eframe::egui::Context) {
        if self.sessions_stamp() != self.views_stamp {
            self.refresh_rows();
            ctx.request_repaint();
        }
    }
}
