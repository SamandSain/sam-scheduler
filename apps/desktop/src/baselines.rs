use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::theme::HintResponse;
use crate::grid_role::GridRole;
use crate::{
    app::App,
    dialogs::Dialog,
    gantt::{FloatValue, display_date},
    lan::BaselineOperation,
    theme::*,
};
use eframe::egui;
use sam_commands::{Session, baseline_conversion as conversion, baseline_network, lan::{BaselineEdit, PreviewCommit, ProjectRevision}};
use sam_commands::baseline_update::{ActivityScope, Options, SourceBaseline};
use sam_domain::baselines::BaselineSlot;
use sam_domain::layouts::FilterCombine;
use std::collections::BTreeSet;
use std::path::Path;

pub const SLOTS: [BaselineSlot; 4] = [
    BaselineSlot::Project,
    BaselineSlot::Primary,
    BaselineSlot::Secondary,
    BaselineSlot::Tertiary,
];
#[derive(Debug, Default)]
pub struct Draft {
    pub planned_value_requested: Option<String>,
    name: String,
    selected: String,
    export: String,
    summaries: Vec<sam_commands::BaselineSummary>,
    restoring: bool,
    destination_id: String,
    review: Option<(PreviewCommit<baseline_network::Request>, baseline_network::Report)>,
    update: Option<UpdateDraft>,
    pub(crate) conversion: Option<ConversionDraft>,
    /// UI-05: the Add New and Import pages of Maintain Baselines.
    page: Page,
    add_from_project: bool,
    other_project: String,
    /// Workspace projects that can become a baseline: ID and name, read when the Add page opens.
    project_choices: Option<Result<Vec<(String, String)>, String>>,
    /// Admin Categories' Baseline Types, read when the window opens: the Baseline Type list.
    type_choices: Option<Result<Vec<String>, String>>,
    /// The retained source's baselines with the import choice, read when the Import page opens.
    source_list: Option<Result<Vec<(SourceBaseline, bool)>, String>>,
    /// r28 walk F1: Add New Baseline's OK returns to the list with the new baseline in it, as the reference does (the
    /// window closed); set by a successful Add, taken once by the dialog frame.
    pub(crate) stay_open: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ConversionDraft {
    pub(crate) projects: Vec<(String, String, i64)>,
    selected: BTreeSet<String>,
    pub(crate) preview: Option<(conversion::Request, conversion::Preview)>,
}

#[derive(Debug)]
struct UpdateDraft {
    filtered: bool,
    combine: FilterCombine,
    names: BTreeSet<String>,
    add_new: bool,
    delete_missing: bool,
    update_existing: bool,
    relationships: bool,
    assignments: bool,
    /// UI-05 data types for matched activities, all on as the dialog opens.
    data: Options,
}

impl Default for UpdateDraft {
    fn default() -> Self {
        Self {
            filtered: false, combine: FilterCombine::And, names: BTreeSet::new(),
            add_new: true, delete_missing: false, update_existing: true,
            relationships: true, assignments: false,
            data: Options::default(),
        }
    }
}

/// UI-05 pages of Maintain Baselines. From the standard help, to be confirmed by the interface inventory.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    List,
    AddNew,
    ImportSource,
}

pub fn slot_label(slot: BaselineSlot) -> &'static str {
    match slot {
        BaselineSlot::Project => "Project Baseline",
        BaselineSlot::Primary => "Primary Baseline",
        BaselineSlot::Secondary => "Secondary Baseline",
        BaselineSlot::Tertiary => "Tertiary Baseline",
    }
}
pub fn slot_picker(ui: &mut egui::Ui, slot: &mut BaselineSlot) {
    egui::ComboBox::from_label(tr("Baseline"))
.selected_text(told(slot_label(*slot)))
.show_ui(ui, |ui| {
            for s in SLOTS {
                ui.selectable_value(slot, s, told(slot_label(s)));
            }
        });
}
fn short(text: &str) -> String {
    text.chars().take(12).collect()
}
/// The chosen baseline's details as Maintain Baselines shows them.
struct Chosen {
    display_id: String,
    name: String,
    data_date: Option<String>,
    inherited_from: Option<String>,
    read_error: Option<String>,
    /// The standard Baseline Type, Date Added and Last Update Date.
    meta: sam_domain::baselines::BaselineMeta,
}

/// Now on this computer's clock as a baseline's Date Added or Last Update Date ("YYYY-MM-DD HH:MM") as expected.
fn baseline_now() -> String {
    crate::date_picker::local_now().format("%Y-%m-%d %H:%M").to_string()
}
/// What the Maintain Baselines window's buttons asked for this frame.
#[derive(Default)]
struct MaintainButtons {
    close: bool,
    add: bool,
    delete: bool,
    copy: bool,
    update: bool,
    restore: bool,
    planned_value: bool,
    import_source: bool,
    import_some: bool,
    convert: bool,
    export: bool,
}

/// What an unassigned slot shows in Assign Baselines, as the 25.12 release shows it: the project itself for the Project and
/// Primary baselines, nothing for Secondary and Tertiary.
pub(crate) fn unassigned_text(slot: BaselineSlot) -> &'static str {
    match slot {
        BaselineSlot::Project | BaselineSlot::Primary => "(current project)",
        BaselineSlot::Secondary | BaselineSlot::Tertiary => "(none)",
    }
}

/// A slot's caption in Assign Baselines: "Project Baseline", then "Primary", "Secondary" and "Tertiary" under User
/// Baselines.
fn assign_caption(slot: BaselineSlot) -> &'static str {
    match slot {
        BaselineSlot::Project => "Project Baseline",
        BaselineSlot::Primary => "Primary",
        BaselineSlot::Secondary => "Secondary",
        BaselineSlot::Tertiary => "Tertiary",
    }
}

/// One slot of Assign Baselines: its caption over a box with the chosen baseline's name and the standard "..." that opens
/// Select Baseline. The box shows the choice; a baseline is chosen with "...".
fn slot_field(ui: &mut egui::Ui, slot: BaselineSlot, shown: &str, current: &str, picking: &mut Option<(BaselineSlot, String)>, indent: f32) {
    crate::kit::row(ui, |ui| {
        ui.add_space(indent);
        ui.label(told(assign_caption(slot)));
    });
    crate::kit::row(ui, |ui| {
        ui.add_space(indent);
        ui.spacing_mut().item_spacing.x = 2.;
        let mut text = shown.to_owned();
        ui.add(egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, 330. - indent))).accessible_name(told(slot_label(slot)));
        if crate::compat_fields::lookup_button(ui, &format!("Select {}", slot_label(slot)), true) {
            *picking = Some((slot, current.to_owned()));
        }
    });
    ui.add_space(crate::layout::SP_XS);
}

/// Select Baseline over Assign Baselines: <Current Project> (or <None>) and the project's baselines; Select puts the
/// chosen one in the slot's box, Cancel leaves it. Unreadable baselines are listed greyed.
fn select_baseline_modal(
    ui: &egui::Ui,
    picking: &mut Option<(BaselineSlot, String)>,
    slots: &mut std::collections::BTreeMap<BaselineSlot, String>,
    summaries: &[sam_commands::BaselineSummary],
) {
    let Some((slot, mut chosen)) = picking.clone() else { return };
    let mut done = None;
    crate::theme::Modal::new(egui::Id::unique("assign-baselines-select")).show(ui.ctx(), |ui| {
        crate::theme::heading(ui, "Select Baseline");
        egui::ScrollArea::vertical().id_salt("assign-baselines-select-list").max_height(240.).show(ui, |ui| {
            crate::layout::table_grid("assign-baselines-select-grid").num_columns(1).min_col_width(300.).show(ui, |ui| {
                let none = ui.add(egui::Button::selectable(chosen.is_empty(), told(unassigned_text(slot))));
                if none.clicked() {
                    chosen.clear();
                }
                if none.double_clicked() {
                    done = Some(true);
                }
                ui.end_row();
                for b in summaries {
                    let row = ui.add_enabled(b.read_error.is_none(), egui::Button::selectable(chosen == b.id, b.name.as_str()));
                    if row.clicked() {
                        chosen = b.id.clone();
                    }
                    if row.double_clicked() {
                        done = Some(true);
                    }
                    ui.end_row();
                }
            }).as_grid(ui, "Select Baseline");
        });
        crate::kit::rule(ui);
        let (select, cancel) = crate::dialogs::button_row(ui, "Select", true);
        if select {
            done = Some(true);
        }
        if cancel {
            done = Some(false);
        }
    });
    match done {
        Some(true) => {
            slots.insert(slot, chosen);
            *picking = None;
        }
        Some(false) => *picking = None,
        None => *picking = Some((slot, chosen)),
    }
}

impl App {
    pub(crate) fn refresh_open_baseline_dialog(&mut self) {
        let Some(session) = &self.session else { return };
        match &mut self.dialog {
            Some(Dialog::Baselines { draft }) => {
                draft.summaries = session.list_baselines();
                if !draft.summaries.iter().any(|b| b.id == draft.selected) {
                    draft.selected.clear();
                    draft.restoring = false;
                }
            }
            Some(Dialog::AssignBaselines { summaries, slots, .. }) => {
                *summaries = session.list_baselines();
                for id in slots.values_mut() {
                    if !summaries.iter().any(|b| &b.id == id) {
                        id.clear();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn maintain_baselines(&mut self) {
        let parent = self.workspace_path.parent().unwrap_or(Path::new("."));
        self.open_dialog(Dialog::Baselines {
            draft: Box::new(Draft {
                export: parent.join("baseline.json").display().to_string(),
                summaries: self
.session
.as_ref()
.map_or_else(Vec::new, |s| s.list_baselines()),
..Default::default()
            }),
        });
    }
    pub fn maintain_baselines_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Maintain Baselines");
        if draft.restoring {
            return self.restore_baseline_body(ui, draft);
        }
        if draft.review.is_some() {
            return self.baseline_review_body(ui, draft);
        }
        if draft.update.is_some() {
            return self.baseline_update_body(ui, draft);
        }
        if draft.conversion.is_some() {
            return self.baseline_conversion_body(ui, draft);
        }
        match draft.page {
            Page::List => {}
            Page::AddNew => return self.add_baseline_page(ui, draft),
            Page::ImportSource => return self.import_source_page(ui, draft),
        }
        // ID/Baseline ID, Baseline Name, Data Date, Date Added, Last Update Date), the selected baseline's Baseline ID,
        // Baseline Name, Baseline Type, Data Date and Last Update Date under it, and Close, Add, Delete, Copy,
        // Update..., Restore and Help in the button column. SAM's own baseline tools (planned value, the exact
        // snapshot export, standard-source imports, converting projects) follow under the standard controls.
        let Some(s) = &self.session else {
            return (true, None);
        };
        let shared = self.lan.active();
        // The browser try-out keeps the project in memory: it is always ready (nothing to Commit first).
        let can_restore = if shared { self.can_edit_shared_baseline(s) } else { crate::app::in_tryout() || (!s.dirty() && s.revision() > 0) };
        let can_capture = can_restore && s.state().accepted_leveling.is_none();
        // A copy repeats a saved snapshot and ignores the live project, so standalone may stage several before Commit.
        let can_copy = if shared { can_restore } else { true };
        let busy = self.lan.busy();
        let has_source = s.document().source_xer.is_some() || s.document().original_source_xer.is_some();
        // r18: the project's ID in the ID column and its name in the Name column (one cell cut the name to "Sample: O").
        let project_row = (s.document().input.project.id.clone(), s.document().name.clone());
        let note = if shared && !can_restore && !busy {
            Some("Changing baselines requires a saved shared project with Editor access.")
        } else if !shared && !can_capture {
            Some("Commit changes before adding or updating a baseline. Accepted leveling must be explicitly cleared first.")
        } else {
            None
        };
        let chosen = draft.summaries.iter().find(|b| b.id == draft.selected);
        let readable = chosen.is_some_and(|b| b.read_error.is_none());
        let owned = chosen.is_some_and(|b| b.read_error.is_none() && b.inherited_from.is_none());
        let detachable = chosen.is_some_and(|b| b.read_error.is_none()
            && b.inherited_from.is_none() && b.converted_from.is_none() && b.slots.is_empty());
        let selected = chosen.map(|b| Chosen {
            display_id: b.display_id.clone(),
            name: b.name.clone(),
            data_date: b.data_date.clone(),
            inherited_from: b.inherited_from.clone(),
            read_error: b.read_error.clone(),
            meta: sam_domain::baselines::BaselineMeta {
                baseline_type: b.baseline_type.clone(),
                date_added: b.date_added.clone(),
                last_update: b.last_update.clone(),
            },
        });
        if draft.type_choices.is_none() {
            draft.type_choices = Some(match (&self.store, shared) {
                (Some(store), false) => store.admin_categories().map(|saved| saved.dictionary.baseline_types),
                _ => Ok(vec![]),
            });
        }
        let type_choices: Vec<String> = match &draft.type_choices {
            Some(Ok(list)) => list.clone(),
            _ => vec![],
        };
        // edits a baseline's type in Maintain Baselines; SAM reviews it like a rename. A shared project shows it.
        let can_type = owned && can_restore && !busy && !shared;
        let mut new_type: Option<Option<String>> = None;
        let size = egui::vec2(108., 25.);
        let mut pressed = MaintainButtons::default();
        let mut renamed = None;
        // The reference's window: the baselines list under the project at the left
        // with the chosen baseline's fields under it, the command column at the right (Close | Add, Delete, Copy | Update... |
        // Restore | Help), and SAM's own baseline tools at the foot of the column. The window is as wide as the list and the
        // column, so the column is never pushed out of a small window.
        // r28 walk A6: a baseline captured in SAM is named by its checksum ("SAM-f62868cd2e2e8840..."), which the column cut;
        // the window shows it as the reference numbers baselines, "MGCC - B1".
        let shown_ids: Vec<String> = draft
.summaries
.iter()
.enumerate()
.map(|(n, b)| if b.display_id.starts_with("SAM-") && b.display_id.len() > 20 { format!("{} - B{}", project_row.0, n + 1) } else { b.display_id.clone() })
.collect();
        // r28 walk B2: the columns take their widths from what they hold (the names were cut at 150 points while the ID
        // column had room to spare); the ID column leaves room for the icon and the baselines' indent.
        let id_w = crate::kit::Col::fit(ui, "Project ID/Baseline ID", shown_ids.iter().map(|r| format!("    {r}")).chain(std::iter::once(project_row.0.clone()))).width + 20.;
        let name_w = crate::kit::Col::fit(ui, "Baseline Name", draft.summaries.iter().map(|b| b.name.as_str()).chain(std::iter::once(project_row.1.as_str()))).width;
        let cols = [
            crate::kit::Col::new("Project ID/Baseline ID", id_w.clamp(150., 240.)),
            crate::kit::Col::new("Baseline Name", name_w.clamp(150., 320.)),
            crate::kit::Col::new("Data Date", 84.),
            crate::kit::Col::new("Date Added", 84.),
            crate::kit::Col::new("Last Update Date", crate::kit::Col::fit(ui, "Last Update Date", std::iter::empty::<&str>()).width.max(112.)),
        ];
        let width = crate::kit::cols_width(&cols);
        let mut pick: Option<String> = None;
        let mut export_to: Option<String> = None;
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
            ui.vertical(|ui| {
                crate::kit::set_width(ui, width + 2.);
                let empty = draft.summaries.is_empty().then_some("No baselines yet. Add keeps the current schedule as the first baseline.");
                crate::kit::list_panel(ui, "maintain-baselines", &cols, crate::kit::ROW_H * 7. + 2., None, None, |ui| {
                    let date = |d: Option<&String>| d.map_or_else(String::new, |d| display_date(d, false));
                    if crate::kit::list_row(ui, &cols, draft.selected.is_empty(), Some(crate::icons::IconId::RowProject), &[&project_row.0, &project_row.1]).clicked() {
                        pick = Some(String::new());
                    }
                    for (n, b) in draft.summaries.iter().enumerate() {
                        let id = format!("    {}", shown_ids[n]);
                        let cells = [id.as_str(), b.name.as_str(), &date(b.data_date.as_ref()), &date(b.date_added.as_ref()), &date(b.last_update.as_ref())];
                        if crate::kit::list_row(ui, &cols, draft.selected == b.id, Some(crate::icons::IconId::Baseline), &cells).clicked() {
                            pick = Some(b.id.clone());
                        }
                    }
                    if let Some(e) = empty {
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::row(ui, |ui| {
                            ui.add_space(crate::layout::SP_SM);
                            ui.add(egui::Label::new(egui::RichText::new(told(e)).color(crate::theme::SECONDARY)).wrap());
                        });
                    }
                });
                ui.add_space(crate::layout::SP_SM);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, width - 2. * crate::layout::SP_SM);
                    crate::layout::table_grid("maintain-baselines-details").num_columns(2).show(ui, |ui| {
                        let id_caption = ui.label(tr("Baseline ID"));
                        let name_caption = ui.label(tr("Baseline Name"));
                        ui.end_row();
                        let id_text = selected.as_ref().map_or("", |b| b.display_id.as_str());
                        crate::compat_fields::greyed_field(ui, id_text, "Baseline ID", 260.).labelled_by(id_caption.id);
                        let stored = selected.as_ref().map_or("", |b| b.name.as_str());
                        // The reference renames a baseline where its name is typed; SAM reviews the rename before it is saved.
                        if let Some(name) = crate::compat_fields::commit_field(ui, ("maintain-baselines-name", draft.selected.as_str()), stored, "Baseline Name", 300., true) {
                            renamed = Some(name);
                        }
                        let _ = name_caption;
                        ui.end_row();
                    });
                    crate::layout::table_grid("maintain-baselines-details-2").num_columns(3).show(ui, |ui| {
                        // The captions over their fields; on a phone held upright each field has its own line under its own caption.
                        let over = |ui: &mut egui::Ui, caption: &str| ui.label(tr(caption)).id;
                        let captions = (!crate::kit::upright(ui)).then(|| { let ids = [over(ui, "Baseline Type"), over(ui, "Data Date"), over(ui, "Last Update Date")]; ui.end_row(); ids });
                        let named = |ui: &mut egui::Ui, n: usize, caption: &str| captions.map_or_else(|| { if n > 0 { ui.end_row(); } let id = over(ui, caption); ui.end_row(); id }, |ids| ids[n]);
                        let type_caption = named(ui, 0, "Baseline Type");
                        // The Baseline Type: <None> or one of Admin Categories' Baseline Types.
                        let current = selected.as_ref().and_then(|b| b.meta.baseline_type.clone());
                        ui.add_enabled_ui(can_type || (selected.is_none() && !busy && !shared), |ui| {
                            egui::ComboBox::from_id_salt("maintain-baselines-type").width(crate::kit::within(ui, 240.))
.selected_text(current.as_deref().unwrap_or("(none)"))
.show_ui(ui, |ui| {
                                    if ui.add(egui::Button::selectable(current.is_none(), tr("(none)"))).clicked() && current.is_some() {
                                        new_type = Some(None);
                                    }
                                    let mut names = type_choices.clone();
                                    if let Some(kept) = &current && !names.contains(kept) {
                                        names.push(kept.clone());
                                    }
                                    for name in names {
                                        let on = current.as_deref() == Some(name.as_str());
                                        if ui.add(egui::Button::selectable(on, name.as_str())).clicked() && !on {
                                            new_type = Some(Some(name.clone()));
                                        }
                                    }
                                })
.response.labelled_by(type_caption);
                        });
                        let date = selected.as_ref().and_then(|b| b.data_date.as_deref()).map_or_else(String::new, |d| display_date(d, false));
                        let caption = named(ui, 1, "Data Date");
                        crate::compat_fields::greyed_field(ui, &date, "Data Date", 120.).labelled_by(caption);
                        let updated = selected.as_ref().and_then(|b| b.meta.last_update.as_deref()).map_or_else(String::new, |d| display_date(d, false));
                        let caption = named(ui, 2, "Last Update Date");
                        crate::compat_fields::greyed_field(ui, &updated, "Last Update Date", 140.).labelled_by(caption);
                        ui.end_row();
                    });
                    if let Some(b) = &selected {
                        if let Some(source) = &b.inherited_from {
                            ui.small(trs(format!("Inherited from {source}")));
                        }
                        if let Some(error) = &b.read_error {
                            ui.colored_label(COPPER_TEXT, trs(format!("Export-only: {error}")));
                        }
                    }
                });
                if let Some(note) = note {
                    ui.colored_label(COPPER_TEXT, told(note));
                }
            });
            crate::kit::command_column(ui, |col| {
                use crate::kit::Btn;
                let why = "Choose a baseline in the list first.";
                pressed.close = col.button(Btn::new("Close").enabled(!busy).why("Wait for the shared project to answer."));
                col.gap();
                pressed.add = col.button(Btn::new("&Add").enabled(can_capture && !busy).why("Commit changes first; accepted leveling must be cleared first."));
                pressed.delete = col.button(Btn::new("&Delete").enabled(readable && !shared).why(why));
                pressed.copy = col.button(Btn::new("C&opy").enabled(readable && can_copy && !busy).why(why));
                col.gap();
                pressed.update = col.button(Btn::new("&Update...").icon(crate::icons::IconId::Refresh).enabled(owned && can_capture && !busy).why("Choose one of this project's own baselines first."));
                col.gap();
                pressed.restore = col.button(Btn::new("&Restore").icon(crate::icons::IconId::Redo).enabled(can_restore && detachable && !busy).why("Choose a baseline that is not assigned or inherited."));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-baselines");
                // SAM's own baseline tools, under the reference's commands.
                col.gap();
                col.gap();
                pressed.planned_value = col.button(Btn::new("Planned Value...").icon(crate::icons::IconId::EarnedValue).enabled(readable && !busy).why(why));
                pressed.import_source = col.button(
                    Btn::new("From Source").icon(crate::icons::IconId::Import).enabled(can_capture && has_source)
.why("Needs a saved project imported from a source file.")
.hint("The baseline projects exported with this project's XER or XML become baselines"),
);
                pressed.import_some = col.button(
                    Btn::new("Pick from Source...").icon(crate::icons::IconId::Import).enabled(can_capture && has_source)
.why("Needs a saved project imported from a source file.")
.hint("Choose which baselines of the imported source file to add"),
);
                pressed.convert = col.button(Btn::new("Convert Projects...").icon(crate::icons::IconId::BaselineAssign).enabled(can_restore && !busy).why("Needs a saved project the planner can edit.").hint("Turn other projects into baselines of this one"));
                if col.button(Btn::new("&Export...").enabled(readable && !busy).why(why).hint("Write the chosen baseline to a new file")) {
                    export_to = crate::file_picker::pick(crate::file_picker::Kind::Save, "Export Baseline", &draft.export);
                }
            });
        });
        if let Some(id) = pick {
            draft.selected = id;
        }
        if let Some(path) = export_to {
            draft.export = path;
            pressed.export = true;
        }
        crate::dialog_help::topic_text(ui, "dlg-baselines");
        let mut outcome = None;
        if pressed.close {
            return (true, None);
        }
        if pressed.add {
            draft.page = Page::AddNew;
            draft.project_choices = None;
            draft.name.clear();
        }
        if pressed.import_some {
            draft.page = Page::ImportSource;
            draft.source_list = None;
        }
        if pressed.planned_value {
            draft.planned_value_requested = Some(draft.selected.clone());
        }
        if pressed.update {
            draft.update = Some(UpdateDraft::default());
        }
        if pressed.restore {
            if let Some(line) = crate::app::tryout_locked("Restoring a baseline as its own project") {
                return (false, Some(Ok(line)));
            }
            draft.restoring = true;
            draft.destination_id.clear();
        }
        if pressed.convert {
            if let Some(line) = crate::app::tryout_locked("Converting projects to baselines") {
                return (false, Some(Ok(line)));
            }
            outcome = self.start_baseline_conversion(ui.ctx(), draft).err().map(Err);
            return (false, outcome);
        }
        if let Some(baseline_type) = new_type
            && let Some(chosen) = &selected
        {
            let meta = sam_domain::baselines::BaselineMeta { baseline_type, ..chosen.meta.clone() };
            let change = baseline_network::Change::Details {
                target: baseline_network::Selection::Snapshot { id: draft.selected.clone() },
                meta,
            };
            outcome = self.preview_baseline_change(draft, change).err().map(Err);
        }
        if let Some(name) = renamed {
            if !owned || !can_restore || busy {
                outcome = Some(Err("Choose a saved baseline of this project to rename it.".into()));
            } else if name.trim().is_empty() {
                outcome = Some(Err("A baseline needs a name.".into()));
            } else {
                let change = baseline_network::Change::Rename { id: draft.selected.clone(), name: name.trim().to_owned() };
                outcome = self.preview_baseline_change(draft, change).err().map(Err);
            }
        }
        if pressed.import_source {
            if shared {
                outcome = self.start_shared_baseline(ui.ctx(), BaselineOperation::Edit(BaselineEdit::ImportFromSource)).err().map(Err);
            } else {
                outcome = Some(self.require_project_editable().and_then(|()| self.session.as_mut().unwrap().import_baselines_from_source()).map(|ids| format!("{} baseline(s) imported from the source schedule: {}. Commit saves them.", ids.len(), ids.join(", "))));
            }
        }
        if pressed.delete {
            outcome = Some(
                self.require_project_editable().and_then(|()| self.session
.as_mut()
.unwrap()
.remove_baseline(&draft.selected))
.map(|()| "Baseline deleted. Commit saves it. Earlier saved versions of the project still hold it; Undo works for recent changes in this session.".into()),
);
        }
        if pressed.copy {
            if shared {
                let edit = BaselineEdit::Copy { source_id: draft.selected.clone(), name: None };
                outcome = self.start_shared_baseline(ui.ctx(), BaselineOperation::Edit(edit)).err().map(Err);
            } else {
                outcome = Some(
                    self.require_project_editable().and_then(|()| self.session
.as_mut()
.unwrap()
.copy_baseline_with(&draft.selected, None, Some(&baseline_now())))
.map(|_| "Baseline copied. Commit saves it; Undo removes it from the list.".into()),
);
            }
        }
        if pressed.export {
            outcome = Some(
                crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())
.and_then(|()| self.session.as_ref().unwrap().baseline_bytes(&draft.selected))
.and_then(|bytes| crate::files::write_new(Path::new(&draft.export), bytes))
.map(|()| "Baseline exported".into()),
);
        }
        (false, outcome)
    }

    fn preview_baseline_change(&self, draft: &mut Draft, change: baseline_network::Change) -> Result<(), String> {
        self.preview_baseline_changes(draft, vec![change])
    }

    /// Several baseline changes reviewed as one.
    fn preview_baseline_changes(&self, draft: &mut Draft, changes: Vec<baseline_network::Change>) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("No project is open")?;
        let revision = session.revision();
        let request = baseline_network::Request { expected_revision: revision, changes };
        let (preview, _) = baseline_network::preview(
            ProjectRevision { revision, state: session.state().clone() }, &request,
)?;
        draft.review = Some((
            PreviewCommit { request, preview_sha256: preview.preview_sha256 },
            preview.baseline_report,
));
        Ok(())
    }

    fn start_baseline_conversion(&mut self, ctx: &egui::Context, draft: &mut Draft) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        draft.conversion = Some(ConversionDraft::default());
        if self.lan.active() {
            if let Err(error) = self.start_conversion_catalog(ctx) {
                draft.conversion = None;
                return Err(error);
            }
        } else {
            let list = self.store.as_ref().ok_or("No workspace is open")?.list()?;
            draft.conversion.as_mut().unwrap().projects = list.into_iter().map(|p| (p.id, p.name, p.revision)).collect();
        }
        Ok(())
    }

    fn baseline_conversion_body(
        &mut self, ui: &mut egui::Ui, draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let Some(session) = self.session.as_ref() else { return (true, None) };
        let owner = session.document().input.project.id.clone();
        let revision = session.revision();
        let shared = self.lan.active();
        let conversion = draft.conversion.as_mut().unwrap();
        let mut outcome = None;
        if let Some((_, preview)) = &conversion.preview {
            crate::theme::heading(ui, "Preview Conversion");
            ui.label(trs(format!("{} projects will become baselines of {}. Their saved versions are kept.", preview.converted.len(), owner)));
            egui::ScrollArea::vertical().max_height(250.).show(ui, |ui| {
                for source in &preview.converted {
                    ui.label(format!("{}  {}", source.source_id, source.name));
                }
            });
            let mut approval = None;
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Back")).clicked() {
                    conversion.preview = None;
                }
                if ui.add_enabled(conversion.preview.is_some() && !self.lan.busy(), crate::kit::cmd("Commit")).clicked() {
                    let (request, preview) = conversion.preview.take().unwrap();
                    approval = Some(PreviewCommit { request, preview_sha256: preview.preview_sha256 });
                }
            });
            if let Some(approval) = approval {
                outcome = if shared {
                    self.start_shared_baseline(ui.ctx(), BaselineOperation::Convert(approval)).err().map(Err)
                } else {
                    Some(self.commit_local_baseline_conversion(&owner, approval, draft))
                };
            }
            return (false, outcome);
        }
        crate::theme::heading(ui, "Convert Projects to Baselines");
        ui.label(tr("Select closed projects. Converted projects leave the active project list."));
        egui::ScrollArea::vertical().max_height(250.).show(ui, |ui| {
            for (id, name, _) in &conversion.projects {
                if *id == owner || self.open_projects.other.contains_key(id) { continue; }
                let mut checked = conversion.selected.contains(id);
                if ui.checkbox(&mut checked, format!("{id}  {name}")).changed() {
                    if checked { conversion.selected.insert(id.clone()); } else { conversion.selected.remove(id); }
                }
            }
        });
        let mut cancel = false;
        crate::kit::row(ui, |ui| {
            cancel = ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Cancel")).clicked();
            if ui.add_enabled(!cancel && !self.lan.busy() && !conversion.selected.is_empty(), crate::kit::cmd("Preview Conversion")).clicked() {
                let request = conversion::Request {
                    expected_revision: revision,
                    sources: conversion.projects.iter().filter(|(id, _, _)| conversion.selected.contains(id))
.map(|(id, _, revision)| (id.clone(), *revision)).collect(),
                };
                if shared {
                    outcome = self.start_shared_conversion_preview(ui.ctx(), request).err().map(Err);
                } else {
                    let review = self.store.as_ref().ok_or("No workspace is open".into())
.and_then(|store| conversion::preview_workspace(store, &owner, &request));
                    match review {
                        Ok(review) => conversion.preview = Some((request, review)),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
            }
        });
        if cancel { draft.conversion = None; }
        (false, outcome)
    }

    fn commit_local_baseline_conversion(
        &mut self, owner: &str, approval: PreviewCommit<conversion::Request>, draft: &mut Draft,
) -> Result<String, String> {
        self.require_modal_drafts_saved()?;
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        let saved = conversion::commit_workspace(store, owner, &approval)?;
        let mut session = Session::from_persisted_state(saved.state, saved.revision)?;
        session.set_baseline_match_mode(store.user_preferences()?.settings.baseline_match);
        draft.summaries = session.list_baselines();
        draft.conversion = None;
        self.session = Some(session);
        self.refresh_rows();
        self.refresh_projects()?;
        Ok(format!("Converted {} projects to baselines.", approval.request.sources.len()))
    }

    fn baseline_update_body(&self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let Some(session) = self.session.as_ref() else { return (true, None) };
        let Some(update) = draft.update.as_mut() else { return (false, None) };
        let layout = session.state().activity_layouts.current();
        ui.label(tr("Update Baseline"));
        crate::kit::row(ui, |ui| {
            ui.radio_value(&mut update.filtered, false, tr("All Activities"));
            ui.radio_value(&mut update.filtered, true, tr("Selected Filters"));
        });
        if update.filtered {
            crate::kit::row(ui, |ui| {
                ui.radio_value(&mut update.combine, FilterCombine::And, tr("Match All"));
                ui.radio_value(&mut update.combine, FilterCombine::Or, tr("Match Any"));
            });
            if layout.filters.is_empty() {
                ui.label(tr("The active layout has no named filters."));
            }
            for name in layout.filters.keys() {
                let mut checked = update.names.contains(name);
                if ui.checkbox(&mut checked, word(name)).changed() {
                    if checked { update.names.insert(name.clone()); } else { update.names.remove(name); }
                }
            }
        }
        ui.checkbox(&mut update.add_new, tr("Add new activities"));
        ui.checkbox(&mut update.delete_missing, tr("Delete activities missing from the current project"));
        ui.checkbox(&mut update.update_existing, tr("Update existing activities"));
        ui.checkbox(&mut update.relationships, tr("Update relationships between selected activities"));
        ui.checkbox(&mut update.assignments, tr("Update resource assignments"));
        ui.add_enabled_ui(update.update_existing, |ui| {
            ui.small(tr("Data an updated activity takes from the project:"));
            let d = &mut update.data;
            for (label, on) in [
                ("General activity data (name, type, status, calendar)", &mut d.general),
                ("Durations and dates", &mut d.dates),
                ("Constraints", &mut d.constraints),
                ("WBS assignment", &mut d.wbs),
                ("Activity code assignments", &mut d.codes),
                ("Activity user field values", &mut d.udfs),
                ("Notebooks", &mut d.notebooks),
                ("Steps", &mut d.steps),
                ("Expenses", &mut d.expenses),
            ] {
                ui.checkbox(on, told(label));
            }
        });
        if ui.add(crate::kit::cmd("Default")).on_hover_text(tr("Choose every activity option and data type")).clicked() {
            *update = UpdateDraft { delete_missing: true, assignments: true, ..UpdateDraft::default() };
        }
        let scope = if update.filtered {
            ActivityScope::Filters {
                combine: update.combine,
                filters: layout.filters.into_iter().filter(|(name, _)| update.names.contains(name)).collect(),
            }
        } else {
            ActivityScope::All
        };
        let options = Options {
            scope, add_new: update.add_new, delete_missing: update.delete_missing,
            update_existing: update.update_existing, relationships: update.relationships,
            assignments: update.assignments,
            match_mode: session.baseline_match_mode(),
..update.data.clone()
        };
        let mut outcome = None;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() { draft.update = None; }
            if ui.add_enabled(draft.update.is_some(), crate::kit::cmd("Preview Changes")).clicked() {
                let change = baseline_network::Change::Update { id: draft.selected.clone(), options: Some(options) };
                // The standard Last Update Date: the update's time, the baseline's type and Date Added kept.
                let kept = session.state().baselines.get(&draft.selected).map(|b| b.meta()).unwrap_or_default();
                let details = baseline_network::Change::Details {
                    target: baseline_network::Selection::Replaced,
                    meta: sam_domain::baselines::BaselineMeta { last_update: Some(baseline_now()), ..kept },
                };
                outcome = self.preview_baseline_changes(draft, vec![change, details]).err().map(Err);
            }
        });
        (false, outcome)
    }

    fn baseline_review_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let Some((_, report)) = draft.review.as_ref() else { return (false, None) };
        crate::theme::heading(ui, "Preview Changes");
        if let Some(update) = &report.update {
            if update.sections.is_empty() {
                ui.label(tr("No baseline data differences."));
            }
            egui::ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                if let Some(selection) = &update.selection {
                    for (label, ids) in [("Matching current activities", &selection.current), ("Matching baseline activities", &selection.baseline)] {
                        ui.collapsing(format!("{label} ({})", ids.len()), |ui| {
                            for id in ids { ui.label(id); }
                        });
                    }
                }
                for (section, rows) in &update.sections {
                    ui.collapsing(format!("{section} ({})", rows.len()), |ui| {
                        for row in rows {
                            let action = match (&row.before, &row.after) {
                                (None, _) => "Add",
                                (_, None) => "Remove",
                                _ => "Update",
                            };
                            ui.collapsing(format!("{action} {}", row.record), |ui| {
                                if let Some(before) = &row.before { ui.label(trs(format!("Before  {before}"))); }
                                if let Some(after) = &row.after { ui.label(trs(format!("After  {after}"))); }
                            });
                        }
                    });
                }
            });
            for slot in &update.reassigned_slots {
                ui.label(trs(format!("{} follows the replacement baseline", slot_label(*slot))));
            }
        } else if let Some(replacement) = report.replaced.last() {
            if let Some(row) = report.baselines.iter().find(|row| row["id"] == replacement.to) {
                ui.label(trs(format!("New baseline name  {}", row["name"].as_str().unwrap_or_default())));
                if let Some(original) = draft.summaries.iter().find(|row| row.id == replacement.from) {
                    for slot in &original.slots {
                        ui.label(trs(format!("{} follows the renamed baseline", slot_label(*slot))));
                    }
                }
            }
        }
        let mut outcome = None;
        crate::kit::row(ui, |ui| {
            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                draft.review = None;
            }
            if ui.add_enabled(draft.review.is_some() && !self.lan.busy(), crate::kit::cmd("Commit")).clicked() {
                let (approval, _) = draft.review.take().unwrap();
                draft.update = None;
                outcome = if self.lan.active() {
                    self.start_shared_baseline(ui.ctx(), BaselineOperation::Reviewed(approval)).err().map(Err)
                } else {
                    Some(self.commit_local_baseline(&approval, draft))
                };
            }
        });
        (false, outcome)
    }

    fn commit_local_baseline(
        &mut self, approval: &PreviewCommit<baseline_network::Request>, draft: &mut Draft,
) -> Result<String, String> {
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("No project is open")?;
        // The browser try-out holds the project in memory: the reviewed change is applied to it there.
        if crate::app::in_tryout() {
            let mut request = approval.request.clone();
            request.set_match_mode(session.baseline_match_mode());
            let (review, _) = baseline_network::preview(ProjectRevision { revision: session.revision(), state: session.state().clone() }, &request)?;
            if approval.preview_sha256 != review.preview_sha256 {
                return Err("The open project changed. Review the baseline changes again.".into());
            }
            let mode = session.baseline_match_mode();
            let mut next = Session::from_persisted_state(review.project.state, review.project.revision)?;
            next.set_baseline_match_mode(mode);
            draft.summaries = next.list_baselines();
            self.session = Some(next);
            self.refresh_rows();
            return Ok("Saved the baseline changes. They are kept in this browser.".into());
        }
        if session.dirty() || session.revision() != approval.request.expected_revision {
            return Err("The open project changed. Review the baseline changes again.".into());
        }
        let id = session.document().input.project.id.clone();
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        let saved = baseline_network::commit_workspace(store, &id, approval)?;
        let mut session = Session::from_persisted_state(saved.state, saved.revision)?;
        session.set_baseline_match_mode(store.user_preferences()?.settings.baseline_match);
        draft.summaries = session.list_baselines();
        self.session = Some(session);
        self.refresh_rows();
        Ok(format!("Saved the baseline changes."))
    }

    fn restore_baseline_body(
        &mut self,
        ui: &mut egui::Ui,
        draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        let Some(selected) = draft.summaries.iter().find(|b| b.id == draft.selected) else {
            draft.restoring = false;
            return (false, None);
        };
        ui.label(trs(format!("Restore “{}” as a separate project", selected.name)));
        ui.small(tr("This removes the baseline from Maintain Baselines. Earlier saved versions of the project still hold it."));
        let label = ui.label(tr("New Project ID"));
        ui.text_edit_singleline(&mut draft.destination_id).labelled_by(label.id);
        let shared = self.lan.active();
        let can_restore = !shared || self.session.as_ref().is_some_and(|session| self.can_edit_shared_baseline(session));
        let detachable = selected.read_error.is_none() && selected.inherited_from.is_none() && selected.slots.is_empty();
        let mut outcome = None;
        crate::kit::row(ui, |ui| {
            if ui
.add_enabled(can_restore && detachable && !draft.destination_id.trim().is_empty(), crate::kit::cmd("Restore project"))
.clicked()
            {
                if shared {
                    let operation = BaselineOperation::Restore {
                        baseline_id: draft.selected.clone(),
                        destination_id: draft.destination_id.trim().into(),
                    };
                    outcome = self.start_shared_baseline(ui.ctx(), operation).err().map(Err);
                } else {
                    outcome = Some(self.restore_selected_baseline(&draft.selected, draft.destination_id.trim()));
                }
            }
            if ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Cancel")).clicked() {
                draft.restoring = false;
            }
        });
        (false, outcome)
    }

    fn restore_selected_baseline(&mut self, baseline: &str, destination: &str) -> Result<String, String> {
        self.require_modal_drafts_saved()?;
        if self.lan.active() {
            return Err("Open a standalone project before restoring its baseline.".into());
        }
        let owner = self.session.as_ref().ok_or("No project is open")?;
        if owner.dirty() || self.issue_draft_changed() || self.notebook_draft.has_changes() || self.step_draft.has_changes() {
            return Err("Save or discard unsaved project changes before restoring a baseline.".into());
        }
        let owner_id = owner.document().input.project.id.clone();
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        Session::restore_baseline_project(store, &owner_id, owner.revision(), baseline, destination)?;
        let message = format!("Restored {destination}. Open it from Projects.");
        match Session::open(store, &owner_id) {
            Ok(owner) => self.session = Some(owner),
            Err(error) => return Ok(format!("{message} Reload the owner project. {error}")),
        }
        if let Err(error) = self.refresh_projects() {
            return Ok(format!("{message} Refresh the project list. {error}"));
        }
        Ok(message)
    }
    /// User Baselines Primary, Secondary and Tertiary, each a box with the standard "..." that opens Select Baseline; OK, Cancel
    /// and Help in the button column. An unassigned slot reads <Current Project> for the Project and Primary baselines
    /// and <None> for Secondary and Tertiary as expected; choosing either clears the slot. OK assigns every
    /// changed slot: standalone stages them (Commit saves; Undo restores), shared saves them through the server.
    pub fn assign_baselines_body(
        &mut self,
        ui: &mut egui::Ui,
        slots: &mut std::collections::BTreeMap<BaselineSlot, String>,
        picking: &mut Option<(BaselineSlot, String)>,
        summaries: &[sam_commands::BaselineSummary],
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Assign Baselines");
        let Some(s) = &self.session else {
            return (true, None);
        };
        let shared = self.lan.active();
        let can_apply = (!shared || self.can_edit_shared_baseline(s)) && !self.lan.busy();
        let project = format!("{} : {}", s.document().input.project.id, s.document().name);
        let saved: std::collections::BTreeMap<BaselineSlot, String> = SLOTS
.into_iter()
.map(|slot| (slot, s.state().baseline_assignments.get(&slot).cloned().unwrap_or_default()))
.collect();
        let name_of = |slot: BaselineSlot, id: &str| -> String {
            if id.is_empty() {
                unassigned_text(slot).to_owned()
            } else {
                summaries.iter().find(|b| b.id == id).map_or_else(|| id.to_owned(), |b| b.name.clone())
            }
        };
        let size = egui::vec2(108., 25.);
        let (mut ok, mut cancel) = (false, false);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 380.);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 368.);
                    let caption = ui.label(tr("Project"));
                    egui::ComboBox::from_id_salt("assign-baselines-project")
.width(crate::kit::within(ui, 353.))
.selected_text(word(project.as_str()))
.show_ui(ui, |ui| {
                            let _ = ui.selectable_label(true, project.as_str());
                        })
.response
.labelled_by(caption.id);
                    ui.add_space(crate::layout::SP_SM);
                    let current = slots[&BaselineSlot::Project].clone();
                    slot_field(ui, BaselineSlot::Project, &name_of(BaselineSlot::Project, &current), &current, picking, 0.);
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 368.);
                    ui.label(tr("User Baselines"));
                    for slot in [BaselineSlot::Primary, BaselineSlot::Secondary, BaselineSlot::Tertiary] {
                        let current = slots[&slot].clone();
                        slot_field(ui, slot, &name_of(slot, &current), &current, picking, 16.);
                    }
                });
            });
            ui.vertical(|ui| {
                ok = crate::dialogs::side_button(ui, can_apply, crate::theme::main_button("OK", can_apply).min_size(size)).clicked();
                cancel = crate::dialogs::side_button(ui, !self.lan.busy(), crate::kit::cmd("Cancel").min_size(size)).clicked();
                ui.add_space(crate::layout::SP_MD);
                crate::dialog_help::column_button(ui, "dlg-baselines", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-baselines");
        select_baseline_modal(ui, picking, slots, summaries);
        ok |= can_apply && picking.is_none() && crate::dialogs::enter_pressed(ui);
        if !ok {
            return (cancel, None);
        }
        let changed: Vec<(BaselineSlot, Option<String>)> = SLOTS
.into_iter()
.filter(|slot| slots[slot] != saved[slot])
.map(|slot| (slot, (!slots[&slot].is_empty()).then(|| slots[&slot].clone())))
.collect();
        if changed.is_empty() {
            return (true, None);
        }
        if shared {
            let result = if let [(slot, id)] = changed.as_slice() {
                self.start_shared_baseline(ui.ctx(), BaselineOperation::Edit(BaselineEdit::Assign { slot: *slot, baseline_id: id.clone() }))
            } else {
                self.shared_assign_batch(ui.ctx(), &changed)
            };
            return (false, result.err().map(Err));
        }
        if let Err(error) = self.require_project_editable() {
            return (false, Some(Err(error)));
        }
        let session = self.session.as_mut().unwrap();
        // The changed slots are one OK: one Undo step, all or none (edit_rules.rs rule 2). Before, each slot was its own
        // Undo step and a refused slot left the ones before it staged.
        let done = changed.len();
        let assigned = session.in_one_step(|s| changed.iter().try_for_each(|(slot, id)| {
            s.assign_baseline(*slot, id.as_deref()).map_err(|error| format!("{}: {error}. Nothing was changed.", slot_label(*slot)))
        }));
        if let Err(error) = assigned {
            return (false, Some(Err(error)));
        }
        (true, Some(Ok(if crate::app::in_tryout() { format!("{done} baseline(s) assigned. They are kept in this browser; Undo restores the earlier choice.") } else { format!("{done} baseline(s) assigned. Commit saves them; Undo restores the earlier choice.") })))
    }

    /// Several changed slots of a shared project: one reviewed baseline request (each slot an Assign change), previewed
    /// here and saved by the server only when its own preview matches.
    fn shared_assign_batch(&mut self, ctx: &egui::Context, changed: &[(BaselineSlot, Option<String>)]) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("No project is open")?;
        let revision = session.revision();
        let changes = changed
.iter()
.map(|(slot, id)| baseline_network::Change::Assign {
                slot: *slot,
                selection: id.clone().map_or(baseline_network::Selection::Current, |id| baseline_network::Selection::Snapshot { id }),
            })
.collect();
        let request = baseline_network::Request { expected_revision: revision, changes };
        let (preview, _) = baseline_network::preview(ProjectRevision { revision, state: session.state().clone() }, &request)?;
        self.start_shared_baseline(ctx, BaselineOperation::Reviewed(PreviewCommit { request, preview_sha256: preview.preview_sha256 }))
    }
    pub fn comparison_dialog(&mut self) {
        let Some(s) = &self.session else { return };
        let slot = BaselineSlot::Primary;
        let report = Box::new(s.compare_baseline(slot));
        let path = self
.workspace_path
.parent()
.unwrap_or(Path::new("."))
.join("baseline-comparison.json")
.display()
.to_string();
        self.open_dialog(Dialog::BaselineComparison { slot, report, path, view: Box::default() });
    }
    // Modal blocks project actions and shortcuts. Cache is rebuilt on open/slot change;
    // every edit/refresh must close the modal before changing the underlying Session.
    pub fn comparison_body(
        &self,
        ui: &mut egui::Ui,
        slot: &mut BaselineSlot,
        cached: &mut Result<sam_commands::BaselineComparison, String>,
        path: &mut String,
        view: &mut ComparisonView,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Baseline Comparison");
        let old_slot = *slot;
        slot_picker(ui, slot);
        let Some(s) = &self.session else {
            return (true, None);
        };
        if old_slot != *slot {
            *cached = s.compare_baseline(*slot);
        }
        match cached {
            Err(e) => {
                ui.colored_label(CRITICAL, told(e.as_str()));
                ui.label(tr("The baseline can still be exported from Project > Maintain Baselines."));
            }
            Ok(report) => {
                crate::theme::strong(ui, trs(format!(
                    "{} compared with the current project{}",
                    report.baseline_name,
                    if report.current_dirty {
                        " (which has unsaved changes)"
                    } else {
                        ""
                    }
)));
                ui.small(trs(format!(
                    "Data Date: {} vs {}",
                    display_date(&report.baseline_data_date, false),
                    display_date(&report.current_data_date, false)
)));
                egui::CollapsingHeader::new(tr("Where the values come from")).show(ui, |ui| {
                    for (label, value) in [
                        ("Baseline", &report.baseline_id),
                        ("Baseline calculated with", &report.baseline_engine),
                        ("Current project calculated with", &report.current_engine),
                    ] {
                        ui.small(format!(
                            "{label}: {}",
                            value.as_deref().map_or("Not available".into(), short)
))
.with_hint(
                            value
.as_deref()
.unwrap_or("Current-project slots are live, not captured."),
);
                    }
                    for (label, value) in [
                        ("Historical profile", &report.baseline_profile),
                        ("Current profile", &report.current_profile),
                    ] {
                        ui.small(format!(
                            "{label}: {}",
                            value.as_deref().unwrap_or(crate::lang::tr("Not calculated"))
));
                    }
                });
                for n in &report.notices {
                    ui.small(n);
                }
                ui.small(
                    tr("Date delta = current minus baseline, elapsed days/hours; exact minutes on hover. Planned duration is input hours, not remaining duration."),
);
                view.controls(ui);
                let shown_rows: Vec<&sam_commands::BaselineComparisonRow> = report.rows.iter().filter(|r| view.selects(r)).collect();
                ui.small(trs(format!("{} of {} activities shown", shown_rows.len(), report.rows.len())));
                if shown_rows.is_empty() {
                    ui.label(if report.rows.is_empty() {
                        tr("There are no activities to compare. Assign a baseline to the project, then compare again.")
                    } else {
                        tr("No activity matches the chosen comparison. Choose another group above.")
                    });
                }
                egui::CollapsingHeader::new(tr("Baseline fields and variances")).show(ui, |ui| {
                    let visible = view.fields.use_visible.then(|| {
                        shown_rows.iter().map(|row| row.activity_id.clone()).collect()
                    });
                    let currency = self.currency_dictionary();
                    view.fields.show(ui, s, *slot, visible, currency.as_ref());
                });
                let height =
                    (ui.ctx().content_rect().height() - ui.min_rect().height() - 210.).max(80.);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    for row in shown_rows {
                        let presence=match row.presence { "matched" => "Matched", "added" => "Added", _ => "Removed" };
                        crate::theme::strong(ui, format!("{}  {} | {presence}",row.activity_id,row.current_name.as_ref().or(row.baseline_name.as_ref()).map_or("",String::as_str)));
                        crate::layout::table_grid(("baseline-row", &row.activity_id)).num_columns(4).min_col_width(140.).show(ui, |ui| {
                            ui.label(tr("Measure")); crate::theme::strong(ui, tr("Baseline")); crate::theme::strong(ui, tr("Current")); crate::theme::strong(ui, tr("Delta")); ui.end_row();
                            if view.measures[0] {
                            ui.label(tr("Planned duration"));
                            for value in [row.baseline_planned_duration_hours, row.current_planned_duration_hours] {
                                ui.label(value.map_or_else(|| "N/A".into(), crate::rate_display::duration));
                            }
                            ui.label(row.planned_duration_delta_hours.map_or_else(|| "N/A".into(), |v| crate::rate_display::signed_duration(i64::from(v.minutes())))); ui.end_row();
                            }
                            let labor = [row.baseline_planned_labor.as_ref(), row.current_planned_labor.as_ref()];
                            if view.measures[1] {
                            ui.label(tr("Planned labor units"));
                            for side in labor {
                                let value = side.and_then(|v| v.units_hours.as_deref());
                                let shown = ui.label(value.map_or("N/A".into(), crate::rate_display::units));
                                if let Some(reason) = side.and_then(|v| v.units_unavailable) {
                                    shown.with_hint(reason);
                                }
                            }
                            ui.label(row.planned_labor_units_delta_hours.as_deref().map_or("N/A".into(), crate::rate_display::units));
                            ui.end_row();
                            }
                            if view.measures[2] {
                            ui.label(tr("Planned labor cost"));
                            for side in labor {
                                let value = side.and_then(|v| v.cost.as_ref());
                                let shown = ui.label(value.map_or("N/A".into(), |v| crate::rate_display::money(&v.currency, &v.amount)));
                                if let Some(reason) = side.and_then(|v| v.cost_unavailable) {
                                    shown.with_hint(reason);
                                }
                            }
                            let cost_delta = ui.label(row.planned_labor_cost_delta.as_ref()
.map_or("N/A".into(), |v| crate::rate_display::money(&v.currency, &v.amount)));
                            if let Some(reason) = row.planned_labor_cost_delta_unavailable {
                                cost_delta.with_hint(reason);
                            }
                            ui.end_row();
                            }
                            for (label,a,b,delta) in [("Start",&row.baseline.remaining_start,&row.current.remaining_start,row.start_delta_elapsed_minutes),("Finish",&row.baseline.remaining_finish,&row.current.remaining_finish,row.finish_delta_elapsed_minutes)] {
                                if (label == "Start" && !view.measures[3]) || (label == "Finish" && !view.measures[4]) { continue; }
                                ui.label(told(label));
                                for (value,status) in [(a,&row.baseline_status),(b,&row.current_status)] {
                                    let shown=if status.as_deref()==Some("completed") || status.is_none() {"N/A".into()} else {value.as_deref().map_or(crate::lang::tr("Not calculated").into(),|d| crate::gantt::display_date_time(d,false))};
                                    ui.label(shown);
                                }
                                let (shown,exact)=elapsed_delta(delta); ui.label(shown).with_hint(exact); ui.end_row();
                            }
                            if view.measures[5] {
                            ui.label(tr("Total Float"));
                            for (value,status) in [(&row.baseline.total_float_hours,&row.baseline_status),(&row.current.total_float_hours,&row.current_status)] {
                                let f=FloatValue::activity(value.as_deref().unwrap_or(""),status.as_deref()==Some("completed")||status.is_none());
                                ui.label(f.rich_text()).with_hint("Stored hours as recorded for this side.");
                            }
                            ui.label(row.total_float_delta_hours.map_or_else(|| "N/A".into(), |v| crate::rate_display::signed_duration(v * 60))).with_hint("Current minus baseline whole hours; unavailable if profiles, calendars or activity state differ."); ui.end_row();
                            }
                        });
                        if let Some(reason)=&row.delta_unavailable { ui.small(told(reason)); }
                        crate::kit::rule(ui);
                    }
                    egui::CollapsingHeader::new(tr("WBS calendar spans")).show(ui, |ui| {
                        wbs_span_rows(ui, s, *slot);
                    });
                });
            }
        }
        let label = ui.label(tr("Print path (PDF or CSV of the rows and measures shown)"));
        crate::file_picker::path_box(ui, &mut view.output, crate::file_picker::Kind::Save, "Print path", f32::INFINITY).labelled_by(label.id);
        let label = ui.label(tr("New comparison report path"));
        crate::file_picker::path_box(ui, path, crate::file_picker::Kind::Save, "New comparison report path", f32::INFINITY).labelled_by(label.id);
        ui.small(tr("JSON includes the selected baseline and whether the project has unsaved changes. An existing file is never replaced."));
        let mut result = None;
        let mut close = false;
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(cached.is_ok(), crate::kit::cmd("Print to PDF")).with_hint("The rows and measures shown, as a PDF at the path below (an existing file is never replaced)").clicked() {
                result = Some(cached.as_ref().map_err(Clone::clone).and_then(|report| view.print(report, s, false)));
            }
            if ui.add_enabled(cached.is_ok(), crate::kit::cmd("Export CSV")).with_hint("The rows and measures shown, as a spreadsheet file at the path below").clicked() {
                result = Some(cached.as_ref().map_err(Clone::clone).and_then(|report| view.print(report, s, true)));
            }
            if ui.add_enabled(cached.is_ok(), crate::kit::cmd("Export comparison")).clicked() {
                result = Some((|| {
                    crate::dialogs::FileAction::ExportSam.check_issue_draft(self.issue_draft_changed())?;
                    let fresh = s.compare_baseline(*slot)?;
                    let shown = cached.as_ref().map_err(Clone::clone)?;
                    let bytes = comparison_bytes(&fresh, shown)?;
                    crate::files::write_new(Path::new(path), &bytes)?;
                    Ok("Baseline comparison exported".into())
                })());
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() { close = true; }
        });
        (close, result)
    }
}
/// UI-05 pages of Maintain Baselines: Update with options, Add New Baseline and Baselines to Import. Each reuses the
/// reviewed baseline route: standalone stages the change for Commit, shared sends the same change through the server's
/// Preview and Commit (`baseline_network`), so nothing is written on a mismatch, a stale revision or lost access.
impl App {
    /// Whether a baseline change can start: a saved project (Editor access when shared), and for a capture or update
    /// no accepted leveling.
    fn baseline_ready(&self, capture: bool) -> bool {
        let Some(s) = &self.session else { return false };
        let saved = if self.lan.active() { self.can_edit_shared_baseline(s) } else { crate::app::in_tryout() || (!s.dirty() && s.revision() > 0) };
        saved && (!capture || s.state().accepted_leveling.is_none())
    }

    fn not_ready_note(&self, ui: &mut egui::Ui, ready: bool) {
        if ready || self.lan.busy() {
            return;
        }
        ui.colored_label(COPPER_TEXT, if self.lan.active() {
            tr("Changing baselines requires a saved shared project with Editor access.")
        } else {
            tr("Commit changes first. Accepted leveling must be explicitly cleared before a capture or update.")
        });
    }

    fn add_baseline_page(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        // The standard Add New Baseline (opened by Maintain Baselines' Add): its two choices in the standard words, OK and Cancel. SAM
        // asks for the new baseline's name here.
        ui.label(tr("Add New Baseline"));
        let shared = self.lan.active();
        // Another project's saved data comes from a workspace: not in the browser try-out (one project, held in memory).
        let only_this = shared || crate::app::in_tryout();
        if only_this {
            draft.add_from_project = false;
        }
        ui.radio_value(&mut draft.add_from_project, false, tr("Save a copy of the current project as a new baseline"));
        ui.add_enabled_ui(!only_this, |ui| {
            ui.radio_value(&mut draft.add_from_project, true, tr("Convert another project to a new baseline of the current project"));
        });
        if only_this {
            ui.small(tr("This project adds a copy of itself only."));
        }
        let label = ui.label(tr("Baseline name"));
        ui.text_edit_singleline(&mut draft.name).labelled_by(label.id);
        if draft.add_from_project {
            if draft.project_choices.is_none() {
                let own = self.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default();
                draft.project_choices = Some(match &self.store {
                    None => Err("No workspace is open".into()),
                    Some(store) => store.list().map(|list| list.into_iter().filter(|p| p.id != own).map(|p| (p.id, p.name)).collect()),
                });
            }
            match &draft.project_choices {
                Some(Ok(list)) if list.is_empty() => {
                    ui.label(tr("This workspace has no other project."));
                }
                Some(Ok(list)) => {
                    let shown = list.iter().find(|(id, _)| *id == draft.other_project)
.map_or_else(|| "Choose a project".to_owned(), |(id, name)| format!("{id} · {name}"));
                    egui::ComboBox::from_label(tr("Project")).selected_text(word(shown)).show_ui(ui, |ui| {
                        for (id, name) in list {
                            ui.selectable_value(&mut draft.other_project, id.clone(), format!("{id} · {name}"));
                        }
                    });
                }
                Some(Err(error)) => {
                    ui.colored_label(CRITICAL, told(error.as_str()));
                }
                None => {}
            }
            ui.small(tr("The chosen project's saved data becomes the baseline; the project itself stays in the workspace. Its schedule results are not kept with the baseline."));
        }
        let ready = self.baseline_ready(!draft.add_from_project);
        self.not_ready_note(ui, ready);
        let mut outcome = None;
        let mut back = false;
        crate::kit::row(ui, |ui| {
            let chosen = !draft.add_from_project || !draft.other_project.is_empty();
            if ui.add_enabled(ready && chosen && !draft.name.trim().is_empty() && !self.lan.busy(), crate::theme::main_button("OK", ready && chosen && !draft.name.trim().is_empty() && !self.lan.busy())).clicked() {
                if shared {
                    let edit = BaselineEdit::Capture { name: draft.name.clone() };
                    outcome = self.start_shared_baseline(ui.ctx(), BaselineOperation::Edit(edit)).err().map(Err);
                } else {
                    let result = if draft.add_from_project {
                        match self.store.as_ref().ok_or_else(|| "No workspace is open".to_string()).and_then(|store| store.load(&draft.other_project)) {
                            Ok(record) => self.require_project_editable().and_then(|()| self.session.as_mut().ok_or_else(|| "No project is open".to_string()))
.and_then(|s| s.add_baseline_from_project_with(&draft.name, &record.state.document, sam_domain::baselines::BaselineMeta { date_added: Some(baseline_now()), ..Default::default() }))
.map(|_| format!("Project {} added as a baseline. Commit saves it; Undo removes it.", draft.other_project)),
                            Err(error) => Err(error),
                        }
                    } else {
                        self.require_project_editable().and_then(|()| self.session.as_mut().ok_or_else(|| "No project is open".to_string()))
.and_then(|s| {
                                let meta = sam_domain::baselines::BaselineMeta { date_added: Some(baseline_now()), ..Default::default() };
                                if crate::app::in_tryout() { s.capture_baseline_in_memory(&draft.name, meta) } else { s.capture_baseline_with(&draft.name, meta) }
                            })
.map(|_| if crate::app::in_tryout() { "Baseline captured. It is kept in this browser; Undo removes it from the list.".to_string() } else { "Baseline captured. Commit saves it; Undo removes it from the list.".to_string() })
                    };
                    if result.is_ok()
                        && let Some(s) = &self.session
                    {
                        draft.summaries = s.list_baselines();
                        draft.stay_open = true;
                        back = true;
                    }
                    outcome = Some(result);
                }
            }
            if ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Cancel")).clicked() {
                back = true;
            }
        });
        if back {
            draft.page = Page::List;
        }
        (false, outcome)
    }

    fn import_source_page(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        ui.label(tr("Baselines to Import"));
        if draft.source_list.is_none() {
            draft.source_list = self.session.as_ref().map(|s| {
                s.source_baselines().map(|list| list.into_iter().map(|b| {
                    let pick = !b.exists;
                    (b, pick)
                }).collect())
            });
        }
        match &mut draft.source_list {
            Some(Ok(list)) if list.is_empty() => {
                ui.label(tr("The imported source file holds no baselines of this project."));
            }
            Some(Ok(list)) => {
                crate::layout::table_grid("baselines-to-import").num_columns(3).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Baseline"));
                    crate::theme::strong(ui, tr("Already in project"));
                    crate::theme::strong(ui, tr("Import"));
                    ui.end_row();
                    for (baseline, pick) in list.iter_mut() {
                        ui.label(&baseline.name);
                        ui.label(if baseline.exists { tr("Yes") } else { tr("No") });
                        ui.add_enabled(!baseline.exists, egui::Checkbox::without_text(pick))
.accessible_name(trs(format!("Import {}", baseline.name)))
.on_disabled_hover_text(tr("Rename or remove the baseline of this name first"));
                        ui.end_row();
                    }
                });
            }
            Some(Err(error)) => {
                ui.colored_label(CRITICAL, told(error.as_str()));
            }
            None => {}
        }
        let names: Vec<String> = match &draft.source_list {
            Some(Ok(list)) => list.iter().filter(|(b, pick)| *pick && !b.exists).map(|(b, _)| b.name.clone()).collect(),
            _ => vec![],
        };
        let ready = self.baseline_ready(false);
        self.not_ready_note(ui, ready);
        ui.small(tr("Nothing is assigned as a baseline. For your own workspace, Commit saves the import; for a shared project it is saved once the server's preview matches."));
        let shared = self.lan.active();
        let mut outcome = None;
        let mut back = false;
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(ready && !names.is_empty() && !self.lan.busy(), crate::kit::cmd("Import")).clicked() {
                if shared {
                    let edit = BaselineEdit::ImportSelected { names: names.clone() };
                    outcome = self.start_shared_baseline(ui.ctx(), BaselineOperation::Edit(edit)).err().map(Err);
                } else if let Err(error) = self.require_project_editable() {
                    outcome = Some(Err(error));
                } else if let Some(session) = self.session.as_mut() {
                    let result = session.import_baselines_from_source_named(Some(&names)).map(|ids| {
                        draft.summaries = session.list_baselines();
                        format!("{} baseline(s) imported from the source schedule: {}. Commit saves them.", ids.len(), names.join(", "))
                    });
                    back = result.is_ok();
                    outcome = Some(result);
                }
            }
            if ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Back")).clicked() {
                back = true;
            }
        });
        if back {
            draft.page = Page::List;
            draft.source_list = None;
        }
        (false, outcome)
    }
}

fn comparison_bytes(fresh: &sam_commands::BaselineComparison, shown: &sam_commands::BaselineComparison) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(fresh).map_err(|e| e.to_string())?;
    if bytes != serde_json::to_vec(shown).map_err(|e| e.to_string())? {
        return Err("Project changed. Close and reopen Baseline Comparison before exporting.".into());
    }
    Ok(bytes)
}

fn elapsed_delta(value: Option<i64>) -> (String, String) {
    let Some(v) = value else {
        return (
            "N/A".into(),
            "Date difference not available; see the reason.".into(),
);
    };
    let n = v.unsigned_abs();
    let sign = if v < 0 { "-" } else { "+" };
    let mut parts = vec![];
    if n >= 1440 {
        parts.push(format!("{}d", n / 1440));
    }
    if n % 1440 >= 60 || n == 0 {
        parts.push(format!("{}h", n % 1440 / 60));
    }
    if n % 60 > 0 {
        parts.push(format!("{}m", n % 60));
    }
    (
        format!("{sign}{}", parts.join(" ")),
        format!("{v:+} elapsed minutes (24h days)"),
)
}

// Working time from the earliest to the latest remaining date under each WBS node, on each side's project
// default calendar (the 22.12 release help; not observed in the standard behaviour). Computed only while expanded.
fn wbs_span_rows(ui: &mut egui::Ui, s: &sam_commands::Session, slot: BaselineSlot) {
    let report = match sam_commands::baseline_wbs_spans::report(s, slot) {
        Ok(r) => r,
        Err(e) => {
            ui.colored_label(CRITICAL, told(e));
            return;
        }
    };
    ui.small(tr("Working time between the earliest remaining start and latest remaining finish of the activities, on the project's default calendar. Delta = current minus baseline."));
    let side = |v: &serde_json::Value| -> String {
        match v["remaining_span_minutes"].as_i64() {
            // Working minutes in the user's Duration Format (fmtsweep).
            Some(m) => crate::rate_display::duration_minutes(m),
            None if v.is_null() => "Not present".into(),
            None => format!("N/A ({})", v["unavailable"].as_str().unwrap_or("unavailable")),
        }
    };
    crate::layout::table_grid("wbs-span-grid").num_columns(5).min_col_width(100.).show(ui, |ui| {
        for h in ["WBS", "Scope", "Baseline", "Current", "Delta"] {
            crate::theme::strong(ui, h);
        }
        ui.end_row();
        for row in report["rows"].as_array().into_iter().flatten() {
            ui.label(row[tr("wbs_id")].as_str().unwrap_or(""));
            ui.label(row[tr("scope")].as_str().unwrap_or(""));
            ui.label(side(&row["baseline"]));
            ui.label(side(&row["current"]));
            let shown = ui.label(row[tr("current_minus_baseline_remaining_span_minutes")].as_i64().map_or("N/A".into(), crate::rate_display::signed_duration));
            if let Some(why) = row["delta_unavailable"].as_str() {
                shown.with_hint(why);
            }
            ui.end_row();
        }
    });
}

/// The comparison report's own selection, measures and output (BASELINE-3, CONTROLS-004): which activities it lists
/// (all, matched, added or removed; only those that changed; an ID or name match) and which measures it shows, and
/// the path a PDF or CSV of exactly that view is written to. SAM's own report: The standard comparison report has its own
#[derive(Debug, Clone)]
pub struct ComparisonView {
    /// 0 all, 1 matched, 2 added, 3 removed.
    pub presence: u8,
    pub changed_only: bool,
    pub find: String,
    /// Planned duration, labor units, labor cost, start, finish, total float.
    pub measures: [bool; 6],
    pub output: String,
    fields: crate::baseline_field_view::FieldView,
}
impl Default for ComparisonView {
    fn default() -> Self {
        Self {
            presence: 0, changed_only: false, find: String::new(), measures: [true; 6],
            output: String::new(), fields: Default::default(),
        }
    }
}
const MEASURES: [&str; 6] = ["Planned duration", "Planned labor units", "Planned labor cost", "Start", "Finish", "Total float"];

/// A signed decimal text that is not zero.
fn nonzero(text: &str) -> bool {
    text.trim_start_matches(['+', '-']).chars().any(|c| c.is_ascii_digit() && c != '0')
}

impl ComparisonView {
    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Show"));
            for (i, words) in ["All", "Matched", "Added", "Removed"].into_iter().enumerate() {
                ui.selectable_value(&mut self.presence, i as u8, told(words));
            }
            ui.checkbox(&mut self.changed_only, tr("Only activities that changed"));
            let label = ui.label(tr("Find"));
            ui.add(egui::TextEdit::singleline(&mut self.find).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(tr("Activity ID or name"))).labelled_by(label.id);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Measures"));
            for (i, words) in MEASURES.into_iter().enumerate() {
                ui.checkbox(&mut self.measures[i], told(words));
            }
        });
    }

    /// Whether the view lists this activity.
    pub fn selects(&self, row: &sam_commands::BaselineComparisonRow) -> bool {
        let presence = match self.presence {
            1 => row.presence == "matched",
            2 => row.presence == "added",
            3 => row.presence == "removed",
            _ => true,
        };
        let changed = row.presence != "matched"
            || row.planned_duration_delta_hours.is_some_and(|v| nonzero(&v.to_string()))
            || row.start_delta_elapsed_minutes.is_some_and(|v| v != 0)
            || row.finish_delta_elapsed_minutes.is_some_and(|v| v != 0)
            || row.total_float_delta_hours.is_some_and(|v| v != 0)
            || row.planned_labor_units_delta_hours.as_deref().is_some_and(nonzero);
        let find = self.find.trim().to_lowercase();
        let found = find.is_empty()
            || row.activity_id.to_lowercase().contains(&find)
            || row.current_name.as_deref().or(row.baseline_name.as_deref()).is_some_and(|n| n.to_lowercase().contains(&find));
        presence && (!self.changed_only || changed) && found
    }

    /// The view as a report sheet: ID, name and presence, then baseline, current and delta for each chosen measure.
    fn sheet(&self, report: &sam_commands::BaselineComparison, project: &str) -> sam_commands::ReportSheet {
        let mut headings = vec!["Activity ID".to_string(), "Activity Name".to_string(), "Presence".to_string()];
        for (_, m) in MEASURES.iter().enumerate().filter(|(i, _)| self.measures[*i]) {
            headings.extend([format!("{m} baseline"), format!("{m} current"), format!("{m} delta")]);
        }
        let na = || "N/A".to_string();
        let mut rows = Vec::new();
        for row in report.rows.iter().filter(|r| self.selects(r)) {
            let mut cells = vec![
                row.activity_id.clone(),
                row.current_name.clone().or(row.baseline_name.clone()).unwrap_or_default(),
                match row.presence {
                    "matched" => "Matched",
                    "added" => "Added",
                    _ => "Removed",
                }
.to_string(),
            ];
            let date = |v: &Option<String>, status: &Option<String>| {
                if status.as_deref() == Some("completed") || status.is_none() {
                    na()
                } else {
                    v.as_deref().map_or(crate::lang::tr("Not calculated").into(), |d| crate::gantt::display_date_time(d, false))
                }
            };
            let labor = [row.baseline_planned_labor.as_ref(), row.current_planned_labor.as_ref()];
            if self.measures[0] {
                cells.push(row.baseline_planned_duration_hours.map_or_else(na, crate::rate_display::duration));
                cells.push(row.current_planned_duration_hours.map_or_else(na, crate::rate_display::duration));
                cells.push(row.planned_duration_delta_hours.map_or_else(na, |v| crate::rate_display::signed_duration(i64::from(v.minutes()))));
            }
            if self.measures[1] {
                for side in labor {
                    cells.push(side.and_then(|v| v.units_hours.as_deref()).map_or_else(na, crate::rate_display::units));
                }
                cells.push(row.planned_labor_units_delta_hours.as_deref().map_or_else(na, crate::rate_display::units));
            }
            if self.measures[2] {
                for side in labor {
                    cells.push(side.and_then(|v| v.cost.as_ref()).map_or_else(na, |v| crate::rate_display::money(&v.currency, &v.amount)));
                }
                cells.push(row.planned_labor_cost_delta.as_ref().map_or_else(na, |v| crate::rate_display::money(&v.currency, &v.amount)));
            }
            if self.measures[3] {
                cells.push(date(&row.baseline.remaining_start, &row.baseline_status));
                cells.push(date(&row.current.remaining_start, &row.current_status));
                cells.push(elapsed_delta(row.start_delta_elapsed_minutes).0);
            }
            if self.measures[4] {
                cells.push(date(&row.baseline.remaining_finish, &row.baseline_status));
                cells.push(date(&row.current.remaining_finish, &row.current_status));
                cells.push(elapsed_delta(row.finish_delta_elapsed_minutes).0);
            }
            if self.measures[5] {
                // Floats in the user's Duration Format (fmtsweep).
                cells.push(row.baseline.total_float_hours.as_deref().map_or_else(na, |v| crate::rate_display::hours_text(v, None)));
                cells.push(row.current.total_float_hours.as_deref().map_or_else(na, |v| crate::rate_display::hours_text(v, None)));
                cells.push(row.total_float_delta_hours.map_or_else(na, |v| crate::rate_display::signed_duration(v * 60)));
            }
            rows.push(sam_commands::SheetRow::Activity { id: row.activity_id.clone(), cells });
        }
        let count = rows.len();
        sam_commands::ReportSheet {
            schema: "sam_baseline_comparison_sheet_v1".into(),
            name: "Baseline Comparison".into(),
            subject: "activities".into(),
            title: format!("Baseline Comparison: {}", report.baseline_name),
            description: format!(
                "Baseline compared with the current project{}",
                if report.current_dirty { " (unsaved changes)" } else { "" }
),
            project_name: project.to_owned(),
            data_date: Some(format!(
                "{} vs {}",
                display_date(&report.baseline_data_date, false),
                display_date(&report.current_data_date, false)
)),
            header: String::new(),
            footer: "Page {page} of {pages}".into(),
            landscape: true,
            widths: headings.iter().enumerate().map(|(i, _)| if i == 1 { 180 } else { 90 }).collect(),
            headings,
            rows,
            activity_count: count,
            total_activity_count: report.rows.len(),
            baseline_context: None,
            notices: report.notices.clone(),
        }
    }

    // The fixed comparison has up to 21 columns and no page setup. Keep the three
    // values of each measure distinct even on the widest sheet.
    fn render_pdf(sheet: &mut sam_commands::ReportSheet, printed: &str) -> Result<Vec<u8>, String> {
        use crate::print::Paper;
        let paper = if sheet.headings.len() > 12 { Paper::A3 } else { Paper::A4 };
        for title in sheet.headings.iter_mut().skip(3) {
            *title = title.replace("Planned duration", "Dur.").replace("Planned labor units", "Units")
.replace("Planned labor cost", "Cost").replace("Total float", "Float")
.replace(" baseline", " base").replace(" current", " now").replace(" delta", " diff.");
        }
        Ok(crate::report_wizard::render(sheet, paper, 12., printed)?.pdf)
    }

    /// Write the view as a PDF or CSV without replacing an existing file.
    pub fn print(&self, report: &sam_commands::BaselineComparison, s: &Session, csv: bool) -> Result<String, String> {
        let path = self.output.trim();
        if path.is_empty() {
            return Err("Enter the path of the new file under Print path.".into());
        }
        let mut sheet = self.sheet(report, &s.document().name);
        let bytes = if csv {
            sheet.csv()?.into_bytes()
        } else {
            // The local date, as the Activities print stamps it (review F12-2: the UTC date ran a day ahead in the evening).
            let (printed, _) = crate::print::printed_now();
            Self::render_pdf(&mut sheet, &printed)?
        };
        crate::files::write_new(path, &bytes)?;
        Ok(format!("{} activities written to {path}.", sheet.activity_count))
    }
}

#[cfg(test)]
mod comparison_output_tests {
    use super::*;

    #[test]
    fn all_measures_print_and_csv_cells_start_with_the_id_and_name() {
        let mut s = Session::new(sam_commands::new_document("TRY", "Try", "2026-11-09 08:00").unwrap()).unwrap();
        s.execute(sam_commands::Command::UpsertActivity {
            previous_id: None, id: "A1000".into(), name: "Pour".into(), wbs: "ROOT".into(), duration_hours: 8,
        }).unwrap();
        s.schedule().unwrap();
        let report = s.compare_baseline(BaselineSlot::Primary).unwrap();
        let mut fresh = s.compare_baseline(BaselineSlot::Primary).unwrap();
        let bytes = comparison_bytes(&fresh, &report).unwrap();
        let downloaded: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(downloaded["rows"][0]["activity_id"], "A1000");
        fresh.current_revision += 1;
        assert!(comparison_bytes(&fresh, &report).is_err());
        let mut sheet = ComparisonView::default().sheet(&report, "Try");
        assert_eq!(sheet.headings.len(), 21);
        let sam_commands::SheetRow::Activity { cells, .. } = &sheet.rows[0] else { panic!() };
        assert_eq!(cells.len(), sheet.headings.len());
        assert!(sheet.csv().unwrap().contains("\"A1000\",\"Pour\",\"Matched\""));
        assert!(ComparisonView::render_pdf(&mut sheet, "2026-11-09").unwrap().starts_with(b"%PDF"));
    }
}
