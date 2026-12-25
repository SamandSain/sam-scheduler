//! Circular Relationships: the loops that keep the open project from being scheduled (`sam_commands::circular`), shortest first, the
//! chosen loop in order, and the relationship to delete. Schedule opens it when the project has loops; Tools > Circular Relationships...
//! opens it at any time. Deleting goes the way every edit goes: Review Changes when it is on, and Undo.
use crate::lang::{told, tr, trs};
use crate::app::{App, View};
use crate::kit::{self, Btn, Col};
use eframe::egui;
use sam_commands::{Command, circular::{Loop, LoopLink, Loops}};

#[derive(Debug)]
pub(crate) struct CircularRelationships {
    loops: Loops,
    /// The project's edits when `loops` was read: read again after any edit.
    stamp: u64,
    picked: usize,
    /// The relationship of the picked loop that Go To and Delete act on: the suggested one until another is clicked.
    link: usize,
    message: Option<Result<String, String>>,
    /// What to say once the deletion is in the project: it waits for Confirm in Review Changes.
    deleting: Option<String>,
    /// As wide as the window has room for, `WIDTH` at most.
    width: f32,
}

/// The two lists' width, their columns included; less in a window with less room.
const WIDTH: f32 = 760.;

impl CircularRelationships {
    pub(crate) fn new(app: &App) -> Self {
        let mut page = Self { loops: Loops { project: String::new(), loops: vec![], more: false }, stamp: 0, picked: 0, link: 0, message: None, deleting: None, width: WIDTH };
        page.read(app);
        page
    }

    fn read(&mut self, app: &App) {
        let Some(session) = &app.session else { return };
        self.stamp = session.change_stamp();
        self.loops = sam_commands::circular::find(session.state());
        self.pick(0);
    }

    fn pick(&mut self, at: usize) {
        self.picked = at.min(self.loops.loops.len().saturating_sub(1));
        self.link = self.loops.loops.get(self.picked).map_or(0, |l| l.suggested);
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        if app.session.as_ref().is_some_and(|s| s.change_stamp() != self.stamp) {
            self.read(app);
            self.message = self.deleting.take().map(Ok);
        }
        crate::theme::heading(ui, format!("Circular Relationships: {}", self.loops.project));
        let chosen = self.loops.loops.get(self.picked).cloned();
        let mut close = false;
        self.width = crate::dialogs::beside_column(ui, WIDTH, "Delete Relationship...");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.set_width(self.width);
                match &chosen {
                    Some(chosen) => self.lists(ui, chosen),
                    None => { ui.add(egui::Label::new(tr("No relationships go round in a loop, so the project can be scheduled (F9).")).wrap()); }
                }
                self.say(ui);
            });
            kit::command_column(ui, |col| {
                if let Some(at) = chosen.as_ref().map(|c| c.links.get(self.link).unwrap_or(&c.links[c.suggested]).clone()) {
                    if col.button(Btn::new("&Go To").hint("Show the picked relationship's predecessor in the Activities window")) {
                        app.view = View::Activities;
                        app.select_activity(at.predecessor.clone());
                        close = true;
                    }
                    if col.button(Btn::new("&Delete Relationship...").default().hint("Delete the picked relationship. Undo brings it back.")) {
                        let command = Command::Unlink { predecessor: at.predecessor.clone(), successor: at.successor.clone() };
                        self.deleting = Some(format!("{} no longer precedes {}. Undo brings it back.", at.predecessor, at.successor));
                        self.message = app.apply(command).err().map(Err);
                    }
                    col.gap();
                    if col.button(Btn::new("&Copy List")) {
                        col.ui().ctx().copy_text(self.text());
                        self.message = Some(Ok("Copied. Paste it into an email or a sheet.".into()));
                    }
                }
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-circular");
            });
        });
        (close, None)
    }

    fn lists(&mut self, ui: &mut egui::Ui, chosen: &Loop) {
        let count = match (self.loops.loops.len(), self.loops.more) {
            (1, _) => "a loop".to_owned(),
            (n, false) => format!("{n} loops"),
            (n, true) => format!("more than {n} loops"),
        };
        ui.add(egui::Label::new(trs(format!(
            "{} can't be scheduled: its relationships make {count}. In a loop each activity waits for the next, so none of them can start. Change or delete one relationship in each loop.",
            self.loops.project
))).wrap());
        ui.add_space(crate::layout::SP_SM);
        crate::theme::strong(ui, tr("Loops, shortest first"));
        let rows: Vec<[String; 4]> = self.loops.loops.iter().enumerate()
.map(|(i, l)| {
                let s = &l.links[l.suggested];
                [(i + 1).to_string(), l.links.len().to_string(), l.in_order(6), format!("Delete {} \u{2192} {} {}{}", s.predecessor, s.successor, s.relationship_type, signed_lag(s))]
            }).collect();
        let cols = columns(ui, ["Loop", "Activities", "In order", "Suggested change"], &rows, 2, self.width);
        let mut clicked = None;
        kit::list_panel(ui, "circular-loops", &cols, kit::ROW_H * (rows.len().clamp(3, 6) + 1) as f32 + 2., None, None, |ui| {
            kit::rows_in_view(ui, rows.len(), |ui, i| {
                let cells: Vec<&str> = rows[i].iter().map(String::as_str).collect();
                if kit::list_row(ui, &cols, i == self.picked, None, &cells).clicked() {
                    clicked = Some(i);
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        crate::theme::strong(ui, trs(format!("Loop {}, in order", self.picked + 1)));
        let named = |id: &str, name: &str| if name.is_empty() { id.to_owned() } else { format!("{id} {name}") };
        let rows: Vec<[String; 5]> = chosen.links.iter().map(|l| [
            named(&l.predecessor, &l.predecessor_name),
            named(&l.successor, &l.successor_name),
            l.relationship_type.clone(),
            crate::rate_display::time_with_unit(i64::from(l.lag_hours.minutes())),
            match l.fits_last_dates { Some(true) => "Yes", Some(false) => "No", None => "No dates" }.to_owned(),
        ]).collect();
        let cols = columns(ui, ["Predecessor", "Successor", "Type", "Lag", "Fits the last dates"], &rows, 0, self.width);
        let mut link = None;
        kit::list_panel(ui, "circular-links", &cols, kit::ROW_H * (rows.len().clamp(3, 8) + 1) as f32 + 2., None, None, |ui| {
            kit::rows_in_view(ui, rows.len(), |ui, i| {
                let colour = if i == chosen.suggested { crate::theme::LATE_TEXT } else { crate::theme::INK };
                let cells: Vec<(&str, egui::Color32)> = rows[i].iter().map(|c| (c.as_str(), colour)).collect();
                if kit::list_row_tinted(ui, &cols, i == self.link, None, &cells).clicked() {
                    link = Some(i);
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        ui.add(egui::Label::new(trs(format!("Why the one in red: {}", chosen.why))).wrap());
        if let Some(i) = clicked {
            self.pick(i);
        }
        if let Some(i) = link {
            self.link = i;
        }
    }

    fn say(&self, ui: &mut egui::Ui) {
        match &self.message {
            Some(Ok(text)) => { ui.label(told(text)); }
            Some(Err(text)) => { ui.colored_label(crate::theme::CRITICAL, told(text)); }
            None => {}
        }
    }

    /// The loops as tab-separated lines: one line per relationship.
    fn text(&self) -> String {
        let mut out = String::from("Loop\tPredecessor\tPredecessor Name\tSuccessor\tSuccessor Name\tType and Lag\tSuggested change\r\n");
        for (n, l) in self.loops.loops.iter().enumerate() {
            for (i, r) in l.links.iter().enumerate() {
                let suggestion = if i == l.suggested { "Delete" } else { "" };
                out.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}{}\t{suggestion}\r\n", n + 1, r.predecessor, r.predecessor_name, r.successor, r.successor_name, r.relationship_type, signed_lag(r)));
            }
        }
        out
    }
}

/// " +2d", " -1d", or nothing without a lag.
fn signed_lag(l: &LoopLink) -> String {
    match l.lag_hours.minutes() {
        0 => String::new(),
        minutes => format!(" {}{}", if minutes > 0 { "+" } else { "" }, crate::rate_display::time_with_unit(i64::from(minutes))),
    }
}

/// Columns as wide as their contents, the width left over to the column `wide`.
fn columns<'a, const N: usize>(ui: &egui::Ui, heads: [&'a str; N], rows: &[[String; N]], wide: usize, width: f32) -> Vec<Col<'a>> {
    const WIDEST: f32 = 280.;
    let mut cols: Vec<Col> = heads.iter().enumerate().map(|(i, h)| {
        let col = Col::fit(ui, h, rows.iter().take(200).map(|r| r[i].as_str()));
        Col { width: col.width.min(WIDEST), ..col }
    }).collect();
    kit::fit_columns(ui, &mut cols, width - 2., wide);
    cols
}

impl App {
    /// Schedule on a project whose relationships loop: the window that says which, instead of a run that must stop. True when it opened.
    pub(crate) fn loops_instead_of_schedule(&mut self) -> bool {
        let looped = self.session.as_ref().is_some_and(|s| !sam_domain::schedule::relationship_loops(&s.document().input).is_empty());
        if looped {
            self.open_circular();
        }
        looped
    }

    pub(crate) fn open_circular(&mut self) {
        let page = CircularRelationships::new(self);
        self.open_dialog(crate::dialogs::Dialog::CircularRelationships(Box::new(page)));
    }
}
