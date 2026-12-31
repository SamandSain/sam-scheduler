//! tools-reports-noproj-main). Both are docked views beside Projects (tabs "Tracking" and "Reports"), opened from the
//! Enterprise toolbar and Enterprise > Tracking:
//!
//! - Tracking (the standard TfrmTrackSplitMgr): "Display: Projects" over the EPS tree (WBS Code / WBS Name) on the left; on the
//!   right "Display - Project Gantt/Profile" with Layout Name ("(Untitled Layout)" until one is chosen) and "...", a
//!   WBS Code / WBS Name table beside a Gantt of the chosen node's projects, and under it the Profile
//!   ("Display - Project Gantt/Profile: Profile"). The rows are the workspace's projects as the Projects window lists
//!   them (refresh_projects). SAM keeps tracking layouts in each project, so "..." lists the open project's tracking
//!   layouts and Tracking Layouts... (Tools); with no project only "(Untitled Layout)". The Profile draws the projects'
//!   stored summary values when there are any; the standard behaviour draws an empty profile for projects never summarized, as here.
//! - Reports (the standard TfrmReportInterface): "Display: All Reports" over the report-group tree (Report Name, Report Scope,
//!   Last Run Date; "Report Group: <name>" bands), then the details panel (Report Name, Report Scope, Report Group with
//!   "...", Last Run Date), greyed with nothing selected. SAM keeps report definitions in each project, so the rows are
//!   every workspace project's definitions (read with the Projects list; the open project's working copy replaces its
//!   stored ones), each of Report Scope "Project". "..." files a report of the open project under another group.
//!   data definition each): right-click Run > Report... or "Run Report..." opens Run Report (HTML File or Delimited Text
//!   File and the file name) and writes the report of the open project as expected. A report whose definition is not
//!   captured yet is listed with Run greyed.
use crate::lang::{told, tr, trs};
use crate::app::App;
use sam_ui_kit::shown_calendar;
use eframe::egui;

/// One report of the Reports view: a report definition of a workspace project, or one of the standard built-in reports
///.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkspaceReport {
    pub project: String,
    pub name: String,
    pub title: String,
    /// The report group path ("A / B"); empty: ungrouped.
    pub group: String,
    /// The standard ID of a built-in report ("RS-01"); empty for a project's own report.
    pub builtin: String,
    /// The standard Report Scope of a built-in report; a project's own report is "Project".
    pub scope: String,
    /// A built-in report on the people of a company's server and their rights.
    pub people: bool,
}

/// The reports `sam_commands::compat_builtin_reports::lists_people` says yes to, without reading each one's layout with every frame.
const PEOPLE: [&str; 4] = ["GS-01", "GS-02", "GS-03", "OB-01"];

impl WorkspaceReport {
    /// The definitions of one project, in name order.
    pub(crate) fn of(project: &str, definitions: &std::collections::BTreeMap<String, sam_domain::reports::ReportDefinition>) -> Vec<Self> {
        definitions
.iter()
.map(|(name, d)| Self {
                project: project.to_owned(),
                name: name.clone(),
                title: d.title.clone(),
                group: d.group.clone(),
                scope: "Project".into(),
..Self::default()
            })
.collect()
    }

    /// The standard built-in reports under the standard names and groups (sam_exchange::compat_reports' catalogue).
    pub(crate) fn builtins() -> Vec<Self> {
        sam_commands::compat_builtin_reports::builtin_reports()
.unwrap_or_default()
.into_iter()
            // A name with no report behind it is not a report: it is listed once SAM can run it.
.filter(|r| r.runnable)
.map(|r| Self {
                project: String::new(),
                title: r.name.clone(),
                name: r.name,
                group: r.group.join(sam_domain::reports::GROUP_SEPARATOR),
                people: PEOPLE.contains(&r.id.as_str()),
                builtin: r.id,
                scope: r.scope,
            })
.collect()
    }
}

/// The Run Report dialog of a built-in report (the standard Report Output Options: HTML File or Delimited Text File).
#[derive(Clone, Debug)]
pub(crate) struct RunReport {
    pub id: String,
    pub name: String,
    pub html: bool,
    pub path: String,
}

/// A row of the Reports view: a "Report Group: <name>" band or a report (an index into the shown reports).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReportRow {
    Group { name: String, depth: usize },
    Report { index: usize, depth: usize },
}

/// The report-group tree: groups in name order (nested groups under their parent, "Ungrouped" last), each band
/// followed by its reports in name then project order. Reports sit one level under their group. The standard built-in groups
/// keep the standard order (Administration & Security, Resources, All Projects, Open Projects...), as the catalogue lists
/// them (the groups the standard behaviour shows with no report read yet are listed empty).
pub(crate) fn report_rows(reports: &[WorkspaceReport]) -> Vec<ReportRow> {
    ordered_report_rows(reports, crate::app::in_tryout())
}

fn ordered_report_rows(reports: &[WorkspaceReport], tryout: bool) -> Vec<ReportRow> {
    use sam_domain::reports::{GROUP_SEPARATOR, UNGROUPED};
    let mut paths: Vec<Vec<String>> = Vec::new();
    for r in reports.iter().filter(|r| !r.group.is_empty()) {
        let parts: Vec<String> = r.group.split(GROUP_SEPARATOR).map(str::to_owned).collect();
        for n in 1..=parts.len() {
            let path = parts[..n].to_vec();
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    // The standard groups, in the standard order; any other group follows in name order.
    let mut compat_order: Vec<Vec<String>> = Vec::new();
    if reports.iter().any(|r| !r.builtin.is_empty()) {
        for path in sam_commands::compat_builtin_reports::builtin_report_groups().unwrap_or_default() {
            if !paths.contains(&path) {
                paths.push(path.clone());
            }
            compat_order.push(path);
        }
    }
    let rank = |path: &[String]| compat_order.iter().position(|p| p.as_slice() == path).unwrap_or(usize::MAX);
    // Rank siblings within each branch so the parent always stays with its reports.
    paths.sort_by_cached_key(|p| (0..p.len()).map(|n| {
        let priority = match p[n].as_str() {
            "Open Projects" | "Schedule" if tryout => 0,
            name if tryout && name.starts_with("Administration") => 2,
            _ => 1,
        };
        (priority, rank(&p[..=n]), p[n].clone())
    }).collect::<Vec<_>>());
    let mut out = Vec::new();
    let mine = |group: &str| {
        let mut v: Vec<usize> = (0..reports.len()).filter(|&i| reports[i].group == group).collect();
        v.sort_by(|&a, &b| (&reports[a].name, &reports[a].project).cmp(&(&reports[b].name, &reports[b].project)));
        v
    };
    // In the try-out the project's own reports (not filed under a group) lead the list.
    let ungrouped = mine("");
    if tryout && !ungrouped.is_empty() {
        out.push(ReportRow::Group { name: UNGROUPED.to_owned(), depth: 0 });
        out.extend(ungrouped.iter().map(|&index| ReportRow::Report { index, depth: 1 }));
    }
    for path in &paths {
        let depth = path.len() - 1;
        out.push(ReportRow::Group { name: path.last().cloned().unwrap_or_default(), depth });
        for index in mine(path.join(GROUP_SEPARATOR).as_str()) {
            out.push(ReportRow::Report { index, depth: depth + 1 });
        }
    }
    if !tryout && !ungrouped.is_empty() {
        out.push(ReportRow::Group { name: UNGROUPED.to_owned(), depth: 0 });
        out.extend(ungrouped.into_iter().map(|index| ReportRow::Report { index, depth: 1 }));
    }
    out
}

/// A Tracking row: the EPS node or project of the Projects list, with its dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrackRow {
    pub id: String,
    pub name: String,
    pub depth: usize,
    pub group: bool,
    pub span: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
}

fn day(text: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()
}

/// The node `id` and everything under it in the Projects list (a node's subtree follows it with a greater depth),
/// with each EPS node's span the earliest start to the latest finish of the projects under it.
pub(crate) fn subtree(items: &[crate::gantt::Row], id: &str) -> Vec<TrackRow> {
    let Some(at) = items.iter().position(|r| r.id == id) else { return Vec::new() };
    let top = items[at].depth;
    let end = items[at + 1..].iter().position(|r| r.depth <= top).map_or(items.len(), |n| at + 1 + n);
    let rows = &items[at..end];
    rows.iter()
.enumerate()
.map(|(i, r)| {
            let own = day(&r.start).zip(day(&r.finish).or_else(|| day(&r.start)));
            let span = if r.group {
                let under = rows[i + 1..].iter().take_while(|x| x.depth > r.depth).filter(|x| !x.group);
                let spans: Vec<_> = under.filter_map(|x| day(&x.start).zip(day(&x.finish).or_else(|| day(&x.start)))).collect();
                spans.iter().map(|s| s.0).min().zip(spans.iter().map(|s| s.1).max()).or(own)
            } else {
                own
            };
            TrackRow { id: r.id.clone(), name: r.name.clone(), depth: r.depth, group: r.group, span }
        })
.collect()
}

const ROW: f32 = 20.;
const HEADER: f32 = 34.;

/// First day of the month after `d`.
fn next_month(d: chrono::NaiveDate) -> chrono::NaiveDate {
    shown_calendar::add_months(shown_calendar::month_start(d), 1).unwrap_or(d)
}

/// The month range a Gantt or Profile shows: from the month of the earliest start to the month after the latest
/// finish (the standard Tracking shows whole months, year over month); this month and the next eight when nothing has dates.
pub(crate) fn month_range(rows: &[TrackRow], today: chrono::NaiveDate) -> (chrono::NaiveDate, chrono::NaiveDate) {
    use chrono::Datelike;
    let first = rows.iter().filter_map(|r| r.span.map(|s| s.0)).min();
    let last = rows.iter().filter_map(|r| r.span.map(|s| s.1)).max();
    let (a, b) = match first.zip(last) {
        Some((a, b)) => (a, b),
        None => {
            let mut b = today;
            for _ in 0..8 {
                b = next_month(b);
            }
            (today, b)
        }
    };
    (shown_calendar::month_start(a), next_month(b))
}

/// Draws the two-line month timescale (year over month) across `rect`'s top and the month grid lines below it.
fn timescale(painter: &egui::Painter, rect: egui::Rect, range: (chrono::NaiveDate, chrono::NaiveDate), x: &dyn Fn(chrono::NaiveDate) -> f32) {
    use chrono::Datelike;
    let font = crate::theme::font(crate::theme::CHART);
    let mut m = range.0;
    let mut year_shown = None;
    while m < range.1 {
        let left = x(m);
        let right = x(next_month(m));
        painter.line_segment([egui::pos2(left, rect.top() + HEADER / 2.), egui::pos2(left, rect.bottom())], egui::Stroke::new(1., crate::theme::PANEL));
        if right - left > 24. {
            painter.text(egui::pos2((left + right) / 2., rect.top() + HEADER * 0.75), egui::Align2::CENTER_CENTER, crate::lang::day(shown_calendar::format(m.and_time(chrono::NaiveTime::MIN), "%b")), font.clone(), crate::theme::INK);
        }
        let year = shown_calendar::parts(m).0;
        if year_shown != Some(year) {
            year_shown = Some(year);
            painter.text(egui::pos2(left + 4., rect.top() + HEADER * 0.25), egui::Align2::LEFT_CENTER, year.to_string(), font.clone(), crate::theme::INK);
        }
        m = next_month(m);
    }
    painter.line_segment([egui::pos2(rect.left(), rect.top() + HEADER), egui::pos2(rect.right(), rect.top() + HEADER)], egui::Stroke::new(1., crate::theme::SECONDARY));
}

impl App {
    /// The Tracking view.
    pub(crate) fn tracking_view(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        use crate::grid_role::GridRole;
        let key = egui::Id::new("tracking-view-node");
        let items = self.projects.items.clone();
        let mut node: String = ui.data(|d| d.get_temp::<String>(key)).filter(|id| items.iter().any(|r| &r.id == id)).or_else(|| items.first().map(|r| r.id.clone())).unwrap_or_default();
        let height = ui.available_height().max(200.);
        crate::kit::beside(ui, |ui| {
            // Left: Display: Projects over the EPS tree.
            ui.allocate_ui_with_layout(egui::vec2(290., height), egui::Layout::top_down(egui::Align::Min), |ui| {
                crate::kit::set_width(ui, 290.);
                crate::kit::display_caption(ui, "Projects");
                egui::ScrollArea::both().id_salt("tracking-eps").auto_shrink([false, false]).show(ui, |ui| {
                    crate::layout::table_grid("tracking-eps-grid").num_columns(2).striped(true).show(ui, |ui| {
                        crate::theme::strong(ui, tr("WBS Code"));
                        crate::theme::strong(ui, tr("WBS Name"));
                        ui.end_row();
                        for r in &items {
                            let code = format!("{}{}", "  ".repeat(r.depth), r.id);
                            if crate::file_grid::cell(ui, node == r.id, code).clicked() {
                                node = r.id.clone();
                            }
                            ui.label(&r.name);
                            ui.end_row();
                        }
                    })
.as_grid(ui, "Projects");
                });
            });
            crate::kit::rule(ui);
            // Right: Display - Project Gantt/Profile, Layout Name, the Gantt and the Profile.
            ui.vertical(|ui| {
                crate::kit::display_caption(ui, "Project Gantt/Profile");
                self.tracking_layout_name(ui);
                let rows = subtree(&items, &node);
                let range = month_range(&rows, crate::date_picker::local_today());
                let half = ((ui.available_height() - 40.) / 2.).max(120.);
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), half), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    crate::layout::form_grid("tracking-gantt-table").num_columns(2).min_row_height(ROW).show(ui, |ui| {
                        crate::theme::strong(ui, tr("WBS Code"));
                        crate::theme::strong(ui, tr("WBS Name"));
                        ui.end_row();
                        for r in &rows {
                            ui.label(format!("{}{}", "  ".repeat(r.depth.saturating_sub(rows[0].depth)), r.id));
                            ui.label(&r.name);
                            ui.end_row();
                        }
                    })
.as_grid(ui, "Project Gantt");
                    gantt(ui, &rows, range, half);
                });
                crate::kit::rule(ui);
                crate::kit::display_caption(ui, "Profile");
                profile(ui, range, ui.available_height().max(100.));
            });
        });
        ui.data_mut(|d| d.insert_temp(key, node));
    }

    /// Layout Name: The standard box with "..." (the tracking layouts SAM keeps in the open project).
    fn tracking_layout_name(&mut self, ui: &mut egui::Ui) {
        let key = egui::Id::new("tracking-view-layout");
        let names = self.session.as_ref().map(|s| s.tracking_layout_names()).unwrap_or_default();
        let mut chosen: Option<String> = ui.data(|d| d.get_temp::<String>(key)).filter(|n| names.contains(n));
        let mut open_dialog = false;
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Layout Name"));
            let shown = chosen.clone().unwrap_or_else(|| "(Untitled Layout)".to_owned());
            crate::compat_fields::shown_field(ui, &shown, "Layout Name", 160.).labelled_by(caption.id);
            ui.menu_button("...", |ui| {
                if ui.selectable_label(chosen.is_none(), tr("(Untitled Layout)")).clicked() {
                    chosen = None;
                    ui.close();
                }
                for n in &names {
                    if ui.selectable_label(chosen.as_deref() == Some(n.as_str()), n).clicked() {
                        chosen = Some(n.clone());
                        ui.close();
                    }
                }
                if ui.add_enabled(self.session.is_some(), crate::kit::cmd("Tracking Layouts...")).clicked() {
                    open_dialog = true;
                    ui.close();
                }
            })
.response
.accessible_name(tr("Select Layout Name"))
.on_hover_text(tr("Open Layout"));
        });
        match chosen {
            Some(n) => ui.data_mut(|d| {
                d.insert_temp(key, n);
            }),
            None => ui.data_mut(|d| d.remove::<String>(key)),
        }
        if open_dialog {
            self.open_dialog(crate::dialogs::Dialog::Tracking { draft: Box::default() });
        }
    }

    /// The reports the Reports view lists: every workspace project's definitions, the open project's working copy in
    /// place of its stored ones.
    pub(crate) fn shown_reports(&self) -> Vec<WorkspaceReport> {
        let open = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let mut out: Vec<WorkspaceReport> = self.workspace_reports.iter().filter(|r| Some(&r.project) != open.as_ref()).cloned().collect();
        if let (Some(id), Some(s)) = (open, self.session.as_ref()) {
            out.extend(WorkspaceReport::of(&id, s.report_definitions()));
        }
        // The reports on people and their rights need a company's server.
        let company = self.lan.active() && !crate::menus::browser();
        out.extend(WorkspaceReport::builtins().into_iter().filter(|r| company || !r.people));
        out
    }

    /// Run a built-in report on the open project into the Run Report dialog's file (today's date, as runs it).
    fn run_builtin_report(&self, run: &RunReport) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("Open a project to run a report on it.")?;
        let path = run.path.trim();
        if path.is_empty() {
            return Err("Choose a file name for the report.".into());
        }
        // Run it, then write it through the one file writer: a new file on the desktop, a download in the browser.
        let company = if sam_commands::compat_builtin_reports::lists_people(&run.id) { Some(crate::global_security_ui::saved(self)?) } else { None };
        let out = session.run_builtin_report_for(&run.id, crate::date_picker::local_today(), company.as_ref())?;
        crate::files::write_new_io(path, if run.html { &out.html } else { &out.text }).map_err(|e| format!("Cannot create {path}: {e}"))?;
        Ok(if out.records == 1 { format!("{} written to {path} (1 record).", out.name) } else { format!("{} written to {path} ({} records).", out.name, out.records) })
    }

    /// A new file name for a built-in report's output beside the activity report's default.
    fn builtin_report_path(&self, id: &str, html: bool) -> String {
        let ext = if html { "htm" } else { "csv" };
        let base = std::path::PathBuf::from(self.default_activity_report_path());
        let dir = base.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        // A report whose ID another report also uses is keyed "ID@group": the file name keeps letters and digits.
        let id: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let mut index = 0;
        loop {
            let tail = if index == 0 { String::new() } else { format!("-{index}") };
            let path = dir.join(format!("report-{id}{tail}.{ext}"));
            if !path.exists() {
                return path.display().to_string();
            }
            index += 1;
        }
    }

    /// The Reports view.
    pub(crate) fn reports_view(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        use crate::grid_role::GridRole;
        let key = egui::Id::new("reports-view-selected");
        let reports = self.shown_reports();
        let rows = report_rows(&reports);
        let mut selected: Option<(String, String)> = ui.data(|d| d.get_temp::<(String, String)>(key)).filter(|(p, n)| reports.iter().any(|r| &r.project == p && &r.name == n));
        let mut run_now: Option<WorkspaceReport> = None;
        crate::kit::display_caption(ui, "All Reports");
        let list_height = (ui.available_height() - 130.).max(120.);
        egui::ScrollArea::vertical().id_salt("reports-view-list").max_height(list_height).auto_shrink([false, false]).show(ui, |ui| {
            crate::layout::table_grid("reports-view-grid").num_columns(3).striped(true).min_col_width(180.).show(ui, |ui| {
                crate::theme::strong(ui, tr("Report Name"));
                crate::theme::strong(ui, tr("Report Scope"));
                crate::theme::strong(ui, tr("Last Run Date"));
                ui.end_row();
                for row in &rows {
                    match row {
                        ReportRow::Group { name, depth } => {
                            ui.label(egui::RichText::new(trs(format!("{}Report Group: {name}", "  ".repeat(*depth)))).family(crate::theme::semibold_family()));
                            ui.label("");
                            ui.label("");
                        }
                        ReportRow::Report { index, depth } => {
                            let r = &reports[*index];
                            let on = selected.as_ref().is_some_and(|(p, n)| *p == r.project && *n == r.name);
                            let hint = if r.builtin.is_empty() { format!("{} (project {})", r.title, r.project) } else { r.title.clone() };
                            let row = crate::file_grid::cell(ui, on, format!("{}{}", "  ".repeat(*depth), r.name)).on_hover_text(told(hint));
                            if row.clicked() {
                                selected = Some((r.project.clone(), r.name.clone()));
                            }
                            // The standard right-click Run > Report... (reports-context-menu.png) for a built-in report.
                            if !r.builtin.is_empty() {
                                row.context_menu(|ui| {
                                    ui.menu_button(tr("Run"), |ui| {
                                        if ui.add(crate::kit::cmd("Report...")).clicked() {
                                            selected = Some((r.project.clone(), r.name.clone()));
                                            run_now = Some(r.clone());
                                            ui.close();
                                        }
                                    });
                                });
                            }
                            ui.label(r.scope.as_str());
                            // SAM does not record when a report last ran.
                            ui.weak("\u{2013}");
                        }
                    }
                    ui.end_row();
                }
            })
.as_grid(ui, "Reports");
        });
        crate::kit::rule(ui);
        let current = selected.as_ref().and_then(|(p, n)| reports.iter().find(|r| &r.project == p && &r.name == n)).cloned();
        let open = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let mut new_group: Option<String> = None;
        if current.is_none() { ui.weak(tr("Select a report to see its details.")); }
        crate::layout::table_grid("reports-view-details").num_columns(2).show(ui, |ui| {
            ui.label(tr("Report Name"));
            ui.label(tr("Report Scope"));
            ui.end_row();
            crate::compat_fields::shown_field(ui, current.as_ref().map_or("", |r| r.name.as_str()), "Report Name", 360.);
            crate::kit::row(ui, |ui| {
                ui.add_enabled_ui(false, |ui| {
                    egui::ComboBox::from_id_salt("reports-view-scope").selected_text(current.as_ref().map_or("", |r| r.scope.as_str())).show_ui(ui, |_| {}).response.accessible_name(tr("Report Scope"));
                });
                // A built-in report runs from here as from the standard Run > Report... (HTML File or Delimited Text File).
                if let Some(r) = current.as_ref().filter(|r| !r.builtin.is_empty()) {
                    if ui.add(crate::kit::cmd("Run Report...")).on_hover_text(tr("Run this report on the open project")).clicked() {
                        run_now = Some(r.clone());
                    }
                }
            });
            ui.end_row();
            ui.label(tr("Report Group"));
            ui.label(tr("Last Run Date"));
            ui.end_row();
            crate::kit::row(ui, |ui| {
                let group = current.as_ref().map_or(String::new(), |r| r.group.clone());
                crate::compat_fields::shown_field(ui, &group, "Report Group", 340.);
                // The standard "..." beside the group; SAM files a report of the open project anew.
                let movable = current.as_ref().is_some_and(|r| Some(&r.project) == open.as_ref());
                ui.menu_button("...", |ui| {
                    let mut groups: Vec<String> = reports.iter().map(|r| r.group.clone()).filter(|g| !g.is_empty()).collect();
                    groups.sort();
                    groups.dedup();
                    if ui.add_enabled(movable, egui::Button::new(sam_domain::reports::UNGROUPED)).clicked() {
                        new_group = Some(String::new());
                        ui.close();
                    }
                    for g in groups {
                        if ui.add_enabled(movable, egui::Button::new(&g)).clicked() {
                            new_group = Some(g);
                            ui.close();
                        }
                    }
                })
.response
.accessible_name(tr("Select Report Group"))
.on_hover_text(tr("Select Report Group"));
            });
            crate::compat_fields::shown_field(ui, "", "Last Run Date", 220.);
            ui.end_row();
        });
        if let (Some(group), Some(r)) = (new_group, current.as_ref()) {
            let result = self.session.as_mut().ok_or_else(|| "No open project".to_owned()).and_then(|s| {
                let mut def = s.report_definitions().get(&r.name).cloned().ok_or("That report no longer exists")?;
                def.group = group;
                s.save_report_definition(&r.name, def, true)
            });
            self.report(result.map(|()| "Report group changed . Commit to keep it.".to_owned()));
        }
        match selected {
            Some(v) => ui.data_mut(|d| {
                d.insert_temp(key, v);
            }),
            None => ui.data_mut(|d| d.remove::<(String, String)>(key)),
        }
        self.run_report_dialog(ui, run_now);
    }

    /// The standard Run Report dialog for a built-in report: Report Output Options (HTML File, Delimited Text File) and the file.
    fn run_report_dialog(&mut self, ui: &mut egui::Ui, open: Option<WorkspaceReport>) {
        let key = egui::Id::new("reports-view-run");
        let mut run: Option<RunReport> = ui.data(|d| d.get_temp::<RunReport>(key));
        if let Some(r) = open {
            run = Some(RunReport { path: self.builtin_report_path(&r.builtin, true), id: r.builtin, name: r.name, html: true });
        }
        let Some(mut draft) = run else { return };
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new(tr("Run Report")).id(egui::Id::new("reports-view-run-window")).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            ui.label(draft.name.as_str());
            ui.add_space(crate::layout::SP_XS);
            ui.label(tr("Report Output Options"));
            let was = draft.html;
            ui.radio_value(&mut draft.html, true, tr("HTML File"));
            ui.radio_value(&mut draft.html, false, tr("Delimited Text File"));
            if was != draft.html {
                let (from, to) = if draft.html { (".csv", ".htm") } else { (".htm", ".csv") };
                if let Some(stem) = draft.path.strip_suffix(from) {
                    draft.path = format!("{stem}{to}");
                }
            }
            ui.label(tr("File name"));
            crate::file_picker::path_box(ui, &mut draft.path, crate::file_picker::Kind::Save, "File name", 360.);
            crate::kit::row(ui, |ui| {
                ok = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "OK"), crate::kit::cmd("OK")).clicked();
                cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
            });
        });
        if ok {
            let result = self.run_builtin_report(&draft);
            let done = result.is_ok();
            self.report(result);
            if done {
                ui.data_mut(|d| d.remove::<RunReport>(key));
                return;
            }
        }
        if cancel {
            ui.data_mut(|d| d.remove::<RunReport>(key));
        } else {
            ui.data_mut(|d| d.insert_temp(key, draft));
        }
    }
}

/// The Tracking Gantt: one bar per project (a thinner one for an EPS node, over its projects' span) under the month
/// timescale.
fn gantt(ui: &mut egui::Ui, rows: &[TrackRow], range: (chrono::NaiveDate, chrono::NaiveDate), height: f32) {
    let width = ui.available_width().max(200.);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height.max(HEADER + ROW * rows.len() as f32)), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let days = (range.1 - range.0).num_days().max(1) as f32;
    let x = |d: chrono::NaiveDate| rect.left() + (d - range.0).num_days() as f32 / days * rect.width();
    timescale(&painter, rect, range, &x);
    for (i, r) in rows.iter().enumerate() {
        let Some((a, b)) = r.span else { continue };
        let top = rect.top() + HEADER + ROW * i as f32;
        let (y0, y1) = if r.group { (top + 7., top + 12.) } else { (top + 4., top + 16.) };
        let bar = egui::Rect::from_min_max(egui::pos2(x(a), y0), egui::pos2(x(b.succ_opt().unwrap_or(b)).max(x(a) + 2.), y1));
        painter.rect_filled(bar, 1., if r.group { crate::theme::INK } else { crate::theme::BLUE });
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Project Gantt chart")));
}

/// The Tracking Profile: the month timescale over the standard value axis. SAM's projects carry no summarized period values
/// into the workspace list, so the profile is empty, as the standard behaviour draws it for projects never summarized.
fn profile(ui: &mut egui::Ui, range: (chrono::NaiveDate, chrono::NaiveDate), height: f32) {
    let width = ui.available_width().max(200.);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let axis = 70.;
    let chart = egui::Rect::from_min_max(egui::pos2(rect.left() + axis, rect.top()), rect.max);
    let days = (range.1 - range.0).num_days().max(1) as f32;
    let x = |d: chrono::NaiveDate| chart.left() + (d - range.0).num_days() as f32 / days * chart.width();
    let base = rect.bottom() - 6.;
    painter.line_segment([egui::pos2(chart.left(), rect.top() + HEADER), egui::pos2(chart.left(), base)], egui::Stroke::new(1., crate::theme::SECONDARY));
    painter.text(egui::pos2(chart.left() - 6., base), egui::Align2::RIGHT_BOTTOM, "$0.00", crate::theme::font(crate::theme::CHART), crate::theme::INK);
    timescale(&painter, chart, range, &x);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Profile")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(project: &str, name: &str, group: &str) -> WorkspaceReport {
        WorkspaceReport { project: project.into(), name: name.into(), title: name.into(), group: group.into(), ..WorkspaceReport::default() }
    }

    #[test]
    fn tryout_opens_on_the_schedule_branch_before_resources() {
        let reports = [
            report("P", "Rates", "Project Office / Resources"),
            report("P", "Dates", "Project Office / Open Projects / Schedule"),
            report("P", "Labor", "Project Office / Open Projects / Cost"),
            report("P", "Access", "Project Office / Administration"),
        ];
        let indices: Vec<_> = ordered_report_rows(&reports, true).into_iter().filter_map(|row| match row {
            ReportRow::Report { index, .. } => Some(index),
            _ => None,
        }).collect();
        assert_eq!(indices, [1, 2, 0, 3]);
    }

    #[test]
    fn reports_list_under_their_groups_with_ungrouped_last() {
        let reports = vec![report("P2", "Weekly", "Site / Daily"), report("P1", "Costs", ""), report("P1", "Look-ahead", "Site")];
        let rows = report_rows(&reports);
        assert_eq!(
            rows,
            vec![
                ReportRow::Group { name: "Site".into(), depth: 0 },
                ReportRow::Report { index: 2, depth: 1 },
                ReportRow::Group { name: "Daily".into(), depth: 1 },
                ReportRow::Report { index: 0, depth: 2 },
                ReportRow::Group { name: "Ungrouped".into(), depth: 0 },
                ReportRow::Report { index: 1, depth: 1 },
            ]
);
        assert!(report_rows(&[]).is_empty());
    }

    fn row(id: &str, depth: usize, group: bool, start: &str, finish: &str) -> crate::gantt::Row {
        crate::gantt::Row {
            estimates: Default::default(),
            id: id.into(),
            name: id.into(),
            duration: String::new(),
            start: start.into(),
            finish: finish.into(),
            group,
            depth,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: crate::gantt::FloatValue::Hidden,
        }
    }

    #[test]
    fn a_node_shows_its_projects_and_spans_them() {
        let items = vec![
            row("SAM", 0, true, "", ""),
            row("EAST", 1, true, "", ""),
            row("P1", 2, false, "2027-01-18 08:00", "2027-03-05 17:00"),
            row("P2", 2, false, "2027-02-01 08:00", "2027-06-30 17:00"),
            row("WEST", 1, true, "", ""),
            row("P3", 2, false, "2026-11-02 08:00", "2026-12-18 17:00"),
        ];
        let east = subtree(&items, "EAST");
        assert_eq!(east.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["EAST", "P1", "P2"]);
        let d = |y, m, dd| chrono::NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(east[0].span, Some((d(2027, 1, 18), d(2027, 6, 30))), "the node spans its projects");
        assert_eq!(subtree(&items, "SAM").len(), 6);
        assert!(subtree(&items, "NONE").is_empty());
        assert_eq!(month_range(&east, d(2026, 11, 23)), (d(2027, 1, 1), d(2027, 7, 1)));
        let empty = subtree(&items[..1], "SAM");
        assert_eq!(month_range(&empty, d(2026, 11, 23)), (d(2026, 11, 1), d(2027, 8, 1)), "no dates: this month and the next eight");
    }
}
