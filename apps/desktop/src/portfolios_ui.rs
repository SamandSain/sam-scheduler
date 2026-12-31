//! Enterprise > Project Portfolios... (STRUCTURE-002): the portfolios this user may see, each with its
//! name, description, type (Select Projects by hand, or Filter By rules), Include closed and What-If
//! projects, the accounts it is shared with (shared server) and its current members. Add, Delete and
//! Save; Show in Projects filters the Projects window to the portfolio. Standalone saves to the
//! workspace; a shared project's server keeps the shared portfolios (each user's own, or any for an
//! administrator).
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use eframe::egui;
use sam_domain::portfolios::{Change, Field, Kind, Listing, Operator, Portfolio, Rule};
use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub(crate) struct Portfolios {
    listing: Listing,
    selected: Option<String>,
    draft: Option<Portfolio>,
    new: bool,
    shared_text: String,
    error: Option<String>,
    note: Option<String>,
    loaded: bool,
    /// Browser only: a reload or a save the server has not answered yet; the window asks again each frame.
    #[cfg(target_arch = "wasm32")]
    loading: bool,
    #[cfg(target_arch = "wasm32")]
    pending_save: Option<Change>,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The project list the browser last read from the shared server (server address, projects), for the project picker.
    static PROJECTS_KEPT: std::cell::RefCell<Option<(String, Vec<(String, String)>)>> = const { std::cell::RefCell::new(None) };
}

const OPERATORS: [(Operator, &str); 7] = [
    (Operator::Equals, "equals"),
    (Operator::NotEquals, "is not equal to"),
    (Operator::Contains, "contains"),
    (Operator::StartsWith, "starts with"),
    (Operator::Within, "is within (EPS)"),
    (Operator::IsEmpty, "is empty"),
    (Operator::IsNotEmpty, "is not empty"),
];

fn field_label(f: &Field) -> String {
    match f {
        Field::ProjectId => "Project ID".into(),
        Field::ProjectName => "Project Name".into(),
        Field::Eps => "EPS".into(),
        Field::Status => "Status".into(),
        Field::ProjectCode { code_type } => format!("Project code {code_type}"),
    }
}

/// A client for the shared server of the open shared project.
fn client(app: &App) -> Result<sam_lan_client::Client, String> {
    let origin = app.server_origin().unwrap_or_default();
    if origin.is_empty() {
        return Err("No shared server is open".into());
    }
    sam_lan_client::Client::from_env(&origin).map_err(|e| e.to_string())
}

impl Portfolios {
    fn load(&mut self, app: &App) {
        self.loaded = true;
        #[cfg(target_arch = "wasm32")]
        PROJECTS_KEPT.with(|k| *k.borrow_mut() = None);
        let result = if app.server_origin().is_some() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                client(app).and_then(|c| ui_blocking!(c.portfolios().map_err(|e| e.to_string())))
            }
            // The browser asks as a job; the window asks again each frame until the server answers.
            #[cfg(target_arch = "wasm32")]
            {
                client(app).and_then(|c| crate::dialogs::browser_call::call("portfolios-load", || async move { c.portfolios().await.map_err(|e| e.to_string()) }))
            }
        } else {
            app.store.as_ref().ok_or("No workspace is open".to_string()).and_then(|s| s.portfolio_listing())
        };
        #[cfg(target_arch = "wasm32")]
        {
            if matches!(&result, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                self.loading = true;
                return;
            }
            self.loading = false;
        }
        match result {
            Ok(l) => {
                self.listing = l;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn save(&mut self, app: &mut App, change: Change) {
        let result = if app.server_origin().is_some() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                client(app).and_then(|c| ui_blocking!([sam_domain::portfolios::Listing] c.commit_portfolios(&change).map_err(|e| e.to_string()))).map(|_| ())
            }
            #[cfg(target_arch = "wasm32")]
            {
                client(app).and_then(|c| {
                    let sent = change.clone();
                    crate::dialogs::browser_call::call("portfolios-save", || async move { c.commit_portfolios(&sent).await.map_err(|e| e.to_string()) })
                }).map(|_| ())
            }
        } else {
            match app.store.as_mut() {
                Some(s) => s.apply_portfolios(&change).map(|_| ()),
                None => Err("No workspace is open".into()),
            }
        };
        #[cfg(target_arch = "wasm32")]
        {
            if matches!(&result, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                self.pending_save = Some(change);
                return;
            }
            self.pending_save = None;
        }
        match result {
            Ok(()) => {
                self.note = Some("Saved.".into());
                self.error = None;
                self.draft = None;
                self.new = false;
                self.load(app);
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn projects(app: &App) -> Vec<(String, String)> {
        if app.server_origin().is_some() {
            #[cfg(not(target_arch = "wasm32"))]
            return client(app)
.and_then(|c| ui_blocking!([sam_commands::lan::ProjectCatalog] c.project_catalog().map_err(|e| e.to_string())))
.map(|cat| cat.projects.into_iter().map(|p| (p.id, p.name)).collect())
.unwrap_or_default();
            // The browser asks as a job and keeps the answer until Refresh (this list is drawn every frame).
            #[cfg(target_arch = "wasm32")]
            {
                let origin = app.server_origin().unwrap_or_default();
                if let Some(kept) = PROJECTS_KEPT.with(|k| k.borrow().as_ref().filter(|(o, _)| *o == origin).map(|(_, p)| p.clone())) {
                    return kept;
                }
                let answer = client(app)
.and_then(|c| crate::dialogs::browser_call::call("portfolios-projects", || async move { c.project_catalog().await.map_err(|e| e.to_string()) }));
                if matches!(&answer, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                    return Vec::new();
                }
                let projects: Vec<(String, String)> = answer
.map(|cat| cat.projects.into_iter().map(|p| (p.id, p.name)).collect())
.unwrap_or_default();
                PROJECTS_KEPT.with(|k| *k.borrow_mut() = Some((origin, projects.clone())));
                return projects;
            }
        }
        app.store.as_ref().and_then(|s| s.list().ok()).unwrap_or_default().into_iter().map(|p| (p.id, p.name)).collect()
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        #[cfg(target_arch = "wasm32")]
        {
            crate::dialogs::browser_call::set_ctx(ui.ctx());
            if self.loading {
                self.load(app);
            }
            if let Some(change) = self.pending_save.take() {
                self.save(app, change);
            }
        }
        crate::dialogs::browser_call::show_working(ui);
        if !self.loaded {
            self.load(app);
        }
        crate::theme::heading(ui, "Project Portfolios");
        let mut close = false;
        // The standard "Display: Portfolios" menu above the grid: Details, Find, Find Next, Print Preview, Table Font and Row.
        // The bar over the grid only, not over the button column (window rule 13: a Display bar as wide as its list).
        let mut act = None;
        // The standard arrangement: the grid
        // at the left, 416 wide, its rows from the left edge (SAM's centred its header and rows apart), the button column
        // beside it, and the General tab under both (SAM had it at the right).
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 416.);
                act = crate::compat_dictionary::display_menu(ui, "portfolios", "Display: Portfolios", &crate::compat_dictionary::list_items(Some("Portfolio Details")));
                // Window rules 3 and 10 (r18 walk): the grid in a framed list with its headings band (it was bare rows).
                {
                    let name_w = if crate::kit::upright(ui) { 220. } else { 300. };
                    crate::kit::list_frame(ui, "pf-list", egui::vec2(416. - 2., 8. * crate::kit::ROW_H + 4.), |ui| {
                        use crate::grid_role::GridRole;
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("pf-grid").num_columns(2).striped(true).min_col_width(60.).show(ui, |ui| {
                            // Captions and names from the cell's left edge, as the standard grid draws them.
                            ui.allocate_ui_with_layout(egui::vec2(name_w, 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_width(name_w);
                                crate::theme::strong(ui, tr("Portfolio Name"));
                            });
                            ui.label(egui::RichText::new(tr("Projects")).family(crate::theme::semibold_family()));
                            ui.end_row();
                            for p in &self.listing.portfolios {
                                let count = self.listing.members.get(&p.id).map(Vec::len).unwrap_or(0);
                                let on = self.selected.as_deref() == Some(p.id.as_str());
                                let fill = crate::file_grid::RowFill::begin(ui);
                                let r = crate::kit::row(ui, |ui| { ui.set_min_width(name_w); fill.cell(ui, on, p.name.as_str()) }).inner.accessible_name(format!("{}  ({count})", p.name));
                                ui.label(count.to_string());
                                ui.end_row();
                                if r.clicked() {
                                    self.selected = Some(p.id.clone());
                                    self.draft = Some(p.clone());
                                    self.shared_text = p.shared_with.iter().cloned().collect::<Vec<_>>().join(", ");
                                    self.new = false;
                                }
                            }
                        })).as_grid(ui, "Portfolios");
                    });
                }
                // made the column three buttons longer and up to 114 px wide).
                crate::kit::row(ui, |ui| {
                    let chosen = self.selected.clone();
                    if ui.add_enabled(chosen.is_some() && !app.server_origin().is_some(), crate::kit::cmd("Show in Projects")).on_hover_text(tr("Show only this portfolio's projects in the Projects window")).clicked() {
                        if let Some(id) = chosen {
                            let members: BTreeSet<String> = self.listing.members.get(&id).cloned().unwrap_or_default().into_iter().collect();
                            app.portfolio_filter = Some((id, members));
                            let _ = app.refresh_projects();
                        }
                    }
                    if ui.add_enabled(app.portfolio_filter.is_some(), crate::kit::cmd("Show All Projects")).clicked() {
                        app.portfolio_filter = None;
                        let _ = app.refresh_projects();
                    }
                    if ui.add(crate::kit::cmd("Refresh")).clicked() {
                        self.load(app);
                    }
                });
            });
            ui.vertical(|ui| {
                use crate::compat_dictionary::column_button as button;
                // The standard Close comes first among the buttons.
                if button(ui, true, crate::kit::cmd("Close")).clicked() {
                    close = true;
                }
                if button(ui, true, crate::kit::cmd("Add")).clicked() {
                    let n = self.listing.portfolios.len() + 1;
                    self.draft = Some(Portfolio { id: format!("PF{n}"), name: format!("Portfolio {n}"), owner: "-".into(), ..Default::default() });
                    self.shared_text.clear();
                    self.new = true;
                    self.selected = None;
                }
                let chosen = self.selected.clone();
                if button(ui, chosen.is_some(), crate::kit::cmd("Delete")).on_hover_text(tr("Deletes the portfolio, never its projects")).clicked() {
                    if let Some(id) = chosen.clone() {
                        let change = Change { expected_revision: self.listing.revision, upsert: vec![], remove: vec![id] };
                        self.selected = None;
                        self.save(app, change);
                    }
                }
                // The standard Cut, Copy and Paste: Paste makes a new portfolio (a new ID, a copy name) from the kept one.
                let kept = crate::dictionary_clipboard::kept::<Portfolio>(ui.ctx(), "portfolios");
                let current = self.selected.as_ref().and_then(|id| self.listing.portfolios.iter().find(|p| &p.id == id)).cloned();
                match crate::dictionary_clipboard::buttons(ui, current.is_some(), kept.is_some()) {
                    Some(crate::dictionary_clipboard::Act::Copy) => if let Some(p) = current { crate::dictionary_clipboard::keep(ui.ctx(), "portfolios", p); },
                    Some(crate::dictionary_clipboard::Act::Cut) => if let Some(p) = current {
                        let id = p.id.clone();
                        crate::dictionary_clipboard::keep(ui.ctx(), "portfolios", p);
                        let change = Change { expected_revision: self.listing.revision, upsert: vec![], remove: vec![id] };
                        self.selected = None;
                        self.save(app, change);
                    },
                    Some(crate::dictionary_clipboard::Act::Paste) => if let Some(mut p) = kept {
                        let id = (self.listing.portfolios.len() + 1..).map(|n| format!("PF{n}")).find(|c| !self.listing.portfolios.iter().any(|q| &q.id == c)).unwrap_or_default();
                        p.id = id;
                        p.name = format!("Copy of {}", p.name);
                        self.shared_text.clear();
                        self.draft = Some(p);
                        self.new = true;
                        self.selected = None;
                    },
                    None => {}
                }
                crate::dialog_help::column_button(ui, "dlg-dictionaries", crate::compat_dictionary::COLUMN_BUTTON);
            });
        });
        if act == Some(crate::compat_dictionary::DisplayAct::Print) {
            let rows: Vec<Vec<String>> = self.listing.portfolios.iter().map(|p| vec![p.id.clone(), p.name.clone(), p.description.clone(), self.listing.members.get(&p.id).map_or(0, Vec::len).to_string()]).collect();
            let html = crate::compat_dictionary::print_html("Project Portfolios", &["Portfolio ID", "Portfolio Name", "Description", "Projects"], &rows);
            match crate::compat_dictionary::write_print(&app.workspace_path, "project-portfolios", &html) {
                Ok(m) => self.note = Some(m),
                Err(e) => self.error = Some(e),
            }
        }
        // The standard General tab under the grid and the column.
        if crate::compat_dictionary::details_shown(ui.ctx(), "portfolios") {
            ui.add_space(crate::layout::SP_SM);
            ui.vertical(|ui| self.editor(app, ui));
        }
        crate::kit::rule(ui);
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        } else if let Some(n) = &self.note {
            ui.label(n);
        }
        crate::dialog_help::topic_text(ui, "dlg-dictionaries");
        (close, None)
    }

    fn editor(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let Some(mut d) = self.draft.take() else {
            // The standard General tab is there with no portfolio chosen too, its name and description greyed.
            crate::kit::row(ui, |ui| {
                let _ = crate::theme::tab(ui, true, "General");
            });
            crate::layout::form_grid("pf-general-none").num_columns(2).show(ui, |ui| {
                let l = ui.label(tr("Portfolio Name"));
                ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).cell_width(crate::kit::within(ui, 240.))).labelled_by(l.id);
                ui.end_row();
                let l = ui.label(tr("Description"));
                ui.add_enabled(false, egui::TextEdit::multiline(&mut String::new()).desired_rows(4).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                ui.end_row();
            });
            return;
        };
        let mut save = false;
        // The standard one tab for a portfolio.
        crate::kit::row(ui, |ui| {
            let _ = crate::theme::tab(ui, true, "General");
        });
        crate::layout::form_grid("pf-general").num_columns(2).show(ui, |ui| {
            ui.label(tr("Portfolio ID"));
            let first = ui.add_enabled(self.new, egui::TextEdit::singleline(&mut d.id).cell_width(crate::kit::within(ui, 240.)));
            crate::kit::first_field(ui, &first);
            ui.end_row();
            ui.label(tr("Portfolio Name"));
            ui.add(egui::TextEdit::singleline(&mut d.name).cell_width(crate::kit::within(ui, 240.)));
            ui.end_row();
            let l = ui.label(tr("Description"));
            ui.add(egui::TextEdit::multiline(&mut d.description).desired_rows(2).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
            ui.end_row();
            if !self.new {
                ui.label(tr("Owner"));
                ui.label(&d.owner);
                ui.end_row();
            }
        });
        crate::kit::row(ui, |ui| {
            ui.radio_value(&mut d.kind, Kind::Manual, tr("Select Projects"));
            ui.radio_value(&mut d.kind, Kind::Filter, tr("Filter By"));
        });
        match d.kind {
            Kind::Manual => {
                d.rules.clear();
                egui::ScrollArea::vertical().id_salt("pf-projects").max_height(160.).show(ui, |ui| {
                    for (id, name) in Self::projects(app) {
                        let mut on = d.projects.contains(&id);
                        if ui.checkbox(&mut on, format!("{id}  {name}")).changed() {
                            if on { d.projects.insert(id); } else { d.projects.remove(&id); }
                        }
                    }
                });
            }
            Kind::Filter => {
                d.projects.clear();
                crate::kit::row(ui, |ui| {
                    ui.radio_value(&mut d.match_any, false, tr("All of the following"));
                    ui.radio_value(&mut d.match_any, true, tr("Any of the following"));
                });
                let mut remove = None;
                for (i, r) in d.rules.iter_mut().enumerate() {
                    crate::kit::row(ui, |ui| {
                        egui::ComboBox::from_id_salt(("pf-field", i)).selected_text(told(field_label(&r.field))).show_ui(ui, |ui| {
                            for f in [Field::ProjectId, Field::ProjectName, Field::Eps, Field::Status] {
                                let label = field_label(&f);
                                ui.selectable_value(&mut r.field, f, told(label));
                            }
                            if ui.selectable_label(matches!(r.field, Field::ProjectCode { .. }), tr("Project code…")).clicked() {
                                r.field = Field::ProjectCode { code_type: String::new() };
                            }
                        }).response.accessible_name(tr("Rule field"));
                        if let Field::ProjectCode { code_type } = &mut r.field {
                            ui.add(egui::TextEdit::singleline(code_type).hint_text(tr("code type")).desired_width(crate::layout::W_SHORT));
                        }
                        egui::ComboBox::from_id_salt(("pf-op", i))
.selected_text(OPERATORS.iter().find(|o| o.0 == r.operator).map(|o| o.1).unwrap_or(""))
.show_ui(ui, |ui| {
                                for (o, l) in OPERATORS {
                                    ui.selectable_value(&mut r.operator, o, word(l));
                                }
                            }).response.accessible_name(tr("Rule operator"));
                        if !matches!(r.operator, Operator::IsEmpty | Operator::IsNotEmpty) {
                            let hint = if r.field == Field::Status { "Planned, Active, Inactive, What-If" } else { "value" };
                            ui.add(egui::TextEdit::singleline(&mut r.value).hint_text(told(hint)).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)));
                        }
                        if ui.small_button(tr("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    d.rules.remove(i);
                }
                if ui.add(crate::kit::cmd("Add rule")).clicked() {
                    d.rules.push(Rule { field: Field::ProjectName, operator: Operator::Contains, value: String::new() });
                }
                ui.checkbox(&mut d.include_closed, tr("Include closed (inactive) projects"));
                ui.checkbox(&mut d.include_what_if, tr("Include What-If projects"));
            }
        }
        if app.server_origin().is_some() {
            crate::kit::row(ui, |ui| {
                ui.label(tr("Shared with (account IDs, comma separated)"));
                ui.text_edit_singleline(&mut self.shared_text);
            });
        }
        if !self.new {
            if let Some(m) = self.listing.members.get(&d.id) {
                ui.label(trs(format!("Members you can see ({}): {}", m.len(), m.join(", "))));
            }
        }
        if ui.add(crate::kit::cmd("Save")).clicked() {
            save = true;
        }
        if save {
            d.shared_with = self.shared_text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let change = Change { expected_revision: self.listing.revision, upsert: vec![d.clone()], remove: vec![] };
            self.selected = Some(d.id.clone());
            self.draft = Some(d);
            self.save(app, change);
            return;
        }
        self.draft = Some(d);
    }
}
