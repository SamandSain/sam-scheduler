//! The desktop's one review step. A dialog's Apply that changes reviewed data (resources,
//! prices, capacity, assignments, expenses, cost accounts, work types and the enforced
//! families) is staged through the same reviewed authority the CLI route uses and shown
//! here as exact before and after values. Confirm applies exactly that Preview to the
//! working copy as one Undo step; Cancel or Escape changes nothing. Commit saves later.
//! The shared (LAN) desktop does not open these dialogs and keeps its own flow.
use crate::lang::{told, tr, trs};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::{app::App, dialogs::{Dialog, footer}};
use eframe::egui;
use sam_commands::ReviewPreview;

/// A staged change waiting to be shown, with the message to report once it is confirmed.
#[derive(Debug)]
pub struct Staged {
    pub preview: ReviewPreview,
    pub done: Option<String>,
    /// Selection and clipboard changes that belong to the confirmed result, not to the Preview.
    pub follow: Option<Follow>,
    /// A shared project's Preview: Confirm commits the server's approval instead of applying
    /// the values to a working copy.
    pub shared: bool,
}

/// What the activity list does once a reviewed Paste or Renumber is confirmed.
#[derive(Debug)]
pub enum Follow {
    Paste { clipboard: sam_commands::ActivityClipboard, wbs: String, ids: Vec<String> },
    Renumber { ids: Vec<String> },
    NewActivity { id: String, wbs: String },
    /// Rows pasted from a table: the new activities are selected (paste_rows_ui.rs).
    Added { ids: Vec<String>, wbs: String },
    /// Add Activity / Activity Details: the form's remaining changes, each through its own command,
    /// applied after this Preview is confirmed (one at a time: a step that is reviewed carries the rest).
    FormSteps { id: String, wbs: String, steps: Vec<(String, sam_commands::Command)> },
    /// A new Project ID was stored: the window's lists follow it.
    ProjectRenamed { old: String, new: String },
    /// A confirmed Schedule with Log to file on writes its log (gapsE1b).
    ScheduleLog(crate::schedule_window::LogOptions),
}

impl App {
    /// Move a change staged by `apply` into the Preview dialog once no other dialog is open.
    pub(crate) fn open_staged_review(&mut self) {
        // A live project saves each change as it is made (lan/live_edits.rs).
        if self.approve_at_once() { return; }
        if let Some(mut staged) = self.review_staged.take() {
            self.dialog_error = None;
            // too (a resource's code or field, a code type, a Global or EPS activity code of an imported project).
            if !staged.shared {
                if let (Some(session), Some(store)) = (self.session.as_ref(), self.store.as_ref()) {
                    match session.shared_review_lines(store, &staged.preview) {
                        Ok(lines) => staged.preview.extend_lines(lines),
                        Err(error) => staged.preview.extend_lines(vec![sam_commands::ReviewLine {
                            subject: "Projects that share this data".into(),
                            field: "Commit".into(),
                            before: String::new(),
                            after: error,
                        }]),
                    }
                }
            }
            // A dialog that stays open after Apply (a manager) waits behind the Preview.
            let parent = self.dialog.take().map(Box::new);
            self.dialog = Some(Dialog::Review {
                preview: Some(Box::new(staged.preview)),
                done: staged.done.unwrap_or_else(|| "Change applied. Commit saves the project.".into()),
                parent,
                follow: staged.follow,
                shared: staged.shared,
            });
        }
    }

    /// Stage a standalone Schedule for review before F10 can publish it.
    /// Schedule on `date`, ready to review; with `log`, the confirmed Schedule writes its log as the standard behaviour writes one when
    /// it schedules (Log to file, As Html, Overwrite or Append; schedule_window.rs, gapsE1b).
    pub(crate) fn schedule_with_review_logged(&mut self, date: &str, log: Option<crate::schedule_window::LogOptions>) -> Result<String, String> {
        if let Some(log) = &log && log.path.trim().is_empty() {
            return Err("Enter the log file, or turn Log to file off.".into());
        }
        let session = self.session.as_ref().ok_or("No open project")?;
        // The browser try-out holds the project in memory with no workspace to read other projects from.
        let preview = if crate::app::in_tryout() { session.preview_schedule_in_memory(Some(date))? } else { session.preview_schedule(self.store.as_ref(), Some(date))? };
        self.review_staged = Some(Staged {
            preview,
            done: Some("Scheduled. Review Status, then F10 commits the results.".into()),
            follow: log.map(Follow::ScheduleLog),
            shared: false,
        });
        Ok("Schedule ready to review.".into())
    }

    /// Select the pasted or renumbered activities once their Preview is confirmed.
    pub(crate) fn follow_confirmed_review(&mut self, follow: Follow) {
        match follow {
            Follow::NewActivity { id, wbs } => {
                self.select_activity(id);
                self.selected_wbs = wbs;
            }
            Follow::FormSteps { id, wbs, steps } => {
                self.select_activity(id.clone());
                self.selected_wbs = wbs.clone();
                let result = self.run_form_steps(id, wbs, steps);
                self.report(result);
            }
            Follow::Paste { clipboard, wbs, ids } => {
                self.selected_activities = ids.iter().cloned().collect();
                self.selected = ids.first().cloned().unwrap_or_default();
                self.selection_anchor = self.selected.clone();
                self.selected_wbs = wbs;
                // A copy stays on the clipboard for another paste; a cut is spent.
                self.activity_clipboard = if clipboard.cut {
                    None
                } else {
                    self.session.as_ref().and_then(|s| s.copy_activities(clipboard.activities.clone(), false).ok())
                };
            }
            Follow::Added { ids, wbs } => {
                self.selected_activities = ids.iter().cloned().collect();
                self.selected = ids.first().cloned().unwrap_or_default();
                self.selection_anchor = self.selected.clone();
                self.selected_wbs = wbs;
            }
            Follow::Renumber { ids } => {
                self.selected_activities = ids.iter().cloned().collect();
                self.selected = ids.first().cloned().unwrap_or_default();
                self.selection_anchor = self.selected.clone();
            }
            Follow::ProjectRenamed { old, new } => self.follow_project_rename(&old, &new),
            Follow::ScheduleLog(log) => {
                let written = self.session.as_ref().ok_or_else(|| "No project is open.".to_string())
.and_then(|s| sam_commands::schedule_log::session_report(s, &sam_commands::schedule_log::stamp_of(crate::date_picker::local_now())))
.and_then(|text| crate::schedule_window::write_log(&log, &text));
                // A log that cannot be written is reported; the confirmed Schedule stays applied.
                if let Err(error) = written {
                    self.report(Err(error));
                }
            }
        }
        self.refresh_rows();
    }

    pub(crate) fn confirm_review(&mut self, preview: ReviewPreview) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        // Every staged change (Apply, Paste, Schedule, the New Activity wizard) is refused here too when the project
        // became read-only after it was staged (edit_rules.rs rule 5).
        self.require_project_editable()?;
        let session = self.session.as_mut().ok_or("No project is open")?;
        if preview.is_persisted_conversion() {
            session.commit_conversion_preview(self.store.as_mut().ok_or("No workspace is open")?, preview)?;
        } else if preview.is_project_rename() {
            // A new Project ID is saved at once, with every record naming it.
            session.commit_project_rename_preview(self.store.as_mut().ok_or("No workspace is open")?, preview)?;
        } else {
            session.apply_review_preview(preview)?;
        }
        self.refresh_rows();
        Ok(())
    }

    pub(crate) fn review_body(
        &mut self,
        ui: &mut egui::Ui,
        preview: &mut Option<Box<ReviewPreview>>,
        done: &str,
        follow: &mut Option<Follow>,
        shared: bool,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Review Changes");
        let Some(shown) = preview.as_ref() else {
            ui.label(tr("This Preview can no longer be applied. Nothing was changed."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        if shared {
            ui.label(tr("Nothing has changed yet. Confirm saves exactly the values below to the shared project; Cancel saves nothing."));
        } else if shown.is_persisted_conversion() {
            ui.label(tr("Commit Conversion saves the reviewed values as a new project revision."));
        } else if shown.is_project_rename() {
            ui.label(tr("Nothing has changed yet. Confirm saves the new Project ID at once, in this project and every record below that names it; Cancel changes nothing."));
        } else {
            ui.label(crate::app::words_for(
                "Confirm applies these values to the open project. Commit then saves them.",
                "Confirm applies these values to the open project in this browser.",
));
        }
        // A Schedule says first what it does to the dates; its hundreds of values are there for whoever wants them.
        let every = egui::Id::new("review-every-value");
        let mut values = true;
        if let Some(moves) = shown.moves() {
            values = ui.ctx().data(|d| d.get_temp(every)).unwrap_or(false);
            moves_body(ui, moves, self.session.as_ref().map(|s| crate::rate_display::calendar_span(&s.document().input.calendar)), !values);
            if ui.checkbox(&mut values, trs(format!("Show every value that changes ({})", shown.lines().len()))).changed() { ui.ctx().data_mut(|d| d.insert_temp(every, values)); }
        }
        // Rows listed only as context (the same Before and After) are not counted as changes.
        let n = shown.lines().iter().filter(|l| l.before != l.after).count();
        if values { ui.small(told(if n == 1 { "1 value changes.".to_string() } else { trs(format!("{n} values change.")) })); }
        if shown.clears_calculation() {
            crate::theme::strong(ui, tr("Calculated dates are cleared by this change. Run Schedule (F9) to refresh them."));
        }
        if !shown.progress_warnings().is_empty() {
            ui.colored_label(crate::theme::COPPER_TEXT, tr("Out-of-sequence progress"));
            egui::ScrollArea::vertical().id_salt("progress-warnings").max_height(90.).show(ui, |ui| {
                for warning in shown.progress_warnings() { ui.label(told(warning)); }
            });
        }
        ui.add_space(crate::layout::SP_SM);
        // A fixed height keeps the modal from resizing (and moving) while the table settles.
        // It uses the height the window has (the Confirm and Cancel buttons stay in view), and a
        // list taller than that scrolls with a solid scroll bar; a list that fits draws no scroll bar.
        let room = (ui.ctx().content_rect().height() - ui.min_rect().height() - 192.).max(84.);
        let height = (shown.lines().len() as f32 * 44. + 36.).clamp(84., room);
        let total = shown.lines().len();
        let mut visible: Vec<usize> = Vec::new();
        let mut overflow = false;
        if values { ui.scope(|ui| {
            let (track, thumb) = scroll_colors();
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            ui.visuals_mut().extreme_bg_color = track;
            ui.visuals_mut().widgets.inactive.bg_fill = thumb;
            ui.visuals_mut().widgets.hovered.bg_fill = thumb;
            ui.visuals_mut().widgets.active.bg_fill = thumb;
            let out = egui::ScrollArea::vertical().min_scrolled_height(height).max_height(height).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| {
                let clip = ui.clip_rect();
                crate::layout::table_grid("review-values").striped(true).min_col_width(120.).max_col_width(250.).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Item"));
                    crate::theme::strong(ui, tr("Before"));
                    crate::theme::strong(ui, tr("After"));
                    ui.end_row();
                    for (n, line) in shown.lines().iter().enumerate() {
                        let [item, field, before, after] = labelled(line);
                        ui.vertical(|ui| {
                            ui.label(item);
                            ui.small(field);
                        });
                        ui.label(before);
                        let r = ui.label(after);
                        if r.rect.min.y >= clip.min.y - 1. && r.rect.max.y <= clip.max.y + 1. {
                            visible.push(n + 1);
                        }
                        ui.end_row();
                    }
                });
            });
            overflow = out.content_size.y > out.inner_rect.height() + 1.;
        }); }
        if overflow {
            let (first, last) = (visible.first().copied().unwrap_or(1), visible.last().copied().unwrap_or(0));
            ui.colored_label(crate::theme::COPPER_TEXT, trs(format!("Showing {first}\u{2013}{last} of {total} changes. Scroll to see the rest.")));
        }
        let conversion = shown.is_persisted_conversion();
        let (confirm, cancel) = footer(ui, if conversion { "Commit Conversion" } else { "Confirm" });
        let mut outcome = None;
        if confirm && shared {
            preview.take();
            outcome = Some(self.lan.queue_network_commit().map(|()| "Committing the shared change…".to_string()));
        } else if confirm {
            let taken = preview.take().expect("preview shown");
            let result = self.confirm_review(*taken);
            if result.is_ok() {
                if let Some(follow) = follow.take() {
                    self.follow_confirmed_review(follow);
                }
            }
            if conversion && result.is_ok() {
                return (true, Some(Ok("The conversion committed.".into())));
            }
            outcome = Some(result.map(|()| done.to_string()));
        }
        (cancel, outcome)
    }
}

/// What a Schedule does to the dates, in two or three sentences, and the activities that move, the largest move first.
fn moves_body(ui: &mut egui::Ui, moves: &sam_commands::schedule_moves::Moves, span: Option<[i64; 4]>, list: bool) {
    use crate::kit::{self, Col};
    let day = |text: &str| crate::gantt::display_date(text, false);
    let (was, is) = (&moves.finish.0, &moves.finish.1);
    let days = sam_commands::schedule_moves::days_between(was, is);
    let (headline, ink) = match (was.is_empty(), days) {
        _ if is.is_empty() => return,
        (true, _) => (format!("The project finishes on {}.", day(is)), crate::theme::INK),
        (false, 0) => (format!("The project still finishes on {}.", day(is)), crate::theme::INK),
        (false, 1) => (format!("The project finishes on {}, 1 day later than before ({}).", day(is), day(was)), crate::theme::LATE_TEXT),
        (false, -1) => (format!("The project finishes on {}, 1 day earlier than before ({}).", day(is), day(was)), crate::theme::GAIN_TEXT),
        (false, n) if n > 0 => (format!("The project finishes on {}, {n} days later than before ({}).", day(is), day(was)), crate::theme::LATE_TEXT),
        (false, n) => (format!("The project finishes on {}, {} days earlier than before ({}).", day(is), -n, day(was)), crate::theme::GAIN_TEXT),
    };
    ui.add_space(crate::layout::SP_XS);
    ui.label(egui::RichText::new(trs(headline)).font(crate::theme::semibold(crate::theme::HEADING)).color(ink));
    if let Some(by) = &moves.misses { ui.colored_label(crate::theme::LATE_TEXT, trs(format!("That is after its Must Finish By date, {}.", day(by)))); }
    if !was.is_empty() {
        let mut said = vec![if moves.later + moves.earlier == 0 { tr("No activity finishes on another day.").to_owned() } else { trs(format!("Finish later: {}. Finish earlier: {}.", moves.later, moves.earlier)) }];
        if moves.now_critical + moves.no_longer_critical > 0 { said.push(trs(format!("Became critical: {}. No longer critical: {}.", moves.now_critical, moves.no_longer_critical))); }
        ui.label(said.join(" "));
    }
    ui.add_space(crate::layout::SP_XS);
    if !list || moves.rows.is_empty() { return; }
    // One line an activity: its name, the finish before and after, and how far it moved.
    let shown = &moves.rows[..moves.rows.len().min(MOST_MOVES)];
    let float = |hours: &str| if hours.is_empty() { String::new() } else { crate::rate_display::hours_text(hours, span) };
    let lines: Vec<[String; 7]> = shown.iter().map(|m| [m.activity.clone(), m.name.clone(), day(&m.finish.0), day(&m.finish.1), if m.days == 0 { String::new() } else { format!("{:+}", m.days) }, float(&m.float.0), float(&m.float.1)]).collect();
    let name_w = Col::fit(ui, "Activity Name", lines.iter().map(|l| l[1].as_str())).width.clamp(150., 260.);
    let id_w = Col::fit(ui, "Activity ID", lines.iter().map(|l| l[0].as_str())).width.clamp(80., 150.);
    let fit = |ui: &egui::Ui, title: &'static str, n: usize| Col::new(title, Col::fit(ui, title, lines.iter().map(|l| l[n].as_str())).width.clamp(60., 150.));
    let cols = [Col::new("Activity ID", id_w), Col::new("Activity Name", name_w), fit(ui, "Finish before", 2), fit(ui, "Finish now", 3), fit(ui, "Days", 4), fit(ui, "Float before", 5), fit(ui, "Float now", 6)];
    let height = (ui.ctx().content_rect().height() - ui.min_rect().height() - 230.).min((lines.len() + 1) as f32 * kit::ROW_H + 2.).clamp(110., 420.);
    kit::list_panel(ui, "review-moves", &cols, height, None, None, |ui| {
        kit::rows_in_view(ui, lines.len(), |ui, n| {
            let (m, l) = (&shown[n], &lines[n]);
            let ink = if m.days > 0 { crate::theme::LATE_TEXT } else if m.days < 0 { crate::theme::GAIN_TEXT } else { crate::theme::INK };
            let cells: Vec<(&str, egui::Color32)> = l.iter().enumerate().map(|(n, text)| (text.as_str(), if n == 4 { ink } else { crate::theme::INK })).collect();
            kit::list_row_tinted(ui, &cols, false, None, &cells);
        });
    });
    if moves.rows.len() > MOST_MOVES { ui.small(trs(format!("The {} largest of {} are listed.", MOST_MOVES, moves.rows.len()))); }
}

/// The activities a Schedule's review lists; the rest is a number.
const MOST_MOVES: usize = 500;

/// The scroll track and thumb of the change list: the thumb is clearly darker than the track.
pub(crate) fn scroll_colors() -> (egui::Color32, egui::Color32) {
    (crate::theme::SLATE_TINT, crate::theme::SECONDARY)
}

/// One row as the Review Changes window shows it: item, field, before and after.
pub(crate) fn labelled(line: &sam_commands::ReviewLine) -> [String; 4] {
    let is_type = line.field == "resource type";
    let row = [
        item_label(&line.subject),
        field_label(&line.subject, &line.field),
        value_label(is_type, &line.field, &line.subject, &line.before),
        value_label(is_type, &line.field, &line.subject, &line.after),
    ];
    record_words(&line.subject, &line.field, row)
}

/// A note, step or issue row, and the whole-activity rows of a Paste or Renumber, read as the
/// Notebook and Steps tabs, the Project Issues window and the Activities window name them.
/// Typed text (names, topics, descriptions, titles) is never altered.
fn record_words(subject: &str, field: &str, mut row: [String; 4]) -> [String; 4] {
    let family = subject.split(' ').next().unwrap_or("");
    let label = match (family, field) {
        ("Steps", "activity id") | ("Notes", "activity id") => Some("Activity ID"),
        ("Steps", "id") => Some("Step ID"),
        ("Steps", "name") => Some("Step name"),
        ("Steps", "completed") => Some("Complete"),
        ("Steps", "description") => Some("Step description"),
        ("Notes", "topic id") => Some("Topic ID"),
        ("Notes", "topic") => Some("Topic"),
        ("Notes", "text") => Some("Note text"),
        ("Issues", "id") => Some("Issue ID"),
        ("Issues", "title") => Some("Issue title"),
        ("Issues", "description") => Some("Issue description"),
        ("Issues", "status") => Some("Status"),
        ("Issues", "priority") => Some("Priority"),
        ("Issues", "owner resource id") => Some("Owner"),
        ("Issues", "activity ids") => Some("Activities"),
        ("Activity", "Duration hours") => Some("Original Duration"),
        _ => None,
    };
    if let Some(label) = label {
        row[1] = label.to_string();
    }
    // An expense's category and cost account link: the stored link type reads as "Assigned".
    let expense_link = subject.to_lowercase().starts_with("activity expenses") && field.ends_with("kind")
        && (field.starts_with("category") || field.starts_with("cost account"));
    if expense_link {
        row[1] = if field.starts_with("category") { "Category Assignment" } else { "Cost Account Assignment" }.to_string();
    }
    let word = |v: &str| -> String {
        // The pricing events Apply Actuals records are yes or no, never a bare boolean.
        if subject.to_lowercase().starts_with("assignment pricing") && (v == "true" || v == "false") {
            return if v == "true" { "Yes" } else { "No" }.into();
        }
        if expense_link {
            return match v {
                "category" | "account" => "Assigned".into(),
                "unassigned" => "Unassigned".into(),
                other => other.to_string(),
            };
        }
        match (family, field, v) {
            ("Steps", "completed", "true") => "Yes".into(),
            ("Steps", "completed", "false") => "No".into(),
            ("Issues", "status" | "priority", v) if v.bytes().all(|b| b.is_ascii_lowercase()) && !v.is_empty() => title(v),
            ("Issues", "activity ids", v) => match serde_json::from_str::<Vec<String>>(v) {
                Ok(ids) if !ids.is_empty() => ids.join(", "),
                Ok(_) => "(none)".into(),
                Err(_) => v.to_string(),
            },
            // The user's Duration Format (fmtsweep).
            ("Activity", "Duration hours", v) if v.parse::<f64>().is_ok() => crate::rate_display::hours_text(v, None),
            _ => v.to_string(),
        }
    };
    row[2] = word(&row[2]);
    row[3] = word(&row[3]);
    row
}

/// Title-cases a plain-words name ("resource directory" becomes "Resource Directory").
fn title(words: &str) -> String {
    words
.split(' ')
.map(|w| match w {
            "id" => "ID".to_string(),
            "wbs" => "WBS".to_string(),
            "" => String::new(),
            w => {
                let mut c = w.chars();
                c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
            }
        })
.collect::<Vec<_>>()
.join(" ")
}

/// The row's own name, as the dialogs say it ("resource directory > CREW" is "Resource CREW").
fn item_label(subject: &str) -> String {
    if let Some(rest) = subject.strip_prefix("resource directory \u{203a} ") {
        return format!("Resource {rest}");
    }
    // Activity code and field definitions read as the Activity Codes and Activity Fields dialogs name them.
    if let Some(rest) = subject.strip_prefix("activity code directory \u{203a} ") {
        return match rest.split_once(" \u{203a} values \u{203a} ") {
            Some((code, value)) => format!("Activity Code {code} \u{203a} Value {value}"),
            None => format!("Activity Code {rest}"),
        };
    }
    if let Some(rest) = subject.strip_prefix("activity udf definitions \u{203a} ") {
        return format!("Activity Field {rest}");
    }
    // An activity's own values read as the Activities window names it, like its name row.
    if let Some(id) = subject.strip_prefix(ACTIVITY_ROW) {
        // An assignment row of an activity names its resource, as the Assignments dialogs do.
        return format!("Activity {}", id.replace(" \u{203a} resources \u{203a} ", " \u{203a} Resource "));
    }
    // The project's own dates (Apply Actuals moves the Data Date) read as the Project dialog names them.
    if subject == "input \u{203a} project" {
        return "Project".into();
    }
    subject.split(" \u{203a} ").map(title).collect::<Vec<_>>().join(" \u{203a} ")
}

/// The generic subject of one activity's stored values.
const ACTIVITY_ROW: &str = "input \u{203a} activities \u{203a} ";

/// An activity's field, named as the Activities columns and detail tabs name it.
fn activity_field(field: &str) -> Option<&'static str> {
    Some(match field {
        "id" => "Activity ID",
        "wbs" => "WBS",
        "type" => "Activity Type",
        "calendar" => "Calendar",
        "duration hours" => "Original Duration",
        "remaining duration hours" => "Remaining Duration",
        "status" => "Activity Status",
        "duration type" => "Duration Type",
        "percent complete type" => "% Complete Type",
        "actual start" => "Actual Start",
        "actual finish" => "Actual Finish",
        "constraints" => "Primary Constraint",
        "expected finish" => "Expected Finish",
        "resume date" => "Resume Date",
        "external early start" => "External Early Start",
        "external late finish" => "External Late Finish",
        "resources" => "Resources",
        "planned units hours" => "Planned units (h)",
        "actual units hours" => "Actual units (h)",
        "remaining units hours" => "Remaining units (h)",
        _ => return None,
    })
}

/// A stored token in the desktop's words ("task_dependent" as "Task Dependent"); a token with
/// no known wording reads as plain title-case words, never as snake_case.
fn plain_token(value: &str) -> String {
    let known = crate::theme::display_value(value);
    if known != value {
        return known;
    }
    let token = !value.is_empty()
        && value.contains('_')
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if token { title(&value.replace('_', " ")) } else { value.to_string() }
}

/// A primary constraint as the Status tab words it ("sam_start_on_or_after_v1" as "Start On or After").
fn constraint_words(value: &str) -> String {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(value) else { return plain_token(value) };
    let words: Vec<String> = items.iter().map(|item| {
        let kind = item["kind"].as_str().unwrap_or("");
        let name = kind.trim_start_matches("sam_").trim_end_matches("_v1").replace('_', " ");
        let name = title(&name).replace(" Or ", " or ");
        match item["date"].as_str() {
            Some(date) if !name.is_empty() => format!("{name} {}", crate::gantt::display_date_time(date, false)),
            _ if !name.is_empty() => name,
            _ => item.to_string(),
        }
    }).collect();
    if words.is_empty() { "(none)".into() } else { words.join(", ") }
}

/// The field's label from the dialog that edits it; other fields read in plain title case.
fn field_label(subject: &str, field: &str) -> String {
    // A Schedule Option reads exactly as the Schedule Options dialog labels it.
    if subject == "settings" || subject == "Schedule Options" {
        return field.to_string();
    }
    let in_resource = subject.starts_with("resource directory");
    let in_code_value = subject.starts_with("activity code directory") && subject.contains(" \u{203a} values \u{203a} ");
    let in_code = subject.starts_with("activity code directory") && !in_code_value;
    let in_field = subject.starts_with("activity udf definitions");
    let dialog = match field {
        "id" if in_code => Some("Code ID"),
        "name" if in_code => Some("Code name"),
        "max length" if in_code => Some("Maximum value length"),
        "id" if in_code_value => Some("Value ID"),
        "name" if in_code_value => Some("Code value"),
        "description" if in_code_value => Some("Description"),
        "parent id" if in_code_value => Some("Parent value"),
        "id" if in_field => Some("Field ID"),
        "name" if in_field => Some("Title"),
        "data type" if in_field => Some("Data Type"),
        _ => None,
    };
    if let Some(label) = dialog {
        return label.to_string();
    }
    if subject.starts_with(ACTIVITY_ROW) {
        if let Some(label) = activity_field(field) {
            return label.to_string();
        }
    }
    field
.split(" \u{203a} ")
.map(|f| match (in_resource, f) {
            (true, "id") => "Resource ID".to_string(),
            (true, "name") => "Resource Name".to_string(),
            (true, "resource type") => "Resource Type".to_string(),
            (_, "flat price per hour") => "Flat price/h".to_string(),
            _ => title(f),
        })
.collect::<Vec<_>>()
.join(" \u{203a} ")
}

/// A resource type shows as the UI label ("labor" as "Labor"); other values stay exact.
fn value_label(is_resource_type: bool, field: &str, subject: &str, value: &str) -> String {
    if is_resource_type {
        match value {
            "labor" => return "Labor".into(),
            "nonlabor" => return "Nonlabor".into(),
            "material" => return "Material".into(),
            _ => {}
        }
    }
    if value == "[]" {
        return "(none)".into();
    }
    // A field's data type reads as the Activity Fields dialog lists it.
    if subject.starts_with("activity udf definitions") && field == "data type" {
        match value {
            "text" => return "Text".into(),
            "indicator" => return "Indicator".into(),
            "integer" => return "Integer".into(),
            "number" => return "Number".into(),
            _ => {}
        }
    }
    let last = field.rsplit(" \u{203a} ").next().unwrap_or(field);
    // An activity's values, and the calculated durations and floats, read as the desktop's columns do.
    let hours = matches!(last, "duration hours" | "remaining duration hours" | "total float" | "free float" | "remaining duration");
    if hours && (subject.starts_with(ACTIVITY_ROW) || subject.starts_with("Calculated ")) && value.parse::<f64>().is_ok() {
        // The user's Duration Format (fmtsweep).
        return crate::rate_display::hours_text(value, None);
    }
    // A calculated date reads as the Activities window shows dates too.
    // The user's Dates format, with the time a reviewed change may be about (fmtsweep).
    if subject.starts_with("Calculated ") && value != "(none)" {
        let shown = crate::gantt::display_date_time(value, false);
        if !shown.is_empty() { return shown; }
    }
    // An actual date reads as the Activities window shows dates; an empty one stays "(none)".
    if subject.starts_with(ACTIVITY_ROW) && matches!(last, "actual start" | "actual finish") && value != "(none)" {
        let shown = crate::gantt::display_date_time(value, false);
        if !shown.is_empty() { return shown; }
    }
    if subject.starts_with(ACTIVITY_ROW) && last == "constraints" {
        return constraint_words(value);
    }
    if subject.starts_with(ACTIVITY_ROW) && matches!(last, "type" | "status" | "duration type" | "percent complete type") {
        return plain_token(value);
    }
    // A calendar's workweek and shifts read as the calendar dialog words them.
    if last == "working weekdays" || last == "work intervals" {
        if let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(value) {
            let days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
            let words: Vec<String> = items.iter().filter_map(|v| match v {
                serde_json::Value::Number(n) => n.as_u64().and_then(|d| days.get((d as usize).wrapping_sub(1)).map(|s| s.to_string())),
                serde_json::Value::Array(pair) if pair.len() == 2 => Some(format!("{}\u{2013}{}", pair[0].as_str()?, pair[1].as_str()?)),
                _ => None,
            }).collect();
            if words.len() == items.len() && !words.is_empty() {
                return words.join(", ");
            }
        }
    }
    // Global-change rules name an activity field, an operator and a match mode by internal
    // tokens; the desktop words them as its Activities columns and dialogs do.
    if subject.starts_with("global change") {
        match last {
            "field" => {
                return match value {
                    "activity_id" => "Activity ID".into(),
                    "activity_name" => "Activity Name".into(),
                    "wbs_id" => "WBS".into(),
                    "status" => "Status".into(),
                    "activity_type" => "Activity Type".into(),
                    "calendar_id" => "Calendar".into(),
                    "original_duration_hours" => "Original Duration (h)".into(),
                    other => match other.split_once(':') {
                        Some(("activity_code", id)) => format!("Activity Code {id}"),
                        Some(("text_field", id)) => format!("Text Field {id}"),
                        _ => other.to_string(),
                    },
                };
            }
            "operator" | "match mode" => return title(&value.replace('_', " ")),
            _ => {}
        }
    }
    // Everything else is a value the user typed or a plain stored value: shown exactly as saved.
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::{Command, Session};

    #[test]
    fn the_preview_uses_the_dialog_labels() {
        let sub = "resource directory \u{203a} CREW-A";
        assert_eq!(item_label(sub), "Resource CREW-A");
        assert_eq!(field_label(sub, "id"), "Resource ID");
        assert_eq!(field_label(sub, "name"), "Resource Name");
        assert_eq!(field_label(sub, "resource type"), "Resource Type");
        assert_eq!(field_label(sub, "flat price per hour"), "Flat price/h");
        assert_eq!(value_label(true, "resource type", "x", "labor"), "Labor");
        assert_eq!(value_label(false, "resource type", "x", "labor"), "labor");
        let rule = "global change rules \u{203a} G1 \u{203a} conditions \u{203a} row 1";
        assert_eq!(value_label(false, "field", rule, "wbs_id"), "WBS");
        assert_eq!(value_label(false, "operator", rule, "starts_with"), "Starts With");
        assert_eq!(value_label(false, "working weekdays", "x", "[1,2,5]"), "Monday, Tuesday, Friday");
        assert_eq!(value_label(false, "work intervals", "x", "[[\"08:00\",\"12:00\"]]"), "08:00\u{2013}12:00");
        assert_eq!(field_label("expense categories \u{203a} X", "name"), "Name");
        let code = "activity code directory \u{203a} ZONE";
        let value = "activity code directory \u{203a} ZONE \u{203a} values \u{203a} N";
        assert_eq!(item_label(code), "Activity Code ZONE");
        assert_eq!(item_label(value), "Activity Code ZONE \u{203a} Value N");
        assert_eq!(field_label(code, "max length"), "Maximum value length");
        assert_eq!(field_label(code, "name"), "Code name");
        assert_eq!(field_label(value, "name"), "Code value");
        assert_eq!(field_label(value, "parent id"), "Parent value");
        let udf = "activity udf definitions \u{203a} TXT";
        assert_eq!(item_label(udf), "Activity Field TXT");
        assert_eq!(field_label(udf, "name"), "Title");
        assert_eq!(field_label(udf, "data type"), "Data Type");
        assert_eq!(value_label(false, "data type", udf, "integer"), "Integer");
    }

    // The desktop no longer edits WBS, calendar definitions, funding or global-change rules
    // directly: a working copy opened from the workspace stages them for review.
    #[test]
    fn a_working_copy_opened_from_the_workspace_reviews_wbs_edits() {
        let dir = crate::test_dir::TestDir::new();
        let mut store = sam_storage::Workspace::create(&dir.join("w.db")).unwrap();
        let mut seed = Session::new(sam_commands::new_document("WB", "Wbs", "2097-03-03 08:00").unwrap()).unwrap();
        seed.save(&mut store).unwrap();
        let mut app = App::new(dir.join("w.db"));
        app.session = Some(Session::open(&store, "WB").unwrap());
        let add = Command::AddWbs { id: "W".into(), name: "Work".into(), parent: app.project_root() };
        let before = serde_json::to_string(app.session.as_ref().unwrap().state()).unwrap();
        app.apply(add).unwrap();
        // Staged only: the working copy is untouched until the Preview is confirmed.
        let staged = app.review_staged.take().expect("WBS edit is ready to review");
        assert_eq!(serde_json::to_string(app.session.as_ref().unwrap().state()).unwrap(), before);
        app.confirm_review(staged.preview).unwrap();
        assert!(app.session.as_ref().unwrap().document().input.wbs.iter().any(|w| w.id == "W"));
    }

    /// A working copy opened from the workspace, as the Activity Codes and Activity Fields dialogs see it.
    fn working_copy(id: &str) -> (App, crate::test_dir::TestDir) {
        let dir = crate::test_dir::TestDir::new();
        let mut store = sam_storage::Workspace::create(&dir.join("w.db")).unwrap();
        let mut seed = Session::new(sam_commands::new_document(id, "Definitions", "2097-03-03 08:00").unwrap()).unwrap();
        seed.save(&mut store).unwrap();
        let mut app = App::new(dir.join("w.db"));
        app.session = Some(Session::open(&store, id).unwrap());
        (app, dir)
    }

    fn state_text(app: &App) -> String {
        serde_json::to_string(app.session.as_ref().unwrap().state()).unwrap()
    }

    /// Stage one dialog Apply, check the window's rows, Cancel (nothing written), stage again and Confirm.
    fn stage_and_confirm(app: &mut App, command: Command, expected: &[(&str, &str, &str, &str)]) {
        let before = state_text(app);
        let undoable = app.session.as_ref().unwrap().can_undo();
        app.apply(command.clone()).unwrap();
        let staged = app.review_staged.take().expect("definition edit is ready to review");
        assert_eq!(state_text(app), before, "staging writes nothing");
        let changed: Vec<_> = staged.preview.lines().iter().filter(|l| l.before != l.after).collect();
        let mut rows: Vec<(String, String, String, String)> = changed
.iter()
.map(|l| (item_label(&l.subject), field_label(&l.subject, &l.field), value_label(false, &l.field, &l.subject, &l.before), value_label(false, &l.field, &l.subject, &l.after)))
.collect();
        for row in &rows {
            assert!(![&row.0, &row.1, &row.2, &row.3].iter().any(|t| t.contains("sam_") || t.contains("kind") || t.contains('_')), "internal text in the window: {row:?}");
        }
        let mut want: Vec<_> = expected.iter().map(|(a, b, c, d)| (a.to_string(), b.to_string(), c.to_string(), d.to_string())).collect();
        // The window lists values in the record's own key order; compare as sets of rows.
        rows.sort();
        want.sort();
        assert_eq!(rows, want);
        // Cancel: dropping the Preview writes nothing and leaves no Undo step.
        drop(staged);
        assert_eq!(state_text(app), before);
        assert_eq!(app.session.as_ref().unwrap().can_undo(), undoable);
        app.apply(command).unwrap();
        let staged = app.review_staged.take().unwrap();
        app.confirm_review(staged.preview).unwrap();
        assert_ne!(state_text(app), before);
        let confirmed = state_text(app);
        // One Undo step, then one Redo step.
        let session = app.session.as_mut().unwrap();
        assert!(session.undo());
        assert_eq!(state_text(app), before);
        assert_eq!(app.session.as_ref().unwrap().can_undo(), undoable);
        assert!(app.session.as_mut().unwrap().redo());
        assert_eq!(state_text(app), confirmed);
    }

    #[test]
    fn activity_code_definition_edits_review_with_the_dialog_labels() {
        let (mut app, _dir) = working_copy("CD");
        stage_and_confirm(
            &mut app,
            Command::SaveActivityCodeDefinition { id: "ZONE".into(), name: "Zone".into(), max_length: 8, replace: false },
            &[
                ("Activity Code ZONE", "Code ID", "(none)", "ZONE"),
                ("Activity Code ZONE", "Code name", "(none)", "Zone"),
                ("Activity Code ZONE", "Maximum value length", "(none)", "8"),
            ],
);
        stage_and_confirm(
            &mut app,
            Command::SaveActivityCodeValue {
                code_id: "ZONE".into(),
                value: sam_domain::activity_codes::CodeValue { id: "N".into(), name: "North".into(), description: "Side".into(), parent_id: None, color: None },
                replace: false,
            },
            &[
                ("Activity Code ZONE \u{203a} Value N", "Value ID", "(none)", "N"),
                ("Activity Code ZONE \u{203a} Value N", "Code value", "(none)", "North"),
                ("Activity Code ZONE \u{203a} Value N", "Description", "(none)", "Side"),
            ],
);
        stage_and_confirm(
            &mut app,
            Command::SaveActivityCodeDefinition { id: "ZONE".into(), name: "Area".into(), max_length: 8, replace: true },
            &[("Activity Code ZONE", "Code name", "Zone", "Area")],
);
        // A refusal keeps its own words and stages nothing.
        let error = app.apply(Command::RemoveActivityCodeDefinition { id: "ZONE".into() }).unwrap_err();
        assert!(error.contains("values explicitly"), "{error}");
        assert!(app.review_staged.is_none());
    }

    #[test]
    fn activity_field_definition_edits_review_with_the_dialog_labels() {
        let (mut app, _dir) = working_copy("FD");
        stage_and_confirm(
            &mut app,
            Command::SaveActivityIntegerField { id: "COUNT".into(), name: "Count".into(), replace: false },
            &[
                ("Activity Field COUNT", "Field ID", "(none)", "COUNT"),
                ("Activity Field COUNT", "Title", "(none)", "Count"),
                ("Activity Field COUNT", "Data Type", "(none)", "Integer"),
            ],
);
        stage_and_confirm(
            &mut app,
            Command::SaveActivityIntegerField { id: "COUNT".into(), name: "Quantity".into(), replace: true },
            &[("Activity Field COUNT", "Title", "Count", "Quantity")],
);
        stage_and_confirm(
            &mut app,
            Command::RemoveActivityIntegerField { id: "COUNT".into() },
            &[
                ("Activity Field COUNT", "Field ID", "COUNT", "(none)"),
                ("Activity Field COUNT", "Title", "Quantity", "(none)"),
                ("Activity Field COUNT", "Data Type", "Integer", "(none)"),
            ],
);
    }
}
