//! 22.12 and 25.12: Bars TfrmEditGantt, Timescale TfrmEditDateRange, Table, Font and Row TfrmEditGridFontColor).
//! Each edits a copy of the layout shown; OK applies it to the Activities window and closes, Apply applies it and
//! stays, Cancel drops it. The change is the layout preview (Layouts... keeps it as a named layout), so no project
//! data changes here. The Bars window's Copy From... opens the standard layout list and copies that layout's bars.
//!
//! window's chart. From the Projects window (with or without a project open)
//! the two windows edit the Projects window's own chart (sam_domain::projects_chart, projects_chart_ui.rs); from the
//! column at its right.
use crate::lang::{told, tr, trs, word};
use crate::dialogs::Dialog;
use crate::{app::App, theme::HintResponse};
use eframe::egui;
use sam_domain::layouts::ActivityLayout;

/// The window's draft: the layout being edited, and the Copy From... list while it is open.
#[derive(Clone, Debug)]
pub struct ViewDraft {
    pub layout: ActivityLayout,
    pub copy: Option<CopyFrom>,
    /// The Projects window's chart, when the window was opened for it; `layout` is not used then.
    pub projects: Option<sam_domain::projects_chart::ProjectsChart>,
}

/// Copy From...'s list: the project's saved layouts, then the standard built-in Activities layouts, as (name, built-in, layout).
#[derive(Clone, Debug, Default)]
pub struct CopyFrom {
    pub entries: Vec<(String, bool, ActivityLayout)>,
    pub picked: Option<usize>,
    /// Import's and Export's layout file.
    pub path: String,
    /// A Delete that needs review, shown before it is staged.
    pub review: Option<(sam_commands::LayoutChange, sam_commands::LayoutReview)>,
    /// What the last Delete, Import or Export did (or why it did not).
    pub notice: Option<Result<String, String>>,
}

/// Which of the three windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Bars,
    TimeScale,
    TableFont,
}
impl Which {
    pub fn title(self) -> &'static str {
        match self {
            Which::Bars => "Bars",
            Which::TimeScale => "Timescale",
            Which::TableFont => "Table, Font and Row",
        }
    }
}

/// What Apply and OK do with the draft: the layout must be valid, then it is the layout shown.
pub fn copy_bars(into: &mut ActivityLayout, from: &ActivityLayout) {
    into.gantt.bars = from.gantt.bars.clone();
    into.gantt.order = from.gantt.order.clone();
    crate::layouts::keep_version_5(into);
}

impl App {
    /// Opens one of the three windows on the layout shown now: the Projects window's chart from the Projects window
    ///, else the Activities layout.
    pub fn open_view_dialog(&mut self, which: Which) {
        // The standard View > Table Font and Row with the Projects window showing sets that window's own table, with or
        // without a project open: its saved look in the dialog's Projects variant.
        if self.view == crate::app::View::Projects && which == Which::TableFont {
            let table = crate::table_style::read_saved(&self.workspace_path, crate::table_style::PROJECTS).unwrap_or_else(crate::table_style::projects_default);
            let layout = ActivityLayout { version: 5, table, ..Default::default() };
            let draft = Box::new(ViewDraft { layout, copy: None, projects: Some(self.projects_chart()) });
            self.open_dialog(Dialog::ViewTableFont { draft });
            return;
        }
        if self.view == crate::app::View::Projects && which != Which::TableFont {
            let draft = Box::new(ViewDraft { layout: ActivityLayout::default(), copy: None, projects: Some(self.projects_chart()) });
            self.open_dialog(match which {
                Which::Bars => Dialog::ViewBars { draft },
                _ => Dialog::ViewTimeScale { draft },
            });
            return;
        }
        if self.session.is_none() {
            self.report(Err(if which == Which::TableFont {
                "Open a project: the table look belongs to its Activities layout."
            } else {
                "Open a project: bars and the time scale belong to its Activities layout (the Projects window has its own)."
            }.into()));
            return;
        }
        let draft = Box::new(ViewDraft { layout: self.visible_layout(), copy: None, projects: None });
        self.open_dialog(match which {
            Which::Bars => Dialog::ViewBars { draft },
            Which::TimeScale => Dialog::ViewTimeScale { draft },
            Which::TableFont => Dialog::ViewTableFont { draft },
        });
    }

    /// Apply: the draft is the layout the Activities window shows (a preview until Layouts... saves it).
    pub fn apply_view_draft(&mut self, draft: &ViewDraft) -> Result<String, String> {
        if let Some(chart) = &draft.projects {
            return self.apply_projects_chart(chart);
        }
        draft.layout.validate()?;
        if draft.layout == self.visible_layout() {
            return Ok("Nothing changed.".into());
        }
        self.layout_preview = Some(draft.layout.clone());
        self.refresh_layout();
        Ok("Applied to the Activities layout. Layouts... saves it under a name.".into())
    }

    fn copy_sources(&self) -> CopyFrom {
        let mut entries = Vec::new();
        if let Some(s) = &self.session {
            for (name, layout) in &s.state().activity_layouts.saved {
                entries.push((name.clone(), false, layout.migrated()));
            }
        }
        for (name, layout, _) in sam_domain::compat_layout::builtin() {
            entries.push((name, true, layout));
        }
        CopyFrom { entries, picked: None, path: String::new(), review: None, notice: None }
    }

    /// The body of one of the three windows; returns (close, outcome).
    pub fn view_dialog_body(&mut self, ui: &mut egui::Ui, which: Which, draft: &mut ViewDraft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, which.title());
        if self.session.is_none() && draft.projects.is_none() {
            return (true, None);
        }
        // The chart's choices from the project (notebook topics, shifts, financial calendars) for the pickers.
        if let Some(s) = &self.session {
            let doc = s.document();
            let signature = (doc.input.project.id.clone(), doc.activity_notes.len(), doc.resource_details.len(), doc.finance.len());
            let key = crate::layouts::chart_choices_id().with("signature");
            if ui.data(|d| d.get_temp::<(String, usize, usize, usize)>(key)).as_ref() != Some(&signature) {
                let chart = crate::layouts::chart_choices(self, doc);
                ui.data_mut(|d| {
                    d.insert_temp(crate::layouts::chart_choices_id(), chart);
                    d.insert_temp(key, signature);
                });
            }
        }
        let room = (ui.ctx().content_rect().height() - 200.).max(160.);
        let mut outcome = None;
        let mut close = false;
        if matches!(which, Which::TimeScale | Which::TableFont) {
            let mut pressed = (false, false, false);
            let projects_window = draft.projects.is_some();
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::theme::fit_scroll(ui, ("view-dialog-body", which.title()), room, |ui| {
                        match draft.projects.as_mut() {
                            _ if which == Which::TableFont && projects_window => projects_table_font_and_row(ui, &mut draft.layout.table),
                            _ if which == Which::TableFont => crate::layouts::table_font_and_row_with(ui, &mut draft.layout, false),
                            Some(chart) => time_scale_fields(ui, &mut chart.timescale),
                            None => {
                                time_scale_fields(ui, &mut draft.layout.gantt.timescale);
                                if draft.layout.gantt.timescale.uses_version_5() {
                                    crate::layouts::keep_version_5(&mut draft.layout);
                                }
                            }
                        }
                    });
                });
                ui.add_space(crate::kit::COLUMN_GAP);
                // The reference's column (r17): OK, Cancel | Apply | Default | Help, each with its icon.
                let valid = draft_valid(draft).is_ok();
                crate::kit::command_column(ui, |col| {
                    use crate::kit::Btn;
                    let why = "Fix the setting named below first.";
                    pressed.0 = col.button(Btn::new("OK").default().enabled(valid).why(why));
                    pressed.1 = col.button(Btn::new("Cancel"));
                    col.gap();
                    pressed.2 = col.button(Btn::new("&Apply").enabled(valid).why(why));
                    // The Activities Table Font and Row keeps Default in this column, before Help.
                    if which == Which::TableFont && !projects_window {
                        col.gap();
                        if col.button(Btn::new("De&fault")) {
                            draft.layout.table = Default::default();
                        }
                    }
                    col.gap();
                    crate::dialog_help::column_help(col, "dlg-layouts");
                });
            });
            if let Err(e) = draft_valid(draft) {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            crate::dialog_help::topic_text(ui, "dlg-layouts");
            let (ok, cancel, apply) = pressed;
            if cancel {
                close = true;
            }
            if ok || apply {
                // The Projects window's Table Font and Row saves that window's own table look (table_style.rs).
                let result = if which == Which::TableFont && projects_window {
                    crate::table_style::save_look(ui.ctx(), &self.workspace_path, crate::table_style::PROJECTS, draft.layout.table.clone())
.map(|()| "Table font and row saved for the Projects window.".to_owned())
                } else {
                    self.apply_view_draft(draft)
                };
                close = ok && result.is_ok();
                outcome = Some(result);
            }
            return (close, outcome);
        }
        let valid_now = draft_valid(draft).is_ok();
        let mut column_pressed: Option<(bool, bool, bool)> = None;
        crate::theme::fit_scroll(ui, ("view-dialog-body", which.title()), room, |ui| match (which, draft.projects.as_mut()) {
            (Which::Bars, Some(chart)) => {
                // The Projects window's Bars too keeps OK, Cancel and Apply at the head of its column.
                let mut p = (false, false, false);
                let mut commands = |ui: &mut egui::Ui| {
                    p.0 = crate::compat_dictionary::column_button(ui, valid_now, crate::theme::primary_button("OK")).clicked();
                    p.1 = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Cancel")).clicked();
                    p.2 = crate::compat_dictionary::column_button(ui, valid_now, crate::kit::cmd("Apply")).clicked();
                    ui.add_space(crate::layout::SP_SM);
                };
                crate::projects_chart_ui::bars_editor(ui, chart, Some(&mut commands));
                column_pressed = Some(p);
            }
            (Which::Bars, None) => {
                let mut p = (false, false, false);
                let mut commands = |ui: &mut egui::Ui| {
                    p.0 = crate::compat_dictionary::column_button(ui, valid_now, crate::theme::primary_button("OK")).clicked();
                    p.1 = crate::compat_dictionary::column_button(ui, true, crate::kit::cmd("Cancel")).clicked();
                    p.2 = crate::compat_dictionary::column_button(ui, valid_now, crate::kit::cmd("Apply")).clicked();
                    ui.add_space(crate::layout::SP_SM);
                };
                if crate::layouts::bars_editor(ui, &mut draft.layout, true, Some(&mut commands)) {
                    draft.copy = Some(self.copy_sources());
                }
                column_pressed = Some(p);
            }
            (_, _) => crate::layouts::table_font_and_row(ui, &mut draft.layout),
        });
        if which == Which::Bars && draft.projects.is_none() {
            self.copy_from_modal(ui.ctx(), draft);
        }
        if let Some((ok, cancel, apply)) = column_pressed {
            if let Err(e) = draft_valid(draft) {
                ui.colored_label(crate::theme::CRITICAL, told(e));
            }
            crate::dialog_help::topic_text(ui, "dlg-layouts");
            if cancel {
                close = true;
            }
            if ok || apply {
                let result = self.apply_view_draft(draft);
                close = ok && result.is_ok();
                outcome = Some(result);
            }
            return (close, outcome);
        }
        if let Err(e) = draft_valid(draft) {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        ui.add_space(crate::layout::SP_MD);
        crate::kit::rule(ui);
        let valid = draft_valid(draft).is_ok();
        crate::kit::row(ui, |ui| {
            let ok = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "OK"), |ui: &mut eframe::egui::Ui| ui.add_enabled(valid, crate::theme::main_button("OK", valid))).clicked();
            let apply = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Apply"), |ui: &mut eframe::egui::Ui| ui.add_enabled(valid, crate::kit::cmd("Apply"))).clicked();
            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                close = true;
            }
            if ok || apply {
                let result = self.apply_view_draft(draft);
                close = ok && result.is_ok();
                outcome = Some(result);
            }
        });
        (close, outcome)
    }

    /// The standard Copy From... window over the Bars window: the layouts to copy bars from, with Open, Apply, Cancel, Delete,
    /// Import, Export and Help as the 25.12 release has them. Delete, Import and Export go through the project's layout
    /// routes (a reviewed LayoutChange::Delete, import_layout_compat, and the layout text written to a new file).
    fn copy_from_modal(&mut self, ctx: &egui::Context, draft: &mut ViewDraft) {
        use crate::grid_role::GridRole;
        let Some(mut copy) = draft.copy.take() else { return };
        let mut done = false;
        let mut reload = false;
        let shown = crate::theme::Modal::new(egui::Id::new("view-bars-copy-from")).show(ctx, |ui| {
            crate::kit::set_min_width(ui, 460.);
            // The 25.12 release titles this window "Open Layout".
            crate::theme::heading(ui, "Open Layout");
            if let Some((change, preview)) = copy.review.clone() {
                ui.label(trs(format!("Review the changes below")));
                for line in &preview.changes {
                    ui.label(told(line));
                }
                crate::kit::row(ui, |ui| {
                    if ui.add(crate::kit::cmd("Stage reviewed change")).clicked() {
                        let result = self
.session
.as_mut()
.ok_or_else(|| "No open project".to_owned())
.and_then(|s| s.apply_layout_change(&change, Some(&preview.preview_sha256)).map_err(|e| e.to_string()));
                        copy.notice = Some(result.map(|_| "Layout deleted. Commit Changes to save it.".to_owned()));
                        copy.review = None;
                        reload = true;
                    }
                    if ui.add(crate::kit::cmd("Back")).clicked() {
                        copy.review = None;
                    }
                });
                return;
            }
            // The standard Open Layout: the layout list and one column right of it, Open, Cancel, Apply,
            // Help at the foot).
            crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
            egui::ScrollArea::vertical().id_salt("copy-from-list").max_height(220.).show(ui, |ui| {
                crate::layout::table_grid("copy-from-grid").num_columns(2).striped(true)
.show(ui, |ui| {
                        crate::theme::strong(ui, tr("Layout Name"));
                        crate::theme::strong(ui, tr("Type"));
                        ui.end_row();
                        for (i, (name, built_in, _)) in copy.entries.iter().enumerate() {
                            if crate::file_grid::cell(ui, copy.picked == Some(i), name).clicked() {
                                copy.picked = Some(i);
                            }
                            ui.label(if *built_in { tr("Built-in") } else { tr("Project") });
                            ui.end_row();
                        }
                    })
.as_grid(ui, "Layouts");
            });
            crate::kit::row(ui, |ui| {
                ui.label(tr("Layout file"));
                crate::file_picker::path_box(ui, &mut copy.path, crate::file_picker::Kind::Save, "Layout file (source layout text)", 240.);
            });
            });
            let picked = copy.picked;
            let project_pick = picked.is_some_and(|i| !copy.entries[i].1);
            ui.vertical(|ui| {
                use crate::compat_dictionary::column_button as button;
                let open = button(ui, picked.is_some(), crate::kit::cmd("Open")).with_disabled_hint("Choose a layout to copy its bars").clicked();
                if button(ui, true, crate::kit::cmd("Cancel")).clicked() {
                    done = true;
                }
                let apply = button(ui, picked.is_some(), crate::kit::cmd("Apply")).with_disabled_hint("Choose a layout to copy its bars").clicked();
                if (open || apply) && let Some(i) = picked {
                    copy_bars(&mut draft.layout, &copy.entries[i].2);
                    done = open;
                }
                // Delete: a saved layout of the project (a built-in one is the standard and stays).
                if button(ui, project_pick, crate::kit::cmd("Delete")).with_disabled_hint("Choose one of the project's own layouts").clicked()
                    && let Some(i) = picked
                {
                    let change = sam_commands::LayoutChange::Delete { name: copy.entries[i].0.clone() };
                    match self.session.as_mut() {
                        None => copy.notice = Some(Err("No open project".into())),
                        Some(session) if session.layout_change_needs_review(&change) => match session.preview_layout_change(&change) {
                            Ok(preview) => copy.review = Some((change, preview)),
                            Err(e) => copy.notice = Some(Err(e.to_string())),
                        },
                        Some(session) => {
                            copy.notice = Some(session.apply_layout_change(&change, None).map(|_| "Layout deleted. Commit Changes to save it.".to_owned()).map_err(|e| e.to_string()));
                            reload = true;
                        }
                    }
                }
                if button(ui, true, crate::kit::cmd("Import")).with_hint("Read a source layout file as a saved layout of this project").clicked() {
                    let path = copy.path.trim().to_owned();
                    let result = (|| {
                        let bytes = crate::files::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let (name, _) = self.session.as_mut().ok_or("No open project")?.import_layout_compat(&text, None, false).map_err(|e| e.to_string())?;
                        Ok::<String, String>(format!("Source layout read as \"{name}\". Commit Changes to keep it."))
                    })();
                    reload = result.is_ok();
                    copy.notice = Some(result);
                }
                if button(ui, picked.is_some(), crate::kit::cmd("Export")).with_disabled_hint("Choose a layout to write").clicked()
                    && let Some(i) = picked
                {
                    let path = copy.path.trim().to_owned();
                    let text = sam_domain::compat_layout::write(&copy.entries[i].0, &copy.entries[i].2);
                    copy.notice = Some((|| {
                        if path.is_empty() {
                            return Err("Enter the path of the new layout file.".to_string());
                        }
                        use std::io::Write;
                        crate::files::write_new_io(&path, text.as_bytes()).map_err(|e| format!("Could not create {path} (an existing file is not overwritten): {e}"))?;
                        Ok(format!("Source layout written to {path}."))
                    })());
                }
                crate::dialog_help::column_button(ui, "dlg-layouts", crate::compat_dictionary::COLUMN_BUTTON);
            });
            });
            match &copy.notice {
                Some(Ok(m)) => {
                    ui.label(told(m));
                }
                Some(Err(e)) => {
                    ui.colored_label(crate::theme::CRITICAL, told(e));
                }
                None => {}
            }
            crate::dialog_help::topic_text(ui, "dlg-layouts");
        });
        if crate::kit::dismissed(&shown) {
            done = true;
        }
        if reload {
            // The layout list changed: the shown layout and the list are read again, the file path and message kept.
            self.layout_preview = None;
            self.refresh_layout();
            let (path, notice) = (std::mem::take(&mut copy.path), copy.notice.take());
            copy = self.copy_sources();
            (copy.path, copy.notice) = (path, notice);
        }
        if !done {
            draft.copy = Some(copy);
        }
    }
}

/// Whether the draft can be applied: the Projects chart's or the Activities layout's own checks.
fn draft_valid(draft: &ViewDraft) -> Result<(), String> {
    match &draft.projects {
        Some(chart) => chart.validate(),
        None => draft.layout.validate(),
    }
}

/// The Time Scale window's fields in the 25.12 release's order: Timescale Format (Two Lines,
/// Three Lines), Timescale Start, Font & Color (AaBbYyZz, Default Font), then Date Format: Show Primary Dates with its
/// Type, Date Interval, Financial Period Calendar and Shift Calendar, and Show Ordinal Dates with its own boxes. The
/// primary boxes are greyed while Show Ordinal Dates is chosen, and the ordinal ones while Show Primary Dates is.
pub(crate) fn time_scale_fields(ui: &mut egui::Ui, scale: &mut sam_domain::layouts::Timescale) {
    use crate::kit::{align_cell as cell, label_cell};
    use sam_domain::layouts::{LowerTier, Timescale, TimescaleTiers};
    // r18: the
    // reference's two captioned boxes, Timescale Format and Date Format, one width; each choice's own boxes indented under it;
    // every caption in the window's caption column and every box in its field column.
    let indented = |ui: &mut egui::Ui, text: &str| {
        cell(ui, 0, |ui| {
            ui.add_space(crate::layout::SP_LG);
            ui.label(told(text))
        })
    };
    crate::layout::section(ui, "Timescale Format", |ui| {
        crate::kit::row(ui, |ui| {
            cell(ui, 0, |ui| {
                if ui.radio(!scale.three_lines, tr("Two Lines")).clicked() {
                    scale.three_lines = false;
                }
            });
            cell(ui, 1, |ui| {
                if ui.radio(scale.three_lines, tr("Three Lines")).clicked() {
                    scale.three_lines = true;
                }
            });
        });
        crate::kit::row(ui, |ui| {
            cell(ui, 0, |_| {});
            cell(ui, 1, |ui| {
                let can = Timescale { year_line: true, ..scale.clone() }.shows_years();
                ui.add_enabled(can, egui::Checkbox::new(&mut scale.year_line, tr("Years on a row of their own")))
.on_disabled_hover_text(tr("Choose a Date Interval such as Month/Week first."));
            });
        });
        // which is what PS gives, so PS stays the unsaved default.
        let mut text = scale.start.clone().unwrap_or_else(|| "PS".to_owned());
        crate::kit::row(ui, |ui| {
            let caption = label_cell(ui, "Timescale Start");
            cell(ui, 1, |ui| {
                ui.add(crate::date_picker::DateEdit::new(&mut text, crate::date_picker::Kind::Date).name("Timescale Start").relative_dates())
.labelled_by(caption.id)
.on_hover_text(tr("PS is the earliest project start. Choose the arrow for the other choices."))
            });
        });
        scale.start = Some(text).filter(|t| !t.trim().is_empty() && !t.trim().eq_ignore_ascii_case("PS")).map(|t| t.trim().to_owned());
        crate::kit::row(ui, |ui| {
            label_cell(ui, "Font & Color");
            cell(ui, 1, |ui| crate::layouts::timescale_font_buttons(ui, scale));
        });
    });
    crate::layout::section(ui, "Date Format", |ui| {
        if ui.radio(!scale.ordinal, tr("Show Primary Dates")).clicked() {
            scale.ordinal = false;
            scale.ordinal_calendar = None;
        }
        let ordinal = scale.ordinal;
        // Type: calendar periods (Year/Quarter... Day/Hour) or the Financial Period pairs.
        let financial = scale.tiers.is_some_and(|t| t.lower() == LowerTier::FinancialPeriod);
        crate::kit::row(ui, |ui| {
            let caption = indented(ui, "Type");
            cell(ui, 1, |ui| {
                ui.add_enabled_ui(!ordinal, |ui| {
                    egui::ComboBox::from_id_salt("view-timescale-type")
.selected_text(if financial { tr("Financial Period") } else { tr("Calendar") })
.width(150.)
.show_ui(ui, |ui| {
                            if ui.selectable_label(!financial, tr("Calendar")).clicked() && financial {
                                scale.tiers = TimescaleTiers::COMPAT_LIST.into_iter().find(|t| t.lower() != LowerTier::FinancialPeriod);
                            }
                            if ui.selectable_label(financial, tr("Financial Period")).clicked() && !financial {
                                scale.tiers = TimescaleTiers::COMPAT_LIST.into_iter().find(|t| t.lower() == LowerTier::FinancialPeriod);
                            }
                        })
.response
.labelled_by(caption.id);
                });
            });
        });
        let financial = scale.tiers.is_some_and(|t| t.lower() == LowerTier::FinancialPeriod);
        crate::kit::row(ui, |ui| {
            let caption = indented(ui, "Date Interval");
            cell(ui, 1, |ui| {
                ui.add_enabled_ui(!ordinal, |ui| {
                    let drawn: Option<TimescaleTiers> = ui.data(|d| d.get_temp(crate::gantt_bars::drawn_pair_id()));
                    let automatic = drawn.map_or("Automatic", TimescaleTiers::label);
                    egui::ComboBox::from_id_salt("view-date-interval")
.selected_text(word(scale.tiers.map_or(automatic, TimescaleTiers::label)))
.width(crate::kit::within(ui, 150.))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut scale.tiers, None, tr("Automatic"));
                            for t in TimescaleTiers::COMPAT_LIST.into_iter().filter(|t| (t.lower() == LowerTier::FinancialPeriod) == financial) {
                                ui.selectable_value(&mut scale.tiers, Some(t), told(t.label()));
                            }
                        })
.response
.labelled_by(caption.id);
                });
            });
        });
        crate::layouts::timescale_calendar_rows(ui, scale, !ordinal);
        crate::kit::rule(ui);
        if ui.radio(scale.ordinal, tr("Show Ordinal Dates")).clicked() {
            scale.ordinal = true;
        }
        // The 25.12 release's ordinal boxes: Ordinal Start, a date-range box
        // like Timescale Start (PS by default), and Ordinal Date Interval (Month by default). The 25.12 release has no ordinal
        // Calendar; a layout that saved one (SAM's earlier window) keeps it for Day.
        let mut start = scale.ordinal_start.clone().unwrap_or_else(|| "PS".to_owned());
        crate::kit::row(ui, |ui| {
            let caption = indented(ui, "Ordinal Start");
            // The standard behaviour leaves its Ordinal Start box live with Show Primary Dates chosen and greys only the Ordinal Date Interval
            //.
            cell(ui, 1, |ui| {
                ui.add(crate::date_picker::DateEdit::new(&mut start, crate::date_picker::Kind::Date).name("Ordinal Start").relative_dates())
.labelled_by(caption.id)
.on_hover_text(tr("PS is the earliest project start. Choose the arrow for the other choices."))
            });
        });
        let start = start.trim();
        scale.ordinal_start = (!start.is_empty() && start != "PS").then(|| start.to_owned());
        let mut interval = scale.ordinal_interval();
        crate::kit::row(ui, |ui| {
            let caption = indented(ui, "Ordinal Date Interval");
            cell(ui, 1, |ui| {
                ui.add_enabled_ui(scale.ordinal, |ui| {
                    egui::ComboBox::from_id_salt("view-ordinal-interval")
.selected_text(told(interval.label()))
.width(crate::kit::within(ui, 150.))
.show_ui(ui, |ui| {
                            for choice in sam_domain::layouts::OrdinalInterval::ALL {
                                ui.selectable_value(&mut interval, choice, told(choice.label()));
                            }
                        })
.response
.labelled_by(caption.id);
                });
            });
        });
        scale.ordinal_interval = (interval != sam_domain::layouts::OrdinalInterval::Month).then_some(interval);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::{BarKind, BarSetting};

    #[test]
    fn copy_from_takes_the_bars_and_their_order_only() {
        let mut from = ActivityLayout::default();
        from.gantt.bars.insert(BarKind::Planned, BarSetting { color: Some("#112233".into()), ..Default::default() });
        from.gantt.order = vec![BarKind::Critical, BarKind::Planned];
        from.filter = "ALP".into();
        let mut into = ActivityLayout::default();
        copy_bars(&mut into, &from);
        assert_eq!(into.gantt.order, from.gantt.order);
        assert_eq!(into.gantt.bars, from.gantt.bars);
        assert!(into.filter.is_empty(), "only the bars are copied");
        assert!(into.validate().is_ok());
    }

    #[test]
    fn table_row_choices_are_exclusive_and_validated() {
        let mut layout = ActivityLayout::default();
        layout.table.optimize_rows = true;
        layout.table.max_lines = Some(3);
        assert!(layout.validate().is_ok());
        layout.table.row_height = Some(30);
        assert!(layout.validate().unwrap_err().contains("cannot both"));
        layout.table.row_height = None;
        layout.table.max_lines = Some(0);
        assert!(layout.validate().unwrap_err().contains("Do not exceed"));
        layout.table.optimize_rows = false;
        layout.table.max_lines = Some(3);
        assert!(layout.validate().is_err());
    }

    #[test]
    fn ordinal_time_scale_settings_are_version_five_and_need_ordinal_dates() {
        let mut layout = ActivityLayout::default();
        layout.gantt.timescale.three_lines = true;
        assert!(layout.uses_version_5());
        layout.gantt.timescale.ordinal_calendar = Some("C1".into());
        assert!(layout.validate().unwrap_err().contains("ordinal Calendar"));
        layout.gantt.timescale.ordinal = true;
        let layout = layout.migrated();
        assert!(layout.validate().is_ok());
        let json = serde_json::to_string(&layout).unwrap();
        let back: ActivityLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(back.gantt.timescale, layout.gantt.timescale);
    }
}

/// The Projects window's Table, Font and Row in the standard arrangement: Background with Font,
/// Color, Row Height and Show Icons, then Group Rows listing each EPS level's band as the window draws it
/// (gantt::COMPAT_EPS_LEVELS). The standard behaviour has no Default button here.
fn projects_table_font_and_row(ui: &mut egui::Ui, table: &mut sam_domain::layouts::TableLook) {
    use crate::grid_role::GridRole;
    use sam_domain::layouts::{MAX_ROW_HEIGHT, MAX_TABLE_FONT, MIN_ROW_HEIGHT, MIN_TABLE_FONT};
    crate::theme::strong(ui, tr("Background"));
    crate::layout::form_grid("projects-table-font-row").num_columns(2).show(ui, |ui| {
        ui.label(tr("Font"));
        let ink = [crate::theme::INK.r(), crate::theme::INK.g(), crate::theme::INK.b()];
        let mut font = crate::compat_pickers::FontChoice {
            family: table.font_face.clone().unwrap_or_else(|| crate::compat_pickers::SAM_FACE.to_owned()),
            size: table.font_size.unwrap_or(13),
            bold: table.font_bold,
            italic: table.font_italic,
            color: table.font_color.as_deref().and_then(crate::compat_pickers::parse_hex).unwrap_or(ink),
..Default::default()
        };
        let support = crate::compat_pickers::FontSupport { sizes: (MIN_TABLE_FONT, MAX_TABLE_FONT), bold: true, italic: true, effects: false, color: true, faces: true };
        if crate::compat_pickers::font_button(ui, "projects-table-font", "Table font", &mut font, support).changed() {
            table.font_size = Some(font.size);
            table.font_face = (!crate::font_faces::is_sam_face(Some(&font.family))).then(|| font.family.clone());
            table.font_bold = font.bold;
            table.font_italic = font.italic;
            table.font_color = (font.color != ink).then(|| crate::compat_pickers::hex(font.color));
        }
        ui.end_row();
        ui.label(tr("Color"));
        let mut back = table.back_color.clone().unwrap_or_else(|| "#FFFFFF".into());
        if crate::compat_pickers::color_button_hex(ui, "projects-table-row-color", "Table row color", &mut back).changed() {
            table.back_color = Some(back);
        }
        ui.end_row();
        let caption = ui.label(tr("Row Height"));
        let mut height = table.row_height.unwrap_or(sam_domain::layouts::DEFAULT_ROW_HEIGHT);
        if ui.add(egui::DragValue::new(&mut height).range(MIN_ROW_HEIGHT..=MAX_ROW_HEIGHT)).labelled_by(caption.id).changed() {
            table.row_height = Some(height);
        }
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut table.show_icons, tr("Show Icons"));
        ui.end_row();
    });
    ui.add_space(crate::layout::SP_XS);
    crate::theme::strong(ui, tr("Group Rows"));
    crate::layout::table_grid("projects-group-rows").num_columns(2).show(ui, |ui| {
        crate::theme::strong(ui, tr("Level"));
        crate::theme::strong(ui, tr("Font & Color"));
        ui.end_row();
        for level in 0..crate::gantt::COMPAT_EPS_LEVELS.len() {
            let (band, words, size, points) = crate::gantt::eps_level(level);
            ui.label((level + 1).to_string());
            let (rect, response) = ui.allocate_exact_size(egui::vec2(220., size + 2.), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0., band);
            ui.painter().text(rect.left_center() + egui::vec2(4., 0.), egui::Align2::LEFT_CENTER, trs(format!("{points} pt")), crate::theme::font(size), words);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, trs(format!("Level {} {points} pt", level + 1))));
            ui.end_row();
        }
    }).as_grid(ui, "Group Rows");
}
