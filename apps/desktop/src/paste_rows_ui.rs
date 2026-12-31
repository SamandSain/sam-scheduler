//! Edit > Paste with rows copied in Excel, or in any other table:
//! the Paste Rows window shows how SAM read them, and one press adds the activities, their relationships and, if wanted, their
//! dates, as one step to undo. What the columns are is worked out in `sam_commands::pasted_rows`. Copying activities in SAM hands
//! the same table to Excel.
use crate::{app::App, dialogs::Dialog, kit::{self, Btn, Col}, lang::{told, tr, trs}, layout::{SP_SM, SP_XS}, rate_display, theme};
use eframe::egui;
use sam_commands::pasted_rows::{Kind, Pasted, Plan, Reading, Unit};
use sam_domain::user_preferences::DateOrder;

const VISIBLE: usize = 10;
/// The table's room; wider ones scroll.
const WIDEST: f32 = 860.;

#[derive(Debug)]
pub(crate) struct PasteRows {
    pasted: Pasted,
    reading: Reading,
    plan: Result<Plan, String>,
    wbs: String,
    place: String,
    schedule: bool,
    /// The columns' widths, measured once for each way of reading.
    widths: Vec<f32>,
    error: Option<String>,
}

/// "1 activity" or "12 activities", each a sentence of its own in every language.
fn counted(count: usize, one: &str, many: &str) -> String { if count == 1 { tr(one).to_owned() } else { trs(many.replacen("{}", &count.to_string(), 1)) } }

/// A length of time with its unit, whatever the preferences say: this window is about what a number counts.
fn length(minutes: i64) -> String { rate_display::time_with_unit(minutes) }

impl PasteRows {
    pub(crate) fn new(app: &App, pasted: Pasted) -> Result<Self, String> {
        let doc = app.session.as_ref().ok_or("Open a project first.")?.document();
        let wbs = doc.input.activities.iter().find(|a| a.id == app.selected).map(|a| a.wbs.clone())
.or_else(|| doc.wbs_names.contains_key(&app.selected_wbs).then(|| app.selected_wbs.clone()))
.unwrap_or_else(|| app.project_root());
        let place = doc.wbs_names.get(&wbs).filter(|name| !name.is_empty()).unwrap_or(&wbs).clone();
        let day_first = rate_display::date_format().is_none_or(|dates| dates.order != DateOrder::MonthDayYear);
        let reading = pasted.guess(day_first);
        let plan = pasted.plan(doc, &reading);
        Ok(Self { pasted, reading, plan, wbs, place, schedule: true, widths: Vec::new(), error: None })
    }

    fn read_again(&mut self, app: &App) {
        self.plan = app.session.as_ref().ok_or_else(|| "Open a project first.".to_owned()).and_then(|s| self.pasted.plan(s.document(), &self.reading));
        self.widths.clear();
        self.error = None;
    }

    /// The place of each row the list shows in `pasted.lines`.
    fn lines(&self) -> Vec<usize> {
        match &self.plan {
            Ok(plan) => plan.rows.iter().filter_map(|row| self.pasted.lines.binary_search_by_key(&row.line, |line| line.at).ok()).collect(),
            Err(_) => (usize::from(self.reading.headings)..self.pasted.lines.len()).collect(),
        }
    }

    /// The row as SAM will add it: a first cell for a new Activity ID when no column brings one, then each copied column.
    fn cells(&self, n: usize, line: usize) -> Vec<(String, egui::Color32)> {
        let raw = &self.pasted.lines[line].cells;
        let row = self.plan.as_ref().ok().and_then(|plan| plan.rows.get(n));
        let mut out = Vec::with_capacity(raw.len() + 1);
        if !self.reading.kinds.contains(&Kind::Id) { out.push((row.map(|row| row.id.clone()).unwrap_or_default(), theme::SECONDARY)); }
        for (col, (kind, cell)) in self.reading.kinds.iter().zip(raw).enumerate() {
            let Some(row) = row else { out.push((cell.clone(), theme::INK)); continue };
            let unread = row.problems.iter().any(|(at, _)| *at == col);
            let text = match kind {
                Kind::Id => row.id.clone(),
                Kind::Name => row.name.clone(),
                Kind::Duration if !unread => length(i64::from(row.duration.minutes())),
                Kind::Predecessors if !unread => row.links.iter().map(|link| {
                    let kind = if link.kind == "FS" && link.lag.minutes() == 0 { String::new() } else { format!(" {}", link.kind) };
                    let lag = match link.lag.minutes() { 0 => String::new(), m => format!(" {}{}", if m > 0 { "+" } else { "-" }, length(i64::from(m.abs()))) };
                    format!("{}{kind}{lag}", link.from)
                }).collect::<Vec<_>>().join(", "),
                Kind::Start if !unread => row.start.as_deref().map(rate_display::date).unwrap_or_default(),
                _ => cell.clone(),
            };
            let usual = *kind == Kind::Duration && row.usual;
            out.push((text, if unread { theme::CRITICAL } else if usual || matches!(kind, Kind::Unused | Kind::Number) { theme::SECONDARY } else { theme::INK }));
        }
        out
    }

    fn table(&mut self, app: &App, ui: &mut egui::Ui) {
        let lines = self.lines();
        let brings = self.reading.kinds.contains(&Kind::Id);
        let titles: Vec<&'static str> = (!brings).then_some("Activity ID").into_iter().chain(self.reading.kinds.iter().map(|kind| kind.label())).collect();
        if self.widths.len() != titles.len() {
            // A long table is measured by its first rows; a longer text further down is cut, and whole under the pointer.
            let shown: Vec<Vec<(String, egui::Color32)>> = lines.iter().take(200).enumerate().map(|(n, line)| self.cells(n, *line)).collect();
            self.widths = titles.iter().enumerate().map(|(col, title)| (Col::fit(ui, title, shown.iter().map(|cells| cells[col].0.as_str())).width + 12.).clamp(70., 300.)).collect();
        }
        let cols: Vec<Col> = titles.iter().zip(&self.widths).map(|(title, width)| Col::new(title, *width)).collect();
        let width = kit::cols_width(&cols);
        let mut chosen = None;
        egui::Frame::new().stroke(egui::Stroke::new(1., theme::BORDER)).fill(theme::CANVAS).show(ui, |ui| {
            let style = theme::solid_bars(ui);
            egui::ScrollArea::horizontal().id_salt("paste-rows-wide").max_width(WIDEST).show(ui, |ui| {
                ui.set_style(style);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                crate::kit::set_width(ui, width + 14.);
                crate::kit::row(ui, |ui| {
                    if !brings { kit::display_bar(ui, "Activity ID", cols[0].width); }
                    for (n, kind) in self.reading.kinds.iter().enumerate() {
                        let bar = kit::menu_bar(ui, kind.label(), cols[n + usize::from(!brings)].width).on_hover_text(tr("What this column holds. Click to change it."));
                        egui::Popup::menu(&bar).id(egui::Id::new(("paste-rows-kind", n))).show(|ui| {
                            for each in Kind::ALL { if ui.selectable_label(each == *kind, tr(each.label())).clicked() { chosen = Some((n, each)); } }
                        });
                    }
                });
                let room = VISIBLE as f32 * kit::ROW_H;
                let style = theme::solid_bars(ui);
                egui::ScrollArea::vertical().id_salt("paste-rows-list").max_height(room).min_scrolled_height(room).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_style(style);
                    kit::rows_in_view(ui, lines.len(), |ui, n| {
                        let cells = self.cells(n, lines[n]);
                        let shown: Vec<(&str, egui::Color32)> = cells.iter().map(|(text, colour)| (text.as_str(), *colour)).collect();
                        let response = kit::list_row_tinted(ui, &cols, false, None, &shown);
                        if let Some(row) = self.plan.as_ref().ok().and_then(|plan| plan.rows.get(n)).filter(|row| !row.problems.is_empty() || row.renumbered.is_some()) {
                            response.on_hover_text(row.renumbered.iter().chain(row.problems.iter().map(|(_, why)| why)).map(|why| told(why).into_owned()).collect::<Vec<_>>().join("\n"));
                        }
                    });
                });
            });
        });
        if let Some((n, kind)) = chosen {
            // Two columns cannot both be the names: the other one gives way.
            for other in &mut self.reading.kinds { if *other == kind && kind != Kind::Unused { *other = Kind::Unused; } }
            self.reading.kinds[n] = kind;
            self.read_again(app);
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let (mut close, mut outcome) = (false, None);
        theme::heading(ui, "Paste Rows");
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = SP_XS + 2.;
                // The table may be wider than a dialog's text, as far as the window has room beside the buttons.
                ui.set_max_width((ctx.content_rect().width() - 260.).clamp(300., WIDEST));
                let rows = self.plan.as_ref().map_or(0, |plan| plan.rows.len());
                ui.label(if rows == 1 { trs(format!("1 new activity goes under {}.", self.place)) } else { trs(format!("{rows} new activities go under {}.", self.place)) });
                self.table(app, ui);
                match &self.plan {
                    Err(why) => { ui.colored_label(theme::CRITICAL, told(why)); }
                    Ok(plan) => {
                        let quiet = |ui: &mut egui::Ui, text: String| { ui.label(egui::RichText::new(text).color(theme::SECONDARY)); };
                        match plan.unread() {
                            0 => {}
                            1 => { ui.colored_label(theme::LATE_TEXT, tr("1 cell could not be read. It is red; the activity is added without it.")); }
                            n => { ui.colored_label(theme::LATE_TEXT, trs(format!("{n} cells could not be read. They are red; the activities are added without them."))); }
                        }
                        if plan.renumbered() > 0 { quiet(ui, counted(plan.renumbered(), "1 Activity ID is taken or not allowed. The row gets a new one.", "{} Activity IDs are taken or not allowed. The rows get new ones.")); }
                        if plan.rows.iter().any(|row| row.usual) {
                            let usual = plan.rows.iter().find(|row| row.usual).map(|row| length(i64::from(row.duration.minutes()))).unwrap_or_default();
                            quiet(ui, trs(format!("Rows without a duration take the project's usual one, {usual}.")));
                        }
                        if plan.nameless > 0 { quiet(ui, counted(plan.nameless, "1 row has no name and is left out.", "{} rows have no name and are left out.")); }
                    }
                }
                if let Some(error) = &self.error { ui.colored_label(theme::CRITICAL, told(error)); }
                ui.add_space(SP_SM);
                let before = self.reading.clone();
                ui.checkbox(&mut self.reading.headings, tr("The first row holds headings"));
                let (long, dated) = (self.reading.kinds.contains(&Kind::Duration), self.reading.kinds.iter().any(|kind| matches!(kind, Kind::Start | Kind::Finish)));
                if long || dated {
                    crate::layout::form_grid("paste-rows-form").show(ui, |ui| {
                        if long {
                            kit::label_cell(ui, "A plain number in Duration counts");
                            crate::kit::row(ui, |ui| for (unit, name) in [(Unit::Days, "days"), (Unit::Weeks, "weeks"), (Unit::Hours, "hours")] { ui.radio_value(&mut self.reading.unit, unit, tr(name)); });
                            ui.end_row();
                        }
                        if dated {
                            kit::label_cell(ui, "In dates like 03/04/27 comes first");
                            crate::kit::row(ui, |ui| { ui.radio_value(&mut self.reading.day_first, true, tr("the day")); ui.radio_value(&mut self.reading.day_first, false, tr("the month")); });
                            ui.end_row();
                        }
                    });
                }
                ui.checkbox(&mut self.schedule, tr("Schedule the project afterwards"));
                if before != self.reading { self.read_again(app); }
            });
            let rows = self.plan.as_ref().map_or(0, |plan| plan.rows.len());
            kit::command_column(ui, |col| {
                let caption = if rows == 1 { "&Add 1 Activity".to_owned() } else { format!("&Add {rows} Activities") };
                if col.button(Btn::new(&caption).default().enabled(rows > 0).why("Say which column holds the activity names.")) {
                    match self.add(app) {
                        Ok(said) => { outcome = Some(Ok(said)); close = true; }
                        Err(error) => self.error = Some(error),
                    }
                }
                if col.button(Btn::new("Cancel")) { close = true; }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-paste-rows");
            });
        });
        (close, outcome)
    }

    /// Adds the rows as the project is now: somebody else may have used an ID while this window was open.
    fn add(&mut self, app: &mut App) -> Result<String, String> {
        self.read_again(app);
        let plan = self.plan.as_ref().map_err(Clone::clone)?;
        let (count, change) = (plan.rows.len(), plan.change(&self.wbs));
        let follow = crate::review::Follow::Added { ids: plan.rows.iter().map(|row| row.id.clone()).collect(), wbs: self.wbs.clone() };
        if app.lan.active() {
            app.queue_shared_network_changes(vec![change], Some(follow))?;
            app.lan.schedule_queued(self.schedule);
            return Ok("Saving\u{2026}".into());
        }
        app.require_project_editable()?;
        if app.review_staged.is_some() { return Err("Confirm or cancel the change waiting in Review Changes first. Nothing was changed.".into()); }
        let session = app.session.as_ref().ok_or("No project is open")?;
        // A project that cannot be scheduled yet (a loop, a missing setting) still takes the activities, and says why it has no dates.
        let (preview, unscheduled) = match session.review_pasted_rows(change.clone(), self.schedule) {
            Err(why) if self.schedule => (session.review_pasted_rows(change, false)?, Some(why)),
            other => (other?, None),
        };
        app.confirm_review(preview)?;
        app.follow_confirmed_review(follow);
        let said = counted(count, "Added 1 activity. Undo takes it back.", "Added {} activities. Undo takes them all back.");
        Ok(match unscheduled { None => said, Some(why) => format!("{said} {}", trs(format!("They have no dates yet: {why}"))) })
    }
}

impl App {
    /// Ctrl+V in the Activities window, with what the computer's clipboard holds. Rows from elsewhere open the Paste Rows window;
    /// activities copied in SAM are pasted as they always were.
    pub(crate) fn paste_text(&mut self, text: &str) {
        let own = self.copied_text.as_deref().is_some_and(|own| own.trim_end() == text.replace("\r\n", "\n").trim_end());
        let rows = if own { None } else { Pasted::read(text) };
        match rows {
            Some(rows) => match PasteRows::new(self, rows) {
                Ok(_) if !self.can_edit_project() => self.report(Err("You can look at this project, not change it.".into())),
                Ok(window) => self.open_dialog(Dialog::PasteRows(Box::new(window))),
                Err(error) => self.report(Err(error)),
            },
            None if self.activity_clipboard.is_some() => self.paste_selected_activities(),
            None => self.report(Err("Copy rows in Excel, or activities here, then paste.".into())),
        }
    }

    /// Edit > Paste: asks the window for the clipboard, which comes back as if Ctrl+V had been pressed. Where nothing comes back (a
    /// browser gives it only to Ctrl+V), the activities copied in SAM are pasted.
    pub(crate) fn ask_for_paste(&mut self, ctx: &egui::Context) {
        if self.activity_clipboard.is_some() && self.copied_text.is_none() { self.paste_selected_activities(); return; }
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        self.paste_wait = 3;
        ctx.request_repaint();
    }

    /// Counts down the frames an asked paste may take.
    pub(crate) fn drive_paste(&mut self, ctx: &egui::Context) {
        if self.paste_wait == 0 { return; }
        self.paste_wait -= 1;
        if self.paste_wait > 0 { ctx.request_repaint(); return; }
        if self.activity_clipboard.is_some() { self.paste_selected_activities(); } else {
            self.report(Err(if cfg!(target_arch = "wasm32") { "Press Ctrl+V to paste rows you copied in Excel." } else { "Copy rows in Excel, or activities here, then paste." }.into()));
        }
    }

    /// Hands the copied activities to the computer's clipboard as a table, for Excel or for another SAM window.
    pub(crate) fn hand_out_copied(&mut self, ctx: &egui::Context) {
        let Some((clip, session)) = self.activity_clipboard.as_ref().zip(self.session.as_ref()) else { return };
        let doc = session.document();
        let shown: std::collections::HashMap<&str, &crate::gantt::Row> = self.activity_rows.items.iter().filter(|row| !row.group).map(|row| (row.id.as_str(), row)).collect();
        let mut before: std::collections::HashMap<&str, Vec<String>> = Default::default();
        for link in &doc.input.relationships {
            let lag = match link.lag_hours.minutes() { 0 => String::new(), m => format!("{}{}h", if m > 0 { "+" } else { "-" }, sam_domain::work_time::format_minutes(i64::from(m.abs()))) };
            before.entry(link.successor.as_str()).or_default().push(format!("{}{}{lag}", link.predecessor, if link.relationship_type == "FS" && lag.is_empty() { "" } else { &link.relationship_type }));
        }
        let mut lines = vec![[Kind::Id, Kind::Name, Kind::Duration, Kind::Start, Kind::Finish, Kind::Predecessors].map(|kind| tr(kind.label()).to_owned()).join("\t")];
        for id in &clip.activities {
            let Some(activity) = doc.input.activities.iter().find(|a| a.id == *id) else { continue };
            let dates = shown.get(id.as_str()).map(|row| [rate_display::date(&row.start), rate_display::date(&row.finish)]).unwrap_or_default();
            let name = doc.activity_names.get(id).cloned().unwrap_or_default().replace(['\t', '\n', '\r'], " ");
            lines.push([id.clone(), name, length(i64::from(activity.duration_hours.minutes())), dates[0].clone(), dates[1].clone(), before.remove(id.as_str()).unwrap_or_default().join(", ")].join("\t"));
        }
        let text = lines.join("\n");
        ctx.copy_text(text.clone());
        self.copied_text = Some(text);
    }
}
