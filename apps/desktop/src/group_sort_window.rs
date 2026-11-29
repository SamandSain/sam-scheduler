//! The reference's Group and Sort window:
//! three framed sections at the left, "Display Options" (Show Group Totals, and under it Show Grand Totals and Show Summaries
//! Only; Shrink vertical grouping bands), "Group By" (a grid: Group By, Indent, To Level, Group Interval, Page Break, Font &
//! Color; one row per level and an empty row to add one) and "Group By Options" for the chosen level (Hide if empty, Sort bands
//! alphabetically, Show: Title, ID / Code, Name / Description); the command column at the right (OK, Cancel | Apply, Delete |
//! Sort..., Default | Help). Sort... opens the Sort window over it (Field Name, Sort Order; OK, Cancel | Add, Delete | Move Up,
//! Move Down | Help). Group and Sort used to be a corner of the one big "Activity layouts" window.
//!
//! A control whose behaviour SAM does not have is drawn disabled and says why when the pointer rests on it (DESIGN-MEMORY:
use crate::app::App;
use crate::kit::{self, Btn, Col};
use crate::layout::{SP_SM, SP_XL, SP_XS};
use eframe::egui;
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping, ActivityLayout, ActivitySort, GroupBy, GroupLevel, MAX_GROUP_LEVELS};

/// The Group and Sort window as edited.
pub(crate) struct GroupSort {
    layout: ActivityLayout,
    /// The chosen row of the Group By grid.
    level: usize,
    /// The Sort window over this one, while open.
    sort: Option<SortDraft>,
    message: Option<String>,
    help: bool,
}

#[cfg(feature = "headless-qa")]
impl GroupSort {
    /// r17 looks: the Sort window opened over the window, as Sort... opens it.
    pub(crate) fn walk_open_sort(&mut self) {
        let keys: Vec<ActivitySort> = self.layout.sort.iter().chain(self.layout.sort_then.iter()).cloned().collect();
        self.sort = Some(SortDraft { keys, at: 0, help: false });
    }
}

/// The Sort window as edited: the sort keys in order and the chosen one.
struct SortDraft {
    keys: Vec<ActivitySort>,
    at: usize,
    help: bool,
}

const COLS: [Col<'static>; 6] = [
    Col::new("Group By", 200.),
    Col::new("Indent", 60.),
    Col::new("To Level", 76.),
    Col::new("Group Interval", 118.),
    Col::new("Page Break", 86.),
    Col::new("Font & Color", 120.),
];

/// The most sort keys the Sort window offers.
const MAX_SORT_KEYS: usize = 8;

const SORT_COLS: [Col<'static>; 2] = [Col::new("Field Name", 240.), Col::new("Sort Order", 130.)];

/// A Group By choice: what it groups by, the code or field ID, and its caption.
type Choice = (GroupBy, Option<String>, String);

/// What the Group By drop-downs offer: SAM's fixed groupings, then every activity code, activity field, project code and resource
/// code of the open project.
fn choices(app: &App) -> Vec<Choice> {
    let mut out: Vec<Choice> = [
        GroupBy::Wbs,
        GroupBy::Status,
        GroupBy::Calendar,
        GroupBy::ActivityType,
        GroupBy::PrimaryResource,
        GroupBy::HasExternalRelationships,
        GroupBy::BlProjectMatch,
        GroupBy::Bl1Match,
        GroupBy::Bl2Match,
        GroupBy::Bl3Match,
        GroupBy::EstimateTimeToComplete,
        GroupBy::EtcLaborUnits,
    ]
.into_iter()
.map(|b| (b, None, b.label().to_owned()))
.collect();
    if let Some(s) = &app.session {
        use sam_domain::layout_fields::FieldSource as F;
        for (f, shown) in &crate::column_picker::FieldChoices::from_document(s.document()).fields {
            let by = match f.source {
                F::ActivityCode => GroupBy::Code,
                F::ActivityUdf => GroupBy::Udf,
                F::ProjectCode => GroupBy::ProjectCode,
                F::ResourceCode => GroupBy::ResourceCode,
                _ => continue,
            };
            out.push((by, Some(f.id.clone()), shown.clone()));
        }
    }
    out
}

fn caption_of(level: &GroupLevel, choices: &[Choice]) -> String {
    choices.iter().find(|(b, c, _)| *b == level.by && *c == level.code).map_or_else(|| level.by.label().to_owned(), |(_, _, s)| s.clone())
}

/// The levels the grid shows: the layout's Group By levels, or its WBS tree as one WBS row.
fn levels_of(layout: &ActivityLayout) -> Vec<GroupLevel> {
    if layout.group_by.is_empty() && layout.grouping == ActivityGrouping::Wbs { vec![GroupLevel::new(GroupBy::Wbs, None)] } else { layout.group_by.clone() }
}

/// Writes the grid's levels back: one plain WBS row is the WBS tree, no row a flat list, anything else Group By levels.
fn set_levels(layout: &mut ActivityLayout, levels: Vec<GroupLevel>) {
    if levels.len() == 1 && levels[0] == GroupLevel::new(GroupBy::Wbs, None) {
        layout.grouping = ActivityGrouping::Wbs;
        layout.group_by.clear();
    } else {
        layout.grouping = ActivityGrouping::None;
        layout.group_by = levels;
    }
}

/// A cell of the grid: `width` wide, its widget centred on the row's line.
fn cell<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(width, kit::ROW_H + 4.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        ui.add_space(SP_XS);
        add(ui)
    })
.inner
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn rgb_of(text: Option<&str>) -> Option<[u8; 3]> {
    let parse = |t: &str| -> Option<[u8; 3]> {
        let t = t.trim().strip_prefix('#')?;
        if t.len() != 6 {
            return None;
        }
        Some([u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?])
    };
    text.and_then(parse)
}

/// The reference's grid lines on one row of a grid of widgets: a rule under the row and one between the columns.
fn grid_lines(ui: &egui::Ui, rect: egui::Rect, cols: &[Col]) {
    let stroke = egui::Stroke::new(1., crate::theme::GRID_LINE);
    let y = rect.bottom() - 0.5;
    ui.painter().line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.left() + kit::cols_width(cols), y)], stroke);
    let mut x = rect.left();
    for col in &cols[..cols.len().saturating_sub(1)] {
        x += col.width;
        ui.painter().line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], stroke);
    }
}

/// What the window's commands asked for this frame.
#[derive(Default)]
struct Clicks {
    ok: bool,
    cancel: bool,
    apply: bool,
    delete: bool,
    sort: bool,
    default: bool,
    help: bool,
}

impl App {
    /// View > Group and Sort...: the Group and Sort window over the layout shown now.
    pub(crate) fn open_group_sort(&mut self) {
        if self.session.is_none() {
            return;
        }
        let layout = self.visible_layout();
        self.layout_window = Some(crate::layout_windows::LayoutWindow::GroupSort(Box::new(GroupSort { layout, level: 0, sort: None, message: None, help: false })));
    }

    /// The Group and Sort window (and its Sort window); false once it closes.
    pub(crate) fn group_sort_window(&mut self, ctx: &egui::Context, g: &mut GroupSort) -> bool {
        let choices = choices(self);
        let mut levels = levels_of(&g.layout);
        g.level = g.level.min(levels.len().saturating_sub(1));
        let mut clicks = Clicks::default();
        let sort_open = g.sort.is_some();
        let modal = crate::theme::Modal::new(egui::Id::new("compat-group-sort")).show(ctx, |ui| {
            crate::theme::heading(ui, "Group and Sort");
            // The sections are as wide as the Group By grid inside its frame (the frame's border and inner margin).
            let width = kit::cols_width(&COLS) + 2. + 2. * SP_SM;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = SP_SM;
                    display_options(ui, &mut g.layout, width);
                    group_by_grid(ui, &mut levels, &mut g.level, &choices, width);
                    group_by_options(ui, levels.get_mut(g.level), &mut g.layout.group_display.hide_empty, width);
                });
                kit::command_column(ui, |col| {
                    clicks.ok = col.button(Btn::new("OK").default());
                    clicks.cancel = col.button(Btn::new("Cancel"));
                    col.gap();
                    clicks.apply = col.button(Btn::new("&Apply"));
                    clicks.delete = col.button(Btn::new("&Delete").enabled(!levels.is_empty()).why("There is no Group By level to delete."));
                    col.gap();
                    clicks.sort = col.button(Btn::new("&Sort..."));
                    clicks.default = col.button(Btn::new("De&fault"));
                    col.gap();
                    clicks.help = col.button(Btn::new("Help"));
                });
            });
            if let Some(m) = &g.message {
                ui.add_space(SP_XS);
                ui.colored_label(crate::theme::CRITICAL, m);
            }
            if g.help {
                ui.add_space(SP_XS);
                ui.weak("Group By sets the bands the activities are grouped under, one level per row; the empty row adds a level. Group By Options apply to the chosen row. Sort... sets the order of the activities inside their bands. Apply shows the result and keeps the window open; OK shows it and closes; Layout > Save keeps it with the layout.");
            }
        });
        set_levels(&mut g.layout, levels);
        if sort_open {
            self.sort_window(ctx, g);
        } else if modal.should_close() {
            return false;
        }
        if clicks.help {
            g.help = !g.help;
        }
        if clicks.cancel {
            return false;
        }
        if clicks.delete {
            let mut levels = levels_of(&g.layout);
            if g.level < levels.len() {
                levels.remove(g.level);
                g.level = g.level.saturating_sub(1);
                if levels.is_empty() {
                    g.layout.grouping = ActivityGrouping::None;
                    g.layout.group_by.clear();
                } else {
                    set_levels(&mut g.layout, levels);
                }
            }
        }
        if clicks.sort {
            let keys: Vec<ActivitySort> = g.layout.sort.iter().chain(g.layout.sort_then.iter()).cloned().collect();
            g.sort = Some(SortDraft { keys, at: 0, help: false });
        }
        if clicks.default {
            // The reference's Default: grouped by WBS with its totals, the activities by Activity ID.
            g.layout.grouping = ActivityGrouping::Wbs;
            g.layout.group_by.clear();
            g.layout.group_display = Default::default();
            g.layout.sort = None;
            g.layout.sort_then.clear();
            g.level = 0;
        }
        if clicks.ok || clicks.apply {
            if let Err(e) = g.layout.validate() {
                g.message = Some(e);
                return true;
            }
            g.message = None;
            if g.layout != self.visible_layout() {
                self.layout_preview = Some(g.layout.clone());
                self.refresh_layout();
                self.report(Ok("Grouping and sort applied to the layout shown. Layout > Save keeps them with it.".into()));
            }
            return !clicks.ok;
        }
        true
    }

    /// The Sort window over Group and Sort: the sort keys, each a field and an order.
    fn sort_window(&mut self, ctx: &egui::Context, g: &mut GroupSort) {
        let Some(draft) = g.sort.as_mut() else { return };
        let (mut ok, mut cancel, mut add, mut delete, mut up, mut down, mut help) = (false, false, false, false, false, false, false);
        let count = draft.keys.len();
        let at = draft.at.min(count.saturating_sub(1));
        let modal = crate::theme::Modal::new(egui::Id::new("compat-group-sort-sort")).show(ctx, |ui| {
            crate::theme::heading(ui, "Sort");
            let keys = &mut draft.keys;
            let mut chosen = at;
            kit::list_window(
                ui,
                "group-sort-sort",
                &SORT_COLS,
                6,
                None,
                keys.is_empty().then_some("No sort key: the activities run by Activity ID. Add sets the first key."),
                |ui| {
                    for (i, key) in keys.iter_mut().enumerate() {
                        let bg = ui.painter().add(egui::Shape::Noop);
                        let row = ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            cell(ui, SORT_COLS[0].width, |ui| {
                                egui::ComboBox::from_id_salt(("group-sort-field", i))
.width(SORT_COLS[0].width - 3. * SP_XS)
.selected_text(key.field.label())
.show_ui(ui, |ui| {
                                        for col in C::ALL {
                                            ui.selectable_value(&mut key.field, col, col.label());
                                        }
                                    })
.response
.accessible_name(format!("Sort key {} field", i + 1))
.on_hover_text("The field the activities are sorted by");
                            });
                            cell(ui, SORT_COLS[1].width, |ui| {
                                egui::ComboBox::from_id_salt(("group-sort-order", i))
.width(SORT_COLS[1].width - 3. * SP_XS)
.selected_text(if key.descending { "Descending" } else { "Ascending" })
.show_ui(ui, |ui| {
                                        ui.selectable_value(&mut key.descending, false, "Ascending");
                                        ui.selectable_value(&mut key.descending, true, "Descending");
                                    })
.response
.accessible_name(format!("Sort key {} order", i + 1));
                            });
                        });
                        let rect = row.response.rect;
                        if i == chosen {
                            ui.painter().set(bg, egui::Shape::rect_filled(rect, 0., crate::theme::BLUE_SELECT));
                        }
                        grid_lines(ui, rect, &SORT_COLS);
                        if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_clicked()) {
                            chosen = i;
                        }
                    }
                },
                |col| {
                    ok = col.button(Btn::new("OK").default());
                    cancel = col.button(Btn::new("Cancel"));
                    col.gap();
                    add = col.button(Btn::new("&Add").enabled(count < MAX_SORT_KEYS).why("The sort has as many keys as a layout keeps."));
                    delete = col.button(Btn::new("&Delete").enabled(count > 0).why("There is no sort key to delete."));
                    col.gap();
                    up = col.button(Btn::new("Move &Up").enabled(at > 0).why("The chosen key is first."));
                    down = col.button(Btn::new("Move Do&wn").enabled(at + 1 < count).why("The chosen key is last."));
                    col.gap();
                    help = col.button(Btn::new("Help"));
                },
);
            draft.at = chosen;
            if draft.help {
                ui.add_space(SP_XS);
                ui.weak("The activities inside each band run by the first key, then the next for equal values. OK keeps the keys for Group and Sort; its Apply or OK shows them.");
            }
        });
        if help {
            draft.help = !draft.help;
        }
        if add {
            draft.keys.push(ActivitySort { field: C::Id, descending: false, custom: None });
            draft.at = draft.keys.len() - 1;
        }
        if delete && draft.at < draft.keys.len() {
            draft.keys.remove(draft.at);
            draft.at = draft.at.saturating_sub(1);
        }
        if up && draft.at > 0 {
            draft.keys.swap(draft.at, draft.at - 1);
            draft.at -= 1;
        }
        if down && draft.at + 1 < draft.keys.len() {
            draft.keys.swap(draft.at, draft.at + 1);
            draft.at += 1;
        }
        if ok {
            let mut keys = draft.keys.clone().into_iter();
            g.layout.sort = keys.next();
            g.layout.sort_then = keys.collect();
            g.sort = None;
        } else if cancel || modal.should_close() {
            g.sort = None;
        }
    }
}

/// "Display Options": Show Group Totals, and under it Show Grand Totals and Show Summaries Only; Shrink vertical grouping bands.
fn display_options(ui: &mut egui::Ui, layout: &mut ActivityLayout, width: f32) {
    kit::band_section(ui, "Display Options", width, |ui| {
        let d = &mut layout.group_display;
        let mut totals = !d.hide_group_totals;
        if kit::mn_checkbox(ui, &mut totals, "Show Group &Totals").changed() {
            d.hide_group_totals = !totals;
        }
        ui.horizontal(|ui| {
            ui.add_space(SP_XL);
            ui.vertical(|ui| {
                ui.add_enabled_ui(totals, |ui| {
                    kit::mn_checkbox(ui, &mut d.grand_totals, "Show &Grand Totals").on_disabled_hover_text("Turn on Show Group Totals first.");
                    kit::mn_checkbox(ui, &mut d.summaries_only, "Show Su&mmaries Only").on_disabled_hover_text("Turn on Show Group Totals first.");
                });
            });
        });
        ui.add_enabled(false, egui::Checkbox::new(&mut d.shrink_bands, "Shrink vertical grouping bands"))
.on_disabled_hover_text("SAM draws its bands across the rows; it has no vertical grouping bands to shrink.");
    });
}

/// "Group By": one row per level and an empty row that adds one; a click on a row chooses it for Group By Options.
fn group_by_grid(ui: &mut egui::Ui, levels: &mut Vec<GroupLevel>, chosen: &mut usize, choices: &[Choice], width: f32) {
    kit::band_section(ui, "Group By", width, |ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        kit::heading_band(ui, &COLS);
        for (i, level) in levels.iter_mut().enumerate() {
            let bg = ui.painter().add(egui::Shape::Noop);
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                cell(ui, COLS[0].width, |ui| {
                    egui::ComboBox::from_id_salt(("group-by-level", i))
.width(COLS[0].width - 3. * SP_XS)
.selected_text(caption_of(level, choices))
.show_ui(ui, |ui| {
                            for (b, c, s) in choices {
                                if ui.selectable_label(level.by == *b && level.code == *c, s).clicked() {
                                    level.by = *b;
                                    level.code = c.clone();
                                }
                            }
                        })
.response
.accessible_name(format!("Group level {}", i + 1))
.on_hover_text(format!("Level {}: what its bands group by", i + 1));
                });
                cell(ui, COLS[1].width, |ui| {
                    ui.add_enabled(false, egui::Checkbox::without_text(&mut true)).accessible_name(format!("Indent level {}", i + 1)).on_disabled_hover_text("SAM indents every level's bands under the level above.");
                });
                cell(ui, COLS[2].width, |ui| {
                    let text = if level.by == GroupBy::Wbs { "All" } else { "" };
                    ui.add_enabled(false, egui::Label::new(text)).on_disabled_hover_text("WBS bands go as deep as the WBS goes.");
                });
                cell(ui, COLS[3].width, |ui| {
                    ui.add_enabled(false, egui::Label::new("")).on_disabled_hover_text("These levels group by value; intervals apply to date and number fields.");
                });
                cell(ui, COLS[4].width, |ui| {
                    ui.add_enabled(false, egui::Checkbox::without_text(&mut level.page_break)).accessible_name(format!("Page break at level {}", i + 1)).on_disabled_hover_text("Printing does not start a page at each band yet.");
                });
                cell(ui, COLS[5].width, |ui| {
                    // The level's band as it is drawn: its colour (SAM's own for the level when none is chosen) with a sample
                    // of its text on it, the reference's "12 Arial" cell.
                    let fallback = crate::gantt::default_band(i);
                    let mut rgb = rgb_of(level.band_color.as_deref()).map_or([fallback.r(), fallback.g(), fallback.b()], |c| c);
                    if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).on_hover_text("The band colour of this level").changed() {
                        level.band_color = Some(hex(rgb));
                    }
                    ui.add_space(SP_XS);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(COLS[5].width - 48., kit::ROW_H - 2.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2., egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                    ui.painter().text(egui::pos2(rect.left() + SP_XS, rect.center().y), egui::Align2::LEFT_CENTER, "Band text", crate::theme::semibold(crate::theme::BODY), crate::theme::INK);
                });
            });
            let rect = row.response.rect;
            if i == *chosen {
                ui.painter().set(bg, egui::Shape::rect_filled(rect, 0., crate::theme::BLUE_SELECT));
            }
            grid_lines(ui, rect, &COLS);
            if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_clicked()) {
                *chosen = i;
            }
        }
        // The empty row: a pick here adds a level.
        if levels.len() < MAX_GROUP_LEVELS {
            ui.horizontal(|ui| {
                cell(ui, COLS[0].width, |ui| {
                    let mut picked: Option<&Choice> = None;
                    egui::ComboBox::from_id_salt("group-by-add")
.width(COLS[0].width - 3. * SP_XS)
.selected_text("")
.show_ui(ui, |ui| {
                            for c in choices {
                                if ui.selectable_label(false, &c.2).clicked() {
                                    picked = Some(c);
                                }
                            }
                        })
.response
.accessible_name("Add a group level")
.on_hover_text("Pick a field to add a level");
                    if let Some((b, c, _)) = picked {
                        levels.push(GroupLevel::new(*b, c.clone()));
                        *chosen = levels.len() - 1;
                    }
                });
            });
        }
        ui.add_space(SP_XS);
    });
}

/// "Group By Options" of the chosen level: Hide if empty, Sort bands alphabetically, and what its headings show.
fn group_by_options(ui: &mut egui::Ui, level: Option<&mut GroupLevel>, hide_empty: &mut bool, width: f32) {
    kit::band_section(ui, "Group By Options", width, |ui| {
        // Hide if empty: bands with no activity under them (an empty WBS element, or one the filter empties) are left out.
        kit::mn_checkbox(ui, hide_empty, "&Hide if empty").on_hover_text("Leave out the bands that have no activities under them");
        let Some(level) = level else {
            ui.weak("Add a Group By level to set its other options.");
            return;
        };
        kit::mn_checkbox(ui, &mut level.sort_alphabetically, "Sort bands &alphabetically");
        ui.label("Show:");
        kit::mn_checkbox(ui, &mut level.show_title, "T&itle");
        kit::mn_checkbox(ui, &mut level.show_id, "I&D / Code");
        let mut name = !level.hide_name;
        if kit::mn_checkbox(ui, &mut name, "&Name / Description").changed() {
            level.hide_name = !name;
        }
    });
}
