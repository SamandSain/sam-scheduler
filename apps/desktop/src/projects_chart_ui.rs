//! View > Bars for the Projects window. The standard behaviour opens View > Bars with no project open, for the Projects
//! window's chart: the Bars list (Display, Name,
//! Timescale, Filter, Preview) of the standard three Projects bars, with Add, Delete, Shift up, Shift down, Options... and
//! Default beside it and the chosen bar's Bar Style and Bar Labels below; no Copy From... (the standard behaviour has none there).
//! Options... opens Bar Chart Options with the two tabs the standard behaviour has for this window (bar_chart_options.rs). The editing is
//! of the Projects window's chart (sam_domain::projects_chart); App::apply_view_draft makes it the chart shown.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::theme::HintResponse;
use eframe::egui;
use sam_domain::layouts::{BarEnd, BarLabel, LabelSide, COMPAT_BAR_SHAPES, COMPAT_END_SHAPES, COMPAT_PATTERNS};
use sam_domain::projects_chart::{ProjectBar, ProjectBarFilter, ProjectsChart, CURRENT_BAR, MAX_PROJECT_BAR_ROW};

enum Action {
    Add,
    Delete,
    Move(usize, usize),
    Default,
}

/// A bar's picture for the Preview column (the chart's own drawing of a bar sample).
fn preview(ui: &mut egui::Ui, bar: &ProjectBar) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(72., 16.), egui::Sense::hover());
    let mut g = sam_domain::layouts::GanttSettings::default();
    g.bars.insert(sam_domain::layouts::BarKind::Planned, bar.setting());
    crate::bar_chart_options::paint_bar_sample(ui.painter(), rect, &g.resolved(sam_domain::layouts::BarKind::Planned));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, trs(format!("Preview of the {} bar", bar.name))));
}

/// The standard Bars window over the Projects window's chart. Returns true when Options... changed the chart's options.
/// `commands` (OK, Cancel, Apply) heads the button column, which then ends with Help, as the Activities Bars window's
///.
pub(crate) fn bars_editor(ui: &mut egui::Ui, chart: &mut ProjectsChart, mut commands: Option<&mut dyn FnMut(&mut egui::Ui)>) -> bool {
    use crate::grid_role::GridRole;
    let picked_id = egui::Id::unique("projects-bar-picked");
    let tab_id = egui::Id::unique("projects-bar-tab");
    let mut list = chart.bar_list();
    let mut picked: usize = ui.data(|d| d.get_temp(picked_id)).unwrap_or(0).min(list.len().saturating_sub(1));
    let mut action = None;
    let mut options_changed = false;
    crate::theme::heading(ui, "Bars");
    crate::kit::beside(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("projects-bars").max_height(190.).show(ui, |ui| {
            crate::layout::table_grid("projects-bars-table").num_columns(5).striped(true)
.show(ui, |ui| {
                    crate::theme::strong(ui, tr("Display"));
                    crate::theme::strong(ui, tr("Name"));
                    crate::theme::strong(ui, tr("Timescale"));
                    crate::theme::strong(ui, tr("Filter"));
                    crate::theme::strong(ui, tr("Preview"));
                    ui.end_row();
                    for (i, bar) in list.iter_mut().enumerate() {
                        ui.checkbox(&mut bar.show, "").accessible_name(trs(format!("Display the {} bar", bar.name)));
                        let stroke = if picked == i { egui::Stroke::new(1.5, crate::theme::BLUE) } else { egui::Stroke::NONE };
                        let name = egui::Frame::NONE
.stroke(stroke)
.corner_radius(3.)
.show(ui, |ui| {
                                ui.add(egui::TextEdit::singleline(&mut bar.name).cell_width(150.)).accessible_name(trs(format!("Name of bar {}", i + 1)))
                            })
.inner;
                        if name.clicked() || name.gained_focus() {
                            picked = i;
                        }
                        // The standard Timescale column: the dates the bar spans; the standard behaviour shows Current Bar for its Projects bars.
                        egui::ComboBox::from_id_salt(("projects-bar-timescale", i))
.selected_text(told(CURRENT_BAR))
.show_ui(ui, |ui| {
                                let _ = ui.selectable_label(true, told(CURRENT_BAR));
                            })
.response
.accessible_name(trs(format!("Timescale of bar {}", i + 1)));
                        egui::ComboBox::from_id_salt(("projects-bar-filter", i))
.selected_text(told(bar.filter.label()))
.show_ui(ui, |ui| {
                                for f in ProjectBarFilter::ALL {
                                    ui.selectable_value(&mut bar.filter, f, told(f.label()));
                                }
                            })
.response
.accessible_name(trs(format!("Filter of bar {}", i + 1)))
.with_hint("Which rows of the Projects window get the bar");
                        preview(ui, bar);
                        ui.end_row();
                    }
                })
.as_grid(ui, "Bars");
        });
        ui.vertical(|ui| {
            use crate::compat_dictionary::column_button as button;
            if let Some(commands) = commands.as_mut() {
                commands(ui);
            }
            if button(ui, list.len() < ProjectBarFilter::ALL.len() * 2, crate::kit::cmd("Add")).with_hint("Add a bar to the Projects window").clicked() {
                action = Some(Action::Add);
            }
            if button(ui, !list.is_empty(), crate::kit::cmd("Delete")).with_hint("Delete the chosen bar").clicked() {
                action = Some(Action::Delete);
            }
            if button(ui, list.len() > 1, crate::kit::cmd("Shift up")).with_hint("Draw the chosen bar earlier (under the bars after it)").clicked() && picked > 0 {
                action = Some(Action::Move(picked, picked - 1));
            }
            if button(ui, list.len() > 1, crate::kit::cmd("Shift down")).with_hint("Draw the chosen bar later (over the bars before it)").clicked() && picked + 1 < list.len() {
                action = Some(Action::Move(picked, picked + 1));
            }
            options_changed = crate::bar_chart_options::projects_options_button(ui, &mut chart.options);
            if button(ui, true, crate::kit::cmd("Default")).with_hint("Back to the default Projects bars").clicked() {
                action = Some(Action::Default);
            }
            if commands.is_some() {
                crate::dialog_help::column_button(ui, "dlg-layouts", crate::compat_dictionary::COLUMN_BUTTON);
            }
        });
    });
    match action {
        Some(Action::Add) => {
            // The standard Add puts a new bar under the chosen one; SAM gives it the first filter the list lacks (else All
            // Projects) with that filter's look.
            let filter = ProjectBarFilter::ALL.into_iter().find(|f| !list.iter().any(|b| b.filter == *f)).unwrap_or(ProjectBarFilter::AllProjects);
            let at = (picked + 1).min(list.len());
            let mut bar = ProjectBar::new(filter);
            bar.name = format!("New Bar {}", list.len() + 1);
            list.insert(at, bar);
            picked = at;
        }
        Some(Action::Delete) if picked < list.len() => {
            list.remove(picked);
            picked = picked.min(list.len().saturating_sub(1));
        }
        Some(Action::Move(a, b)) => {
            list.swap(a, b);
            picked = b;
        }
        Some(Action::Default) => {
            list = sam_domain::projects_chart::default_bars();
            picked = 0;
        }
        _ => {}
    }
    ui.data_mut(|d| d.insert_temp(picked_id, picked));
    // The chosen bar's Bar Style and Bar Labels (the standard tabs under the list).
    let mut tab: u8 = ui.data(|d| d.get_temp(tab_id)).unwrap_or(0);
    crate::kit::row(ui, |ui| {
        for (n, caption) in [(0u8, "Bar Style"), (1u8, "Bar Labels")] {
            if crate::theme::tab(ui, tab == n, caption).clicked() {
                tab = n;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(tab_id, tab));
    if let Some(bar) = list.get_mut(picked) {
        // r19: the page framed under its tabs (window rule 12).
        crate::kit::tab_body(ui, |ui| {
            if tab == 0 {
                bar_style(ui, picked, bar);
            } else {
                bar_labels(ui, picked, bar);
            }
        });
    }
    chart.set_bars(list);
    options_changed
}

/// The standard Bar Style tab: Shape, Color and Pattern of the bar's start, the bar and its finish, and its Row.
fn bar_style(ui: &mut egui::Ui, i: usize, bar: &mut ProjectBar) {
    use crate::bar_style::{bar_shape_words, code_combo, end_shape_words, pattern_words, Sample};
    use crate::grid_role::GridRole;
    let color = crate::gantt_bars::parse_color(&bar.color);
    let mut start = bar.start.clone().unwrap_or_default();
    let mut end = bar.end.clone().unwrap_or_default();
    crate::layout::form_grid(("projects-bar-style", i)).num_columns(4)
.show(ui, |ui| {
            ui.label("");
            crate::theme::strong(ui, tr("Start"));
            crate::theme::strong(ui, tr("Bar"));
            crate::theme::strong(ui, tr("Finish"));
            ui.end_row();
            ui.label(tr("Shape"));
            code_combo(ui, ("projects-start-shape", i), &format!("Start shape of the {} bar", bar.name), &COMPAT_END_SHAPES, &mut start.shape, Sample::End, end_shape_words, color);
            code_combo(ui, ("projects-bar-shape", i), &format!("Shape of the {} bar", bar.name), &COMPAT_BAR_SHAPES, &mut bar.middle_shape, Sample::Bar, bar_shape_words, color);
            code_combo(ui, ("projects-end-shape", i), &format!("Finish shape of the {} bar", bar.name), &COMPAT_END_SHAPES, &mut end.shape, Sample::End, end_shape_words, color);
            ui.end_row();
            ui.label(tr("Color"));
            let mut start_color = start.color.clone().unwrap_or_else(|| bar.color.clone());
            if crate::compat_pickers::color_button_hex(ui, ("projects-start-color", i), &format!("Start color of the {} bar", bar.name), &mut start_color).changed() {
                start.color = Some(start_color);
            }
            crate::compat_pickers::color_button_hex(ui, ("projects-bar-color", i), &format!("{} bar color", bar.name), &mut bar.color);
            let mut end_color = end.color.clone().unwrap_or_else(|| bar.color.clone());
            if crate::compat_pickers::color_button_hex(ui, ("projects-end-color", i), &format!("Finish color of the {} bar", bar.name), &mut end_color).changed() {
                end.color = Some(end_color);
            }
            ui.end_row();
            ui.label(tr("Pattern"));
            code_combo(ui, ("projects-start-pattern", i), &format!("Start pattern of the {} bar", bar.name), &COMPAT_PATTERNS, &mut start.pattern, Sample::Pattern, pattern_words, color);
            code_combo(ui, ("projects-bar-pattern", i), &format!("Pattern of the {} bar", bar.name), &COMPAT_PATTERNS, &mut bar.pattern, Sample::Pattern, pattern_words, color);
            code_combo(ui, ("projects-end-pattern", i), &format!("Finish pattern of the {} bar", bar.name), &COMPAT_PATTERNS, &mut end.pattern, Sample::Pattern, pattern_words, color);
            ui.end_row();
            // The standard Row spinner (1 by default).
            let caption = ui.label(tr("Row"));
            ui.add(egui::DragValue::new(&mut bar.row).range(1..=MAX_PROJECT_BAR_ROW))
.labelled_by(caption.id)
.with_hint(format!("Row of the {} bar (1 is the bar's own row)", bar.name));
            ui.end_row();
        })
.as_grid(ui, "Bar Style");
    let none = BarEnd::default();
    bar.start = (start != none).then_some(start);
    bar.end = (end != none).then_some(end);
}

/// The standard Bar Labels tab for a Projects bar: one label, its Position and the field shown (the row's ID, name, start or
/// finish).
fn bar_labels(ui: &mut egui::Ui, i: usize, bar: &mut ProjectBar) {
    use crate::grid_role::GridRole;
    let mut remove = false;
    let mut add = false;
    crate::layout::table_grid(("projects-bar-labels", i)).num_columns(2).striped(true)
.show(ui, |ui| {
            crate::theme::strong(ui, tr("Position"));
            crate::theme::strong(ui, tr("Label"));
            ui.end_row();
            if bar.label != BarLabel::None {
                egui::ComboBox::from_id_salt(("projects-label-side", i))
.selected_text(told(crate::mirror::beside(bar.label_side.label())))
.show_ui(ui, |ui| {
                        for (v, t) in LabelSide::ALL {
                            ui.selectable_value(&mut bar.label_side, v, told(crate::mirror::beside(t)));
                        }
                    })
.response
.accessible_name(trs(format!("Position of the {} bar's label", bar.name)));
                egui::ComboBox::from_id_salt(("projects-label-field", i))
.selected_text(told(ProjectBar::LABELS.iter().find(|(l, _)| *l == bar.label).map_or("", |(_, t)| *t)))
.show_ui(ui, |ui| {
                        for (v, t) in ProjectBar::LABELS.into_iter().filter(|(v, _)| *v != BarLabel::None) {
                            ui.selectable_value(&mut bar.label, v, told(t));
                        }
                    })
.response
.accessible_name(trs(format!("Label of the {} bar", bar.name)));
                ui.end_row();
            }
            // The standard Add makes any number of labels: the further ones, each with its position and field.
            for (n, entry) in bar.extra_labels.iter_mut().enumerate() {
                egui::ComboBox::from_id_salt(("projects-extra-side", i, n))
.selected_text(told(crate::mirror::beside(entry.position.label())))
.show_ui(ui, |ui| {
                        for (v, t) in LabelSide::ALL {
                            ui.selectable_value(&mut entry.position, v, told(crate::mirror::beside(t)));
                        }
                    })
.response
.accessible_name(trs(format!("Position of label {} of the {} bar", n + 2, bar.name)));
                egui::ComboBox::from_id_salt(("projects-extra-field", i, n))
.selected_text(told(ProjectBar::LABELS.iter().find(|(l, _)| *l == entry.field).map_or("", |(_, t)| *t)))
.show_ui(ui, |ui| {
                        for (v, t) in ProjectBar::LABELS.into_iter().filter(|(v, _)| *v != BarLabel::None) {
                            ui.selectable_value(&mut entry.field, v, told(t));
                        }
                    })
.response
.accessible_name(trs(format!("Label {} of the {} bar", n + 2, bar.name)));
                ui.end_row();
            }
        })
.as_grid(ui, "Bar Labels");
    crate::kit::row(ui, |ui| {
        if ui.add_enabled(bar.label == BarLabel::None || bar.extra_labels.len() < sam_domain::layouts::MAX_EXTRA_LABELS, crate::kit::cmd("Add")).with_hint("Add a label to the bar").clicked() {
            add = true;
        }
        if ui.add_enabled(bar.label != BarLabel::None || !bar.extra_labels.is_empty(), crate::kit::cmd("Delete")).with_hint("Delete the bar's last label").clicked() {
            remove = true;
        }
    });
    if add {
        if bar.label == BarLabel::None {
            bar.label = BarLabel::Name;
        } else {
            bar.extra_labels.push(sam_domain::layouts::BarLabelEntry { position: LabelSide::Right, field: BarLabel::Id });
        }
    }
    if remove {
        if bar.extra_labels.pop().is_none() {
            bar.label = BarLabel::None;
            bar.label_side = LabelSide::Right;
        }
    }
}

impl crate::app::App {
    /// The chart the Projects window shows: the one applied from View > Bars or Time Scale, else the shown Projects
    /// layout's, else the standard.
    pub(crate) fn projects_chart(&self) -> ProjectsChart {
        if let Some(chart) = &self.projects_chart_preview {
            return chart.clone();
        }
        self.planner_profiles
.shown(sam_domain::planner_profiles::View::Projects)
.and_then(|(_, layout)| layout.chart.clone())
.unwrap_or_default()
    }

    /// Apply and OK of View > Bars or Time Scale over the Projects window: the chart it shows from now on (Layouts...
    /// keeps it with a Projects layout).
    pub(crate) fn apply_projects_chart(&mut self, chart: &ProjectsChart) -> Result<String, String> {
        chart.validate()?;
        if *chart == self.projects_chart() {
            return Ok("Nothing changed.".into());
        }
        self.projects_chart_preview = Some(chart.clone());
        Ok("Applied to the Projects window. Layouts... keeps it with a Projects layout.".into())
    }
}

/// The Projects chart's rows with Show Ordinal Dates' origin and interval: the Ordinal Start resolved
/// against the projects' dates (PS: the earliest project start), Monday to Friday as the work days.
pub(crate) fn with_ordinal(rows: &crate::gantt::Rows, scale: &sam_domain::layouts::Timescale) -> crate::gantt::Rows {
    let day = |text: &str| chrono::NaiveDate::parse_from_str(text.get(..10).unwrap_or(""), "%Y-%m-%d").ok();
    let anchors = sam_domain::layouts::TimescaleAnchors {
        project_start: rows.items.iter().filter_map(|r| day(&r.start)).min(),
        project_finish: rows.items.iter().filter_map(|r| day(&r.finish)).max(),
        data_date: day(&rows.data_date),
        today: crate::date_picker::local_today(),
        week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
    };
    let mut tick_sources = rows.tick_sources.clone();
    tick_sources.ordinal_origin = scale.ordinal_start_with(&anchors);
    tick_sources.ordinal_unit = scale.ordinal_interval().interval();
    crate::gantt::Rows {
        items: rows.items.clone(),
        links: rows.links.clone(),
        data_date: rows.data_date.clone(),
        tick_sources,
        // The Summary bar's spans.
        baselines: rows.baselines.clone(),
        project_calendar: rows.project_calendar.clone(),
..Default::default()
    }
}
