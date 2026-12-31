//! View > Columns > Customize... (and the Activities table's Columns...) as the 25.12 release's Columns window (TfrmEditColumns2;
//! button "Available Options" (it opens or closes every group), the four arrows that add one, add all, remove one and
//! remove all, Selected Options in the layout's order with the up and down arrows, and OK, Cancel, Apply, Default,
//! Edit Column... and Help in the button column.
//!
//! OK and Apply make the edited columns the Activities window's layout, the same preview the Bars, Time Scale and Table
//! Font windows use (View > Layout > Save keeps it); Default puts back the default columns; Edit Column... edits the
//! selected column's title, width and alignment. Activity ID stays in every layout, as before.
use crate::lang::{told, tr};
use crate::grid_role::CellWidth;
use crate::app::App;
use crate::dialogs::Dialog;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::layout_fields::{CustomField, FieldSource, MAX_CUSTOM_COLUMNS};
use sam_domain::layouts::{ActivityColumn as C, ActivityLayout, ColumnAlign, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH};
use std::collections::BTreeSet;

/// A column of Available Options or Selected Options: a catalog column or a code / field column.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Column(C),
    Custom(CustomField),
}

/// Edit Column...: the selected column's title, width and alignment.
#[derive(Clone, Debug)]
pub(crate) struct EditColumn {
    column: C,
    title: String,
    width: u16,
    align: ColumnAlign,
}

#[derive(Clone, Debug)]
pub struct Draft {
    pub layout: ActivityLayout,
    available: Option<Item>,
    selected: Option<Item>,
    /// Groups of Available Options that are closed.
    closed: BTreeSet<&'static str>,
    edit: Option<EditColumn>,
    /// Copy From...'s layouts (the project's saved ones, then the built-in ones, as (name, built-in, layout)) and the chosen
    /// one, while its window is open (r17; the reference's Columns window has Copy From...).
    copy: Option<(Vec<(String, bool, ActivityLayout)>, Option<usize>)>,
}

/// The standard group of a catalog column in Available Options (General, Dates, Durations, Units).
pub(crate) fn group_of(column: C) -> &'static str {
    match column {
        C::Start | C::Finish | C::ActualStart | C::ActualFinish | C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish
        | C::ExpectedFinish | C::PrimaryConstraintDate | C::SecondaryConstraintDate => "Dates",
        C::OriginalDurationHours | C::RemainingDurationHours | C::TotalFloatHours | C::FreeFloatHours => "Durations",
        C::EstimateTimeToComplete | C::EtcLaborUnits => "Units",
        _ => "General",
    }
}

/// The group of a code or field column.
fn custom_group(source: FieldSource) -> &'static str {
    match source {
        FieldSource::ActivityCode => "Activity Codes",
        FieldSource::ActivityUdf => "User Defined",
        FieldSource::ProjectCode => "Project Codes",
        FieldSource::ResourceCode => "Resource Codes",
        _ => "User Defined",
    }
}

/// Available Options: each group in alphabetical order with its columns in alphabetical order, as lists them,
/// leaving out the columns already selected.
pub(crate) fn available(layout: &ActivityLayout, fields: &[(CustomField, String)]) -> Vec<(&'static str, Vec<(Item, String)>)> {
    let mut groups: std::collections::BTreeMap<&'static str, Vec<(Item, String)>> = Default::default();
    for column in C::ALL {
        if !layout.columns.contains(&column) {
            groups.entry(group_of(column)).or_default().push((Item::Column(column), column.label().to_owned()));
        }
    }
    for (field, shown) in fields {
        if !layout.custom_columns.contains(field) {
            groups.entry(custom_group(field.source)).or_default().push((Item::Custom(field.clone()), shown.clone()));
        }
    }
    groups
.into_iter()
.map(|(group, mut items)| {
            items.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
            (group, items)
        })
.collect()
}

/// Adds a column at the end of Selected Options (a code or field column after the catalog ones, within its limit).
pub(crate) fn add(layout: &mut ActivityLayout, item: &Item) -> Result<(), String> {
    match item {
        Item::Column(column) => {
            if !layout.columns.contains(column) {
                layout.columns.push(*column);
            }
        }
        Item::Custom(field) => {
            if layout.custom_columns.contains(field) {
                return Ok(());
            }
            if layout.custom_columns.len() >= MAX_CUSTOM_COLUMNS {
                return Err(format!("A layout shows at most {MAX_CUSTOM_COLUMNS} code and field columns."));
            }
            layout.custom_columns.push(field.clone());
        }
    }
    Ok(())
}

/// Removes a column from Selected Options, with what the layout keeps for it (title, width, sort keys). Activity ID
/// stays: every layout shows it.
pub(crate) fn remove(layout: &mut ActivityLayout, item: &Item) {
    match item {
        Item::Column(C::Id) => {}
        Item::Column(column) => {
            layout.columns.retain(|c| c != column);
            layout.forget_column(*column);
            layout.sort_then.retain(|k| k.custom.is_some() || k.field != *column);
            if layout.sort.as_ref().is_some_and(|k| k.custom.is_none() && k.field == *column) {
                layout.sort = None;
                layout.sort_then.clear();
            }
            layout.frozen_columns = layout.frozen_columns.min(layout.columns.len().saturating_sub(1) as u8);
        }
        Item::Custom(field) => {
            layout.custom_columns.retain(|c| c != field);
            layout.sort_then.retain(|k| k.custom.as_ref() != Some(field));
            if layout.sort.as_ref().is_some_and(|k| k.custom.as_ref() == Some(field)) {
                layout.sort = None;
                layout.sort_then.clear();
            }
        }
    }
}

/// Moves a selected column one place up (-1) or down (1) among its kind.
pub(crate) fn shift(layout: &mut ActivityLayout, item: &Item, by: isize) {
    fn step<T: PartialEq>(list: &mut [T], value: &T, by: isize) {
        if let Some(i) = list.iter().position(|v| v == value) {
            let j = i as isize + by;
            if j >= 0 && (j as usize) < list.len() {
                list.swap(i, j as usize);
            }
        }
    }
    match item {
        Item::Column(column) => step(&mut layout.columns, column, by),
        Item::Custom(field) => step(&mut layout.custom_columns, field, by),
    }
}

/// Default: the default layout's columns, no code or field columns.
pub(crate) fn reset(layout: &mut ActivityLayout) {
    let selected: Vec<Item> = layout.columns.iter().map(|c| Item::Column(*c)).chain(layout.custom_columns.iter().cloned().map(Item::Custom)).collect();
    for item in &selected {
        remove(layout, item);
    }
    layout.columns = ActivityLayout::default().columns;
}

/// The arrows beside a list, from its first row down; on a phone a row of buttons under it.
fn arrows(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    if crate::kit::upright(ui) { crate::kit::row(ui, add); } else { ui.vertical(|ui| { ui.add_space(40.); add(ui) }); }
}

/// One of the window's drawn arrows: a filled triangle pointing right, left, up or down (two for add all / remove
/// all), in the theme's blue or the disabled grey. Its accessible name says what it does.
fn arrow(ui: &mut egui::Ui, name: &str, direction: egui::Vec2, double: bool, enabled: bool) -> bool {
    // To the right and to the left say nothing where the lists stand under each other: there the button says what it does.
    if crate::kit::upright(ui) { return ui.add_enabled(enabled, egui::Button::new(tr(name))).clicked(); }
    let response = ui.add_enabled(enabled, egui::Button::new("").min_size(egui::vec2(30., 30.))).accessible_name(told(name));
    let colour = if enabled { crate::theme::INK } else { crate::theme::DISABLED_TEXT };
    let centre = response.rect.center();
    let across = egui::vec2(-direction.y, direction.x);
    let offsets: &[f32] = if double { &[-3.5, 3.5] } else { &[0.] };
    for offset in offsets {
        let c = centre + direction * *offset;
        let tip = c + direction * 3.5;
        let base = c - direction * 3.5;
        ui.painter().add(egui::Shape::convex_polygon(vec![base + across * 4.5, base - across * 4.5, tip], colour, egui::Stroke::NONE));
    }
    response.clicked()
}

impl App {
    pub(crate) fn open_columns_window(&mut self) {
        if self.session.is_none() {
            self.report(Err("Open a project: the columns belong to its Activities layout.".into()));
            return;
        }
        let layout = self.visible_layout();
        self.open_dialog(Dialog::Columns { draft: Box::new(Draft { layout, available: None, selected: None, closed: BTreeSet::new(), edit: None, copy: None }) });
    }

    fn apply_columns(&mut self, layout: &ActivityLayout) -> Result<String, String> {
        layout.validate()?;
        if *layout == self.visible_layout() {
            return Ok("Nothing changed.".into());
        }
        self.layout_preview = Some(layout.clone());
        self.refresh_layout();
        Ok("Applied to the Activities layout. Layouts... saves it under a name.".into())
    }

    pub(crate) fn columns_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        let mut copy_from = false;
        crate::theme::heading(ui, "Columns");
        let Some(session) = self.session.as_ref() else { return (true, None) };
        let choices = crate::column_picker::FieldChoices::from_document(session.document());
        let groups = available(&draft.layout, &choices.fields);
        let mut outcome = None;
        let mut close = false;
        let size = egui::vec2(108., 25.);
        let (mut ok, mut apply, mut cancel, mut default, mut edit) = (false, false, false, false, false);
        // Window rule 8: both lists as wide as the longest caption either can show (a group, an indented column, a chosen
        // column), the same width for the two, plus the scroll bar's own strip; nothing written in as a number.
        let selected_names: Vec<String> = draft.layout.columns.iter().map(|c| draft.layout.column_title(*c).to_owned())
.chain(draft.layout.custom_columns.iter().map(|f| choices.shown(f)))
.collect();
        let shown: Vec<String> = groups.iter().flat_map(|(g, items)| std::iter::once((*g).to_owned()).chain(items.iter().map(|(_, s)| format!("    {s}"))))
.chain(selected_names.iter().cloned())
.collect();
        let fitted = crate::kit::Col::fit(ui, "Available Options", shown.iter().map(String::as_str)).width + 2. * crate::kit::PAD;
        let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin + ui.spacing().scroll.bar_outer_margin;
        // On a phone the lists stand under each other, both as wide as the window, with the arrows' words between them.
        let phone = crate::kit::upright(ui);
        let list_w = if phone { crate::kit::within(ui, f32::INFINITY) - 2. } else { fitted + bar };
        let (fitted, list_h) = if phone { (list_w - bar, 176.) } else { (fitted, 253.) };
        crate::kit::beside(ui, |ui| {
            // Available Options.
            ui.vertical(|ui| {
                crate::kit::set_width(ui, list_w + 2.);
                let all_open = draft.closed.is_empty();
                let header = ui.add(egui::Button::new((crate::theme::caret_atom(all_open), tr("Available Options"))).min_size(egui::vec2(list_w, 18.)));
                if header.clicked() {
                    if all_open {
                        draft.closed = groups.iter().map(|(g, _)| *g).collect();
                    } else {
                        draft.closed.clear();
                    }
                }
                egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
                    crate::kit::set_width(ui, list_w);
                    ui.set_min_height(list_h);
                    // r18: the kit's rows, each as wide
                    // as the list with its padding, a group row per group with its fold box, as every list window draws them.
                    let cols = [crate::kit::Col::new("Available Options", fitted)];
                    // Window rule 10: a solid bar in its own strip at the list's right edge.
                    let original = crate::theme::solid_bars(ui);
                    egui::ScrollArea::vertical().id_salt("columns-available").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_style(original);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
                            for (group, items) in &groups {
                                let closed = draft.closed.contains(group);
                                if crate::kit::list_group_row(ui, &cols, group, closed).clicked() {
                                    if closed { draft.closed.remove(group); } else { draft.closed.insert(group); }
                                }
                                if closed {
                                    continue;
                                }
                                for (item, shown) in items {
                                    let on = draft.available.as_ref() == Some(item);
                                    let row = crate::kit::list_row(ui, &cols, on, None, &[&format!("    {shown}")]);
                                    if row.clicked() {
                                        draft.available = Some(item.clone());
                                    }
                                    if row.double_clicked() {
                                        if let Err(e) = add(&mut draft.layout, item) { outcome = Some(Err(e)); }
                                        draft.available = None;
                                    }
                                }
                            }
                        });
                    });
                });
            });
            // The four arrows.
            arrows(ui, |ui| {
                let right = egui::vec2(1., 0.);
                let left = egui::vec2(-1., 0.);
                if arrow(ui, "Add Column", right, false, draft.available.is_some())
                    && let Some(item) = draft.available.take()
                    && let Err(e) = add(&mut draft.layout, &item)
                {
                    outcome = Some(Err(e));
                }
                if arrow(ui, "Add All Columns", right, true, groups.iter().any(|(_, items)| !items.is_empty())) {
                    for (_, items) in &groups {
                        for (item, _) in items {
                            if matches!(item, Item::Custom(_)) && draft.layout.custom_columns.len() >= MAX_CUSTOM_COLUMNS {
                                continue;
                            }
                            let _ = add(&mut draft.layout, item);
                        }
                    }
                    draft.available = None;
                }
                ui.add_space(crate::layout::SP_MD);
                let removable = draft.selected.as_ref().is_some_and(|item| *item != Item::Column(C::Id));
                if arrow(ui, "Remove Column", left, false, removable)
                    && let Some(item) = draft.selected.take()
                {
                    remove(&mut draft.layout, &item);
                }
                if arrow(ui, "Remove All Columns", left, true, draft.layout.columns.len() > 1 || !draft.layout.custom_columns.is_empty()) {
                    let selected: Vec<Item> = draft.layout.columns.iter().map(|c| Item::Column(*c)).chain(draft.layout.custom_columns.iter().cloned().map(Item::Custom)).collect();
                    for item in &selected {
                        remove(&mut draft.layout, item);
                    }
                    draft.selected = None;
                }
            });
            // Selected Options.
            ui.vertical(|ui| {
                crate::kit::set_width(ui, list_w + 2.);
                crate::theme::left_cell(ui, [list_w, 18.], egui::Label::new(egui::RichText::new(tr("Selected Options")).family(crate::theme::semibold_family())));
                egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).fill(crate::theme::CANVAS).show(ui, |ui| {
                    crate::kit::set_width(ui, list_w);
                    ui.set_min_height(list_h);
                    let cols = [crate::kit::Col::new("Selected Options", fitted)];
                    // Window rule 10: a solid bar in its own strip at the list's right edge.
                    let original = crate::theme::solid_bars(ui);
                    egui::ScrollArea::vertical().id_salt("columns-selected").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_style(original);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
                            let rows: Vec<(Item, String)> = draft.layout.columns.iter().map(|c| (Item::Column(*c), draft.layout.column_title(*c).to_owned()))
.chain(draft.layout.custom_columns.iter().map(|f| (Item::Custom(f.clone()), choices.shown(f))))
.collect();
                            for (item, shown) in rows {
                                let on = draft.selected.as_ref() == Some(&item);
                                let row = crate::kit::list_row(ui, &cols, on, None, &[shown.as_str()]);
                                if row.clicked() {
                                    draft.selected = Some(item.clone());
                                }
                                if row.double_clicked() {
                                    remove(&mut draft.layout, &item);
                                    draft.selected = None;
                                }
                            }
                        });
                    });
                });
            });
            // Up and down.
            arrows(ui, |ui| {
                let chosen = draft.selected.clone();
                if arrow(ui, "Move Column Up", egui::vec2(0., -1.), false, chosen.is_some())
                    && let Some(item) = &chosen
                {
                    shift(&mut draft.layout, item, -1);
                }
                if arrow(ui, "Move Column Down", egui::vec2(0., 1.), false, chosen.is_some())
                    && let Some(item) = &chosen
                {
                    shift(&mut draft.layout, item, 1);
                }
            });
            // The reference's column: OK, Cancel | Apply | Copy From... | Default | Edit Column... |
            // Help.
            let valid = draft.layout.validate().is_ok();
            crate::kit::command_column(ui, |col| {
                use crate::kit::Btn;
                let why = "Fix the setting named below first.";
                ok = col.button(Btn::new("OK").default().enabled(valid).why(why));
                cancel = col.button(Btn::new("Cancel"));
                col.gap();
                apply = col.button(Btn::new("&Apply").enabled(valid).why(why));
                col.gap();
                copy_from = col.button(Btn::new("Copy &From...").icon(crate::icons::IconId::Copy).hint("Copy the columns of another layout into this list"));
                col.gap();
                default = col.button(Btn::new("De&fault"));
                col.gap();
                // The reference keeps Edit Column... live whatever is chosen; with no column chosen it edits nothing.
                edit = col.button(Btn::new("&Edit Column...").icon(crate::icons::IconId::Modify));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-layouts");
            });
            let _ = size;
        });
        crate::dialog_help::topic_text(ui, "dlg-layouts");
        if let Err(e) = draft.layout.validate() {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        if default {
            reset(&mut draft.layout);
            draft.selected = None;
        }
        if edit && let Some(Item::Column(column)) = draft.selected.clone() {
            draft.edit = Some(EditColumn {
                column,
                title: draft.layout.table.titles.get(&column).cloned().unwrap_or_else(|| column.label().to_owned()),
                width: draft.layout.width_of(column),
                align: draft.layout.table.align_of(column),
            });
        }
        edit_column_modal(ui, &mut draft.layout, &mut draft.edit);
        if copy_from {
            let mut entries = Vec::new();
            if let Some(s) = &self.session {
                for (name, layout) in &s.state().activity_layouts.saved {
                    entries.push((name.clone(), false, layout.migrated()));
                }
            }
            for (name, layout, _) in sam_domain::compat_layout::builtin() {
                entries.push((name, true, layout));
            }
            draft.copy = Some((entries, None));
        }
        copy_from_modal(ui, &mut draft.layout, &mut draft.copy);
        ok |= draft.edit.is_none() && draft.layout.validate().is_ok() && crate::dialogs::enter_pressed(ui);
        if cancel {
            close = true;
        }
        if ok || apply {
            let result = self.apply_columns(&draft.layout);
            close |= ok && result.is_ok();
            outcome = Some(result);
        }
        (close, outcome)
    }
}

/// Copy From... over the Columns window: the layouts to copy columns from, grouped as Open Layout shows them; Copy puts the
/// chosen layout's columns (their order, widths, titles and alignment, and its custom columns) into the window's list.
fn copy_from_modal(ui: &egui::Ui, layout: &mut ActivityLayout, copy: &mut Option<(Vec<(String, bool, ActivityLayout)>, Option<usize>)>) {
    let Some((entries, picked)) = copy.as_mut() else { return };
    let (mut take, mut cancel) = (false, false);
    let cols = [crate::kit::Col::new("Layout", 300.)];
    let shown = crate::theme::Modal::new(egui::Id::new("columns-copy-from")).show(ui.ctx(), |ui| {
        crate::theme::heading(ui, "Copy Columns From");
        let mut pick = None;
        let chosen = *picked;
        crate::kit::list_window(
            ui,
            "columns-copy-from",
            &cols,
            10,
            None,
            None,
            |ui| {
                for (group, built_in) in [("Project", false), ("Built-in", true)] {
                    if !entries.iter().any(|e| e.1 == built_in) {
                        continue;
                    }
                    crate::kit::list_group_row(ui, &cols, group, false);
                    for (i, (name, b, _)) in entries.iter().enumerate().filter(|(_, e)| e.1 == built_in) {
                        let _ = b;
                        let row = crate::kit::list_row(ui, &cols, chosen == Some(i), Some(crate::icons::IconId::Layout), &[&format!("    {name}")]);
                        if row.double_clicked() {
                            pick = Some((i, true));
                        } else if row.clicked() {
                            pick = Some((i, false));
                        }
                    }
                }
            },
            |col| {
                use crate::kit::Btn;
                take = col.button(Btn::new("C&opy").default().enabled(chosen.is_some()).why("Choose a layout in the list first."));
                cancel = col.button(Btn::new("Cancel"));
            },
);
        if let Some((i, open)) = pick {
            *picked = Some(i);
            take |= open;
        }
    });
    if take && let Some(i) = *picked {
        let from = &entries[i].2;
        layout.columns = from.columns.clone();
        layout.widths = from.widths.clone();
        layout.table.titles = from.table.titles.clone();
        layout.table.align = from.table.align.clone();
        layout.custom_columns = from.custom_columns.clone();
        crate::layouts::keep_version_5(layout);
        *copy = None;
    } else if cancel || crate::kit::dismissed(&shown) {
        *copy = None;
    }
}

/// Edit Column... over the Columns window: Title, Width and Alignment of one column; OK keeps them in the window's
/// layout, Cancel drops them.
fn edit_column_modal(ui: &egui::Ui, layout: &mut ActivityLayout, edit: &mut Option<EditColumn>) {
    let Some(mut e) = edit.clone() else { return };
    let mut done = None;
    crate::theme::Modal::new(egui::Id::unique("columns-edit-column")).show(ui.ctx(), |ui| {
        crate::theme::heading(ui, "Edit Column");
        crate::layout::form_grid("columns-edit-column-grid").num_columns(2).show(ui, |ui| {
            let caption = ui.label(tr("Title"));
            ui.add(egui::TextEdit::singleline(&mut e.title).cell_width(crate::kit::within(ui, 220.))).labelled_by(caption.id);
            ui.end_row();
            let caption = ui.label(tr("Width"));
            ui.add(egui::DragValue::new(&mut e.width).range(MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH)).labelled_by(caption.id);
            ui.end_row();
            let caption = ui.label(tr("Alignment"));
            egui::ComboBox::from_id_salt("columns-edit-align").width(crate::kit::within(ui, 110.)).selected_text(told(crate::mirror::side(e.align.label()))).show_ui(ui, |ui| {
                for a in ColumnAlign::ALL {
                    ui.selectable_value(&mut e.align, a, told(crate::mirror::side(a.label())));
                }
            }).response.labelled_by(caption.id);
            ui.end_row();
        });
        crate::kit::rule(ui);
        let (ok, cancel) = crate::dialogs::button_row(ui, "OK", true);
        if ok {
            done = Some(true);
        }
        if cancel {
            done = Some(false);
        }
    });
    match done {
        Some(true) => {
            let title = e.title.trim();
            if title.is_empty() || title == e.column.label() {
                layout.table.titles.remove(&e.column);
            } else {
                layout.table.titles.insert(e.column, title.to_owned());
            }
            if e.width == e.column.default_width() {
                layout.widths.remove(&e.column);
            } else {
                layout.widths.insert(e.column, e.width);
            }
            // Only a choice other than the column's alignment is kept.
            if e.align == e.column.compat_align() {
                layout.table.align.remove(&e.column);
            } else {
                layout.table.align.insert(e.column, e.align);
            }
            *edit = None;
        }
        Some(false) => *edit = None,
        None => *edit = Some(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_path_is_offered_in_the_general_group_in_reference_alphabetical_place() {
        let layout = ActivityLayout::default();
        let groups = available(&layout, &[]);
        let names: Vec<&str> = groups.iter().map(|(g, _)| *g).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "groups in alphabetical order");
        let general = &groups.iter().find(|(g, _)| *g == "General").expect("General").1;
        let shown: Vec<&str> = general.iter().map(|(_, s)| s.as_str()).collect();
        assert!(shown.contains(&"Longest Path"), "{shown:?}");
        let mut alphabetical = shown.clone();
        alphabetical.sort_by_key(|s| s.to_lowercase());
        assert_eq!(shown, alphabetical);
        assert_eq!(group_of(C::LongestPath), "General");
        assert_eq!(group_of(C::EarlyStart), "Dates");
        assert_eq!(group_of(C::TotalFloatHours), "Durations");
    }

    #[test]
    fn add_remove_move_and_default_keep_activity_id_and_the_layout_valid() {
        let mut layout = ActivityLayout::default();
        add(&mut layout, &Item::Column(C::LongestPath)).unwrap();
        assert_eq!(layout.columns.last(), Some(&C::LongestPath));
        shift(&mut layout, &Item::Column(C::LongestPath), -1);
        assert_eq!(layout.columns[layout.columns.len() - 2], C::LongestPath);
        layout.widths.insert(C::LongestPath, 200);
        remove(&mut layout, &Item::Column(C::LongestPath));
        assert!(!layout.columns.contains(&C::LongestPath) && !layout.widths.contains_key(&C::LongestPath));
        remove(&mut layout, &Item::Column(C::Id));
        assert!(layout.columns.contains(&C::Id), "Activity ID stays");
        add(&mut layout, &Item::Column(C::FreeFloatHours)).unwrap();
        reset(&mut layout);
        assert_eq!(layout.columns, ActivityLayout::default().columns);
        assert!(layout.validate().is_ok());
    }
}
