//! "Resource Units To Estimate" (Estimate Labor, Estimate Nonlabor), "Activities To Estimate" (WBS and Resource, each
//! with its "..." Select window, beside the read-only Total Activities and Current Units), "Estimation Method" (Prior
//! Experience with its Estimated Units, Function Point with "Function Points..." and its units, the method's Estimated
//! Units, Apply adjustment with its percent, Adjusted Units), and Close, Apply, Save As..., History... and Help in the
//! button column. Sub-windows: Select WBS, Select Resource, Function Point Estimation (with the count and the general
//! system characteristics), Save As, Estimation History (General, Detail, Assumptions and Notes) and the Apply question.
//!
//! The calculation is `sam_domain::top_down` (`summary`, `plan_estimate`); every change goes through
//! `Command::TopDown` (an ordinary working-copy change: Undo reverts it, Commit saves it). Estimation weights are not in
//! The standard window: as in the standard behaviour, they are the Est Weight columns of the WBS window and the Activities table (est_wt both ways
//! in files), and the Estimation History goes through XER PROJEST. The per-resource estimates SAM saved before this
//! window are listed in the Estimation History.
//!
//! The text and the draft-to-command conversions are plain functions so the tests at the end read them without a
//! window.
use crate::lang::{told, tr, trs};
use crate::{app::App, grid_role::GridRole, compat_fields, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::top_down::{self, EstimateInput, FunctionPoints, Method, Op, SavedEstimate, UnitKind};
use sam_domain::workspace::ProjectDocument;

pub const TITLE: &str = "Top Down Estimation";

/// The button column's button size (capture: 108 x 25).
const BUTTON: egui::Vec2 = egui::vec2(108., 25.);
/// The read-only number boxes and the units edits (capture: 78 x 21).
const NUMBER_WIDTH: f32 = 78.;

/// The Estimation History window's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryTab {
    #[default]
    General,
    Detail,
    Notes,
}

/// The Function Point Estimation window's own windows: "Calculate..." (Function Point Estimation - Data &
/// Transactions) and "Characteristics..." (Function Point Estimation - System Characteristics).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Calculator {
    /// Counts by element and complexity, as typed.
    Count([[String; 3]; 5]),
    /// The 14 characteristics' values and the chosen row.
    Influence { ratings: [u8; 14], chosen: usize },
}

/// The window's sub-window: one at a time, over the main window.
#[derive(Debug)]
pub enum Sub {
    SelectWbs { chosen: String },
    SelectResource { chosen: String },
    FunctionPoints { points: FunctionPoints, calculator: Option<Calculator> },
    SaveAs { name: String, notes: String },
    History { chosen: Option<String>, tab: HistoryTab },
    /// The Apply question, with the operation it confirms and what it would write.
    ConfirmApply { op: Op, text: String },
}

#[derive(Debug, Default)]
pub struct Draft {
    pub kind: UnitKind,
    /// The WBS element estimated (the standard behaviour opens on the project's own element).
    pub scope: String,
    /// The Resource box: only the activities assigned this resource, and only its assignments (None: all of the kind).
    pub resource: Option<String>,
    pub method: Method,
    /// Prior Experience's Estimated Units, as typed (hours).
    pub units: String,
    /// The Function Point Estimation window's values, once OK'd.
    pub points: Option<FunctionPoints>,
    pub adjust: bool,
    /// The adjustment percent, as typed (kept while Apply adjustment is off).
    pub percent: String,
    pub sub: Option<Sub>,
}

impl Draft {
    /// The window as the standard behaviour opens it (capture): Estimate Labor, the project's element, no resource, Prior Experience with
    /// Estimated Units 0, Apply adjustment off with 0 %.
    pub fn new(doc: &ProjectDocument) -> Self {
        let scope = doc.input.wbs.iter().find(|n| n.parent.is_none()).map(|n| n.id.clone()).unwrap_or_default();
        Self { scope, units: "0".into(), percent: "0".into(), ..Self::default() }
    }
}

/// The window's values as the estimate the commands read.
pub fn input_of(d: &Draft) -> EstimateInput {
    EstimateInput {
        scope_wbs: d.scope.clone(),
        kind: d.kind,
        resource_id: d.resource.clone(),
        method: d.method,
        estimated_units: d.units.trim().to_owned(),
        function_points: d.points.clone(),
        adjustment_percent: d.adjust.then(|| d.percent.trim().to_owned()),
    }
}

pub fn apply_op(d: &Draft) -> Op {
    Op::ApplyEstimate { input: input_of(d) }
}

pub fn save_as_op(d: &Draft, name: &str, notes: &str, date: &str) -> Op {
    Op::SaveEstimateAs { name: name.trim().to_owned(), notes: notes.to_owned(), input: input_of(d), date: date.to_owned() }
}

/// The planner's clock as a saved estimate's date.
fn now() -> String {
    crate::date_picker::local_now().format("%Y-%m-%d %H:%M").to_string()
}

/// Units in hundredths of an hour as the standard behaviour shows them in this window: "136", "136.5", "136.25".
pub fn units_shown(cents: u128) -> String {
    let (whole, part) = (cents / 100, cents % 100);
    match part {
        0 => whole.to_string(),
        p if p % 10 == 0 => format!("{whole}.{}", p / 10),
        p => format!("{whole}.{p:02}"),
    }
}

/// "ID  Name", as the standard WBS box shows the element.
pub fn label(names: &std::collections::BTreeMap<String, String>, id: &str) -> String {
    match names.get(id) {
        Some(n) if !n.is_empty() => format!("{id}  {n}"),
        _ => id.to_string(),
    }
}

fn resource_label(doc: &ProjectDocument, id: &str) -> String {
    match doc.resource_directory.iter().find(|r| r.id == id) {
        Some(r) if !r.name.is_empty() => format!("{}  {}", r.id, r.name),
        _ => id.to_owned(),
    }
}

/// The Estimation History grid's columns.
pub const HISTORY_COLUMNS: [&str; 5] = ["WBS Code", "Estimate Name", "Applied", "Resource", "Adjusted Units"];

/// One Estimation History row: WBS Code, Estimate Name, Applied, Resource, Adjusted Units.
pub fn history_row(h: &SavedEstimate) -> [String; 5] {
    [
        h.input.scope_wbs.clone(),
        h.name.clone(),
        if h.applied { "Yes" } else { "No" }.to_owned(),
        h.input.resource_id.clone().unwrap_or_default(),
        h.input.adjusted_units().map(units_shown).unwrap_or_default(),
    ]
}

/// The General tab's values: Estimate Name, Method, WBS, Resource, Total Activities, Date.
pub fn history_general(doc: &ProjectDocument, h: &SavedEstimate) -> [String; 6] {
    [
        h.name.clone(),
        h.input.method.label().to_owned(),
        label(&doc.wbs_names, &h.input.scope_wbs),
        h.input.resource_id.as_deref().map(|r| resource_label(doc, r)).unwrap_or_default(),
        h.total_activities.to_string(),
        crate::date_picker::shown(&h.date, crate::date_picker::Kind::DateTime, crate::rate_display::date_format().as_ref()),
    ]
}

/// The Detail tab's "Units" box: Units (the method's estimated units), Adjustment (percent, 0 without one) and Adjusted
/// Units.
pub fn history_units(h: &SavedEstimate) -> [String; 3] {
    let i = &h.input;
    [
        i.method_units().map(units_shown).unwrap_or_default(),
        i.adjustment_percent.clone().unwrap_or_else(|| "0".to_owned()),
        i.adjusted_units().map(units_shown).unwrap_or_default(),
    ]
}

/// The Detail tab's list beside the units: a function point estimate's values; none ("No Details") for prior experience.
pub fn history_details(h: &SavedEstimate) -> Vec<(&'static str, String)> {
    match (h.input.method, &h.input.function_points) {
        (Method::FunctionPoint, Some(p)) => vec![
            ("Unadjusted Function Point Count (UFP)", p.unadjusted_count.clone()),
            ("Total Degree of Influence (TDI)", p.total_degree_of_influence.clone()),
            ("Final Adjusted Function Point Count", p.final_count().map(units_shown).unwrap_or_default()),
            ("Average Productivity", p.average_productivity.clone()),
        ],
        _ => vec![],
    }
}

/// "TDI 0 X ( 0.65 + (0.01 X 0 ))=" as the Function Point Estimation window prints it under UFP and TDI.
pub fn formula_line(points: &FunctionPoints) -> String {
    format!("{} X ( 0.65 + (0.01 X {} ))=", points.unadjusted_count.trim(), points.total_degree_of_influence.trim())
}

/// The System Characteristics footer, exactly as the 25.12 release prints it ("Total Degree of Influence (TDI): 42out of 70").
pub fn influence_footer(total: u128) -> String {
    format!("Total Degree of Influence (TDI): {total}out of 70")
}

/// What the System Characteristics window says of a characteristic and of its chosen value. The 25.12 release's text is captured
/// for Distributed Data Processing at value 3; the rest is not captured yet and
/// shows nothing.
pub fn characteristic_text(index: usize, value: u8) -> (&'static str, &'static str) {
    match (index, value) {
        (0, 3) => (DISTRIBUTED_DATA_PROCESSING, "Distributed processing and data transfer are online and in one direction only."),
        (0, _) => (DISTRIBUTED_DATA_PROCESSING, ""),
        _ => ("", ""),
    }
}

/// The characteristic text the 25.12 release shows for Distributed Data Processing (the capture shows its first line; the rest is
/// cut by the box).
const DISTRIBUTED_DATA_PROCESSING: &str = "Distributed data or processing functions are a characteristic of the application within the application boundary.";

/// The Apply question: what Apply is about to write.
pub fn apply_question(applied: &sam_commands::top_down::Applied, adjusted: &str) -> String {
    let mut text = format!(
        "Apply {adjusted} units? The remaining units of {} assignments in scope are replaced (and their planned units on Not Started activities).",
        applied.updated
);
    if applied.created > 0 {
        text.push_str(&format!(" {} assignments are added.", applied.created));
    }
    if !applied.skipped.is_empty() {
        text.push_str(&format!(" {} activities are skipped.", applied.skipped.len()));
    }
    text.push_str(" Undo reverts it.");
    text
}

/// The function point counts as numbers (an empty box counts 0).
pub fn counts_of(typed: &[[String; 3]; 5]) -> Result<[[u32; 3]; 5], String> {
    let mut out = [[0u32; 3]; 5];
    for (r, (row, (name, _))) in typed.iter().zip(top_down::FUNCTION_TYPES).enumerate() {
        for (i, text) in row.iter().enumerate() {
            let t = text.trim();
            out[r][i] = if t.is_empty() { 0 } else { t.parse().map_err(|_| format!("{name} ({}) is a whole count", top_down::COMPLEXITY[i]))? };
        }
    }
    Ok(out)
}

/// Rows of a tree (WBS or resources) in display order, each with its depth: children follow their parent in list order.
fn tree_rows<'a>(items: impl Iterator<Item = (&'a str, Option<&'a str>)> + Clone) -> Vec<(&'a str, usize)> {
    let ids: std::collections::BTreeSet<&str> = items.clone().map(|(id, _)| id).collect();
    let mut children: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    let mut roots = Vec::new();
    for (id, parent) in items {
        match parent.filter(|p| ids.contains(p)) {
            Some(p) => children.entry(p).or_default().push(id),
            None => roots.push(id),
        }
    }
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut stack: Vec<(&str, usize)> = roots.into_iter().rev().map(|r| (r, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        out.push((id, depth));
        if let Some(c) = children.get(id) {
            stack.extend(c.iter().rev().map(|k| (*k, depth + 1)));
        }
    }
    out
}

/// A read-only number box (Total Activities, Current Units, Estimated Units, Adjusted Units), right-aligned as the standard.
/// The standard boxes are read-only TCDBEdits that report enabled, so
/// this one is drawn greyed and reported read only, not disabled (the shared compat_fields::shown_field rule).
fn number_box(ui: &mut egui::Ui, value: &str, name: &str) {
    let mut text = value.to_owned();
    let response = ui
.add(egui::TextEdit::singleline(&mut text).desired_width(NUMBER_WIDTH).align(egui::Align2::RIGHT_TOP).interactive(false).background_color(PANEL))
.accessible_name(told(name));
    compat_fields::mark_read_only(ui, &response);
}

/// A units edit (Estimated Units, the percent), right-aligned as the standard.
fn number_edit(ui: &mut egui::Ui, value: &mut String, name: &str, width: f32, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::TextEdit::singleline(value).desired_width(crate::kit::within(ui, width)).align(egui::Align2::RIGHT_TOP)).accessible_name(told(name))
}

/// One of the standard titled groups: a bold title strip over a framed area.
fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    crate::layout::group_frame(ui).show(ui, |ui| {
        crate::kit::set_width(ui, 486.);
        crate::theme::strong(ui, told(title));
        crate::kit::rule(ui);
        add(ui);
    });
}

fn shown_or_blank(units: &Result<u128, String>) -> String {
    units.as_ref().map(|c| units_shown(*c)).unwrap_or_default()
}

/// What the window does once it has drawn.
enum Act {
    TypedWbs(String),
    TypedResource(String),
    /// Ask the Apply question for this operation.
    Ask(Op),
    /// Run this operation now.
    Run(Op),
}

impl App {
    pub fn top_down_body(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, TITLE);
        let Some(session) = &self.session else {
            return (true, None);
        };
        let doc = session.document();
        if d.resource.as_ref().is_some_and(|r| !doc.resource_directory.iter().any(|x| x.id == *r && d.kind.matches(x.resource_type))) {
            // Estimate Labor / Nonlabor changed under a resource of the other kind (or the resource is gone).
            d.resource = None;
        }
        let input = input_of(d);
        let summary = top_down::summary(doc, &input);
        let method_units = input.method_units();
        let adjusted = input.adjusted_units();
        let point_units = d.points.as_ref().map_or(Ok(0), FunctionPoints::estimated_units);
        let mut act: Option<Act> = None;
        let mut close = false;
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 500.);
                group(ui, "Resource Units To Estimate", |ui| {
                    crate::kit::row(ui, |ui| {
                        let upright = crate::kit::upright(ui);
                        if !upright { ui.add_space(crate::layout::SP_XL); }
                        ui.radio_value(&mut d.kind, UnitKind::Labor, tr("Estimate Labor"));
                        if !upright { ui.add_space(60.); }
                        ui.radio_value(&mut d.kind, UnitKind::Nonlabor, tr("Estimate Nonlabor"));
                    });
                });
                group(ui, "Activities To Estimate", |ui| {
                    crate::kit::row(ui, |ui| {
                        ui.add_sized([70., 20.], egui::Label::new(tr("WBS")));
                        ui.spacing_mut().item_spacing.x = 2.;
                        if let Some(typed) = compat_fields::commit_field(ui, "top-down-wbs", &label(&doc.wbs_names, &d.scope), "WBS", 236., true) {
                            act = Some(Act::TypedWbs(typed));
                        }
                        if compat_fields::lookup_button(ui, "Select WBS", true) {
                            d.sub = Some(Sub::SelectWbs { chosen: d.scope.clone() });
                        }
                        ui.spacing_mut().item_spacing.x = 8.;
                        crate::kit::at_right(ui, |ui| {
                            number_box(ui, &summary.as_ref().map(|s| s.total_activities.to_string()).unwrap_or_default(), "Total Activities");
                            ui.label(tr("Total Activities"));
                        });
                    });
                    crate::kit::row(ui, |ui| {
                        ui.add_sized([70., 20.], egui::Label::new(tr("Resource")));
                        ui.spacing_mut().item_spacing.x = 2.;
                        let shown = d.resource.as_deref().map(|r| resource_label(doc, r)).unwrap_or_default();
                        if let Some(typed) = compat_fields::commit_field(ui, "top-down-resource", &shown, "Resource", 168., true) {
                            act = Some(Act::TypedResource(typed));
                        }
                        if compat_fields::lookup_button(ui, "Select Resource", true) {
                            d.sub = Some(Sub::SelectResource { chosen: d.resource.clone().unwrap_or_default() });
                        }
                        ui.spacing_mut().item_spacing.x = 8.;
                        crate::kit::at_right(ui, |ui| {
                            number_box(ui, &summary.as_ref().map(|s| units_shown(s.current_units)).unwrap_or_default(), "Current Units");
                            ui.label(tr("Current Units"));
                        });
                    });
                });
                group(ui, "Estimation Method", |ui| {
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_width(ui, 470.);
                        crate::kit::row(ui, |ui| {
                            ui.radio_value(&mut d.method, Method::PriorExperience, tr("Prior Experience"));
                            crate::kit::at_right(ui, |ui| {
                                ui.add_space(36.);
                                // The standard behaviour leaves this box open under Function Point too.
                                number_edit(ui, &mut d.units, "Prior Experience Estimated Units", NUMBER_WIDTH, true);
                                ui.label(tr("Estimated Units"));
                            });
                        });
                        crate::kit::row(ui, |ui| {
                            ui.radio_value(&mut d.method, Method::FunctionPoint, tr("Function Point"));
                            crate::kit::at_right(ui, |ui| {
                                ui.add_space(36.);
                                number_box(ui, &shown_or_blank(&point_units), "Function Point Estimated Units");
                                let function = d.method == Method::FunctionPoint;
                                if crate::dialogs::side_button(ui, function, crate::kit::cmd("Function Points...").min_size(egui::vec2(125., 23.))).clicked() {
                                    let mut points = d.points.clone().unwrap_or_default();
                                    points.hours_per_month_tenths = crate::rate_display::hours_per_month_tenths();
                                    d.sub = Some(Sub::FunctionPoints { points, calculator: None });
                                }
                            });
                        });
                    });
                    crate::kit::row(ui, |ui| {
                        crate::kit::at_right(ui, |ui| {
                            number_box(ui, &shown_or_blank(&method_units), "Total Estimated Units");
                            ui.label(tr("Total Estimated Units"));
                        });
                    });
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        ui.checkbox(&mut d.adjust, tr("Apply adjustment"));
                        ui.add_space(crate::layout::SP_LG);
                        number_edit(ui, &mut d.percent, "Adjustment percent", 34., true);
                        ui.label("%");
                        crate::kit::at_right(ui, |ui| {
                            number_box(ui, &shown_or_blank(&adjusted), "Adjusted Units");
                            ui.label(tr("Adjusted Units"));
                        });
                    });
                });
                for why in [summary.as_ref().err(), adjusted.as_ref().err()].into_iter().flatten() {
                    ui.colored_label(CRITICAL, told(why));
                }
            });
            // The reference's column: Close | Apply, Save As... | History... | Help.
            crate::kit::command_column(ui, |col| {
                use crate::kit::Btn;
                let why = "Fix the estimate named at the left first.";
                close = col.button(Btn::new("Close"));
                col.gap();
                if col.button(Btn::new("&Apply").enabled(adjusted.is_ok()).why(why)) {
                    act = Some(Act::Ask(apply_op(d)));
                }
                if col.button(Btn::new("&Save As...").enabled(adjusted.is_ok()).why(why)) {
                    d.sub = Some(Sub::SaveAs { name: String::new(), notes: String::new() });
                }
                col.gap();
                if col.button(Btn::new("&History...")) {
                    d.sub = Some(Sub::History { chosen: None, tab: HistoryTab::General });
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-costs");
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-costs");
        if let Some(sub_act) = self.top_down_sub(ui.ctx(), doc, d) {
            act = Some(sub_act);
        }
        let mut outcome = None;
        match act {
            Some(Act::TypedWbs(typed)) => match doc.input.wbs.iter().find(|n| n.id.eq_ignore_ascii_case(typed.trim())) {
                Some(n) => d.scope = n.id.clone(),
                None => outcome = Some(Err(format!("There is no WBS {}. Choose one with the ... button.", typed.trim()))),
            },
            Some(Act::TypedResource(typed)) => {
                let typed = typed.trim();
                match doc.resource_directory.iter().find(|r| r.id.eq_ignore_ascii_case(typed) && d.kind.matches(r.resource_type)) {
                    _ if typed.is_empty() => d.resource = None,
                    Some(r) => d.resource = Some(r.id.clone()),
                    None => outcome = Some(Err(format!("There is no {} resource {typed}. Choose one with the ... button.", d.kind.label().to_lowercase()))),
                }
            }
            Some(Act::Ask(op)) => {
                let adjusted = match &op {
                    Op::ApplyEstimate { input } => input.adjusted_units().map(units_shown).unwrap_or_default(),
                    Op::ApplyHistory { id, .. } => top_down::read(doc)
.ok()
.and_then(|s| s.history.into_iter().find(|h| h.id == *id))
.and_then(|h| h.input.adjusted_units().ok())
.map(units_shown)
.unwrap_or_default(),
                    _ => String::new(),
                };
                match sam_commands::top_down::preview_op(doc, &op) {
                    Ok(Some(applied)) => d.sub = Some(Sub::ConfirmApply { text: apply_question(&applied, &adjusted), op }),
                    Ok(None) => outcome = Some(self.apply_top_down(op)),
                    Err(e) => outcome = Some(Err(e)),
                }
            }
            Some(Act::Run(op)) => outcome = Some(self.apply_top_down(op)),
            None => {}
        }
        (close, outcome)
    }

    /// The open sub-window, if any; what it asks the main window to do.
    fn top_down_sub(&self, ctx: &egui::Context, doc: &ProjectDocument, d: &mut Draft) -> Option<Act> {
        let mut act = None;
        let mut done = false;
        let kind = d.kind;
        // The window's values as they stand (Save As keeps these).
        let input = input_of(d);
        let Some(sub) = d.sub.as_mut() else { return None };
        match sub {
            Sub::SelectWbs { chosen } => {
                let mut pick: Option<String> = None;
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-select-wbs")).show(ctx, |ui| {
                    crate::theme::heading(ui, "Select WBS");
                    egui::ScrollArea::vertical().id_salt("top-down-select-wbs-list").max_height(320.).show(ui, |ui| {
                        ui.set_min_width(360.);
                        if doc.input.wbs.is_empty() {
                            crate::file_grid::empty_note(ui, "This project has no WBS elements yet. Add them in the Work Breakdown Structure window.");
                        }
                        for (id, depth) in tree_rows(doc.input.wbs.iter().map(|n| (n.id.as_str(), n.parent.as_deref()))) {
                            ui.scope(|ui| {
                                let row = crate::file_grid::row(ui, chosen.as_str() == id, format!("{}{}", "    ".repeat(depth), label(&doc.wbs_names, id)));
                                if row.clicked() {
                                    *chosen = id.to_owned();
                                }
                                if row.double_clicked() {
                                    pick = Some(id.to_owned());
                                }
                            });
                        }
                    });
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Select"), |ui: &mut eframe::egui::Ui| ui.add_enabled(!chosen.is_empty(), crate::kit::cmd("Select"))).clicked() {
                            pick = Some(chosen.clone());
                        }
                        done |= crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                    });
                });
                done |= crate::kit::dismissed(&shown);
                if let Some(id) = pick {
                    d.scope = id;
                    done = true;
                }
            }
            Sub::SelectResource { chosen } => {
                let mut pick: Option<String> = None;
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-select-resource")).show(ctx, |ui| {
                    crate::theme::heading(ui, "Select Resource");
                    ui.small(trs(format!("{} resources", kind.label())));
                    egui::ScrollArea::vertical().id_salt("top-down-select-resource-list").max_height(320.).show(ui, |ui| {
                        ui.set_min_width(360.);
                        let of_kind = doc.resource_directory.iter().filter(|r| kind.matches(r.resource_type));
                        if doc.resource_directory.iter().all(|r| !kind.matches(r.resource_type)) {
                            crate::file_grid::empty_note(ui, &format!("There are no {} resources yet. Add them in the Resources window.", kind.label().to_lowercase()));
                        }
                        for (id, depth) in tree_rows(of_kind.map(|r| (r.id.as_str(), r.parent_id.as_deref()))) {
                            ui.scope(|ui| {
                                let row = crate::file_grid::row(ui, chosen.as_str() == id, format!("{}{}", "    ".repeat(depth), resource_label(doc, id)));
                                if row.clicked() {
                                    *chosen = id.to_owned();
                                }
                                if row.double_clicked() {
                                    pick = Some(id.to_owned());
                                }
                            });
                        }
                    });
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Select"), |ui: &mut eframe::egui::Ui| ui.add_enabled(!chosen.is_empty(), crate::kit::cmd("Select"))).clicked() {
                            pick = Some(chosen.clone());
                        }
                        done |= crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                    });
                });
                done |= crate::kit::dismissed(&shown);
                if let Some(id) = pick {
                    d.resource = Some(id);
                    done = true;
                }
            }
            Sub::FunctionPoints { points, calculator } => {
                // The 25.12 release TfrmEstFp: UFP with Calculate..., TDI with
                // Characteristics..., the formula line, Final Adjusted Function Point Count, Average Productivity
                // (Function Points / Person Month), Estimated Units; Help and Close. Close keeps the values.
                let mut close = false;
                let units = points.estimated_units();
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-function-points")).show(ctx, |ui| {
                    crate::theme::heading(ui, "Function Point Estimation");
                    crate::kit::set_width(ui, 470.);
                    let final_count = points.final_count();
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_width(ui, 458.);
                        crate::kit::row(ui, |ui| {
                            ui.add_sized([230., 22.], egui::Label::new(tr("Unadjusted Function Point Count (UFP)")));
                            if crate::dialogs::side_button(ui, true, crate::kit::cmd("Calculate...").min_size(egui::vec2(92., 25.))).clicked() {
                                *calculator = Some(Calculator::Count(Default::default()));
                            }
                            number_edit(ui, &mut points.unadjusted_count, "Unadjusted Function Point Count (UFP)", NUMBER_WIDTH, true);
                        });
                        crate::kit::row(ui, |ui| {
                            ui.add_sized([230., 22.], egui::Label::new(tr("Total Degree of Influence (TDI)")));
                            if crate::dialogs::side_button(ui, true, crate::kit::cmd("Characteristics...").min_size(egui::vec2(92., 25.))).clicked() {
                                *calculator = Some(Calculator::Influence { ratings: [top_down::DEFAULT_RATING; 14], chosen: 0 });
                            }
                            number_edit(ui, &mut points.total_degree_of_influence, "Total Degree of Influence (TDI)", NUMBER_WIDTH, true);
                        });
                        crate::kit::row(ui, |ui| {
                            ui.add_space(crate::layout::SP_MD);
                            ui.label(tr("UFP"));
                            ui.add_space(160.);
                            ui.label(tr("TDI     ="));
                            ui.add_space(crate::layout::SP_LG);
                            ui.label(tr("Final FP Count"));
                        });
                        crate::kit::row(ui, |ui| {
                            ui.add_space(40.);
                            ui.add_sized([230., 22.], egui::Label::new(told(formula_line(points))));
                            number_box(ui, &final_count.as_ref().map(|c| units_shown(*c)).unwrap_or_default(), "Final FP Count");
                        });
                    });
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_width(ui, 458.);
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Final Adjusted Function Point Count"));
                            crate::kit::at_right(ui, |ui| {
                                number_box(ui, &final_count.as_ref().map(|c| units_shown(*c)).unwrap_or_default(), "Final Adjusted Function Point Count");
                            });
                        });
                    });
                    crate::kit::row(ui, |ui| {
                        ui.label(tr("Average Productivity ( Function Points / Person Month )"));
                        crate::kit::at_right(ui, |ui| {
                            number_edit(ui, &mut points.average_productivity, "Average Productivity", NUMBER_WIDTH, true);
                        });
                    });
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_width(ui, 458.);
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Estimated Units"));
                            crate::kit::at_right(ui, |ui| {
                                number_box(ui, &shown_or_blank(&units), "Estimated Units");
                            });
                        });
                    });
                    if let Err(e) = &units {
                        ui.colored_label(CRITICAL, told(e));
                    }
                    crate::kit::rule(ui);
                    crate::kit::at_right(ui, |ui| {
                        close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(BUTTON)).clicked();
                        crate::dialog_help::column_button(ui, "dlg-costs", BUTTON);
                    });
                    crate::dialog_help::topic_text(ui, "dlg-costs");
                });
                close |= crate::kit::dismissed(&shown) && calculator.is_none();
                let mut close_calculator = false;
                if let Some(calc) = calculator.as_mut() {
                    let shown = crate::theme::Modal::new(egui::Id::unique("top-down-function-point-calculator")).show(ctx, |ui| match calc {
                        Calculator::Count(typed) => {
                            // The 25.12 release TfrmEstFpUfp.
                            crate::theme::heading(ui, "Function Point Estimation - Data & Transactions");
                            let counts = counts_of(typed);
                            crate::layout::form_grid("top-down-function-point-count").num_columns(5)
.show(ui, |ui| {
                                    crate::theme::strong(ui, tr("Element"));
                                    for c in top_down::COMPLEXITY {
                                        crate::theme::strong(ui, trs(format!("{c}\nComplexity")));
                                    }
                                    crate::theme::strong(ui, tr("Total"));
                                    ui.end_row();
                                    for (r, (row, (name, weights))) in typed.iter_mut().zip(top_down::FUNCTION_TYPES).enumerate() {
                                        ui.label(name);
                                        for (i, cell) in row.iter_mut().enumerate() {
                                            crate::kit::row(ui, |ui| {
                                                number_edit(ui, cell, &format!("{name} {} Complexity", top_down::COMPLEXITY[i]), 46., true);
                                                ui.label(if i == 2 { format!("X {} =", weights[i]) } else { format!("X {}", weights[i]) });
                                            });
                                        }
                                        let total = counts.as_ref().map(|c| (0..3).map(|i| weights[i] * u128::from(c[r][i])).sum::<u128>().to_string());
                                        crate::theme::strong(ui, total.unwrap_or_default());
                                        ui.end_row();
                                    }
                                })
.as_grid(ui, "Function Point Estimation - Data & Transactions");
                            let count = counts.as_ref().map(top_down::unadjusted_count);
                            crate::kit::row(ui, |ui| {
                                ui.add_space(260.);
                                crate::theme::strong(ui, tr("Unadjusted Function Point Count"));
                                ui.add_space(40.);
                                crate::theme::strong(ui, count.as_ref().map(u128::to_string).unwrap_or_default());
                            });
                            if let Err(e) = &count {
                                ui.colored_label(CRITICAL, told(e.as_str()));
                            }
                            crate::kit::rule(ui);
                            crate::kit::at_right(ui, |ui| {
                                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(BUTTON)).clicked() {
                                    if let Ok(n) = count {
                                        points.unadjusted_count = n.to_string();
                                    }
                                    close_calculator = true;
                                }
                                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Clear").min_size(BUTTON)).clicked() {
                                    *typed = Default::default();
                                }
                                crate::dialog_help::column_button(ui, "dlg-costs", BUTTON);
                            });
                        }
                        Calculator::Influence { ratings, chosen } => {
                            // The 25.12 release TfrmEstCmplx.
                            crate::theme::heading(ui, "Function Point Estimation - System Characteristics");
                            let total = top_down::degree_of_influence(ratings);
                            crate::kit::beside(ui, |ui| {
                                ui.vertical(|ui| {
                                    crate::kit::set_width(ui, 266.);
                                    crate::layout::table_grid("top-down-system-characteristics").num_columns(2).striped(true)
.show(ui, |ui| {
                                            crate::theme::strong(ui, tr("System Characteristic"));
                                            crate::theme::strong(ui, tr("Value"));
                                            ui.end_row();
                                            for (i, (rating, name)) in ratings.iter().zip(top_down::SYSTEM_CHARACTERISTICS).enumerate() {
                                                if crate::file_grid::cell(ui, *chosen == i, name).clicked() {
                                                    *chosen = i;
                                                }
                                                ui.label(rating.to_string());
                                                ui.end_row();
                                            }
                                        })
.as_grid(ui, "System Characteristic");
                                    ui.label(influence_footer(total.as_ref().copied().unwrap_or(0)));
                                });
                                ui.vertical(|ui| {
                                    let i = (*chosen).min(13);
                                    let (about, value_text) = characteristic_text(i, ratings[i]);
                                    crate::layout::group_frame(ui).show(ui, |ui| {
                                        crate::kit::set_width(ui, 300.);
                                        crate::theme::strong(ui, top_down::SYSTEM_CHARACTERISTICS[i]);
                                        ui.add_sized([300., 90.], egui::Label::new(told(about)).wrap());
                                    });
                                    crate::kit::beside(ui, |ui| {
                                        crate::theme::group_box(ui, |ui| {
                                            crate::kit::set_width(ui, 70.);
                                            crate::theme::strong(ui, tr("Value"));
                                            for v in 0..=5u8 {
                                                ui.radio_value(&mut ratings[i], v, v.to_string());
                                            }
                                        });
                                        crate::theme::group_box(ui, |ui| {
                                            crate::kit::set_width(ui, 220.);
                                            crate::theme::strong(ui, tr("Value Description"));
                                            ui.add_sized([220., 130.], egui::Label::new(told(value_text)).wrap());
                                        });
                                    });
                                });
                            });
                            crate::kit::rule(ui);
                            crate::kit::at_right(ui, |ui| {
                                if crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(BUTTON)).clicked() {
                                    if let Ok(n) = total {
                                        points.total_degree_of_influence = n.to_string();
                                    }
                                    close_calculator = true;
                                }
                                crate::dialog_help::column_button(ui, "dlg-costs", BUTTON);
                            });
                        }
                    });
                    close_calculator |= crate::kit::dismissed(&shown);
                }
                if close_calculator {
                    *calculator = None;
                }
                if close {
                    // Close keeps what the window holds (the standard behaviour has no Cancel here); unreadable values are not taken.
                    if units.is_ok() {
                        d.points = Some(points.clone());
                    }
                    done = true;
                }
            }
            Sub::SaveAs { name, notes } => {
                // The 25.12 release TfrmEstSave "Save Estimate": the "Top Down Estimate" box with Estimate
                // Name, Assumptions and Notes and the read-only Adjusted Units; Save, Cancel and Help.
                let mut save = false;
                let adjusted = input.adjusted_units().map(units_shown).unwrap_or_default();
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-save-as")).show(ctx, |ui| {
                    crate::theme::heading(ui, "Save Estimate");
                    crate::kit::beside(ui, |ui| {
                        crate::theme::group_box(ui, |ui| {
                            crate::kit::set_width(ui, 372.);
                            crate::theme::strong(ui, tr("Top Down Estimate"));
                            crate::kit::rule(ui);
                            ui.label(tr("Estimate Name"));
                            let first = ui.add(egui::TextEdit::singleline(name).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).char_limit(top_down::MAX_NAME_CHARS)).accessible_name(tr("Estimate Name"));
                            crate::kit::first_field(ui, &first);
                            ui.label(tr("Assumptions and Notes"));
                            ui.add(egui::TextEdit::multiline(notes).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).desired_rows(6).char_limit(top_down::MAX_NOTES_CHARS))
.accessible_name(tr("Assumptions and Notes"));
                            crate::kit::row(ui, |ui| {
                                crate::kit::at_right(ui, |ui| {
                                    number_box(ui, &adjusted, "Adjusted Units");
                                    ui.label(tr("Adjusted Units"));
                                });
                            });
                        });
                        ui.vertical(|ui| {
                            save = crate::dialogs::side_button(ui, !name.trim().is_empty(), crate::kit::cmd("Save").min_size(BUTTON)).clicked();
                            done |= crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(BUTTON)).clicked();
                            crate::dialog_help::column_button(ui, "dlg-costs", BUTTON);
                        });
                    });
                    crate::dialog_help::topic_text(ui, "dlg-costs");
                });
                done |= crate::kit::dismissed(&shown);
                if save {
                    act = Some(Act::Run(Op::SaveEstimateAs { name: name.trim().to_owned(), notes: notes.clone(), input: input.clone(), date: now() }));
                    done = true;
                }
            }
            Sub::History { chosen, tab } => {
                // The 25.12 release TfrmEstProj "Estimation History": the grid
                // (WBS Code, Estimate Name, Applied, Resource, Adjusted Units), the General / Detail / Assumptions and
                // Notes tabs, and Close, Apply, Delete and Help (Apply and Delete need a chosen estimate).
                let store = top_down::read(doc);
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-history")).show(ctx, |ui| {
                    crate::theme::heading(ui, "Estimation History");
                    let history: &[SavedEstimate] = store.as_ref().map_or(&[], |s| s.history.as_slice());
                    if chosen.as_ref().is_some_and(|c| !history.iter().any(|h| h.id == *c)) {
                        *chosen = None;
                    }
                    if let Err(e) = &store {
                        ui.colored_label(CRITICAL, told(e));
                    }
                    crate::kit::beside(ui, |ui| {
                        ui.vertical(|ui| {
                            crate::kit::set_width(ui, 556.);
                            egui::ScrollArea::both().id_salt("top-down-history-list").max_height(157.).show(ui, |ui| {
                                ui.set_min_height(150.);
                                crate::layout::table_grid("top-down-history-grid").num_columns(HISTORY_COLUMNS.len()).striped(true)
.show(ui, |ui| {
                                        for head in HISTORY_COLUMNS {
                                            crate::theme::strong(ui, head);
                                        }
                                        ui.end_row();
                                        for h in history {
                                            let row = history_row(h);
                                            let on = chosen.as_deref() == Some(h.id.as_str());
                                            let fill = crate::file_grid::RowFill::begin(ui);
                                            for cell in &row {
                                                if fill.cell(ui, on, cell.as_str()).clicked() {
                                                    *chosen = Some(h.id.clone());
                                                }
                                            }
                                            ui.end_row();
                                        }
                                    })
.as_grid(ui, "Estimation History");
                            });
                            crate::kit::row(ui, |ui| {
                                ui.selectable_value(tab, HistoryTab::General, tr("General"));
                                ui.selectable_value(tab, HistoryTab::Detail, tr("Detail"));
                                ui.selectable_value(tab, HistoryTab::Notes, tr("Assumptions and Notes"));
                            });
                            crate::layout::group_frame(ui).show(ui, |ui| {
                                crate::kit::set_width(ui, 544.);
                                ui.set_min_height(140.);
                                let picked = history.iter().find(|h| chosen.as_deref() == Some(h.id.as_str()));
                                history_tab(ui, doc, picked, *tab);
                            });
                            if let Ok(s) = &store
                                && !s.estimates.is_empty()
                            {
                                ui.add_space(crate::layout::SP_SM);
                                crate::theme::strong(ui, tr("Earlier SAM estimates (per resource)"));
                                crate::layout::table_grid("top-down-sam-estimates").num_columns(4).striped(true)
.show(ui, |ui| {
                                        for e in &s.estimates {
                                            ui.label(format!("{}  {}", e.id, e.name));
                                            ui.label(trs(format!("{} rows under {}", e.rows.len(), e.scope_wbs)));
                                            if ui.add(crate::kit::cmd("Apply")).clicked() {
                                                act = Some(Act::Ask(Op::ApplySaved { id: e.id.clone() }));
                                            }
                                            if ui.add(crate::kit::cmd("Delete")).clicked() {
                                                act = Some(Act::Run(Op::RemoveEstimate { id: e.id.clone() }));
                                            }
                                            ui.end_row();
                                        }
                                    })
.as_grid(ui, "Earlier SAM estimates");
                            }
                        });
                        ui.vertical(|ui| {
                            done |= crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(BUTTON)).clicked();
                            ui.add_space(crate::layout::SP_MD);
                            let has = chosen.is_some();
                            if crate::dialogs::side_button(ui, has, crate::kit::cmd("Apply").min_size(BUTTON)).clicked()
                                && let Some(id) = chosen.clone()
                            {
                                act = Some(Act::Ask(Op::ApplyHistory { id, date: now() }));
                            }
                            if crate::dialogs::side_button(ui, has, crate::kit::cmd("Delete").min_size(BUTTON)).clicked()
                                && let Some(id) = chosen.clone()
                            {
                                act = Some(Act::Run(Op::RemoveHistory { id }));
                            }
                            ui.add_space(crate::layout::SP_MD);
                            crate::dialog_help::column_button(ui, "dlg-costs", BUTTON);
                        });
                    });
                    crate::dialog_help::topic_text(ui, "dlg-costs");
                });
                done |= crate::kit::dismissed(&shown);
                if matches!(act, Some(Act::Ask(_))) {
                    // The Apply question takes the History window's place.
                    done = true;
                }
            }
            Sub::ConfirmApply { op, text } => {
                let mut yes = false;
                let shown = crate::theme::Modal::new(egui::Id::unique("top-down-confirm-apply")).show(ctx, |ui| {
                    crate::theme::heading(ui, TITLE);
                    ui.set_max_width(420.);
                    ui.label(told(text.as_str()));
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        yes = ui.add(crate::kit::cmd("Yes")).clicked();
                        done |= ui.add(crate::kit::cmd("No")).clicked();
                    });
                });
                done |= crate::kit::dismissed(&shown);
                if yes {
                    act = Some(Act::Run(op.clone()));
                    done = true;
                }
            }
        }
        if done {
            d.sub = None;
        }
        act
    }

    /// Run one top-down command in the working copy. Applying reports how many assignments it
    /// changed and which activities it skipped.
    fn apply_top_down(&mut self, op: Op) -> Result<String, String> {
        if self.lan.active() {
            // Shared project: the server stages the operation; Review Changes lists it before Confirm commits it.
            self.queue_shared_top_down(op)?;
            return Ok("Sent to the server for a Preview; review it before it is committed.".into());
        }
        let report = match self.session.as_ref() {
            Some(s) => sam_commands::top_down::preview_op(s.document(), &op)?,
            None => None,
        };
        let saved = matches!(op, Op::SaveEstimateAs { .. });
        self.apply(Command::TopDown { op })?;
        Ok(match report {
            Some(r) => format!(
                "Top-down units written: {} assignments updated, {} created, {} activities skipped. Schedule (F9) to recalculate; Commit (F10) saves; Undo reverts.",
                r.updated,
                r.created,
                r.skipped.len()
),
            None if saved => "Estimate saved to the Estimation History. Commit (F10) saves it; Undo reverts it.".into(),
            None => "Done. Commit (F10) saves it; Undo reverts it.".into(),
        })
    }
}

/// The Estimation History's tab for the chosen saved estimate (empty boxes when none is chosen as expected).
fn history_tab(ui: &mut egui::Ui, doc: &ProjectDocument, h: Option<&SavedEstimate>, tab: HistoryTab) {
    let boxed = |ui: &mut egui::Ui, caption: &str, value: &str, width: f32| {
        ui.vertical(|ui| {
            ui.label(told(caption));
            let mut text = value.to_owned();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(crate::kit::within(ui, width))).accessible_name(told(caption));
        });
    };
    match tab {
        HistoryTab::General => {
            let v = h.map(|h| history_general(doc, h)).unwrap_or_default();
            crate::kit::row(ui, |ui| {
                boxed(ui, "Estimate Name", &v[0], 290.);
                ui.add_space(crate::layout::SP_XS);
                boxed(ui, "Method", &v[1], 120.);
            });
            crate::kit::row(ui, |ui| {
                boxed(ui, "WBS", &v[2], 110.);
                boxed(ui, "Resource", &v[3], 110.);
                boxed(ui, "Total Activities", &v[4], 80.);
                boxed(ui, "Date", &v[5], 80.);
            });
        }
        HistoryTab::Detail => {
            let units = h.map(history_units).unwrap_or_default();
            let details = h.map(history_details).unwrap_or_default();
            crate::kit::beside(ui, |ui| {
                crate::theme::group_box(ui, |ui| {
                    crate::kit::set_width(ui, 300.);
                    crate::theme::strong(ui, tr("Units"));
                    for (caption, value, suffix) in [("Units", &units[0], ""), ("Adjustment", &units[1], "%"), ("Adjusted Units", &units[2], "")] {
                        crate::kit::row(ui, |ui| {
                            ui.add_sized([170., 22.], egui::Label::new(told(caption)));
                            number_box(ui, value, caption);
                            ui.label(suffix);
                        });
                    }
                });
                crate::theme::group_box(ui, |ui| {
                    crate::kit::set_width(ui, 220.);
                    if details.is_empty() {
                        crate::theme::strong(ui, tr("No Details"));
                    } else {
                        crate::layout::table_grid("top-down-history-details").num_columns(2).striped(true).show(ui, |ui| {
                            for (caption, value) in &details {
                                ui.label(told(*caption));
                                ui.label(value);
                                ui.end_row();
                            }
                        }).as_grid(ui, "Details");
                    }
                });
            });
        }
        HistoryTab::Notes => {
            let mut text = h.map(|h| h.notes.clone()).unwrap_or_default();
            ui.add_enabled(false, egui::TextEdit::multiline(&mut text).desired_width(crate::kit::within(ui, 530.)).desired_rows(6)).accessible_name(tr("Assumptions and Notes"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            scope: "W1".into(),
            kind: UnitKind::Nonlabor,
            resource: Some("PUMP".into()),
            units: " 400 ".into(),
            adjust: true,
            percent: " 50 ".into(),
..Draft::default()
        }
    }

    #[test]
    fn the_window_opens_as_reference_does() {
        let d = Draft { scope: "P".into(), units: "0".into(), percent: "0".into(), ..Draft::default() };
        let input = input_of(&d);
        assert_eq!((input.kind, input.method), (UnitKind::Labor, Method::PriorExperience));
        assert_eq!(input.resource_id, None);
        assert_eq!(input.adjustment_percent, None, "Apply adjustment starts off");
        assert_eq!(input.adjusted_units(), Ok(0));
    }

    #[test]
    fn the_input_trims_the_typed_numbers_and_carries_the_adjustment_only_when_marked() {
        let mut d = draft();
        let input = input_of(&d);
        assert_eq!(input.estimated_units, "400");
        assert_eq!(input.adjustment_percent.as_deref(), Some("50"));
        assert_eq!(input.adjusted_units(), Ok(60_000), "The standard example: 400 units with 50 % gives 600");
        d.adjust = false;
        assert_eq!(input_of(&d).adjustment_percent, None);
        assert!(matches!(save_as_op(&d, " Plan A ", "n", "2026-11-23 19:30"), Op::SaveEstimateAs { name, date, .. } if name == "Plan A" && date == "2026-11-23 19:30"));
        assert!(matches!(apply_op(&d), Op::ApplyEstimate { input } if input.scope_wbs == "W1" && input.resource_id.as_deref() == Some("PUMP")));
    }

    #[test]
    fn units_show_without_trailing_zeros() {
        assert_eq!(units_shown(13_600), "136");
        assert_eq!(units_shown(13_650), "136.5");
        assert_eq!(units_shown(13_625), "136.25");
        assert_eq!(units_shown(0), "0");
    }

    #[test]
    fn the_apply_question_says_what_is_written() {
        let applied = sam_commands::top_down::Applied { updated: 5, created: 0, skipped: vec![] };
        assert_eq!(
            apply_question(&applied, "600"),
            "Apply 600 units? The remaining units of 5 assignments in scope are replaced (and their planned units on Not Started activities). Undo reverts it."
);
    }

    #[test]
    fn function_point_counts_read_blank_as_zero_and_refuse_text() {
        let mut typed: [[String; 3]; 5] = Default::default();
        typed[0][1] = "2".into();
        typed[3][2] = " 1 ".into();
        let counts = counts_of(&typed).unwrap();
        // Internal Logical File Average x 10, External Output High x 7 (the standard Data & Transactions weights).
        assert_eq!(top_down::unadjusted_count(&counts), 2 * 10 + 7);
        typed[1][0] = "x".into();
        assert!(counts_of(&typed).is_err());
    }

    #[test]
    fn the_history_row_and_tabs_show_reference_columns() {
        let input = EstimateInput { scope_wbs: "W1".into(), resource_id: Some("CREW".into()), estimated_units: "400".into(), adjustment_percent: Some("50".into()), ..EstimateInput::default() };
        let h = SavedEstimate { id: "1".into(), name: "Plan A".into(), notes: String::new(), input, total_activities: 3, date: "2026-11-23 19:30".into(), applied: true };
        assert_eq!(HISTORY_COLUMNS, ["WBS Code", "Estimate Name", "Applied", "Resource", "Adjusted Units"]);
        assert_eq!(history_row(&h), ["W1".to_owned(), "Plan A".into(), "Yes".into(), "CREW".into(), "600".into()]);
        assert_eq!(history_units(&h), ["400".to_owned(), "50".into(), "600".into()]);
        assert!(history_details(&h).is_empty(), "prior experience: No Details");
    }

    #[test]
    fn the_function_point_window_prints_reference_formula_and_footer() {
        let p = FunctionPoints { unadjusted_count: "120".into(), total_degree_of_influence: "42".into(), ..FunctionPoints::default() };
        assert_eq!(formula_line(&p), "120 X ( 0.65 + (0.01 X 42 ))=");
        assert_eq!(influence_footer(42), "Total Degree of Influence (TDI): 42out of 70");
        assert_eq!(top_down::degree_of_influence(&[top_down::DEFAULT_RATING; 14]), Ok(42), "every characteristic opens at 3");
        assert_eq!(FunctionPoints::default().estimated_units(), Ok(0), "the window opens at 0");
    }

    #[test]
    fn trees_list_children_under_their_parents() {
        let items = [("B", Some("A")), ("A", None), ("C", Some("A")), ("D", Some("B"))];
        let rows = tree_rows(items.iter().map(|(i, p)| (*i, *p)));
        assert_eq!(rows, vec![("A", 0), ("B", 1), ("D", 2), ("C", 1)]);
    }
}
