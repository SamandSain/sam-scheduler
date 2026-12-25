//! Budget Log, Spending Plan, Budget Summary, Dates, Funding, Codes, Defaults, Resources, Settings, Calculations;
//! Resources, Settings and Calculations tabs are edited in place as the standard are.
use crate::lang::{told, tr};
use crate::app::App;
use crate::dialogs::Dialog;
use crate::menus::{Body, Cmd};
use eframe::egui;
use sam_domain::{finance::{self, Record, Scope}, project_record, structure_codes::{Codes, Subject}, workspace::ProjectDocument};

pub(crate) fn is_project_tab(body: Body) -> bool {
    matches!(body, Body::Notebook | Body::BudgetLog | Body::SpendingPlan | Body::BudgetSummary | Body::Funding | Body::Codes
        | Body::Resources | Body::Settings | Body::Calculations)
}

/// An amount in the user's Currency format (fmtsweep).
fn money(m: &sam_domain::costs::Money) -> String { crate::rate_display::money(&m.currency, &m.amount) }

fn option_money(m: &Option<sam_domain::costs::Money>) -> String { m.as_ref().map_or_else(String::new, money) }

/// The project-level records of one tab, as table rows (header, cells).
pub(crate) fn rows(doc: &ProjectDocument, body: Body) -> (Vec<&'static str>, Vec<Vec<String>>) {
    rows_in(doc, body, &Scope::Project)
}

/// The records of one tab for a scope.
pub(crate) fn rows_in(doc: &ProjectDocument, body: Body, of: &Scope) -> (Vec<&'static str>, Vec<Vec<String>>) {
    let records = finance::read(doc).unwrap_or_default();
    match body {
        Body::BudgetLog => (
            // The standard Budget Change Log columns, in its order (c04-wbs-budget-log).
            vec!["Date", "Amount", "Responsible", "Status", "Reason", "Change Number"],
            records.iter().filter_map(|r| match r {
                Record::BudgetLog { id, scope, date, currency, amount, status, responsible, reason } if scope == of => Some(vec![
                    crate::rate_display::date(date), crate::rate_display::money(currency, amount),
                    responsible.clone().unwrap_or_default(), status.words().to_owned(), reason.clone().unwrap_or_default(), id.clone(),
                ]),
                _ => None,
            }).collect(),
),
        Body::SpendingPlan => (
            vec!["Date", "Amount"],
            records.iter().filter_map(|r| match r {
                Record::Spending { scope, date, amount, .. } if scope == of => Some(vec![crate::rate_display::date(date), money(amount)]),
                _ => None,
            }).collect(),
),
        Body::BudgetSummary => (
            vec!["Original Budget", "Current Budget"],
            records.iter().filter_map(|r| match r {
                Record::Budget { scope, original, current } if scope == of => Some(vec![option_money(original), option_money(current)]),
                _ => None,
            }).collect(),
),
        Body::Funding => (
            vec!["Funding Source", "Amount", "Fund Share"],
            records.iter().filter_map(|r| match r {
                Record::Funding { source_id, amount, share_percent } => {
                    let name = records.iter().find_map(|s| match s {
                        Record::Source { id, name, .. } if id == source_id => Some(name.clone()),
                        _ => None,
                    }).unwrap_or_else(|| source_id.clone());
                    Some(vec![name, money(amount), share_percent.clone().unwrap_or_default()])
                }
                _ => None,
            }).collect(),
),
        Body::Codes => (
            vec!["Project Code", "Code Value", "Code Description"],
            Codes::read(doc).map(|codes| codes.assignments.iter()
.filter(|a| a.subject == Subject::Project && a.subject_id == doc.input.project.id)
.map(|a| {
                    let kind = codes.code_type(Subject::Project, &a.code_id);
                    let description = kind.and_then(|k| k.values.iter().find(|v| v.id == a.value_id)).map(|v| v.description.clone()).unwrap_or_default();
                    vec![kind.map_or_else(|| a.code_id.clone(), |k| if k.name.is_empty() { k.id.clone() } else { k.name.clone() }), a.value_id.clone(), description]
                }).collect()).unwrap_or_default(),
),
        _ => (Vec::new(), Vec::new()),
    }
}

/// An amount as whole units times 10 000 (exact, four decimals), None when it is not a plain decimal.
fn scaled(amount: &str) -> Option<i128> {
    let text = amount.trim();
    let (negative, text) = text.strip_prefix('-').map_or((false, text), |t| (true, t));
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() && fraction.is_empty() { return None; }
    let whole: i128 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let mut digits: String = fraction.chars().take(4).collect();
    if !digits.chars().all(|c| c.is_ascii_digit()) { return None; }
    while digits.len() < 4 { digits.push('0'); }
    let value = whole * 10_000 + digits.parse::<i128>().ok()?;
    Some(if negative { -value } else { value })
}

#[cfg(test)]
pub(crate) fn scaled_for_test(amount: &str) -> Option<i128> { scaled(amount) }

#[cfg(test)]
pub(crate) fn unscaled_for_test(value: i128) -> String { unscaled(value) }

/// [`scaled`] back to text for the money formatter.
fn unscaled(value: i128) -> String {
    let (sign, v) = if value < 0 { ("-", -value) } else { ("", value) };
    format!("{sign}{}.{:04}", v / 10_000, v % 10_000)
}

/// The project's currency: that of its first budget or plan record, else blank (the formatter's default).
fn finance_currency(records: &[Record]) -> String {
    records.iter().find_map(|r| match r {
        Record::Budget { current: Some(m), .. } | Record::Budget { original: Some(m), .. } => Some(m.currency.clone()),
        Record::Spending { amount, .. } | Record::Benefit { amount, .. } => Some(amount.currency.clone()),
        _ => None,
    }).unwrap_or_else(crate::rate_display::base_currency)
}

/// Whether `candidate` lies directly under `of`: every WBS element under the project, the child elements under a WBS element.
fn is_under(d: &ProjectDocument, of: &Scope, candidate: &Scope) -> bool {
    match (of, candidate) {
        (Scope::Project, Scope::Wbs { .. }) => true,
        (Scope::Wbs { id }, Scope::Wbs { id: other }) => d.input.wbs.iter().any(|w| w.id == *other && w.parent.as_deref() == Some(id.as_str())),
        _ => false,
    }
}

/// Sum of the spending (or benefit) amounts of one scope (`own`) or of the scopes under it (the tally).
fn plan_total(d: &ProjectDocument, records: &[Record], benefit: bool, of: &Scope, own: bool) -> i128 {
    records.iter().filter_map(|r| match r {
        Record::Spending { scope, amount, .. } if !benefit && if own { scope == of } else { is_under(d, of, scope) } => scaled(&amount.amount),
        Record::Benefit { scope, amount, .. } if benefit && if own { scope == of } else { is_under(d, of, scope) } => scaled(&amount.amount),
        _ => None,
    }).sum()
}

/// The 25.12 release's Projects > Budget Summary: Budget, Variance, Spending Plan and Benefit Plan group boxes of read-only
/// the tallies are the WBS elements' own plans, the variance is current budget less the spending plan).
fn budget_summary_boxes(ui: &mut egui::Ui, d: &ProjectDocument, of: &Scope) {
    let records = finance::read(d).unwrap_or_default();
    let currency = finance_currency(&records);
    let current = records.iter().find_map(|r| match r {
        Record::Budget { scope, current, .. } if scope == of => current.as_ref().and_then(|m| scaled(&m.amount)),
        _ => None,
    }).unwrap_or(0);
    let distributed: i128 = records.iter().filter_map(|r| match r {
        Record::Budget { scope, current: Some(m), .. } if is_under(d, of, scope) => scaled(&m.amount),
        _ => None,
    }).sum();
    let spending = plan_total(d, &records, false, of, true);
    let spending_tally = plan_total(d, &records, false, of, false);
    let benefit = plan_total(d, &records, true, of, true);
    let benefit_tally = plan_total(d, &records, true, of, false);
    let show = |v: i128| crate::rate_display::money(&currency, &unscaled(v));
    let groups: [(&str, Vec<(&str, i128)>); 4] = [
        ("Budget", vec![("Current Budget", current), ("Unallocated Budget", current - distributed), ("Distributed Current Budget", distributed)]),
        ("Variance", vec![("Current Variance", current - spending)]),
        ("Spending Plan", vec![("Total Spending Plan", spending), ("Undistributed Current Variance", spending - spending_tally), ("Total Spending Plan Tally", spending_tally)]),
        ("Benefit Plan", vec![("Total Benefit Plan", benefit), ("Total Benefit Plan Tally", benefit_tally)]),
    ];
    ui.horizontal_top(|ui| {
        for (title, boxes) in groups {
            crate::layout::group(ui, |ui| {
                ui.set_min_width(150.);
                ui.vertical(|ui| {
                    crate::theme::strong(ui, told(title));
                    ui.add_space(crate::layout::SP_XS);
                    for (caption, value) in boxes {
                        ui.label(told(caption));
                        crate::compat_fields::shown_field(ui, &show(value), caption, 110.);
                        ui.add_space(crate::layout::SP_XS);
                    }
                });
            });
        }
    });
}

/// The standard Spending Plan grid: Date, Spending Plan, Spending Plan Tally, Undistributed Current Variance, Benefit Plan,
/// Benefit Plan Tally, Benefit Variance; a Total row first, then one row per month that has a spending or benefit
/// amount (the project's own plan; the tally is the WBS elements' amounts of that month).
fn spending_plan_rows(d: &ProjectDocument) -> (Vec<&'static str>, Vec<Vec<String>>) {
    let records = finance::read(d).unwrap_or_default();
    let currency = finance_currency(&records);
    let show = |v: i128| crate::rate_display::money(&currency, &unscaled(v));
    // month key (yyyy-mm) -> [plan, tally, benefit, benefit tally]
    let mut months: std::collections::BTreeMap<String, [i128; 4]> = Default::default();
    for r in &records {
        let (scope, date, amount, benefit) = match r {
            Record::Spending { scope, date, amount, .. } => (scope, date, amount, false),
            Record::Benefit { scope, date, amount, .. } => (scope, date, amount, true),
            _ => continue,
        };
        let Some(v) = scaled(&amount.amount) else { continue };
        let key: String = date.chars().take(7).collect();
        let slot = usize::from(benefit) * 2 + usize::from(*scope != Scope::Project);
        months.entry(key).or_default()[slot] += v;
    }
    let header = vec!["Date", "Spending Plan", "Spending Plan Tally", "Undistributed Current Variance", "Benefit Plan", "Benefit Plan Tally", "Benefit Variance"];
    let line = |label: String, m: [i128; 4]| vec![label, show(m[0]), show(m[1]), show(m[0] - m[1]), show(m[2]), show(m[3]), show(m[2] - m[3])];
    let mut total = [0i128; 4];
    for m in months.values() { for i in 0..4 { total[i] += m[i]; } }
    let mut data = vec![line("Total".into(), total)];
    for (key, m) in &months {
        let label = key.split_once('-').map_or_else(|| key.clone(), |(y, mo)| {
            let name = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
.get(mo.parse::<usize>().unwrap_or(0).wrapping_sub(1)).copied().unwrap_or(mo);
            format!("{} - {name}", y.get(2..).unwrap_or(y))
        });
        data.push(line(label, *m));
    }
    (header, data)
}

/// One table of a record tab: the header and the rows, or the standard empty grid when there are none. A click on a row picks it
/// (r18: the tabs' Delete, Remove and Move buttons act on the picked row); the picked row's place, if any.
fn record_table(ui: &mut egui::Ui, salt: &str, header: &[&str], data: &[Vec<String>], grid: &str) -> Option<usize> {
    let key = egui::Id::new(("record-tab-picked", salt));
    let mut picked: Option<usize> = ui.ctx().data(|d| d.get_temp(key)).filter(|i: &usize| *i < data.len());
    use crate::grid_role::GridRole;
    // A framed table with its headings on a tinted band, and a plain sentence when it holds nothing (r14 mainwin: bare
    // headings over a blank pane read as unfinished).
    egui::Frame::new().stroke(egui::Stroke::new(1., crate::theme::BORDER)).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        egui::Frame::new().fill(crate::theme::HEAD).inner_margin(egui::Margin::symmetric(4, 3)).show(ui, |ui| {
            crate::layout::table_grid(salt).num_columns(header.len().max(1)).striped(true).min_col_width(90.).show(ui, |ui| {
                for title in header { crate::theme::strong(ui, told(*title)); }
                ui.end_row();
                for (i, row) in data.iter().enumerate() {
                    for cell in row {
                        if ui.selectable_label(picked == Some(i), cell).clicked() {
                            picked = Some(i);
                        }
                    }
                    ui.end_row();
                }
            }).as_grid(ui, grid);
        });
        if data.is_empty() {
            ui.weak(tr("Nothing recorded yet."));
        }
    });
    ui.ctx().data_mut(|d| match picked {
        Some(i) => { d.insert_temp(key, i); }
        None => { d.remove::<usize>(key); }
    });
    picked
}

/// The budget record behind each row of a record tab, in the rows' order: its key and how the Remove question names it.
fn row_records(doc: &ProjectDocument, body: Body, of: &Scope) -> Vec<(String, String)> {
    let records = finance::read(doc).unwrap_or_default();
    records.iter().filter_map(|r| match (body, r) {
        (Body::BudgetLog, Record::BudgetLog { id, scope, .. }) if scope == of => Some((r.key(), format!("budget change {id}"))),
        (Body::Funding, Record::Funding { source_id, .. }) => {
            let name = records.iter().find_map(|s| match s {
                Record::Source { id, name, .. } if id == source_id => Some(name.clone()),
                _ => None,
            }).unwrap_or_else(|| source_id.clone());
            Some((r.key(), format!("the funding from {name}")))
        }
        (Body::WbsMilestones, Record::WbsMilestone { wbs_id, name, .. }) if matches!(of, Scope::Wbs { id } if id == wbs_id) => {
            Some((r.key(), format!("WBS milestone {name}")))
        }
        _ => None,
    }).collect()
}

impl App {
    /// Delete on a record tab: the Budget window opens on the picked record's Remove question (its checks and review run
    /// there, as for a Remove in the window itself).
    fn remove_tab_record(&mut self, tab: crate::finance_ui::Tab, record: (String, String)) {
        let mut manager = crate::finance_ui::Manager::new(tab);
        manager.remove = Some(crate::finance_ui::Removal { key: record.0, text: record.1 });
        self.open_dialog(Dialog::Finance { manager: Box::new(manager) });
    }

    /// window that edits them (Budget Log, Spending Plan and Budget Summary: Enterprise's budget window, whose forms take a
    /// WBS scope; WBS Milestones: the WBS Earned Value window). Notebook shows the project's notebook on the project's own
    /// element (the standard behaviour keeps the project notebook on the root WBS, project_options.rs) and is edited in place for every other
    /// element.
    pub(crate) fn wbs_tab_body(&mut self, ui: &mut egui::Ui, body: Body, d: &ProjectDocument, wbs: &sam_domain::schedule::Wbs, editable: bool) {
        let scope = Scope::Wbs { id: wbs.id.clone() };
        match body {
            Body::Notebook if wbs.parent.is_some() => self.wbs_notebook_in_place(ui, d, &wbs.id, editable),
            Body::Notebook => {
                let topics: Vec<Vec<String>> = project_record::effective(d).options.notebook.iter()
.map(|t| vec![t.topic.clone(), sam_domain::rich_text::to_plain(&t.html)]).collect();
                let _ = record_table(ui, "wbs-tab-notebook", &["Notebook Topic", "Notes"], &topics, "Notebook");
                if editable && ui.add(crate::kit::cmd("Edit Project Details…")).clicked() {
                    let draft = crate::project_fields_ui::Draft::new(d, crate::project_fields_ui::Tab::Notebook);
                    self.open_dialog(Dialog::ProjectFields { draft: Box::new(draft) });
                }
            }
            Body::BudgetSummary => budget_summary_boxes(ui, d, &scope),
            Body::BudgetLog | Body::SpendingPlan => {
                if body == Body::BudgetLog {
                    // The standard Original, Current and Proposed Budget boxes above the Budget Change Log (C04).
                    let (_, summary) = rows_in(d, Body::BudgetSummary, &scope);
                    // The standard behaviour shows $0.00 in each box when the element has no budget.
                    let zero = crate::rate_display::money(&crate::rate_display::base_currency(), "0");
                    let (original, current) = summary.first().map_or((zero.clone(), zero), |r| (r[0].clone(), r[1].clone()));
                    ui.horizontal(|ui| {
                        ui.label(tr("Original Budget:"));
                        crate::compat_fields::shown_field(ui, &original, "Original Budget", 110.);
                        ui.label(tr("Current Budget:"));
                        crate::compat_fields::shown_field(ui, &current, "Current Budget", 110.);
                        // No pending change is recorded apart from the log, so the proposed budget is the current one.
                        ui.label(tr("Proposed Budget:"));
                        crate::compat_fields::shown_field(ui, &current, "Proposed Budget", 110.);
                    });
                    ui.add_space(crate::layout::SP_XS);
                    crate::theme::strong(ui, tr("Budget Change Log"));
                }
                let (header, data) = rows_in(d, body, &scope);
                let grid = if body == Body::BudgetLog { "Budget Change Log" } else { "Spending Plan" };
                let picked = record_table(ui, &format!("wbs-tab-{grid}"), &header, &data, grid);
                ui.add_space(crate::layout::SP_SM);
                if body == Body::BudgetLog {
                    let target = picked.and_then(|i| row_records(d, body, &scope).into_iter().nth(i));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(editable, crate::kit::cmd("Add")).clicked() { self.run(Cmd::Finance(2), ui.ctx()); }
                        if ui.add_enabled(editable && target.is_some(), crate::kit::cmd("Delete")).on_disabled_hover_text(tr("Select a budget change first")).clicked()
                            && let Some(t) = target
                        {
                            self.remove_tab_record(crate::finance_ui::Tab::Budget, t);
                        }
                    });
                } else if editable && ui.add(crate::kit::cmd("Edit Budget and Spending…")).clicked() {
                    self.run(Cmd::Finance(2), ui.ctx());
                }
            }
            // The 25.12 release (c04-wbs-milestones): the % Complete box over the grid (WBS Milestone, Weight, Completed) with
            // Add, Delete and the two move buttons under it (Delete and the moves greyed with no row picked).
            Body::WbsMilestones => {
                let records = finance::read(d).unwrap_or_default();
                let data: Vec<Vec<String>> = records.iter().filter_map(|r| match r {
                    Record::WbsMilestone { wbs_id, name, weight, .. } if *wbs_id == wbs.id => {
                        Some(vec![name.clone(), weight.to_string(), String::new()])
                    }
                    _ => None,
                }).collect();
                ui.horizontal(|ui| {
                    ui.label(tr("% Complete"));
                    crate::compat_fields::shown_field(ui, "0%", "% Complete", 80.);
                });
                ui.add_space(crate::layout::SP_XS);
                let picked = record_table(ui, "wbs-tab-milestones", &["WBS Milestone", "Weight", "Completed"], &data, "WBS Milestones");
                let target = picked.and_then(|i| row_records(d, body, &scope).into_iter().nth(i));
                ui.add_space(crate::layout::SP_SM);
                ui.horizontal(|ui| {
                    if ui.add_enabled(editable, crate::kit::cmd("Add")).clicked() { self.run(Cmd::WbsEarnedValue, ui.ctx()); }
                    if ui.add_enabled(editable && target.is_some(), crate::kit::cmd("Delete")).on_disabled_hover_text(tr("Select a WBS milestone first")).clicked()
                        && let Some(t) = target
                    {
                        self.remove_tab_record(crate::finance_ui::Tab::Budget, t);
                    }
                    let order = "SAM keeps WBS milestones in the order they were added; their weights set the % complete";
                    ui.add_enabled(false, crate::kit::cmd("Move Up")).on_disabled_hover_text(order);
                    ui.add_enabled(false, crate::kit::cmd("Move Down")).on_disabled_hover_text(order);
                });
            }
            _ => {}
        }
    }

    pub(crate) fn project_tab_body(&mut self, ui: &mut egui::Ui, body: Body, d: &ProjectDocument) {
        let record = project_record::effective(d);
        let editable = self.lan.description().is_none() && self.can_edit_project();
        match body {
            // The 25.12 release (C04 c04-projects-budget-summary): four group boxes of read-only amounts, built from the capture.
            Body::BudgetSummary => budget_summary_boxes(ui, d, &Scope::Project),
            // The standard Spending Plan grid: one row per month beside a Total row (c04-projects-spending-plan).
            Body::SpendingPlan => {
                let (header, data) = spending_plan_rows(d);
                let _ = record_table(ui, "project-tab-spending", &header, &data, "Spending Plan");
                ui.add_space(crate::layout::SP_SM);
                if editable && ui.add(crate::kit::cmd("Edit Budget and Spending…")).clicked() { self.run(Cmd::Finance(2), ui.ctx()); }
            }
            Body::BudgetLog => {
                let (header, data) = rows(d, body);
                let picked = record_table(ui, "project-tab-budget-log", &header, &data, "Budget Change Log");
                let target = picked.and_then(|i| row_records(d, body, &Scope::Project).into_iter().nth(i));
                ui.add_space(crate::layout::SP_SM);
                ui.horizontal(|ui| {
                    if ui.add_enabled(editable, crate::kit::cmd("Add")).clicked() { self.run(Cmd::Finance(2), ui.ctx()); }
                    if ui.add_enabled(editable && target.is_some(), crate::kit::cmd("Delete")).on_disabled_hover_text(tr("Select a budget change first")).clicked()
                        && let Some(t) = target
                    {
                        self.remove_tab_record(crate::finance_ui::Tab::Budget, t);
                    }
                });
            }
            // The standard Funding grid with Add / Delete under it; Codes with Assign / Remove (Delete / Remove greyed with no row picked).
            Body::Funding | Body::Codes => {
                let (header, data) = rows(d, body);
                let name = if body == Body::Funding { "Funding" } else { "Codes" };
                let picked = record_table(ui, &format!("project-tab-{name}"), &header, &data, name);
                ui.add_space(crate::layout::SP_SM);
                let (first, second, cmd) = if body == Body::Funding { ("Add", "Delete", Cmd::Finance(1)) } else { ("Assign", "Remove", Cmd::ProjectCodes) };
                ui.horizontal(|ui| {
                    if ui.add_enabled(editable, crate::kit::cmd(first)).clicked() { self.run(cmd, ui.ctx()); }
                    if body == Body::Funding {
                        let target = picked.and_then(|i| row_records(d, body, &Scope::Project).into_iter().nth(i));
                        if ui.add_enabled(editable && target.is_some(), crate::kit::cmd(second)).on_disabled_hover_text(tr("Select a funding row first")).clicked()
                            && let Some(t) = target
                        {
                            self.remove_tab_record(crate::finance_ui::Tab::Funding, t);
                        }
                    } else if ui.add_enabled(editable && picked.is_some(), crate::kit::cmd(second))
.on_hover_text(tr("Opens Project Codes, where the picked code is removed"))
.on_disabled_hover_text(tr("Select a code row first"))
.clicked()
                    {
                        self.run(cmd, ui.ctx());
                    }
                });
            }
            // The standard Resources, Settings and Calculations tabs, edited in place: project_fields_ui/inplace.rs.
            Body::Resources | Body::Settings | Body::Calculations => self.project_switches_in_place(ui, body, d, editable),
            Body::Notebook => {
                crate::layout::form_grid("project-tab-fields").num_columns(2).show(ui, |ui| {
                    if record.options.notebook.is_empty() {
                        ui.label(tr("Topics"));
                        ui.label(tr("None recorded for this project."));
                        ui.end_row();
                    }
                    for topic in &record.options.notebook {
                        ui.label(&topic.topic);
                        ui.label(sam_domain::rich_text::to_plain(&topic.html));
                        ui.end_row();
                    }
                });
                ui.add_space(crate::layout::SP_SM);
                if editable && ui.add(crate::kit::cmd("Edit Project Details…")).clicked() {
                    let draft = crate::project_fields_ui::Draft::new(d, crate::project_fields_ui::Tab::Notebook);
                    self.open_dialog(Dialog::ProjectFields { draft: Box::new(draft) });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_tabs_follow_reference_order() {
        let captions: Vec<_> = crate::menus::PROJECT_TABS.iter().map(|t| t.caption).collect();
        assert_eq!(captions, ["General", "Notebook", "Budget Log", "Spending Plan", "Budget Summary", "Dates", "Funding", "Codes", "Defaults", "Resources", "Settings", "Calculations"]);
        assert!(crate::menus::PROJECT_TABS.iter().filter(|t| is_project_tab(t.body)).count() >= 9);
    }
}
