use crate::lang::{told, tr};
use crate::app::App;
use sam_domain::{assignments::ResourceAssignment, costs, planner_profiles::{CodeName, Column, Layout, ProjectCreation, View}};
use std::{cmp::Ordering, collections::{BTreeMap, BTreeSet}};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Row {
    pub id: String,
    pub fields: BTreeMap<Column, String>,
    pub heading: Option<String>,
    pub group_path: Vec<String>,
    pub(crate) creation: ProjectCreation,
    pub(crate) eps_id: Option<String>,
    pub(crate) eps_name: Option<String>,
}

/// Project status, responsible manager and scheduled dates shown in the Projects window.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ProjectExtra {
    pub status: String,
    pub manager: String,
    pub start: String,
    pub finish: String,
    /// "Checked Out" or "Checked In" (the standard Check Out Status; the app fills it from the workspace's project lock).
    pub checkout: String,
    /// Project Leveling Priority, a number from 1 to 100.
    pub priority: String,
    /// The number of activities in the project.
    pub total_activities: String,
    /// Project code type name -> the value assigned to this project.
    pub codes: BTreeMap<String, String>,
}

impl ProjectExtra {
    /// From a project's document and its displayed calculation. The manager is the project's OBS element, named
    /// from the OBS directory when it is known.
    pub(crate) fn of(session: &sam_commands::Session, obs: Option<&sam_domain::obs::Directory>) -> Self {
        let doc = session.document();
        let record = sam_domain::project_record::effective(doc);
        let manager = record.responsible_managers.get("project").map(|id| manager_label(id, obs)).unwrap_or_default();
        let start = scheduled_start(session);
        Self {
            status: record.status.label().into(), manager, start, finish: session.scheduled_finish().unwrap_or_default().to_owned(),
            checkout: "Checked In".into(), priority: record.leveling_priority.to_string(), total_activities: doc.input.activities.len().to_string(),
            codes: project_codes(doc),
        }
    }

    /// Every project column this record holds, for a project row.
    pub(crate) fn columns(&self) -> Vec<(Column, String)> {
        let mut columns = vec![
            (Column::Status, self.status.clone()), (Column::Manager, self.manager.clone()),
            (Column::Start, self.start.clone()), (Column::Finish, self.finish.clone()),
            (Column::CheckoutStatus, self.checkout.clone()), (Column::LevelingPriority, self.priority.clone()),
            (Column::TotalActivities, self.total_activities.clone()),
        ];
        columns.extend(self.codes.iter().map(|(name, value)| (Column::Code(CodeName::new(name)), value.clone())));
        columns
    }
}

/// The project code types of a project's document (name, in the codes dialog's order) and the value each assigned to
/// the project itself (the standard project codes; a code type of another subject is not one).
pub(crate) fn project_code_types(doc: &sam_domain::workspace::ProjectDocument) -> Vec<String> {
    let codes = sam_domain::structure_codes::Codes::read(doc).unwrap_or_default();
    codes.types.iter().filter(|t| t.subject == sam_domain::structure_codes::Subject::Project)
.map(|t| if t.name.is_empty() { t.id.clone() } else { t.name.clone() }).collect()
}

fn project_codes(doc: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, String> {
    use sam_domain::structure_codes::{Codes, Subject};
    let codes = Codes::read(doc).unwrap_or_default();
    codes.assignments.iter().filter(|a| a.subject == Subject::Project && a.subject_id == doc.input.project.id).filter_map(|a| {
        let kind = codes.code_type(Subject::Project, &a.code_id)?;
        Some((if kind.name.is_empty() { kind.id.clone() } else { kind.name.clone() }, a.value_id.clone()))
    }).collect()
}

/// "Capture Division North"); the ID when the node is not in the directory.
pub(crate) fn manager_name(id: &str, obs: Option<&sam_domain::obs::Directory>) -> String {
    obs.and_then(|d| d.nodes.get(id)).map_or_else(|| id.to_owned(), |node| node.name.clone())
}

/// "Name (ID)" of an OBS element when the directory knows it, else the ID.
pub(crate) fn manager_label(id: &str, obs: Option<&sam_domain::obs::Directory>) -> String {
    obs.and_then(|d| d.nodes.get(id)).map_or_else(|| id.to_owned(), |node| format!("{} ({id})", node.name))
}

/// Earliest start of the displayed calculation: the activity's own actual start first, else the early start, which a Schedule puts on
/// the data date once an activity has started.
fn scheduled_start(session: &sam_commands::Session) -> String {
    let Some(calc) = session.state().display_calculation() else { return String::new() };
    let actual: BTreeMap<&str, &String> = session.document().input.activities.iter().filter_map(|a| Some((a.id.as_str(), a.actual_start.as_ref()?))).collect();
    calc.activities.iter().filter_map(|a| {
        actual.get(a.key.activity.as_str()).copied().filter(|v| !v.is_empty())
.or_else(|| a.values.get("early_start_date")).or_else(|| a.values.get("act_start_date")).filter(|v| !v.is_empty()).cloned()
    }).min().unwrap_or_default()
}

impl Row {
    fn data(id: String, fields: impl IntoIterator<Item = (Column, String)>) -> Self {
        Self { id, fields: fields.into_iter().collect(), ..Self::default() }
    }

    pub fn field(&self, column: Column) -> &str {
        self.fields.get(&column).map_or("", String::as_str)
    }
}

pub(crate) fn catalog_rows(catalog: sam_commands::lan::ProjectCatalog) -> Vec<Row> {
    use Column::*;
    let nodes: BTreeMap<_, _> = catalog.eps_nodes.into_iter()
.map(|node| ((node.id.source_namespace, node.id.source_id), node.name)).collect();
    catalog.projects.into_iter().map(|project| {
        let dates = project.dates;
        let membership = project.eps.and_then(|id| {
            let name = nodes.get(&(id.source_namespace.clone(), id.source_id.clone()))?;
            Some((format!("{} / {}", id.source_namespace, crate::eps_ui::eps_label(name, &id.source_id)), id.source_id, name.clone()))
        });
        let (eps, eps_id, eps_name) = membership.map_or_else(
            || (String::new(), None, None),
            |(display, id, name)| (display, Some(id), Some(name)),
);
        let mut row = Row::data(project.id.clone(), [
            (Id, project.id), (Name, project.name), (Eps, eps),
            (PlannedStart, dates.as_ref().map(|dates| dates.planned_start.clone()).unwrap_or_default()),
            (DataDate, dates.as_ref().map(|dates| dates.data_date.clone()).unwrap_or_default()),
            (MustFinishBy, dates.and_then(|dates| dates.must_finish_by).unwrap_or_default()),
        ]);
        row.creation = project.creation.unwrap_or_default();
        if project.created_utc { row.creation.date_added = row.creation.date_added.map(|at| at.and_utc().with_timezone(&chrono::Local).naive_local()); }
        if let Some(status) = project.status { row.fields.insert(Status, status); }
        if let Some(manager) = project.manager { row.fields.insert(Manager, manager); }
        row.eps_id = eps_id;
        row.eps_name = eps_name;
        row
    }).collect()
}

/// A column's caption in a planner window and its print: The standard Projects window names its first two columns Project ID
/// and Project Name, else the column's own label.
pub(crate) fn caption(view: View, column: Column) -> &'static str {
    match (view, column) {
        (View::Projects, Column::Id) => "Project ID",
        (View::Projects, Column::Name) => "Project Name",
        _ => column.label(),
    }
}

pub(crate) fn rows(app: &App, view: View) -> (Vec<Row>, usize) {
    use Column::*;
    // An imported project's rows come from the resources and assignments its file holds (resource_copy::view_document).
    let shown = app.session.as_ref().map(|session| sam_commands::resource_copy::view_document(session.document()));
    let doc = shown.as_ref().map(|d| d.as_ref());
    let mut unavailable = 0;
    let rows = match view {
        View::Projects => {
            if !app.lan.target().0.is_empty() {
                let mut shared = app.planner_profiles.shared_projects.clone().unwrap_or_default();
                if let Some(doc) = doc && let Some(row) = shared.iter_mut().find(|row| row.id == doc.input.project.id) {
                    row.fields.insert(Name, doc.name.clone());
                    row.fields.insert(PlannedStart, doc.input.project.planned_start.clone());
                    row.fields.insert(DataDate, doc.input.project.data_date.clone());
                    row.fields.insert(MustFinishBy, doc.input.project.must_finish_by.clone().unwrap_or_default());
                    if let Some(session) = app.session.as_ref() {
                        let extra = ProjectExtra::of(session, None);
                        for (column, value) in extra.columns() {
                            row.fields.insert(column, value);
                        }
                    }
                }
                shared
            } else {
                app.projects.items.iter().filter(|row| !row.group).map(|row| {
                    let project = doc.filter(|doc| doc.input.project.id == row.id).map(|doc| &doc.input.project)
.or_else(|| app.planner_project_fields.get(&row.id));
                    let membership = app.planner_eps.placements.get(&row.id)
.and_then(|id| Some((id, app.planner_eps.nodes.get(id)?)));
                    // A project in no EPS of its own sits under the root EPS, as the standard Projects window shows it
                    let eps = membership.map_or_else(
                        || format!("{} ({})", sam_domain::eps::ROOT_NAME, sam_domain::eps::ROOT_ID),
                        |(id, node)| crate::eps_ui::eps_label(&node.name, id),
);
                    let mut entry = Row::data(row.id.clone(), [
                        (Id, row.id.clone()), (Name, row.name.clone()), (Eps, eps),
                        (PlannedStart, project.map_or_else(|| row.start.clone(), |p| p.planned_start.clone())),
                        (DataDate, project.map_or_else(String::new, |p| p.data_date.clone())),
                        (MustFinishBy, project.and_then(|p| p.must_finish_by.clone()).unwrap_or_default()),
                    ]);
                    entry.creation = app.planner_project_creation.get(&row.id).cloned().unwrap_or_default();
                    if let Some(extra) = app.planner_project_extra.get(&row.id) {
                        for (column, value) in extra.columns() {
                            entry.fields.insert(column, value);
                        }
                    }
                    if let Some((id, node)) = membership {
                        entry.eps_id = Some(id.clone());
                        entry.eps_name = Some(node.name.clone());
                    }
                    entry
                }).collect()
            }
        }
        View::Wbs => {
            // WBS dates are the span of the activities below each element, as the Activities window's WBS bands show.
            let gantt = app.session.as_ref().map(|session| crate::gantt::from_state(session.state()));
            let spans: BTreeMap<&str, (&str, &str)> = gantt.iter().flat_map(|rows| rows.items.iter())
.filter(|row| row.group).map(|row| (row.id.as_str(), (row.start.as_str(), row.finish.as_str()))).collect();
            let managers = doc.map(sam_domain::project_record::effective).map(|record| record.responsible_managers).unwrap_or_default();
            let weights = doc.and_then(|doc| sam_domain::top_down::read(doc).ok()).map(|store| store.wbs_weights).unwrap_or_default();
            doc.into_iter().flat_map(|doc| {
                doc.input.wbs.iter().map(|row| {
                    let (start, finish) = spans.get(row.id.as_str()).copied().unwrap_or_default();
                    Row::data(row.id.clone(), [
                        (Id, row.id.clone()), (Name, doc.wbs_names.get(&row.id).cloned().unwrap_or_default()),
                        (Parent, row.parent.clone().unwrap_or_default()),
                        (Manager, managers.get(&format!("wbs:{}", row.id)).cloned().unwrap_or_default()),
                        (Start, start.to_owned()), (Finish, finish.to_owned()),
                        (EstWeight, weights.get(&row.id).cloned().unwrap_or_else(|| sam_domain::top_down::DEFAULT_WEIGHT.to_owned())),
                    ])
                }).collect::<Vec<_>>()
            }).collect()
        }
        View::Assignments => {
            let mut rows = Vec::new();
            // An assignment shows its activity's dates (SAM's choice: assignment lag is not offset here; unverified).
            let gantt = app.session.as_ref().map(|session| crate::gantt::from_state(session.state()));
            let dates: BTreeMap<&str, (&str, &str)> = gantt.iter().flat_map(|rows| rows.items.iter())
.filter(|row| !row.group).map(|row| (row.id.as_str(), (row.start.as_str(), row.finish.as_str()))).collect();
            if let Some(doc) = doc {
                let details = sam_domain::resource_details::read(doc).unwrap_or_default();
                for activity in &doc.input.activities {
                    let (start, finish) = dates.get(activity.id.as_str()).copied().unwrap_or_default();
                    for value in &activity.resources {
                        match ResourceAssignment::read(value) {
                            Ok(row) => rows.push(Row::data(activity.id.clone(), [
                                (Activity, activity.id.clone()),
                                (ActivityName, doc.activity_names.get(&activity.id).cloned().unwrap_or_default()),
                                (ResourceName, doc.resource_directory.iter().find(|r| r.id == row.resource_id).map(|r| r.name.clone()).unwrap_or_default()),
                                (Role, details.iter().find_map(|r| match r {
                                    sam_domain::resource_details::Record::RoleAssignment { activity_id, resource_id, role_id, .. }
                                        if *activity_id == activity.id && *resource_id == row.resource_id => Some(role_id.clone()),
                                    _ => None,
                                }).unwrap_or_default()),
                                (Resource, row.resource_id),
                                (Start, start.to_owned()), (Finish, finish.to_owned()),
                                (PlannedUnits, row.planned_units_hours), (RemainingUnits, row.remaining_units_hours),
                                (ActualUnits, row.actual_units_hours.unwrap_or_default()),
                                (Wbs, activity.wbs.clone()),
                            ])),
                            _ => unavailable += 1,
                        }
                    }
                }
            }
            rows
        }
    };
    (rows, unavailable)
}

fn compare(a: &Row, b: &Row, column: Column) -> Ordering {
    let (a, b) = (a.field(column), b.field(column));
    if column.is_number() {
        return match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            (Ok(x), Ok(y)) => x.total_cmp(&y),
            // A blank value sorts before any number.
            _ => a.cmp(b),
        };
    }
    if column.is_units()
        && let Ok(difference) = costs::difference(a, b)
    {
        return match difference.as_str() {
            "0" => Ordering::Equal, n if n.starts_with('-') => Ordering::Less, _ => Ordering::Greater,
        };
    }
    a.cmp(b)
}

fn heading(title: String, rows: &[Row], totals: bool) -> Row {
    let mut fields = BTreeMap::new();
    if totals {
        for column in [Column::PlannedUnits, Column::ActualUnits, Column::RemainingUnits] {
            let mut values = rows.iter().filter_map(|row| row.fields.get(&column));
            if let Some(first) = values.next() {
                let sum = values.try_fold(first.clone(), |total, value| costs::sum(&total, value));
                fields.insert(column, sum.unwrap_or_else(|_| "Unavailable".into()));
            }
        }
    }
    let title = if totals { format!("{title} · {}", rows.len()) } else { title };
    Row { fields, heading: Some(title), ..Row::default() }
}

fn append_groups(ordered: &mut Vec<Row>, rows: Vec<Row>, groups: &[Column], path: &[String], layout: &Layout) {
    let Some((&column, rest)) = groups.split_first() else {
        ordered.extend(rows.into_iter().map(|mut row| {
            row.group_path = path.to_vec();
            row
        }));
        return;
    };
    let mut bands = BTreeMap::<String, Vec<Row>>::new();
    for row in rows {
        bands.entry(row.field(column).into()).or_default().push(row);
    }
    let mut bands: Vec<_> = bands.into_iter().collect();
    if column.is_number() {
        bands.sort_by(|(a, _), (b, _)| match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            (Ok(x), Ok(y)) => x.total_cmp(&y),
            _ => a.cmp(b),
        });
    }
    for (name, rows) in bands {
        let mut group_path = path.to_vec();
        group_path.push(name.clone());
        let mut band = heading(if name.is_empty() { "(Blank)".into() } else { name }, &rows, layout.group_totals);
        if layout.columns.contains(&Column::ProjectCount) {
            band.fields.insert(Column::ProjectCount, rows.len().to_string());
        }
        band.group_path.clone_from(&group_path);
        ordered.push(band);
        append_groups(ordered, rows, rest, &group_path, layout);
    }
}

pub(crate) fn arrange(mut rows: Vec<Row>, layout: &Layout) -> Vec<Row> {
    if !layout.filter.is_empty() {
        let filter = layout.filter.to_lowercase();
        rows.retain(|row| match layout.filter_column {
            Some(column) => row.field(column).to_lowercase().contains(&filter),
            None => row.fields.values().any(|word| word.to_lowercase().contains(&filter)),
        });
    }
    if let Some(filter) = layout.active_project_filter.as_ref().and_then(|name| layout.project_filters.get(name)) {
        rows.retain(|row| filter.matches(&row.creation, row.eps_id.as_deref(), row.eps_name.as_deref()));
    }
    let keys: Vec<_> = layout.sort_keys().collect();
    if !keys.is_empty() {
        // A stable sort on every key in order: the first key decides, later keys break its ties.
        rows.sort_by(|a, b| keys.iter().map(|key| if key.descending { compare(b, a, key.column) } else { compare(a, b, key.column) })
.find(|order| *order != Ordering::Equal).unwrap_or(Ordering::Equal));
    }
    let mut ordered = Vec::new();
    if layout.grand_totals {
        ordered.push(heading("Grand total".into(), &rows, true));
    }
    let groups: Vec<_> = layout.groups().collect();
    append_groups(&mut ordered, rows, &groups, &[], layout);
    ordered
}

/// The key in-cell editing knows a data row by: the row ID, or activity and resource for an assignment.
pub(crate) fn cell_key(row: &Row, key: View) -> String {
    if key == View::Assignments {
        crate::table_cells::assignment_key(row.field(Column::Activity), row.field(Column::Resource))
    } else {
        row.id.clone()
    }
}

/// layout's columns): the window's rows (`App.projects`, for each row's bar dates and the Summary bar spans), the
/// Projects chart's settings, and the time range the chart spans.
pub(crate) struct ChartColumn<'a> {
    pub rows: &'a crate::gantt::Rows,
    pub gantt: sam_domain::layouts::GanttSettings,
    pub first: chrono::NaiveDateTime,
    pub days: f32,
    pub width: f32,
}

impl ChartColumn<'_> {
    /// The chart for a saved Projects layout: the Projects chart's bars, options and time scale over `rows`.
    pub(crate) fn of<'a>(rows: &'a crate::gantt::Rows, chart: &sam_domain::projects_chart::ProjectsChart, width: f32) -> Option<ChartColumn<'a>> {
        let date = |s: &str| crate::date_picker::read_stored(s).map(|(d, t)| d.and_time(t.unwrap_or_default()));
        let first = rows.items.iter().filter_map(|r| date(&r.start)).min().or_else(|| date(&rows.data_date));
        let last = rows.items.iter().filter_map(|r| date(&r.finish)).max().or(first);
        let gantt = chart.gantt();
        let (first, days) = crate::gantt_bars::chart_range(first, last, &gantt.timescale, gantt.zoom_factor(), &rows.data_date);
        // The standard weekly density, as the Activities chart.
        let (first, days) = crate::gantt_bars::compat_range(first, days, &gantt.timescale, width - 24., gantt.zoom_factor());
        Some(ChartColumn { rows, gantt, first: first?, days, width })
    }

    fn x(&self, s: &str) -> Option<f32> {
        crate::date_picker::read_stored(s)
.map(|(d, t)| d.and_time(t.unwrap_or_default()))
.map(|at| crate::gantt_bars::x_of(self.first, self.days, 0., self.width, at))
    }

    /// The header cell: The standard two-row time scale (months over weeks), a line between the rows and between cells, each
    /// tiers on one line).
    fn header(&self, ui: &mut eframe::egui::Ui) -> f32 {
        use eframe::egui;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(self.width, 36.), egui::Sense::hover());
        let chart_left = rect.left();
        let painter = ui.painter_at(rect);
        let font = crate::gantt::timescale_font(false);
        let measure = |s: &str, _: bool| painter.layout_no_wrap(s.to_owned(), font.clone(), crate::theme::INK).size().x;
        let ticks = crate::gantt_bars::ticks_with(self.first, self.days, self.width - 24., &self.gantt.timescale, &measure, &self.rows.tick_sources);
        // The pair this header drew, for View > Time Scale.
        crate::gantt_bars::keep_drawn_pair(ui.ctx(), self.first, self.days, self.width - 24., &self.gantt.timescale, &measure);
        let x = |t: &crate::gantt_bars::Tick| rect.left() + 12. + t.at_minutes as f32 / (1440. * self.days) * (self.width - 24.);
        let split = rect.center().y;
        let line = egui::Stroke::new(1., crate::theme::BORDER);
        painter.line_segment([egui::pos2(rect.left(), split), egui::pos2(rect.right(), split)], line);
        for (i, t) in ticks.iter().enumerate() {
            let top = if t.major.is_empty() && i > 0 { split } else { rect.top() };
            painter.line_segment([egui::pos2(x(t), top), egui::pos2(x(t), rect.bottom())], line);
            for (major, text, mid) in [(true, &t.major, (rect.top() + split) / 2.), (false, &t.minor, (split + rect.bottom()) / 2.)] {
                if text.is_empty() {
                    continue;
                }
                let end = ticks[i + 1..].iter().find(|n| !major || !n.major.is_empty()).map_or(rect.right(), x);
                let w = measure(text, major);
                let left = if end - x(t) > w + 6. { x(t) + (end - x(t) - w) / 2. } else { x(t) + 3. };
                painter.text(egui::pos2(left, mid), egui::Align2::LEFT_CENTER, text, font.clone(), crate::theme::INK);
            }
        }
        chart_left
    }

    /// One row's cell: the Projects chart's bars of the window row with this ID (none for a heading).
    fn cell(&self, ui: &mut eframe::egui::Ui, id: Option<&str>) -> eframe::egui::Response {
        use eframe::egui;
        let (rect, response) = ui.allocate_exact_size(egui::vec2(self.width, 20.), egui::Sense::click());
        let Some(row) = id.and_then(|id| self.rows.items.iter().find(|r| r.id == id)) else { return response };
        let bars = ui.painter_at(rect);
        for shape in crate::gantt_bars::plan_row(row, self.rows, &self.gantt, &|s| self.x(s)) {
            crate::gantt::paint_shape(&bars, rect, &shape, &self.gantt.options);
        }
        response
    }
}

/// The standard Resource Assignments window keeps a time-phased spreadsheet beside its table (its "Display" pane: Remaining
/// read only, from the same calculation as the Resource Usage Spreadsheet (`sam_commands::usage_grid::report`).
pub(crate) struct UsageColumn<'a> {
    pub grid: &'a sam_domain::usage_grid::UsageGrid,
    /// The grid row of each assignment, by (activity, resource).
    index: BTreeMap<(&'a str, &'a str), usize>,
    /// The periods shown (the first ones from the Data Date window) and each cell's width.
    shown: usize,
    cell: f32,
}

/// The usage grid the Resource Assignments window's Display pane shows, from the usage spreadsheet's calculation
/// (`sam_commands::usage_grid::report`, weekly periods), kept in egui memory and rebuilt only when the window's rows or
/// the Data Date change. None when SAM cannot calculate the project's usage (a shared project, a retained file's
/// assignments): the table shows alone.
pub(crate) fn usage_grid(ui: &eframe::egui::Ui, app: &App, rows: &[Row]) -> Option<std::sync::Arc<sam_domain::usage_grid::UsageGrid>> {
    use std::hash::{Hash, Hasher};
    let session = app.session.as_ref()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{rows:?}").hash(&mut hasher);
    session.document().input.project.data_date.hash(&mut hasher);
    session.document().input.project.id.hash(&mut hasher);
    let fingerprint = hasher.finish();
    let key = eframe::egui::Id::new("gapsk-assignment-usage-grid");
    type Cached = (u64, Option<std::sync::Arc<sam_domain::usage_grid::UsageGrid>>);
    if let Some((seen, grid)) = ui.data(|m| m.get_temp::<Cached>(key)) && seen == fingerprint {
        return grid;
    }
    let request = sam_domain::usage_grid::Request::new(sam_domain::usage_grid::Timescale::Week);
    let grid = sam_commands::usage_grid::report(session.document(), &request).ok().map(std::sync::Arc::new);
    ui.data_mut(|m| m.insert_temp::<Cached>(key, (fingerprint, grid.clone())));
    grid
}

impl<'a> UsageColumn<'a> {
    pub(crate) fn of(grid: &'a sam_domain::usage_grid::UsageGrid, width: f32) -> Self {
        let cell = 56.;
        let shown = ((width / cell).floor() as usize).clamp(1, 60).min(grid.buckets.len().max(1));
        let index = grid.rows.iter().enumerate()
.filter_map(|(i, r)| r.activity_id.as_deref().map(|a| ((a, r.resource_id.as_str()), i)))
.collect();
        Self { grid, index, shown, cell }
    }

    /// Exact hours ("3" or "7/3") in the user's Units Format; blank when none.
    fn units(text: &str) -> String {
        let hours = match text.split_once('/') {
            Some((n, d)) => n.trim().parse::<f64>().ok().zip(d.trim().parse::<f64>().ok()).filter(|(_, d)| *d != 0.).map(|(n, d)| n / d),
            None => text.trim().parse::<f64>().ok(),
        };
        match hours {
            Some(h) if h.abs() > f64::EPSILON => {
                let decimal = format!("{h:.4}");
                crate::rate_display::units(decimal.trim_end_matches('0').trim_end_matches('.'))
            }
            _ => String::new(),
        }
    }

    /// The header cell: "Remaining Units" over the periods' labels.
    fn header(&self, ui: &mut eframe::egui::Ui) {
        use eframe::egui;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(self.cell * self.shown as f32, 20.), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        for (i, bucket) in self.grid.buckets.iter().take(self.shown).enumerate() {
            let left = rect.left() + self.cell * i as f32;
            painter.line_segment([egui::pos2(left, rect.top()), egui::pos2(left, rect.bottom())], egui::Stroke::new(1., crate::theme::GRID_LINE));
            painter.text(egui::pos2(left + 3., rect.center().y), egui::Align2::LEFT_CENTER, &bucket.label, crate::theme::font(crate::theme::CHART), crate::theme::INK);
        }
        ui.interact(rect, ui.id().with("usage-header"), egui::Sense::hover())
.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tr("Remaining Units")));
    }

    /// One assignment row's cells (blank for a heading row).
    fn cell(&self, ui: &mut eframe::egui::Ui, assignment: Option<(&str, &str)>) {
        use eframe::egui;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(self.cell * self.shown as f32, 20.), egui::Sense::hover());
        let Some(row) = assignment.and_then(|key| self.index.get(&key)).map(|i| &self.grid.rows[*i]) else { return };
        let painter = ui.painter_at(rect);
        for (i, value) in row.remaining_units_hours.iter().take(self.shown).enumerate() {
            let text = Self::units(value);
            if text.is_empty() {
                continue;
            }
            let right = rect.left() + self.cell * (i + 1) as f32 - 3.;
            painter.text(egui::pos2(right, rect.center().y), egui::Align2::RIGHT_CENTER, text, crate::theme::font(crate::theme::CHART), crate::theme::INK);
        }
    }
}

pub(crate) fn show(ui: &mut eframe::egui::Ui, rows: &[Row], layout: &Layout, selected: &str, key: View,
    cells: Option<(&mut crate::cell_edit::Grid, crate::cell_edit::Table)>)
    -> Option<(String, bool)>
{
    show_with_chart(ui, rows, layout, selected, key, cells, None)
}

/// `show` with the Resource Assignments window's time-phased spreadsheet as the table's last column.
pub(crate) fn show_with_usage(ui: &mut eframe::egui::Ui, rows: &[Row], layout: &Layout, selected: &str, key: View,
    cells: Option<(&mut crate::cell_edit::Grid, crate::cell_edit::Table)>, usage: Option<&UsageColumn<'_>>)
    -> Option<(String, bool)>
{
    show_inner(ui, rows, layout, selected, key, cells, None, usage)
}

/// `show` with the Projects chart as the table's last column.
pub(crate) fn show_with_chart(ui: &mut eframe::egui::Ui, rows: &[Row], layout: &Layout, selected: &str, key: View,
    cells: Option<(&mut crate::cell_edit::Grid, crate::cell_edit::Table)>, chart: Option<&ChartColumn<'_>>)
    -> Option<(String, bool)>
{
    show_inner(ui, rows, layout, selected, key, cells, chart, None)
}

#[allow(clippy::too_many_arguments)]
fn show_inner(ui: &mut eframe::egui::Ui, rows: &[Row], layout: &Layout, selected: &str, key: View,
    mut cells: Option<(&mut crate::cell_edit::Grid, crate::cell_edit::Table)>, chart: Option<&ChartColumn<'_>>,
    usage: Option<&UsageColumn<'_>>)
    -> Option<(String, bool)>
{
    use eframe::egui;
    let mut chosen = None;
    let title_column = title_column(&layout.columns);
    let collapse_id = ui.id().with(("planner-collapsed-groups", key, layout.groups().collect::<Vec<_>>()));
    let mut collapsed: BTreeSet<Vec<String>> = ui.data_mut(|data| data.get_temp(collapse_id).unwrap_or_default());
    // View > Expand All / Collapse All / Collapse To reach this table through the request they leave (`request_fold`).
    if let Some((view, level)) = ui.data(|data| data.get_temp::<(View, usize)>(fold_request_id())) {
        if view == key {
            ui.data_mut(|data| data.remove_temp::<(View, usize)>(fold_request_id()));
            collapsed = if level == 0 {
                BTreeSet::new()
            } else {
                rows.iter().filter(|r| r.heading.is_some() && r.group_path.len() >= level).map(|r| r.group_path.clone()).collect()
            };
        }
    }
    // In-cell editing (cell_edit.rs): the data rows and the layout's columns.
    if let Some((grid, table)) = cells.as_mut() {
        let keys = rows.iter().filter(|r| r.heading.is_none() && !hidden_by_group(r, &collapsed)).map(|r| cell_key(r, key)).collect();
        let columns = layout.columns.iter().map(|c| crate::cell_edit::Column::Planner(*c)).collect();
        grid.on_table(*table, keys, columns, ui.ctx().cumulative_pass_nr());
    }
    // Right-click on blank grid (below the rows) or in the chart's blank part: a widget under the table, so the rows' own
    // widgets, drawn after it, take their clicks first.
    let blank = ui.interact(ui.available_rect_before_wrap(), ui.id().with(("planner-blank", key.label())), egui::Sense::click());
    let mut chart_left = None;
    let selected_exists = rows.iter().any(|r| r.heading.is_none() && r.id == selected);
    // The Projects window's other selected rows (Ctrl / Shift click, Select All; r8 look).
    let multi_selected: BTreeSet<String> = ui.data(|d| d.get_temp(selected_rows_id())).unwrap_or_default();
    // The Projects window's own Table, Font and Row: Show Icons (on by
    // default as expected) and the rows' font size, style and colour.
    let projects_look: Option<sam_domain::layouts::TableLook> =
        if key == View::Projects { ui.data(|d| d.get_temp(crate::table_style::planner_projects_look_id())) } else { None };
    let projects_icons = key == View::Projects && projects_look.as_ref().is_none_or(|t| t.show_icons);
    let styled = |words: String| -> egui::WidgetText {
        match &projects_look {
            Some(look) => crate::table_style::text(look, &words).into(),
            None => words.into(),
        }
    };
    eframe::egui::ScrollArea::both().show(ui, |ui| {
        // Columns keep a clear gap (Project Name no longer runs into the number beside it).
        let grid = crate::layout::table_grid(("planner-table", key.label())).striped(true).show(ui, |ui| {
            for column in &layout.columns {
                crate::theme::strong(ui, caption(key, *column));
            }
            if let Some(chart) = chart { chart_left = Some(chart.header(ui)); }
            if let Some(usage) = usage { usage.header(ui); }
            ui.end_row();
            for row in rows {
                if hidden_by_group(row, &collapsed) { continue; }
                let row_key = cell_key(row, key);
                // The selected row is filled edge to edge, under every cell of its row (r13-uiwalk2).
                let fill = crate::file_grid::RowFill::begin(ui);
                for (index, column) in layout.columns.iter().enumerate() {
                    if row.heading.is_none()
                        && let Some((grid, table)) = cells.as_mut()
                    {
                        let (grid, table) = (&mut **grid, *table);
                        if grid.editing_at(table, &row_key, index) {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(150., 24.), egui::Sense::hover());
                            crate::cell_edit::editor(ui, grid, rect, column.label());
                            continue;
                        }
                        let indent = "  ".repeat(row.group_path.len());
                        let response = if index == title_column && key == View::Projects && projects_icons {
                            // The standard project icon leads the row while the window shows icons.
                            crate::kit::row(ui, |ui| {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::hover());
                                crate::icons::paint(ui.painter(), rect, crate::icons::IconId::RowProject, true);
                                fill.cell(ui, row.id == selected || multi_selected.contains(&row.id), styled(format!("{indent}{}", said(row, *column))))
                            }).inner
                        } else if index == title_column {
                            fill.cell(ui, row.id == selected || multi_selected.contains(&row.id), styled(format!("{indent}{}", said(row, *column))))
                        } else {
                            ui.add(egui::Label::new(styled(shown(row, *column))).sense(egui::Sense::click()))
                        };
                        if index == title_column {
                            if response.clicked() { chosen = Some((row.id.clone(), false)); }
                            if response.double_clicked() { chosen = Some((row.id.clone(), true)); }
                        }
                        context_menu(ui, &response, key, Some(&row.id), false, selected_exists, &mut chosen);
                        if response.clicked() || response.double_clicked() {
                            crate::cell_edit::click(grid, table, &row_key, index, response.double_clicked());
                        }
                        if grid.is_current(table, &row_key, index) {
                            crate::cell_edit::outline(ui, response.rect.expand2(egui::vec2(3., 2.)));
                            if grid.scroll_to.as_deref() == Some(row_key.as_str()) {
                                response.scroll_to_me(None);
                                grid.scroll_to = None;
                            }
                        }
                        continue;
                    }
                    if row.heading.is_some() {
                        let cell = display_cell(row, *column, index == title_column);
                        if index == title_column && !row.group_path.is_empty() {
                            // The group's expand / collapse box (drawn, theme::tree_toggle) and its heading; either toggles.
                            let indent = 12. * (row.group_path.len() - 1) as f32;
                            let closed = collapsed.contains(&row.group_path);
                            let toggled = crate::kit::row(ui, |ui| {
                                // An EPS row is a band across the whole row in its level's colours (gantt::COMPAT_EPS_LEVELS), led by
                                // its EPS icon: the band is filled under the row once its words are placed (r13-uiwalk: it was
                                // a coloured box behind the words only).
                                let band_slot = (key == View::Projects).then(|| ui.painter().add(eframe::egui::Shape::Noop));
                                ui.add_space(indent);
                                let name = format!("{} {cell}", if closed { "Expand" } else { "Collapse" });
                                let toggle = crate::theme::tree_toggle(ui, closed).accessible_name(told(name));
                                let words = if key == View::Projects {
                                    if projects_icons {
                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::hover());
                                        crate::icons::paint(ui.painter(), rect, crate::icons::IconId::RowEps, true);
                                    }
                                    let (_, ink, size, _) = crate::gantt::eps_level(row.group_path.len().saturating_sub(1));
                                    eframe::egui::RichText::new(&cell).family(crate::theme::semibold_family()).size(crate::theme::snap(size)).color(ink)
                                } else {
                                    eframe::egui::RichText::new(crate::lang::tr(&cell)).family(crate::theme::semibold_family())
                                };
                                let heading = ui.add(eframe::egui::Label::new(words).sense(eframe::egui::Sense::click()));
                                if let Some(slot) = band_slot {
                                    let (band, _, _, _) = crate::gantt::eps_level(row.group_path.len().saturating_sub(1));
                                    let clip = ui.clip_rect();
                                    let rect = egui::Rect::from_x_y_ranges(clip.left()..=clip.right(), (heading.rect.top() - 3.)..=(heading.rect.bottom() + 3.));
                                    ui.painter().set(slot, eframe::egui::Shape::rect_filled(rect, 0., band));
                                }
                                toggle.clicked() || heading.clicked()
                            }).inner;
                            if toggled {
                                if closed { collapsed.remove(&row.group_path); }
                                else { collapsed.insert(row.group_path.clone()); }
                            }
                        } else if key == View::Projects {
                            // The row's band is filled under the heading cell across the whole row; these cells' words sit on it.
                            let (_, ink, _, _) = crate::gantt::eps_level(row.group_path.len().saturating_sub(1));
                            ui.label(eframe::egui::RichText::new(cell).family(crate::theme::semibold_family()).color(ink));
                        } else {
                            crate::theme::strong(ui, cell);
                        }
                    } else if index == title_column {
                        // The indent is space, not spaces in the text, so the cell's name stays the value ("CTX").
                        let indent = 7. * row.group_path.len() as f32;
                        let response = crate::kit::row(ui, |ui| {
                            ui.add_space(indent);
                            // The standard project icon leads the row while the window shows icons.
                            if key == View::Projects && projects_icons {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(16., 16.), egui::Sense::hover());
                                crate::icons::paint(ui.painter(), rect, crate::icons::IconId::RowProject, true);
                            }
                            fill.cell(ui, row.id == selected || multi_selected.contains(&row.id), styled(said(row, *column)))
                        }).inner;
                        if response.clicked() { chosen = Some((row.id.clone(), false)); }
                        if response.double_clicked() { chosen = Some((row.id.clone(), true)); }
                        context_menu(ui, &response, key, Some(&row.id), false, selected_exists, &mut chosen);
                    } else {
                        let response = ui.add(egui::Label::new(styled(shown(row, *column))).sense(egui::Sense::click()));
                        context_menu(ui, &response, key, Some(&row.id), false, selected_exists, &mut chosen);
                    }
                }
                if let Some(chart) = chart {
                    let response = chart.cell(ui, row.heading.is_none().then_some(row.id.as_str()));
                    chart_left = Some(chart_left.map_or(response.rect.left(), |x: f32| x.min(response.rect.left())));
                    if row.heading.is_none() { context_menu(ui, &response, key, Some(&row.id), true, selected_exists, &mut chosen); }
                }
                if let Some(usage) = usage {
                    usage.cell(ui, row.heading.is_none().then(|| (row.field(Column::Activity), row.field(Column::Resource))));
                }
                ui.end_row();
            }
        });
        // The columns' own width (the grid less its chart), so the chart takes the rest of the window next frame.
        // The columns end where the chart's cells start this frame (r19: measured, not the grid's width less the chart's,
        // which keeps last frame's chart column for a frame and made the Projects table re-size itself forever while a cell
        // was edited).
        let columns_width = chart_left.map_or_else(|| grid.response.rect.width() - chart.map_or(0., |c| c.width), |x| x - grid.response.rect.left());
        let id = columns_width_id(key);
        if ui.data(|d| d.get_temp::<f32>(id)).is_none_or(|old| (old - columns_width).abs() > 1.) {
            ui.data_mut(|d| d.insert_temp(id, columns_width));
            ui.ctx().request_repaint();
        }
    });
    ui.data_mut(|data| data.insert_temp(collapse_id, collapsed));
    // Where the right-click landed is kept while its menu is open (the pointer moves to the menu's items).
    let place_id = blank.id.with("place");
    if blank.secondary_clicked() {
        let over = chart_left.is_some_and(|left| blank.interact_pointer_pos().is_some_and(|p| p.x >= left));
        ui.data_mut(|d| d.insert_temp(place_id, over));
    }
    let over_chart = ui.data(|d| d.get_temp::<bool>(place_id)).unwrap_or(false);
    context_menu(ui, &blank, key, None, over_chart, selected_exists, &mut chosen);
    chosen
}

/// The width the table's columns took last frame, kept for the chart column beside them.
pub(crate) fn columns_width_id(key: View) -> eframe::egui::Id {
    eframe::egui::Id::new(("planner-columns-width", key.label()))
}

/// Where a right-click menu leaves the command its row chose (`planner_profiles::show_planner_table` runs it).
pub(crate) fn context_cmd_id() -> eframe::egui::Id {
    eframe::egui::Id::new("planner-table-context-cmd")
}
/// The rows a multi-row selection holds beyond the table's current row (Projects window).
pub(crate) fn selected_rows_id() -> eframe::egui::Id {
    eframe::egui::Id::new("planner-selected-rows")
}

/// Whether Details is shown, for the checked "Project Details" / "WBS Details" item of the menus below.
pub(crate) fn details_visible_id() -> eframe::egui::Id {
    eframe::egui::Id::new("planner-table-details-visible")
}

/// The standard right-click menus of the Projects and WBS tables (the same entries the Gantt-drawn tables use): the row's menu,
/// the chart's menu over the chart column, or on blank grid. A secondary click also selects the row it is on.
fn context_menu(ui: &eframe::egui::Ui, response: &eframe::egui::Response, key: View, row: Option<&str>, chart: bool, selected_exists: bool, chosen: &mut Option<(String, bool)>) {
    use crate::menus as m;
    let entries = match (key, chart, row.is_some() || selected_exists) {
        (View::Projects, true, _) => m::PROJECT_CHART_CONTEXT,
        (View::Projects, false, true) => m::PROJECT_CONTEXT,
        (View::Projects, false, false) => m::PROJECT_BLANK_NO_SELECTION_CONTEXT,
        (View::Wbs, true, _) => m::WBS_CHART_CONTEXT,
        (View::Wbs, false, _) => m::WBS_CONTEXT,
        (View::Assignments, false, _) => m::ASSIGNMENT_CONTEXT,
        _ => return,
    };
    if let (true, Some(id)) = (response.secondary_clicked(), row) {
        *chosen = Some((id.to_owned(), false));
    }
    let details = ui.ctx().data(|d| d.get_temp::<bool>(details_visible_id())).unwrap_or(false);
    let mut cmd = None;
    response.context_menu(|ui| crate::gantt::context_entries_with_paste(ui, entries, &mut cmd, None, false, details, true));
    if let Some(cmd) = cmd {
        ui.ctx().data_mut(|d| d.insert_temp(context_cmd_id(), cmd));
    }
}

fn fold_request_id() -> eframe::egui::Id {
    eframe::egui::Id::new("planner-table-fold-request")
}

/// View > Expand All (level 0), Collapse All (level 1) and Collapse To (the level): the next draw of the table of `view`
/// opens or folds its group headings the same way. The Projects and WBS windows drawn through this table keep their
/// folds here, not in the app's tree set.
pub(crate) fn request_fold(ctx: &eframe::egui::Context, app_view: crate::app::View, level: usize) {
    let view = match app_view {
        crate::app::View::Projects => View::Projects,
        crate::app::View::Wbs => View::Wbs,
        _ => return,
    };
    ctx.data_mut(|data| data.insert_temp(fold_request_id(), (view, level)));
    ctx.request_repaint();
}

fn hidden_by_group(row: &Row, collapsed: &BTreeSet<Vec<String>>) -> bool {
    let prefix_count = row.group_path.len().saturating_sub(usize::from(row.heading.is_some()));
    (1..=prefix_count).any(|len| collapsed.contains(&row.group_path[..len]))
}

pub(crate) fn title_column(columns: &[Column]) -> usize {
    columns.iter().position(|column| *column != Column::ProjectCount).unwrap_or(0)
}

/// A cell as shown: units in the standard Units Format, dates in the user's Dates
/// format (fmtsweep), the rest as held. Sorting, filtering and totals keep using the exact stored hours and dates.
pub(crate) fn shown(row: &Row, column: Column) -> String {
    if column.is_units() {
        crate::rate_display::units(row.field(column))
    } else if is_date(column) {
        crate::rate_display::date(row.field(column))
    } else {
        row.field(column).to_owned()
    }
}

/// `shown` on the screen: a column of SAM's own values speaks the person's language, everything a person named stays as it is.
fn said(row: &Row, column: Column) -> String {
    let text = shown(row, column);
    if matches!(column, Column::Status | Column::CheckoutStatus) { crate::lang::word(text).into_owned() } else { text }
}

/// The Projects, WBS and Resource Assignments columns that hold a date.
fn is_date(column: Column) -> bool {
    matches!(column, Column::PlannedStart | Column::DataDate | Column::MustFinishBy | Column::DateAdded | Column::Start | Column::Finish)
}

pub(crate) fn display_cell(row: &Row, column: Column, show_title: bool) -> String {
    let value = shown(row, column);
    let value = value.as_str();
    match &row.heading {
        Some(title) if show_title && value.is_empty() => title.clone(),
        Some(title) if show_title => format!("{title} · {value}"),
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::{layouts::FilterOperator, planner_profiles::ProjectFilter};

    #[test]
    fn counts_filtered_projects_in_each_nested_band_before_collapse() {
        let row = |id: &str, eps: &str, name: &str, user: Option<&str>| {
            let mut row = Row::data(id.into(), [(Column::Name, name.into()), (Column::Eps, eps.into())]);
            row.creation = ProjectCreation::from_source(user, None);
            row
        };
        let rows = vec![
            row("A", "North", "Road", Some("Alice")), row("B", "North", "Rail", Some("alice")),
            row("C", "North", "Road", None), row("D", "South", "Road", Some("Bob")),
        ];
        let mut layout = Layout {
            columns: vec![Column::Name, Column::ProjectCount],
            group: Some(Column::Eps), group_then: vec![Column::Name], grand_totals: true, group_totals: false,
..Layout::standard(View::Projects)
        };
        layout.project_filters.insert("Created by Alice".into(), ProjectFilter {
            field: Column::AddedBy, operator: FilterOperator::Equals, value: "ALICE".into(), high_value: String::new(),
        });
        layout.active_project_filter = Some("Created by Alice".into());
        let restricted = arrange(rows[..1].to_vec(), &layout);
        let wide = arrange(rows.clone(), &layout);
        assert_eq!(restricted[1].field(Column::ProjectCount), "1");
        assert_eq!(wide[1].field(Column::ProjectCount), "2");
        assert_eq!(wide[0].field(Column::ProjectCount), "");
        assert_eq!(wide[2].field(Column::ProjectCount), "1");
        assert_eq!(wide[4].field(Column::ProjectCount), "1");
        assert_eq!(wide[3].field(Column::ProjectCount), "");
        let collapsed = BTreeSet::from([vec!["North".into()]]);
        assert!(!hidden_by_group(&wide[1], &collapsed));
        assert!(wide[2..].iter().all(|row| hidden_by_group(row, &collapsed)));
        layout.group = None;
        layout.group_then.clear();
        assert!(arrange(rows, &layout).iter().all(|row| row.field(Column::ProjectCount).is_empty()));
    }

    #[test]
    fn typed_project_filters_use_inclusive_dates_and_current_immediate_eps() {
        use sam_commands::lan::{CatalogNode, CatalogNodeId, CatalogProject, ProjectCatalog};
        let id = |code: &str| CatalogNodeId { source_namespace: "N".into(), source_id: code.into() };
        let projects = |placement| ProjectCatalog {
            projects: vec![CatalogProject {
                id: "A".into(), name: "Road".into(), revision: 1, editor_grant: false,
                dates: None, eps: Some(id(placement)),
                creation: Some(ProjectCreation::from_source(None, Some("2026-10-31 23:59:59"))),
                status: Some("Active".into()), manager: None, shared_by: None, saved: None, here: Vec::new(), created_utc: false, file: None, untouched: false,
            }],
            eps_nodes: [
                ("PARENT", "Portfolio", None), ("BEFORE", "Old Program", Some("PARENT")), ("AFTER", "New Program", Some("PARENT")),
            ].into_iter().map(|(code, name, parent)| CatalogNode {
                id: id(code), name: name.into(), parent_source_id: parent.map(str::to_owned), position: None,
            }).collect(),
        };
        let passes = |field, operator, value: &str, high: &str, placement| {
            let row = &catalog_rows(projects(placement))[0];
            let filter = ProjectFilter { field, operator, value: value.into(), high_value: high.into() };
            filter.matches(&row.creation, row.eps_id.as_deref(), row.eps_name.as_deref())
        };
        use FilterOperator::*;
        assert!(passes(Column::AddedBy, IsBlank, "", "", "BEFORE"));
        assert!(!passes(Column::AddedBy, NotEquals, "alice", "", "BEFORE"));
        assert!(passes(Column::DateAdded, IsBetween, "2026-10-01", "2026-10-31", "BEFORE"));
        assert!(!passes(Column::DateAdded, IsBetween, "2026-11-01", "2026-11-30", "BEFORE"));
        assert!(!passes(Column::EpsId, Equals, "before", "", "AFTER"));
        assert!(passes(Column::EpsId, Equals, "after", "", "AFTER"));
        assert!(passes(Column::EpsName, Contains, "NEW", "", "AFTER"));
        assert!(!passes(Column::EpsName, Contains, "Portfolio", "", "AFTER"));
    }

    #[test]
    fn projects_group_by_priority_numbers_check_out_status_and_project_codes() {
        let size = Column::Code(CodeName::new("Estimated Project Size"));
        let row = |id: &str, priority: &str, out: &str, code: Option<&str>| {
            let mut row = Row::data(id.into(), [(Column::Id, id.into()), (Column::LevelingPriority, priority.into()), (Column::CheckoutStatus, out.into())]);
            if let Some(code) = code { row.fields.insert(size, code.into()); }
            row
        };
        let rows = vec![row("A", "10", "Checked In", Some("Large")), row("B", "2", "Checked Out", None), row("C", "100", "Checked In", Some("Large"))];
        let by = |column| Layout { group: Some(column), group_totals: false, ..Layout::standard(View::Projects) };
        let headings = |column| arrange(rows.clone(), &by(column)).into_iter().filter_map(|r| r.heading).collect::<Vec<_>>();
        assert_eq!(headings(Column::LevelingPriority), ["2", "10", "100"]);
        assert_eq!(headings(Column::CheckoutStatus), ["Checked In", "Checked Out"]);
        let counted = |id: &str, n: &str| Row::data(id.into(), [(Column::TotalActivities, n.into())]);
        let by_count = arrange(vec![counted("A", "100"), counted("B", "9"), counted("C", "25")], &Layout { sort: Some(Column::TotalActivities), group_totals: false, ..Layout::standard(View::Projects) });
        assert_eq!(by_count.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["B", "C", "A"]);
        assert_eq!(headings(size), ["(Blank)", "Large"]);
        assert_eq!(size.label(), "Estimated Project Size");
        assert!(by(size).validate(View::Projects).is_ok());
        assert!(by(size).validate(View::Wbs).is_err());
        let json = serde_json::to_string(&by(size)).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&json).unwrap().group, Some(size));
    }

    #[test]
    fn sort_keys_break_ties_in_order_and_wbs_groups_by_manager() {
        use sam_domain::planner_profiles::SortKey;
        let row = |id: &str, resource: &str, units: &str| Row::data(id.into(), [
            (Column::Resource, resource.into()), (Column::PlannedUnits, units.into()), (Column::Activity, id.into()),
        ]);
        let rows = vec![row("A", "Plant", "5"), row("B", "Labour", "2"), row("C", "Labour", "10"), row("D", "Plant", "5")];
        let layout = Layout {
            sort: Some(Column::Resource),
            sort_then: vec![SortKey { column: Column::PlannedUnits, descending: true }, SortKey { column: Column::Activity, descending: true }],
            group_totals: false, ..Layout::standard(View::Assignments)
        };
        let ids: Vec<_> = arrange(rows, &layout).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["C", "B", "D", "A"]);
        let wbs = |id: &str, manager: &str| Row::data(id.into(), [(Column::Id, id.into()), (Column::Manager, manager.into())]);
        let layout = Layout { group: Some(Column::Manager), group_totals: false, ..Layout::standard(View::Wbs) };
        let arranged = arrange(vec![wbs("W1", "Site"), wbs("W2", ""), wbs("W3", "Site")], &layout);
        assert_eq!(arranged[0].heading.as_deref(), Some("(Blank)"));
        assert_eq!(arranged[2].heading.as_deref(), Some("Site"));
        assert_eq!(arranged[3].group_path, vec!["Site".to_string()]);
        let collapsed = BTreeSet::from([vec!["Site".to_string()]]);
        assert!(hidden_by_group(&arranged[3], &collapsed) && hidden_by_group(&arranged[4], &collapsed));
    }

    #[test]
    fn grouping_filters_and_sorts_assignments_with_exact_totals() {
        let row = |id: &str, resource: &str, units: &str| Row::data(id.into(), [
            (Column::Resource, resource.into()), (Column::PlannedUnits, units.into()),
        ]);
        let rows = vec![row("A", "Labour", "10.5"), row("C", "Plant", "30"), row("B", "Labour", "2.25")];
        let layout = Layout {
            group: Some(Column::Resource), sort: Some(Column::PlannedUnits),
            filter_column: Some(Column::Resource), filter: "lab".into(),
            grand_totals: true, ..Layout::standard(View::Assignments)
        };
        let result = arrange(rows, &layout);
        assert_eq!(result[0].heading.as_deref(), Some("Grand total · 2"));
        assert_eq!(result[0].field(Column::PlannedUnits), "12.75");
        assert_eq!(result[1].field(Column::PlannedUnits), "12.75");
        assert_eq!(result[2].id, "B");
        assert_eq!(result[3].id, "A");
    }
}

#[cfg(test)]
mod chart_column_tests {
    use super::ChartColumn;

    fn row(id: &str, start: &str, finish: &str) -> crate::gantt::Row {
        crate::gantt::Row {
            estimates: Default::default(), id: id.into(), name: id.into(), duration: String::new(), start: start.into(),
            finish: finish.into(), group: false, depth: 1, critical: false, milestone: false, actual_start: false,
            actual_finish: false, remaining_start: String::new(), total_float: crate::gantt::FloatValue::Hidden,
        }
    }

    /// A saved Projects layout's chart column spans the projects' dates, and a project's start lies left of
    /// its finish inside the column.
    #[test]
    fn the_chart_column_spans_the_projects() {
        let rows = crate::gantt::Rows {
            items: vec![row("P1", "2030-01-02 08:00", "2030-03-29 17:00"), row("P2", "2030-02-01 08:00", "2030-05-30 17:00")],
            data_date: "2030-01-02 08:00".into(),
..Default::default()
        };
        let chart = ChartColumn::of(&rows, &sam_domain::projects_chart::ProjectsChart::default(), 400.).expect("a chart over dated rows");
        let (a, b) = (chart.x("2030-01-02 08:00").unwrap(), chart.x("2030-05-30 17:00").unwrap());
        assert!(a >= 0. && a < b && b <= 400., "{a} {b}");
        assert!(chart.gantt.drawn(sam_domain::layouts::BarKind::Planned), "The standard All Projects bar");
    }
}

#[cfg(test)]
mod usage_column_tests {
    use super::UsageColumn;

    /// The Display pane's cells: exact hours in the user's Units Format, blank for none.
    #[test]
    fn usage_cells_show_units_and_leave_zero_blank() {
        assert_eq!(UsageColumn::units("0"), "");
        assert_eq!(UsageColumn::units(""), "");
        assert_eq!(UsageColumn::units("16"), crate::rate_display::units("16"));
        assert_eq!(UsageColumn::units("7/2"), crate::rate_display::units("3.5"));
    }
}
