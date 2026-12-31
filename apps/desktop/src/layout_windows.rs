//! to see how compat is doing it and then figure it out on how we should do it"). View > Layout > Save As... is the Save Layout
//! then Help, Save and Cancel along the bottom, right-aligned). Save As used to open the one big "Activity layouts" window
//! that Open, Save As, Group and Sort and the column settings all shared (DESIGN-MEMORY "Window rules" 4: one window per
//! layouts in groups under a band, and Open, Cancel | Apply, Delete | Import, Export | Help at the right; Open, Apply, Delete and
//! Export wait for a chosen layout; with unsaved changes to the layout shown, Open and Apply first ask whether to save them).
use crate::lang::{told, tr};
use crate::app::App;
use crate::kit::{self, Btn};
use crate::layout::{SP_LG, SP_SM, SP_XS};
use eframe::egui;

/// A layout window while it is open.
pub(crate) enum LayoutWindow {
    /// Save Layout As: the name typed, a refusal or question to show, and the name whose replacement was asked about (a second
    /// Save with the same name replaces the saved layout).
    SaveAs { name: String, message: Option<String>, replace_asked: Option<String> },
    /// Open Layout: the chosen layout, the folded groups, a refusal to show, and the layout waiting while the window asks
    /// whether to save the changes to the one shown (and whether it then closes).
    Open { chosen: Option<Pick>, closed: [bool; 2], message: Option<String>, ask: Option<(Pick, bool)> },
    /// Group and Sort (group_sort_window.rs).
    GroupSort(Box<crate::group_sort_window::GroupSort>),
    /// One part of the layout in a window of its own (r17): View > Attachments (curtains and text on the Gantt chart) or
    /// Activity Network Options; the layout as edited.
    Part { part: Part, layout: Box<sam_domain::layouts::ActivityLayout>, help: bool },
}

/// The layout parts that have a window of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Attachments,
    Network,
}

impl Part {
    fn title(self) -> &'static str {
        match self {
            Part::Attachments => "Attachments",
            Part::Network => "Activity Network Options",
        }
    }
}

/// A layout in the Open Layout list: one the project saved, or one of SAM's built-in layouts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Saved(String),
    Builtin(String),
}

impl Pick {
    fn name(&self) -> &str {
        match self {
            Pick::Saved(n) | Pick::Builtin(n) => n,
        }
    }
}

/// What the Open Layout window's commands asked for this frame.
#[derive(Default)]
struct OpenClicks {
    open: bool,
    cancel: bool,
    apply: bool,
    delete: bool,
    import: bool,
    export: bool,
    help: bool,
}

/// The width of the Save Layout As window's body: its three bottom buttons and the gaps between them.
fn save_as_width() -> f32 {
    3. * kit::COLUMN_W + 2. * SP_SM
}

impl App {
    /// View > Layout > Save As...: the Save Layout As window, its name the layout shown now (the reference's).
    pub(crate) fn open_save_layout_as(&mut self) {
        if self.session.is_none() { return }
        let name = self.standing_layout_name();
        self.layout_window = Some(LayoutWindow::SaveAs { name, message: None, replace_asked: None });
    }

    /// View > Layout > Open...: the Open Layout window, the layout shown now chosen.
    pub(crate) fn open_open_layout(&mut self) {
        let Some(s) = &self.session else { return };
        let chosen = s.state().activity_layouts.active.clone().map(Pick::Saved).or_else(|| (self.standing_layout_name() == sam_domain::task_sheet::NAME).then(|| Pick::Builtin(sam_domain::task_sheet::NAME.into())));
        self.layout_window = Some(LayoutWindow::Open { chosen, closed: [false; 2], message: None, ask: None });
    }

    /// View > Attachments (Add Curtain, Add Text, Show All, Hide All) and Activity Network Options: that part of the layout
    /// shown now, in a window of its own.
    pub(crate) fn open_layout_part(&mut self, part: Part) {
        if self.session.is_none() {
            return;
        }
        self.layout_window = Some(LayoutWindow::Part { part, layout: Box::new(self.visible_layout()), help: false });
    }

    /// A layout part's window: the part's settings at the left, OK, Cancel | Apply | Help at the right; OK and Apply show
    /// the result in the layout (Layout > Save keeps it). False once it closes.
    fn layout_part_window(&mut self, ctx: &egui::Context, part: Part, layout: &mut sam_domain::layouts::ActivityLayout, help: &mut bool) -> bool {
        let (mut ok, mut cancel, mut apply, mut toggle) = (false, false, false, false);
        let valid = layout.validate();
        let modal = crate::theme::Modal::new(egui::Id::new(("compat-layout-part", part.title()))).show(ctx, |ui| {
            crate::theme::heading(ui, part.title());
            crate::kit::beside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                ui.vertical(|ui| {
                    crate::kit::set_max_width(ui, 560.);
                    match part {
                        Part::Attachments => crate::layouts::gantt_attachments_editor(ui, layout),
                        Part::Network => crate::layouts::network_options_body(ui, layout),
                    }
                });
                kit::command_column(ui, |col| {
                    let why = "Fix the setting named below first.";
                    ok = col.button(Btn::new("OK").default().enabled(valid.is_ok()).why(why));
                    cancel = col.button(Btn::new("Cancel"));
                    col.gap();
                    apply = col.button(Btn::new("&Apply").enabled(valid.is_ok()).why(why));
                    col.gap();
                    toggle = col.button(Btn::new("&Help"));
                });
            });
            if let Err(e) = &valid {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            if *help {
                ui.add_space(SP_XS);
                ui.weak(match part {
                    Part::Attachments => tr("Curtains shade a span of dates on the Gantt chart; text attachments place a note at a date on an activity's row. OK or Apply shows them; Layout > Save keeps them with the layout."),
                    Part::Network => tr("What each activity box shows, top to bottom, and how far apart the boxes sit. OK or Apply shows them; Layout > Save keeps them with the layout."),
                });
            }
        });
        if toggle {
            *help = !*help;
        }
        if cancel || crate::kit::dismissed(&modal) {
            return false;
        }
        if (ok || apply) && valid.is_ok() {
            crate::layouts::keep_version_5(layout);
            if *layout != self.visible_layout() {
                self.layout_preview = Some(layout.clone());
                self.refresh_layout();
                self.report(Ok(format!("{} applied to the layout shown. Layout > Save keeps them with it.", part.title())));
            }
            return !ok;
        }
        true
    }

    /// Draws the open layout window, if any.
    pub(crate) fn show_layout_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.layout_window.take() else { return };
        let keep = match &mut w {
            LayoutWindow::SaveAs { name, message, replace_asked } => self.save_layout_as_window(ctx, name, message, replace_asked),
            LayoutWindow::Open { chosen, closed, message, ask } => self.open_layout_window(ctx, chosen, closed, message, ask),
            LayoutWindow::GroupSort(g) => self.group_sort_window(ctx, g),
            LayoutWindow::Part { part, layout, help } => self.layout_part_window(ctx, *part, layout, help),
        };
        if keep {
            self.layout_window = Some(w);
        }
    }

    /// The Save Layout As window; false once it closes.
    fn save_layout_as_window(&mut self, ctx: &egui::Context, name: &mut String, message: &mut Option<String>, replace_asked: &mut Option<String>) -> bool {
        let project = self
.session
.as_ref()
.map(|s| s.document().input.project.id.clone())
.unwrap_or_default();
        let (mut save, mut cancel, mut help) = (false, false, false);
        let shown_help = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("save-layout-as-help"))).unwrap_or(false);
        let modal = crate::theme::Modal::new(egui::Id::new("compat-save-layout-as")).show(ctx, |ui| {
            let width = save_as_width();
            crate::kit::set_width(ui, width);
            crate::theme::heading(ui, "Save Layout As");
            crate::layout::group(ui, |ui| {
                let inner = width - 2. * SP_SM - 2.;
                crate::kit::set_width(ui, inner);
                ui.spacing_mut().item_spacing.y = SP_XS;
                let label = ui.label(tr("Layout Name"));
                let field = ui.add(egui::TextEdit::singleline(name).desired_width(crate::kit::within(ui, inner))).labelled_by(label.id);
                if field.changed() {
                    *replace_asked = None;
                }
                if ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ui.add_space(SP_SM);
                let phone = crate::kit::upright(ui);
                let half = if phone { crate::kit::within(ui, inner) } else { (inner - SP_LG) / 2. };
                crate::kit::beside(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = SP_LG;
                    ui.vertical(|ui| {
                        crate::kit::set_width(ui, half);
                        let label = ui.label(tr("Available to"));
                        // SAM keeps a project's layouts in the project, so Project is what a layout is saved for.
                        egui::ComboBox::from_id_salt("save-layout-available")
.width(half)
.selected_text(tr("Project"))
.show_ui(ui, |ui| {
                                let _ = ui.selectable_label(true, tr("Project"));
                            })
.response
.labelled_by(label.id)
.on_hover_text(tr("Layouts are saved with the open project."));
                    });
                    ui.vertical(|ui| {
                        crate::kit::set_width(ui, half);
                        let label = ui.label(tr("User"));
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::kit::within(ui, half))).labelled_by(label.id);
                    });
                });
                ui.add_space(SP_XS);
                crate::kit::beside(ui, |ui| {
                    if !phone { ui.add_space(half + SP_LG); }
                    ui.vertical(|ui| {
                        crate::kit::set_width(ui, half);
                        let label = ui.label(tr("Project"));
                        let mut shown = project.clone();
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut shown).desired_width(crate::kit::within(ui, half))).labelled_by(label.id);
                    });
                });
            });
            if let Some(m) = message.as_deref() {
                ui.add_space(SP_XS);
                ui.colored_label(crate::theme::CRITICAL, told(m));
            }
            if shown_help {
                ui.add_space(SP_XS);
                ui.weak(tr("Saves the layout shown now under this name with the open project; Commit keeps it. A name already in use asks first, then Save replaces that layout."));
            }
            ui.add_space(SP_SM);
            // The reference's buttons along the bottom, right-aligned: Help, Save, Cancel.
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = SP_SM;
                let help_b = kit::button(ui, Btn::new("Help"));
                help = kit::pressed(ui, &help_b);
                let save_b = kit::button(ui, Btn::new("Save").default().enabled(!name.trim().is_empty()).why("Type a name for the layout first."));
                save = kit::pressed(ui, &save_b) || (!name.trim().is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                let cancel_b = kit::button(ui, Btn::new("Cancel"));
                cancel = kit::pressed(ui, &cancel_b);
            });
        });
        if help {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("save-layout-as-help"), !shown_help));
        }
        if cancel || crate::kit::dismissed(&modal) {
            return false;
        }
        if !save {
            return true;
        }
        let wanted = name.trim().to_owned();
        let exists = self.session.as_ref().is_some_and(|s| s.state().activity_layouts.saved.contains_key(&wanted));
        if exists && replace_asked.as_deref() != Some(wanted.as_str()) {
            *message = Some(format!("A layout named \"{wanted}\" is already saved. Press Save again to replace it."));
            *replace_asked = Some(wanted);
            return true;
        }
        let layout = self.visible_layout();
        let result = self
.session
.as_mut()
.ok_or_else(|| "No open project".to_string())
.and_then(|s| {
                s.save_activity_layout(&wanted, layout, exists).map_err(|e| e.to_string())?;
                s.select_activity_layout(Some(&wanted)).map_err(|e| e.to_string())
            })
.map(|()| format!("Layout \"{wanted}\" saved. Commit to keep it."));
        match result {
            Ok(done) => {
                self.layout_preview = None;
                self.refresh_layout();
                self.report(Ok(done));
                false
            }
            Err(e) => {
                *message = Some(e);
                true
            }
        }
    }
    /// The Open Layout window; false once it closes.
    fn open_layout_window(&mut self, ctx: &egui::Context, chosen: &mut Option<Pick>, closed: &mut [bool; 2], message: &mut Option<String>, ask: &mut Option<(Pick, bool)>) -> bool {
        let Some(session) = &self.session else { return false };
        let saved: Vec<String> = session.state().activity_layouts.saved.keys().cloned().collect();
        let mut builtin: Vec<String> = sam_domain::compat_layout::builtin().into_iter().map(|(n, _, _)| n).filter(|n| !saved.contains(n)).collect();
        // The two looks of the table people choose between stand first.
        builtin.sort_by_key(|n| (n != crate::layouts::CLASSIC, n != sam_domain::task_sheet::NAME));
        let active = session.state().activity_layouts.active.clone();
        // The reference first asks about unsaved changes to the layout shown.
        if let Some((pick, close)) = ask.clone() {
            let (mut yes, mut no, mut back) = (false, false, false);
            let modal = crate::theme::Modal::new(egui::Id::new("compat-open-layout-ask")).show(ctx, |ui| {
                crate::kit::set_width(ui, save_as_width());
                crate::theme::heading(ui, "Open Layout");
                ui.label(tr("Would you like to save the changes to this layout?"));
                ui.add_space(SP_SM);
                crate::kit::row(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = SP_SM;
                    let b = kit::button(ui, Btn::new("&Yes").default());
                    yes = kit::pressed(ui, &b);
                    let b = kit::button(ui, Btn::new("&No"));
                    no = kit::pressed(ui, &b);
                    let b = kit::button(ui, Btn::new("Cancel"));
                    back = kit::pressed(ui, &b);
                });
            });
            if back || crate::kit::dismissed(&modal) {
                *ask = None;
                return true;
            }
            if yes {
                *ask = None;
                // Yes saves the changes into the layout shown; a layout with no saved name is named in Save Layout As first.
                match active.clone() {
                    Some(name) => {
                        let layout = self.visible_layout();
                        if let Err(e) = self.session.as_mut().ok_or_else(|| "No open project".to_string()).and_then(|s| s.save_activity_layout(&name, layout, true).map_err(|e| e.to_string())) {
                            *message = Some(e);
                            return true;
                        }
                    }
                    None => {
                        self.open_save_layout_as();
                        return false;
                    }
                }
                return self.show_picked(&pick, close, message);
            }
            if no {
                *ask = None;
                self.layout_preview = None;
                return self.show_picked(&pick, close, message);
            }
            return true;
        }
        let cols = [kit::Col::new("Layout", 300.)];
        let mut clicks = OpenClicks::default();
        let mut pick_now: Option<(Pick, bool)> = None;
        let mut fold: Option<usize> = None;
        let has = chosen.is_some();
        let deletable = matches!(chosen, Some(Pick::Saved(_)));
        let shown_help = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("open-layout-help"))).unwrap_or(false);
        let groups: [(&str, Vec<Pick>); 2] = [
            ("Project", saved.iter().cloned().map(Pick::Saved).collect()),
            ("Built-in", builtin.iter().cloned().map(Pick::Builtin).collect()),
        ];
        let modal = crate::theme::Modal::new(egui::Id::new("compat-open-layout")).show(ctx, |ui| {
            crate::theme::heading(ui, "Open Layout");
            kit::list_window(
                ui,
                "open-layout",
                &cols,
                12,
                None,
                None,
                |ui| {
                    for (g, (caption, picks)) in groups.iter().enumerate() {
                        if picks.is_empty() {
                            continue;
                        }
                        if kit::list_group_row(ui, &cols, caption, closed[g]).clicked() {
                            fold = Some(g);
                        }
                        if closed[g] {
                            continue;
                        }
                        for pick in picks {
                            let shown = format!("    {}", pick.name());
                            let row = kit::list_row(ui, &cols, chosen.as_ref() == Some(pick), Some(crate::icons::IconId::Layout), &[&shown]);
                            if row.double_clicked() {
                                pick_now = Some((pick.clone(), true));
                            } else if row.clicked() {
                                pick_now = Some((pick.clone(), false));
                            }
                        }
                    }
                },
                |col| {
                    let why = "Choose a layout in the list first.";
                    clicks.open = col.button(Btn::new("&Open").default().enabled(has).why(why));
                    clicks.cancel = col.button(Btn::new("Cancel"));
                    col.gap();
                    clicks.apply = col.button(Btn::new("&Apply").enabled(has).why(why));
                    clicks.delete = col.button(Btn::new("&Delete").enabled(deletable).why("Choose one of the project's saved layouts; a built-in layout stays."));
                    col.gap();
                    clicks.import = col.button(Btn::new("&Import"));
                    clicks.export = col.button(Btn::new("&Export").enabled(has).why(why));
                    col.gap();
                    clicks.help = col.button(Btn::new("Help"));
                },
);
            if let Some(m) = message.as_deref() {
                ui.add_space(SP_XS);
                ui.colored_label(crate::theme::CRITICAL, told(m));
            }
            if shown_help {
                ui.add_space(SP_XS);
                ui.weak(tr("Open shows the chosen layout and closes; Apply shows it and keeps this window open. Import reads a layout file into the project's layouts; Export writes the chosen layout to a file."));
            }
        });
        if let Some(g) = fold {
            closed[g] = !closed[g];
        }
        if clicks.help {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("open-layout-help"), !shown_help));
        }
        if clicks.cancel || crate::kit::dismissed(&modal) {
            return false;
        }
        if let Some((pick, open)) = pick_now {
            *chosen = Some(pick);
            *message = None;
            clicks.open |= open;
        }
        if (clicks.open || clicks.apply)
            && let Some(pick) = chosen.clone()
        {
            if self.layout_preview.is_some() {
                *ask = Some((pick, clicks.open));
                return true;
            }
            return self.show_picked(&pick, clicks.open, message);
        }
        if clicks.delete
            && let Some(Pick::Saved(name)) = chosen.clone()
        {
            let result = self.session.as_mut().ok_or_else(|| "No open project".to_string()).and_then(|s| s.delete_activity_layout(&name).map_err(|e| e.to_string()));
            match result {
                Ok(()) => {
                    *chosen = None;
                    self.refresh_layout();
                    self.report(Ok(format!("Layout \"{name}\" deleted. Commit to keep the change.")));
                }
                Err(e) => *message = Some(e),
            }
        }
        if clicks.import
            && let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Open, "Import Layout", "")
        {
            match self.import_layout_file(&path) {
                Ok(done) => {
                    *message = None;
                    self.report(Ok(done));
                }
                Err(e) => *message = Some(e),
            }
        }
        if clicks.export
            && let Some(pick) = chosen.clone()
            && let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Export Layout To", &format!("{}.plf", pick.name()))
        {
            match self.export_layout_file(&pick, &path) {
                Ok(done) => {
                    *message = None;
                    self.report(Ok(done));
                }
                Err(e) => *message = Some(e),
            }
        }
        true
    }

    /// Shows the picked layout (a built-in one is added to the project's layouts first); `close` closes the window after.
    /// Returns whether the window stays open.
    fn show_picked(&mut self, pick: &Pick, close: bool, message: &mut Option<String>) -> bool {
        let result = match pick {
            Pick::Saved(name) => self.choose_layout(Some(name)).map(|()| format!("Layout \"{name}\" shown.")),
            Pick::Builtin(name) => self
.session
.as_mut()
.ok_or_else(|| "No open project".to_string())
.and_then(|s| s.add_compat_builtin_layout(name, false).map_err(|e| e.to_string()))
.and_then(|_| self.choose_layout(Some(name)))
.map(|()| format!("Layout \"{name}\" added to the project's layouts and shown. Commit to keep it.")),
        };
        match result {
            Ok(done) => {
                self.layout_preview = None;
                self.refresh_layout();
                self.report(Ok(done));
                !close
            }
            Err(e) => {
                *message = Some(e);
                true
            }
        }
    }

    /// Import...: a layout file read into the project's layouts (a SAM layout file, else a source layout file).
    fn import_layout_file(&mut self, path: &str) -> Result<String, String> {
        let len = crate::files::len(path).map_err(|e| format!("Could not read {path}: {e}"))?;
        if len > sam_domain::plf::MAX_PLF_BYTES as u64 {
            return Err(format!("A layout file is at most {} MiB.", sam_domain::plf::MAX_PLF_BYTES >> 20));
        }
        let bytes = crate::files::read(path).map_err(|e| format!("Could not read {path}: {e}"))?;
        let session = self.session.as_mut().ok_or("No open project")?;
        let said = if sam_domain::plf::PlfFile::from_bytes(&bytes).is_ok() {
            let n = session.import_layouts_plf(&bytes, false).map_err(|e| e.to_string())?;
            format!("{n} layout(s) read from {path}. Commit to keep them.")
        } else {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let (name, _) = session.import_layout_compat(&text, None, false).map_err(|e| e.to_string())?;
            format!("Layout \"{name}\" read from {path}. Commit to keep it.")
        };
        self.refresh_layout();
        Ok(said)
    }

    /// Export...: the chosen layout written to a new file (an existing file is never overwritten).
    fn export_layout_file(&self, pick: &Pick, path: &str) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("No open project")?;
        let layout = match pick {
            Pick::Saved(name) => session.state().activity_layouts.saved.get(name).cloned().ok_or_else(|| format!("There is no saved layout named {name}."))?,
            Pick::Builtin(name) => sam_domain::compat_layout::builtin().into_iter().find(|(n, _, _)| n == name).map(|(_, l, _)| l).ok_or_else(|| format!("There is no built-in layout named {name}."))?,
        };
        if layout.uses_external_relationships() || layout.uses_visualizer_curtains() {
            return Err("This layout keeps settings a layout file cannot carry (Has External Relationships grouping or Visualizer curtains).".into());
        }
        let text = sam_domain::compat_layout::write(pick.name(), &layout);
        use std::io::Write;
        crate::files::write_new_io(path, text.as_bytes()).map_err(|e| format!("Could not create {path} (an existing file is not overwritten): {e}"))?;
        Ok(format!("Layout \"{}\" written to {path}.", pick.name()))
    }
}
