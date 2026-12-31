//! Enterprise > Calendars with no project open. The standard behaviour enables Calendars before any project: the Global and
//! Resource calendars are enterprise-wide and the Project radio is disabled. SAM keeps them in the workspace's global
//! calendar catalog (`store.global_calendars`, changed only through `calendars::stage_catalog` and `commit_catalog`),
//! so this window reuses the standard Calendars windows (`crate::calendar_compat`: list, Modify..., Workweek..., Time Periods, Add
//! copy list, Delete) over a small stand-in document that holds the catalog's calendars. Each OK, Delete or To button
//! is turned into one catalog request; the window shows the staged review and commits exactly that preview on Confirm.
use crate::lang::{told, trs};
use crate::{app::App, calendar_dialog::CopyInfo, calendar_compat};
use sam_commands::{Command, calendars::CatalogRequest};
use sam_domain::{calendars::CalendarType, schedule::Calendar, workspace::ProjectDocument};
use std::collections::BTreeMap;

/// The id of the stand-in default calendar: a Project calendar, so it is never listed (the Project radio is off).
const PLACEHOLDER: &str = "(no project)";

struct Review {
    request: CatalogRequest,
    approval: String,
    lines: Vec<String>,
}

impl std::fmt::Debug for Review {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Review").field("calendar_id", &self.request.calendar_id).field("approval", &self.approval).finish()
    }
}

#[derive(Debug)]
pub struct Draft {
    doc: ProjectDocument,
    calendar: Calendar,
    adding: bool,
    copy: CopyInfo,
    compat: calendar_compat::State,
    /// Catalog revision and project bindings of each stored calendar.
    heads: BTreeMap<String, (i64, BTreeMap<String, String>)>,
    review: Option<Review>,
}

impl Draft {
    /// The catalog's calendars as a stand-in project document.
    pub fn load(store: &sam_storage::Workspace) -> Result<Self, String> {
        let mut doc = sam_commands::new_document("CATALOG", "Enterprise Calendars", "2026-01-05 08:00")?;
        let mut stand_in = doc.input.calendar.clone();
        stand_in.id = PLACEHOLDER.into();
        stand_in.calendar_type = Some(CalendarType::Project);
        let mut heads = BTreeMap::new();
        let mut listed = Vec::new();
        for (id, entry) in store.global_calendars()? {
            if let Some(calendar) = entry.calendar {
                heads.insert(id, (entry.revision, entry.bindings));
                listed.push(calendar);
            }
        }
        let calendar = listed.first().cloned().unwrap_or_else(|| stand_in.clone());
        doc.input.calendar = stand_in;
        doc.input.additional_calendars = listed;
        let mut compat = calendar_compat::State::default();
        compat.catalog = true;
        Ok(Self { doc, calendar, adding: false, copy: CopyInfo::default(), compat, heads, review: None })
    }

    /// The stored calendars again after a commit; the window returns to the list on `selected` when it still exists.
    fn reload(&mut self, store: &sam_storage::Workspace, selected: &str) -> Result<(), String> {
        let fresh = Self::load(store)?;
        self.doc = fresh.doc;
        self.heads = fresh.heads;
        self.calendar = self.doc.input.calendar_by_id(selected).cloned().unwrap_or(fresh.calendar);
        self.adding = false;
        self.compat.view = calendar_compat::View::List;
        self.compat.error = None;
        Ok(())
    }

    /// One window button as a catalog request: a new calendar, a changed one, or a deletion.
    fn request_for(&self, store: &sam_storage::Workspace, command: Command) -> Result<CatalogRequest, String> {
        let (id, calendar, add) = match command {
            Command::AddCalendar { calendar } => (calendar.id.trim().to_owned(), Some(calendar), true),
            Command::CalendarUpdate { calendar } => (calendar.id.clone(), Some(calendar), false),
            Command::DeleteCalendar { id } => (id, None, false),
            Command::ReplaceCalendar { .. } => {
                return Err("Replacing a calendar moves a project's uses: open the project's Calendars window for that.".into());
            }
            _ => return Err("This calendar change is not available with no project open.".into()),
        };
        let (revision, bindings) = if add {
            if self.heads.contains_key(&id) {
                return Err(format!("A calendar {id} already exists."));
            }
            (0, BTreeMap::new())
        } else {
            self.heads.get(&id).cloned().ok_or_else(|| format!("Calendar {id} is not in the workspace."))?
        };
        // A bound project is part of the review: its revision is read now and checked again at Commit.
        let mut expected_revisions = BTreeMap::new();
        for project in bindings.keys() {
            expected_revisions.insert(project.clone(), store.load(project)?.revision);
        }
        let bindings = if calendar.is_some() { bindings } else { BTreeMap::new() };
        Ok(CatalogRequest {
            calendar_id: id,
            expected_catalog_revision: revision,
            calendar: calendar.map(|mut c| {
                c.id = c.id.trim().to_owned();
                c
            }),
            copy: None,
            bindings,
            expected_revisions,
            schedule: false,
        })
    }
}

fn review_lines(request: &CatalogRequest, bound: usize) -> Vec<String> {
    let what = match (&request.calendar, request.expected_catalog_revision) {
        (None, _) => format!("Delete calendar {}.", request.calendar_id),
        (Some(c), 0) => format!("Add {} calendar {}.", c.calendar_type.map_or("Global", CalendarType::label), c.id),
        (Some(c), _) => format!("Change {} calendar {}.", c.calendar_type.map_or("Global", CalendarType::label), c.id),
    };
    let mut lines = vec![what];
    if bound > 0 {
        lines.push(format!("{bound} project(s) bound to it take the change at their reviewed revisions."));
    }
    lines
}

impl App {
    /// Enterprise > Calendars with no project (standalone workspace).
    pub(crate) fn open_global_calendars(&mut self) {
        let Some(store) = &self.store else {
            self.report(Err("Open a workspace first: the calendars are kept in it.".into()));
            return;
        };
        match Draft::load(store) {
            Ok(draft) => self.open_dialog(crate::dialogs::Dialog::GlobalCalendars(Box::new(draft))),
            Err(e) => self.report(Err(e)),
        }
    }

    pub(crate) fn global_calendars_body(&mut self, ui: &mut eframe::egui::Ui, d: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let Some(store) = &self.store else { return (true, None) };
        if let Some(review) = &d.review {
            crate::theme::heading(ui, "Review Calendar Change");
            for line in &review.lines {
                ui.label(told(line));
            }
            ui.small(trs(format!("Preview {}", &review.approval[..review.approval.len().min(12)])));
            let (mut confirm, mut back) = (false, false);
            crate::kit::row(ui, |ui| {
                confirm = ui.add(crate::kit::cmd("Confirm")).clicked();
                back = ui.add(crate::kit::cmd("Back")).clicked();
            });
            if back {
                d.review = None;
            } else if confirm {
                let result = sam_commands::calendars::commit_catalog(store.path(), &review.request, &review.approval);
                let id = review.request.calendar_id.clone();
                match result {
                    Ok(_) => {
                        d.review = None;
                        let reloaded = d.reload(store, &id);
                        self.report(reloaded.map(|()| format!("Calendar {id} saved.")));
                    }
                    Err(e) => {
                        d.review = None;
                        d.compat.error = Some(e);
                    }
                }
            }
            return (false, None);
        }
        let (command, close) = calendar_compat::show(ui, &mut d.calendar, false, &mut d.adding, &d.doc, &mut d.copy, &mut d.compat);
        if d.compat.launch.take().is_some() {
            d.compat.error = Some("Open a project first: print and layout windows need one.".into());
        }
        if let Some(command) = command {
            let staged = d.request_for(store, command).and_then(|request| {
                let staged = sam_commands::calendars::stage_catalog(store, &request)?;
                let lines = review_lines(&request, staged.sessions.len());
                Ok(Review { request, approval: staged.preview_sha256, lines })
            });
            match staged {
                Ok(review) => d.review = Some(review),
                Err(e) => d.compat.error = Some(e),
            }
        }
        (close, None)
    }
}
