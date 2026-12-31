//! windows SAM lacked:
//!
//! - Admin > Financial Period Calendars > Used By... (the standard "Financial Period Calendar Used By"): the projects of the
//!   workspace whose financial periods come from the calendar (a project copies an enterprise calendar under the same
//!   Calendar ID), with the standard columns Project ID and Project Name.
//! - File > Open > Users... (the standard "Project Users"): who has the workspace's projects open or checked out, from what
//!   SAM records (this window's open projects and every project lock), with Refresh.
//! - Enterprise > Stored Images (the standard "Images Manager"): the workspace's images with the standard columns (Thumbnail, Default,
//!   Name, Purpose, Description) and buttons (Close, Select, Add, Delete, Save). The Thumbnail column draws PNG and BMP
//!   images small and names the kind and size of others; Select stays off, as in when
//!   the window opens from the Enterprise menu; Group & Sort opens the standard Group and Sort and Sort windows
//!, which order the list.
//! - Enterprise > External Applications: links from a project to its project in an external application, with the standard
//!   columns, Close, Add, Delete and the General and Login tabs. Nothing here starts a program, and no login name or
//!   password is stored (Login keeps the standard "Prompt for login name and password" choice).
//!
//! Each is a modal over the dialog it is opened from; the look is SAM's.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_domain::stored_images::Images;

/// The open Images Manager: the list as edited, the revision it was read at, the selected row and any refusal.
pub(crate) struct ImagesManager {
    images: Images,
    selected: Option<usize>,
    dirty: bool,
    message: Option<Result<String, String>>,
    /// The Thumbnail column's pictures, by the image's file name and size; None when
    /// SAM cannot read the format.
    thumbs: std::collections::BTreeMap<(String, usize), Option<egui::TextureHandle>>,
    /// The Group & Sort in force and its window while open.
    view: ViewOrder,
    group_sort: Option<GroupSort>,
}

impl ImagesManager {
    pub(crate) fn open(store: Option<&sam_storage::Workspace>) -> Result<Self, String> {
        let store = store.ok_or("Stored Images are kept in a local workspace. Open one first.")?;
        Ok(Self { images: store.stored_images()?, selected: None, dirty: false, message: None, thumbs: Default::default(), view: ViewOrder::default(), group_sort: None })
    }

    fn save(&mut self, store: &mut sam_storage::Workspace) -> Result<(), String> {
        self.images = store.save_stored_images(self.images.revision, &self.images.images)?;
        self.dirty = false;
        Ok(())
    }
}

/// The columns Group & Sort can use, in the Images Manager's order.
const IMAGE_COLUMNS: [&str; 3] = ["Name", "Purpose", "Description"];

/// The Images Manager's Group & Sort (the standard "Group and Sort" window and its Sort... window): one grouping column and an
/// ordered list of sort columns, each ascending or descending. Only the order the rows are shown in changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ViewOrder {
    /// The column whose values form the bands (an index into IMAGE_COLUMNS).
    pub(crate) group: Option<usize>,
    /// The sort columns in order: (column index, ascending).
    pub(crate) sort: Vec<(usize, bool)>,
}

fn image_text(image: &sam_domain::stored_images::StoredImage, column: usize) -> String {
    match column {
        0 => image.name.clone(),
        1 => image.purpose.clone(),
        _ => image.description.clone(),
    }
.to_lowercase()
}

impl ViewOrder {
    /// The rows' indices in display order: bands by their value, then the sort columns, then the stored order.
    pub(crate) fn order(&self, images: &[sam_domain::stored_images::StoredImage]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..images.len()).collect();
        order.sort_by(|&a, &b| {
            let mut result = std::cmp::Ordering::Equal;
            if let Some(g) = self.group {
                result = image_text(&images[a], g).cmp(&image_text(&images[b], g));
            }
            for &(column, ascending) in &self.sort {
                if result != std::cmp::Ordering::Equal {
                    break;
                }
                let by = image_text(&images[a], column).cmp(&image_text(&images[b], column));
                result = if ascending { by } else { by.reverse() };
            }
            result
        });
        order
    }
}

/// The open Group & Sort window: the draft order, and whether its Sort... window is showing.
#[derive(Clone, Debug)]
pub(crate) struct GroupSort {
    pub(crate) draft: ViewOrder,
    sorting: bool,
    picked: Option<usize>,
    /// The sort rows when Sort... opened, restored by its Cancel.
    before: Vec<(usize, bool)>,
}

impl GroupSort {
    pub(crate) fn new(current: &ViewOrder) -> Self {
        Self { draft: current.clone(), sorting: false, picked: None, before: Vec::new() }
    }
}

/// What the Group & Sort window's buttons asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GroupSortAct {
    Apply,
    Ok,
    Cancel,
}

/// Draws Group & Sort (and its Sort... window) over the Images Manager; the button pressed, if any. The 25.12 release's layout
///: Display Options (Show Grand Totals, Show Summaries
/// Only), the Group By grid (Group By, Indent, To Level, Group Interval, Font & Color) and Group By Options (Hide if
/// empty, Sort grouping bands alphabetically, Show: Title, ID / Code, Name / Description), with OK, Cancel, Apply,
/// Delete, Sort... and Help in a column at the right; Sort is the Field Name / Sort Order grid with OK, Cancel, Add,
/// Delete, Move Up, Move Down and Help. SAM bands by one column and keeps no totals, indents or band fonts, so those
/// boxes stay greyed with the standard values (the standard behaviour greys them too until a band is set).
pub(crate) fn group_sort_window(ctx: &egui::Context, gs: &mut GroupSort) -> Option<GroupSortAct> {
    let mut act = None;
    let size = egui::vec2(108., 25.);
    let shown = crate::theme::Modal::new(egui::Id::new("compat-images-group-sort")).show(ctx, |ui| {
        crate::kit::set_min_width(ui, 560.);
        if gs.sorting {
            crate::theme::heading(ui, "Sort");
            let mut close = None;
            crate::kit::beside(ui, |ui| {
                crate::theme::group_box(ui, |ui| {
                    crate::kit::set_min_size(ui, egui::vec2(322., 300.));
                    crate::layout::table_grid("images-sort-rows").num_columns(2).min_col_width(100.).show(ui, |ui| {
                        crate::theme::strong(ui, tr("Field Name"));
                        crate::theme::strong(ui, tr("Sort Order"));
                        ui.end_row();
                        for (i, (column, ascending)) in gs.draft.sort.iter_mut().enumerate() {
                            let picked = gs.picked == Some(i);
                            let field = egui::ComboBox::from_id_salt(("images-sort-column", i)).selected_text(word(IMAGE_COLUMNS[*column])).width(crate::kit::within(ui, 200.)).show_ui(ui, |ui| {
                                for (n, name) in IMAGE_COLUMNS.iter().enumerate() {
                                    ui.selectable_value(column, n, word(*name));
                                }
                            }).response.accessible_name(trs(format!("Field Name {}", i + 1)));
                            let order = egui::ComboBox::from_id_salt(("images-sort-order", i)).selected_text(if *ascending { tr("Ascending") } else { tr("Descending") }).width(90.).show_ui(ui, |ui| {
                                ui.selectable_value(ascending, true, tr("Ascending"));
                                ui.selectable_value(ascending, false, tr("Descending"));
                            }).response.accessible_name(trs(format!("Sort Order {}", i + 1)));
                            if field.clicked() || order.clicked() || picked && (field.has_focus() || order.has_focus()) {
                                gs.picked = Some(i);
                            }
                            ui.end_row();
                        }
                    }).as_grid(ui, "Sort");
                });
                ui.vertical(|ui| {
                    if ui.add(crate::theme::primary_button("OK").min_size(size)).clicked() {
                        close = Some(true);
                    }
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked() {
                        close = Some(false);
                    }
                    ui.add_space(crate::layout::SP_MD);
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked() {
                        gs.draft.sort.push((0, true));
                        gs.picked = Some(gs.draft.sort.len() - 1);
                    }
                    // The standard behaviour keeps Delete on with its blank row selected; SAM's takes the picked row, else the last one.
                    let picked = gs.picked.filter(|&i| i < gs.draft.sort.len());
                    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Delete").min_size(size)).clicked() {
                        if let Some(i) = picked.or(gs.draft.sort.len().checked_sub(1)) {
                            gs.draft.sort.remove(i);
                        }
                        gs.picked = None;
                    }
                    if crate::dialogs::side_button(ui, picked.is_some_and(|i| i > 0), crate::kit::cmd("Move Up").min_size(size)).clicked() {
                        if let Some(i) = picked {
                            gs.draft.sort.swap(i, i - 1);
                            gs.picked = Some(i - 1);
                        }
                    }
                    if crate::dialogs::side_button(ui, picked.is_some_and(|i| i + 1 < gs.draft.sort.len()), crate::kit::cmd("Move Down").min_size(size)).clicked() {
                        if let Some(i) = picked {
                            gs.draft.sort.swap(i, i + 1);
                            gs.picked = Some(i + 1);
                        }
                    }
                    ui.add_space(crate::layout::SP_MD);
                    crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
                });
            });
            crate::dialog_help::topic_text(ui, "dlg-dictionaries");
            if let Some(ok) = close {
                if !ok {
                    gs.draft.sort = std::mem::take(&mut gs.before);
                }
                gs.sorting = false;
            }
            return;
        }
        crate::theme::heading(ui, "Group and Sort");
        let off = |ui: &mut egui::Ui, label: &str, on: bool| {
            let mut value = on;
            ui.add_enabled(false, egui::Checkbox::new(&mut value, told(label)));
        };
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 470.);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_width(ui, 456.);
                    crate::theme::strong(ui, tr("Display Options"));
                    off(ui, "Show Grand Totals", false);
                    off(ui, "Show Summaries Only", false);
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_width(ui, 456.);
                    crate::theme::strong(ui, tr("Group By"));
                    crate::layout::table_grid("images-group-by").num_columns(5).show(ui, |ui| {
                        for title in ["Group By", "Indent", "To Level", "Group Interval", "Font & Color"] {
                            crate::theme::strong(ui, told(title));
                        }
                        ui.end_row();
                        let shown = gs.draft.group.map_or("", |g| IMAGE_COLUMNS[g]);
                        egui::ComboBox::from_id_salt("images-group-by-field").selected_text(word(shown)).width(crate::kit::within(ui, 130.)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut gs.draft.group, None, "");
                            for (n, name) in IMAGE_COLUMNS.iter().enumerate() {
                                ui.selectable_value(&mut gs.draft.group, Some(n), word(*name));
                            }
                        }).response.accessible_name(tr("Group By"));
                        for _ in 0..4 {
                            ui.label("");
                        }
                        ui.end_row();
                    }).as_grid(ui, "Group By");
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_width(ui, 456.);
                    crate::theme::strong(ui, tr("Group By Options"));
                    off(ui, "Hide if empty", false);
                    off(ui, "Sort grouping bands alphabetically", false);
                    ui.label(tr("Show :"));
                    off(ui, "Title", false);
                    off(ui, "ID / Code", true);
                    off(ui, "Name / Description", true);
                });
            });
            ui.vertical(|ui| {
                if ui.add(crate::theme::primary_button("OK").min_size(size)).clicked() {
                    act = Some(GroupSortAct::Ok);
                }
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked() {
                    act = Some(GroupSortAct::Cancel);
                }
                ui.add_space(crate::layout::SP_MD);
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Apply").min_size(size)).clicked() {
                    act = Some(GroupSortAct::Apply);
                }
                // The standard behaviour keeps Delete on with its blank Group By row selected; it takes the band away.
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Delete").min_size(size)).clicked() {
                    gs.draft.group = None;
                }
                ui.add_space(crate::layout::SP_MD);
                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Sort...").min_size(size)).clicked() {
                    gs.before = gs.draft.sort.clone();
                    gs.sorting = true;
                }
                ui.add_space(crate::layout::SP_MD);
                crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-dictionaries");
    });
    if crate::kit::dismissed(&shown) && act.is_none() {
        if gs.sorting {
            gs.sorting = false;
        } else {
            act = Some(GroupSortAct::Cancel);
        }
    }
    act
}
fn kilobytes(image: &sam_domain::stored_images::StoredImage) -> String {
    let size = image.bytes().map(|b| b.len()).unwrap_or(0);
    format!("{} {} KB", image.kind(), size.div_ceil(1024))
}

impl App {
    /// Enterprise > Stored Images.
    pub(crate) fn open_stored_images(&mut self) {
        match ImagesManager::open(self.store.as_ref()) {
            Ok(manager) => self.stored_images = Some(manager),
            Err(e) => self.report(Err(e)),
        }
    }

    /// Draws the Images Manager while it is open (called once a frame).
    pub(crate) fn show_stored_images(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.stored_images.take() else { return };
        let mut close = false;
        let (mut add, mut delete, mut save_file) = (false, false, false);
        let shown = crate::theme::Modal::new(egui::Id::unique("compat-images-manager")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 640.);
            crate::theme::heading(ui, "Images Manager");
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_min_width(ui, 500.);
                    // r18 (window rule 3): the list is a framed panel of fixed height, the note under its headings; the
                    // headings floated on the window with no frame.
                    let area = crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_size(ui, egui::vec2(486., 360.));
                    crate::kit::set_max_width(ui, 486.);
                    let area = egui::ScrollArea::vertical().id_salt("images-manager-rows").max_height(360.).max_width(crate::kit::within(ui, 486.)).auto_shrink([false, false]).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("images-manager").striped(true).num_columns(5).show(ui, |ui| {
                            for t in ["Thumbnail", "Default", "Name", "Purpose", "Description"] {
                                crate::theme::strong(ui, told(t));
                            }
                            ui.end_row();
                            let mut default_change = None;
                            let order = m.view.order(&m.images.images);
                            let mut band: Option<String> = None;
                            for i in order {
                                if let Some(g) = m.view.group {
                                    let value = image_text(&m.images.images[i], g);
                                    if band.as_ref() != Some(&value) {
                                        // A band's header row: the column and the value shared by the rows under it.
                                        let shown = match g { 0 => &m.images.images[i].name, 1 => &m.images.images[i].purpose, _ => &m.images.images[i].description };
                                        crate::theme::strong(ui, format!("{}: {}", IMAGE_COLUMNS[g], shown));
                                        for _ in 1..5 {
                                            ui.label("");
                                        }
                                        ui.end_row();
                                        band = Some(value);
                                    }
                                }
                                let image = &mut m.images.images[i];
                                // The standard behaviour draws the image small; SAM does for PNG and BMP, and names the kind and size otherwise.
                                let bytes = image.bytes().unwrap_or_default();
                                let key = (image.file_name.clone(), bytes.len());
                                let texture = m.thumbs.entry(key).or_insert_with(|| {
                                    crate::image_thumbs::thumbnail(&bytes, 40)
.map(|picture| ui.ctx().load_texture(format!("stored-image-{i}-{}", image.file_name), picture, Default::default()))
                                }).clone();
                                let picked = match texture {
                                    Some(texture) => ui.add(egui::Button::image(egui::Image::new(&texture).max_size(egui::vec2(40., 40.))).selected(m.selected == Some(i)))
.accessible_name(kilobytes(image)).on_hover_text(kilobytes(image)).clicked(),
                                    None => crate::file_grid::cell(ui, m.selected == Some(i), kilobytes(image)).clicked(),
                                };
                                if picked {
                                    m.selected = Some(i);
                                }
                                let mut on = image.default;
                                if ui.checkbox(&mut on, "").accessible_name(tr("Default")).changed() {
                                    default_change = Some((i, on));
                                }
                                for (value, width, name) in [(&mut image.name, 140., "Name"), (&mut image.purpose, 110., "Purpose"), (&mut image.description, 160., "Description")] {
                                    let r = ui.add(egui::TextEdit::singleline(value).cell_width(width)).accessible_name(told(name));
                                    if r.changed() {
                                        m.dirty = true;
                                    }
                                    if r.gained_focus() {
                                        m.selected = Some(i);
                                    }
                                }
                                ui.end_row();
                            }
                            if let Some((i, on)) = default_change {
                                m.images.set_default(i, on);
                                m.dirty = true;
                            }
                        }));
                        if m.images.images.is_empty() {
                            crate::file_grid::empty_note(ui, "No images are stored yet. Press Add to bring one in from a file.");
                        }
                    });
                    area
                    }).inner;
                    crate::compat_dictionary::mark_grid(ui, area.inner_rect, "Images Manager");
                });
                ui.vertical(|ui| {
                    // The standard side column, one width, Help at its foot.
                    use crate::compat_dictionary::column_button as button;
                    close = button(ui, true, crate::kit::cmd("Close")).clicked();
                    button(ui, false, crate::kit::cmd("Select")).on_disabled_hover_text(tr("Select picks an image for a field; open this list from that field to use it."));
                    add = button(ui, true, crate::kit::cmd("Add")).clicked();
                    delete = button(ui, m.selected.is_some(), crate::kit::cmd("Delete")).clicked();
                    // The standard caption.
                    if button(ui, true, crate::kit::cmd("Group & Sort")).clicked() {
                        m.group_sort = Some(GroupSort::new(&m.view));
                    }
                    save_file = button(ui, m.selected.is_some(), crate::kit::cmd("Save")).clicked();
                    crate::dialog_help::column_button(ui, "dlg-dictionaries", crate::compat_dictionary::COLUMN_BUTTON);
                });
            });
            // The standard Help on every window, in its column.
            crate::dialog_help::topic_text(ui, "dlg-dictionaries");
            if let Some(message) = &m.message {
                match message {
                    Ok(text) => ui.label(told(text)),
                    Err(text) => ui.colored_label(crate::theme::CRITICAL, told(text)),
                };
            }
        });
        close |= crate::kit::dismissed(&shown) && m.group_sort.is_none();
        if let Some(gs) = m.group_sort.as_mut() {
            match group_sort_window(ctx, gs) {
                Some(GroupSortAct::Ok) => {
                    m.view = gs.draft.clone();
                    m.group_sort = None;
                }
                Some(GroupSortAct::Apply) => m.view = gs.draft.clone(),
                Some(GroupSortAct::Cancel) => m.group_sort = None,
                None => {}
            }
        }
        let result = (|| -> Result<Option<String>, String> {
            let store = self.store.as_mut().ok_or("No workspace is open.")?;
            if add {
                let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Open, "Open", "") else { return Ok(None) };
                let bytes = crate::files::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
                let at = m.images.add(&path, &bytes)?;
                m.selected = Some(at);
                m.save(store)?;
                return Ok(Some(format!("Added {}.", m.images.images[at].name)));
            }
            if delete && let Some(i) = m.selected.take().filter(|&i| i < m.images.images.len()) {
                let gone = m.images.images.remove(i);
                m.save(store)?;
                return Ok(Some(format!("Deleted {}.", gone.name)));
            }
            if save_file && let Some(image) = m.selected.and_then(|i| m.images.images.get(i)) {
                let Some(path) = crate::file_picker::pick(crate::file_picker::Kind::Save, "Save", &image.file_name) else { return Ok(None) };
                crate::files::write_new(std::path::Path::new(&path), &image.bytes()?).map_err(|e| e.to_string())?;
                return Ok(Some(format!("Saved {} to {path}.", image.name)));
            }
            if close && m.dirty {
                m.save(store)?;
                return Ok(Some("Stored images saved.".into()));
            }
            Ok(None)
        })();
        match result {
            Ok(Some(text)) => m.message = Some(Ok(text)),
            Ok(None) => {}
            Err(e) => {
                m.message = Some(Err(e));
                close = false;
            }
        }
        if !close {
            self.stored_images = Some(m);
        }
    }
}

/// The projects of `store` whose financial records hold calendar `calendar` (compares Calendar IDs without case).
pub(crate) fn calendar_users(store: &sam_storage::Workspace, calendar: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for project in store.list()? {
        let record = store.load(&project.id)?;
        let uses = sam_domain::finance::read(&record.state.document)?
.iter()
.any(|r| matches!(r, sam_domain::finance::Record::Calendar { id, .. } if id.eq_ignore_ascii_case(calendar)));
        if uses {
            out.push((project.id, project.name));
        }
    }
    Ok(out)
}

/// The open Used By window: the calendar and what was read.
pub(crate) type UsedBy = (String, Result<Vec<(String, String)>, String>);

fn grid(ui: &mut egui::Ui, salt: &str, titles: &[&str], rows: &[Vec<String>]) {
    egui::ScrollArea::vertical().id_salt((salt, "scroll")).max_height(260.).show(ui, |ui| {
        crate::layout::table_grid(salt).striped(true).num_columns(titles.len()).show(ui, |ui| {
            for t in titles {
                crate::theme::strong(ui, told(*t));
            }
            ui.end_row();
            for row in rows {
                for cell in row {
                    ui.label(cell);
                }
                ui.end_row();
            }
        }).as_grid(ui, "Used By");
    });
}

/// Draws "Financial Period Calendar Used By" while `state` holds a calendar; Close or Escape shuts it.
pub(crate) fn used_by_modal(ctx: &egui::Context, state: &mut Option<UsedBy>) {
    let Some((calendar, rows)) = state.as_ref() else { return };
    let shown = crate::theme::Modal::new(egui::Id::unique("compat-financial-calendar-used-by")).show(ctx, |ui| {
        crate::kit::set_min_width(ui, 420.);
        crate::theme::heading(ui, "Financial Period Calendar Used By");
        ui.label(trs(format!("Calendar {calendar}")));
        match rows {
            // The standard behaviour shows the grid's headings over no rows; SAM wrote a sentence instead.
            Ok(rows) => {
                let rows: Vec<Vec<String>> = rows.iter().map(|(id, name)| vec![id.clone(), name.clone()]).collect();
                grid(ui, "fp-calendar-used-by", &["Project ID", "Project Name"], &rows);
            }
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
        }
        ui.add_space(crate::layout::SP_SM);
        // The standard foot: Help, then Close, at the window's right, one width each.
        let close = ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            let close = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Close")).clicked();
            crate::dialog_help::column_button(ui, "dlg-admin", crate::compat_dictionary::COLUMN_BUTTON);
            close
        }).inner || crate::dialogs::enter_pressed(ui);
        crate::dialog_help::topic_text(ui, "dlg-admin");
        close
    });
    if shown.inner || crate::kit::dismissed(&shown) {
        *state = None;
    }
}

/// One line of Project Users: user, project, and how the project is held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectUser {
    pub user: String,
    pub project: String,
    pub access: String,
}

/// Who has the workspace's projects: this window's open projects (read and write) and every project lock's holder.
pub(crate) fn project_users(store: &sam_storage::Workspace, open_here: &[String]) -> Result<Vec<ProjectUser>, String> {
    let me = sam_storage::locks::local_actor();
    let mut out: Vec<ProjectUser> = open_here
.iter()
.map(|p| ProjectUser { user: me.clone(), project: p.clone(), access: "Open in this window".into() })
.collect();
    for project in store.list()? {
        if let Some(lock) = store.project_lock(&project.id)? {
            let access = if lock.kind == sam_storage::locks::LockKind::CheckedOut { "Checked out" } else { "Exclusive" };
            out.push(ProjectUser { user: lock.holder.clone(), project: project.id.clone(), access: access.into() });
        }
    }
    Ok(out)
}

/// Project Users read from the SAM server: every project the account can see and the holder of its lock.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
pub(crate) async fn project_users_from_server(origin: &str) -> Result<Vec<ProjectUser>, String> {
    let client = sam_lan_client::Client::from_env(origin)?;
    let catalog = client.project_catalog().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for project in catalog.projects {
        let status = client.lock_status(&project.id).await.map_err(|e| e.to_string())?;
        if let Some(lock) = status.lock {
            let access = if lock.kind() == Some(sam_commands::project_locks::LockKind::CheckedOut) { "Checked out" } else { "Exclusive" };
            let user = if lock.yours { format!("{} (you)", lock.holder) } else { lock.holder.clone() };
            out.push(ProjectUser { user, project: project.id.clone(), access: access.into() });
        }
    }
    Ok(out)
}

/// The browser has no lock reading yet (the client's lock status lives with the desktop's check-out code).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn project_users_from_server(_origin: &str) -> Result<Vec<ProjectUser>, String> {
    Err("This is not available in the browser yet.".to_owned())
}

/// The open Project Users window.
pub(crate) type Users = Result<Vec<ProjectUser>, String>;

/// Draws "Project Users" while `state` is set. Refresh asks the caller to read again (returns true); Close shuts it.
pub(crate) fn users_modal(ctx: &egui::Context, state: &mut Option<Users>) -> bool {
    let Some(users) = state.as_ref() else { return false };
    let mut refresh = false;
    let shown = crate::theme::Modal::new(egui::Id::unique("compat-project-users")).show(ctx, |ui| {
        crate::kit::set_min_width(ui, 480.);
        // A window over a dialog has no width of its own: bound it, or its list takes the whole screen (r13-uiwalk).
        crate::kit::set_max_width(ui, 560.);
        crate::theme::heading(ui, "Project Users");
        // The standard Project Users: the grid and a column right of it, Close, Refresh, Help, one width
        //.
        let close = crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| match users {
                Ok(users) => {
                    // The standard Project Users is a grid even when it is empty.
                    let rows: Vec<Vec<String>> = users.iter().map(|u| vec![u.user.clone(), u.project.clone(), u.access.clone()]).collect();
                    crate::file_grid::show_empty(ui, "project-users", "Project Users list", &["User Name", "Project ID", "Access"], &rows, None,
                        "No one has a project open or checked out right now. People appear here while they work in a project.");
                }
                Err(e) => {
                    ui.colored_label(crate::theme::CRITICAL, told(e));
                }
            });
            ui.vertical(|ui| {
                let close = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Close")).clicked();
                refresh = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Refresh")).clicked();
                crate::dialog_help::column_button(ui, "dlg-open", crate::compat_dictionary::COLUMN_BUTTON);
                close
            })
.inner
        })
.inner;
        crate::dialog_help::topic_text(ui, "dlg-open");
        close
    });
    if shown.inner || crate::kit::dismissed(&shown) {
        *state = None;
    }
    refresh
}

/// The tabs under External Applications' list (the standard behaviour: General, Login).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtTab {
    General,
    Login,
}

/// The open External Applications window: the links as edited, the selected row, the tab and any refusal.
pub(crate) struct ExternalApplications {
    links: sam_domain::external_applications::Links,
    projects: Vec<(String, String)>,
    selected: Option<usize>,
    tab: ExtTab,
    dirty: bool,
    message: Option<Result<String, String>>,
}

impl ExternalApplications {
    pub(crate) fn open(store: Option<&sam_storage::Workspace>) -> Result<Self, String> {
        let store = store.ok_or("External Applications are kept in a local workspace. Open one first.")?;
        let projects = store.list()?.into_iter().map(|p| (p.id, p.name)).collect();
        Ok(Self { links: store.external_applications()?, projects, selected: None, tab: ExtTab::General, dirty: false, message: None })
    }

    fn save(&mut self, store: &mut sam_storage::Workspace) -> Result<(), String> {
        self.links = store.save_external_applications(self.links.revision, &self.links.links)?;
        self.dirty = false;
        Ok(())
    }
}

impl App {
    /// Enterprise > External Applications.
    pub(crate) fn open_external_applications(&mut self) {
        match ExternalApplications::open(self.store.as_ref()) {
            Ok(window) => self.external_applications = Some(window),
            Err(e) => self.report(Err(e)),
        }
    }

    /// Draws External Applications while it is open (called once a frame). Nothing here starts a program.
    pub(crate) fn show_external_applications(&mut self, ctx: &egui::Context) {
        use sam_domain::external_applications::{APPLICATIONS, ExternalLink};
        let Some(mut w) = self.external_applications.take() else { return };
        let mut close = false;
        let (mut add, mut delete) = (false, false);
        let current = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let shown = crate::theme::Modal::new(egui::Id::unique("compat-external-applications")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 560.);
            crate::theme::heading(ui, "External Applications");
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_min_width(ui, 420.);
                    // r18 (window rule 3): a framed list of fixed height, the note under its headings.
                    crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_min_size(ui, egui::vec2(406., 200.));
                    crate::kit::set_max_width(ui, 406.);
                    egui::ScrollArea::new([crate::kit::in_bar(ui), true]).id_salt("external-applications-rows").max_height(200.).max_width(crate::kit::within(ui, 406.)).auto_shrink([false, false]).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("external-applications").striped(true).num_columns(3).show(ui, |ui| {
                            for t in ["Project ID", "Application Name", "External Project Name/Identifier"] {
                                crate::theme::strong(ui, told(t));
                            }
                            ui.end_row();
                            for (i, link) in w.links.links.iter().enumerate() {
                                if crate::file_grid::cell(ui, w.selected == Some(i), &link.project_id).clicked() {
                                    w.selected = Some(i);
                                }
                                ui.label(&link.application);
                                ui.label(&link.external_project);
                                ui.end_row();
                            }
                        // The grid's own cells (the scroll area's rectangle spanned the window's width, under the
                        })).as_grid(ui, "External Applications Grid");
                        if w.links.links.is_empty() {
                            crate::file_grid::empty_note(ui, "No external applications are linked to this project yet. Press Add to link one.");
                        }
                    });
                    });
                });
                ui.vertical(|ui| {
                    // Help stood under the grid).
                    use crate::compat_dictionary::column_button as button;
                    close = button(ui, true, crate::kit::cmd("Close")).clicked();
                    // The 22.12 release and 25.12 keep Add live with no project open: the link
                    // is the open project's, or the first project of the workspace.
                    add = button(ui, true, crate::kit::cmd("Add")).clicked();
                    delete = button(ui, w.selected.is_some(), crate::kit::cmd("Delete")).clicked();
                    crate::dialog_help::column_button(ui, "dlg-dictionaries", crate::compat_dictionary::COLUMN_BUTTON);
                });
            });
            crate::dialog_help::topic_text(ui, "dlg-dictionaries");
            crate::kit::rule(ui);
            crate::kit::row(ui, |ui| {
                for (tab, name) in [(ExtTab::General, "General"), (ExtTab::Login, "Login")] {
                    if crate::theme::tab(ui, w.tab == tab, name).clicked() {
                        w.tab = tab;
                    }
                }
            });
            let selected = w.selected.filter(|&i| i < w.links.links.len());
            // The 25.12 release with no link chosen: the Application list greyed and empty, the External Project
            // Name/Identifier box and its "..." live but taking no typing, the Login choices and Login name greyed, the
            // Password box live and read only. With a link chosen every field takes its edit.
            crate::kit::tab_body(ui, |ui| if selected.is_none() {
                match w.tab {
                    ExtTab::General => {
                        crate::layout::form_grid("external-application-general-none").num_columns(2).show(ui, |ui| {
                            let caption = ui.label(tr("Application")); crate::kit::next_line(ui);
                            ui.add_enabled_ui(false, |ui| {
                                egui::ComboBox::from_id_salt("external-application-none").selected_text(tr("Choose a link first")).show_ui(ui, |_| {})
.response.labelled_by(caption.id);
                            });
                            ui.end_row();
                            let caption = ui.label(tr("Project")); crate::kit::next_line(ui);
                            ui.add_enabled_ui(false, |ui| {
                                egui::ComboBox::from_id_salt("external-application-project-none").selected_text(tr("Choose a link first")).show_ui(ui, |_| {})
.response.labelled_by(caption.id);
                            });
                            ui.end_row();
                            let caption = ui.label(tr("External Project Name/Identifier")); crate::kit::next_line(ui);
                            crate::kit::row(ui, |ui| {
                                let mut blank = String::new();
                                ui.add(egui::TextEdit::singleline(&mut blank).interactive(false).cell_width(crate::kit::within(ui, 240.))).labelled_by(caption.id);
                            });
                            ui.end_row();
                        });
                    }
                    ExtTab::Login => external_login_page(ui, false),
                }
            } else {
            ui.add_enabled_ui(selected.is_some(), |ui| match w.tab {
                ExtTab::General => {
                    let mut scratch = ExternalLink::new("");
                    let link = match selected {
                        Some(i) => &mut w.links.links[i],
                        None => &mut scratch,
                    };
                    let before = link.clone();
                    crate::layout::form_grid("external-application-general").num_columns(2).show(ui, |ui| {
                        let caption = ui.label(tr("Application"));
                        egui::ComboBox::from_id_salt("external-application").selected_text(word(link.application.clone())).show_ui(ui, |ui| {
                            for a in APPLICATIONS {
                                ui.selectable_value(&mut link.application, a.to_owned(), a);
                            }
                        }).response.labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("Project"));
                        egui::ComboBox::from_id_salt("external-application-project").selected_text(link.project_id.clone()).show_ui(ui, |ui| {
                            for (id, name) in &w.projects {
                                ui.selectable_value(&mut link.project_id, id.clone(), format!("{id}  {name}"));
                            }
                        }).response.labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("External Project Name/Identifier")); crate::kit::next_line(ui);
                        crate::kit::row(ui, |ui| {
                            ui.add(egui::TextEdit::singleline(&mut link.external_project).cell_width(crate::kit::within(ui, 240.))).labelled_by(caption.id);
                        });
                        ui.end_row();
                    });
                    if *link != before && selected.is_some() {
                        w.dirty = true;
                    }
                }
                ExtTab::Login => external_login_page(ui, true),
            });
            });
            if let Some(message) = &w.message {
                match message {
                    Ok(text) => ui.label(told(text)),
                    Err(text) => ui.colored_label(crate::theme::CRITICAL, told(text)),
                };
            }
        });
        close |= crate::kit::dismissed(&shown);
        let result = (|| -> Result<Option<String>, String> {
            let store = self.store.as_mut().ok_or("No workspace is open.")?;
            if add {
                let project = current.clone().or_else(|| w.projects.first().map(|p| p.0.clone())).ok_or("Add a project to the workspace first.")?;
                w.links.links.push(ExternalLink::new(&project));
                w.selected = Some(w.links.links.len() - 1);
                w.save(store)?;
                return Ok(Some(format!("Linked project {project} to an external application.")));
            }
            if delete && let Some(i) = w.selected.take().filter(|&i| i < w.links.links.len()) {
                let gone = w.links.links.remove(i);
                w.save(store)?;
                return Ok(Some(format!("Removed the link of project {}.", gone.project_id)));
            }
            if close && w.dirty {
                w.save(store)?;
                return Ok(Some("External Applications saved.".into()));
            }
            Ok(None)
        })();
        match result {
            Ok(Some(text)) => w.message = Some(Ok(text)),
            Ok(None) => {}
            Err(e) => {
                w.message = Some(Err(e));
                close = false;
            }
        }
        if !close {
            self.external_applications = Some(w);
        }
    }
}

/// The Login tab of External Applications: the two login choices as plain radio buttons and the login name and password
/// boxes with their captions. SAM keeps the first choice (it asks for the login each time) and stores no login name or
/// password, so the rest is drawn greyed with that said (r14 dictui: unlabeled boxes and near-invisible radio buttons).
fn external_login_page(ui: &mut egui::Ui, link_chosen: bool) {
    if !link_chosen {
        crate::list_dialog::empty_note(ui, "Choose a link in the list to see how its application asks for a login.");
    }
    ui.add_enabled_ui(link_chosen, |ui| {
        ui.radio(link_chosen, tr("Ask for the login name and password each time"));
    });
    ui.add_enabled_ui(false, |ui| {
        ui.radio(false, tr("Use this login name and password"));
        crate::layout::form_grid("external-login-fields").num_columns(2).show(ui, |ui| {
            let caption = ui.label(tr("Login name"));
            let mut blank = String::new();
            ui.add(egui::TextEdit::singleline(&mut blank).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
            ui.end_row();
            let caption = ui.label(tr("Password"));
            let mut hidden = String::new();
            ui.add(egui::TextEdit::singleline(&mut hidden).password(true).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
            ui.end_row();
        });
    });
    ui.label(egui::RichText::new(tr("SAM does not keep a login name or password for an external application.")).color(crate::theme::SECONDARY));
}
