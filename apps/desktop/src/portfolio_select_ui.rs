//! File > Select Project Portfolio: the portfolios in a grid (Portfolio Name),
//! a Display: Portfolios menu, OK, Cancel and Help. OK limits the Projects window and File > Open to that portfolio's
//! projects (the same filter Enterprise > Project Portfolios > Show in Projects sets). The same window opens from
//! File > Open's "..." button and returns to Open Project when it closes.

use crate::lang::{told, tr};
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_domain::portfolios::Listing;

#[derive(Debug, Default)]
pub(crate) struct SelectPortfolio {
    /// Opened from File > Open's "...": closing returns to Open Project.
    pub(crate) return_to_open: bool,
    selected: Option<usize>,
    descending: bool,
    error: Option<String>,
}

impl SelectPortfolio {
    pub(crate) fn from_open() -> Self {
        Self { return_to_open: true, ..Default::default() }
    }

    fn listing(app: &App) -> Result<Listing, String> {
        app.store.as_ref().ok_or_else(|| "Portfolios are kept in a local workspace. Open one first.".to_owned())?.portfolio_listing()
    }

    /// Draws the window. Returns whether it closes, and the dialog to show next.
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Dialog>) {
        crate::theme::heading(ui, "Select A Portfolio");
        crate::kit::rule(ui);
        let listing = Self::listing(app);
        let mut names: Vec<(String, String)> = match &listing {
            Ok(l) => l.portfolios.iter().map(|p| (p.id.clone(), p.name.clone())).collect(),
            Err(_) => Vec::new(),
        };
        names.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        if self.descending {
            names.reverse();
        }
        if let Err(error) = &listing {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        crate::kit::display_menu(ui, "Display: Portfolios", |ui| {
            if ui.add(crate::kit::cmd("Sort by Portfolio Name, A to Z")).clicked() {
                self.descending = false;
                ui.close();
            }
            if ui.add(crate::kit::cmd("Sort by Portfolio Name, Z to A")).clicked() {
                self.descending = true;
                ui.close();
            }
            if ui.add_enabled(app.portfolio_filter.is_some(), crate::kit::cmd("Show All Projects")).clicked() {
                app.portfolio_filter = None;
                let _ = app.refresh_projects();
                ui.close();
            }
        });
        let rows: Vec<Vec<String>> = names.iter().map(|(_, name)| vec![name.clone()]).collect();
        if self.selected.is_none_or(|i| i >= rows.len()) && !rows.is_empty() {
            self.selected = Some(0);
        }
        let picked = crate::file_grid::show_empty(
            ui, "select-portfolio-grid", "Portfolios", &["Portfolio Name"], &rows, self.selected,
            "There are no portfolios yet. A portfolio is a saved group of projects. Create one under Enterprise > Project Portfolios, then choose it here to list only its projects.",
);
        if let Some(i) = picked.selected {
            self.selected = Some(i);
        }
        if let Some(i) = picked.activated {
            self.selected = Some(i);
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        ui.add_space(crate::layout::SP_SM);
        crate::kit::rule(ui);
        let mut close = false;
        let mut replacement = None;
        let chosen = self.selected.and_then(|i| names.get(i)).map(|(id, _)| id.clone());
        let usable = chosen.is_some() && !app.lan.active();
        // The standard column right of the list, the dialog frame's
        // column.
        let ok = crate::dialogs::column_button(ui, |ui: &mut egui::Ui| {
            ui.add_enabled(usable, crate::theme::main_button("OK", usable))
.on_disabled_hover_text(if app.lan.active() { tr("Portfolios are kept in a local workspace.") } else { tr("Choose a portfolio first.") })
        })
.clicked()
            || (picked.activated.is_some() && usable);
        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
            close = true;
            if self.return_to_open {
                replacement = Some(Dialog::OpenProject);
            }
        }
        crate::dialog_help::frame_column_button(ui, "dlg-open");
        crate::dialog_help::topic_text(ui, "dlg-open");
        if ok {
            if let (Some(id), Ok(listing)) = (chosen, &listing) {
                let members = listing.members.get(&id).cloned().unwrap_or_default().into_iter().collect();
                app.portfolio_filter = Some((id, members));
                match app.refresh_projects() {
                    Ok(()) => {
                        close = true;
                        if self.return_to_open {
                            replacement = Some(Dialog::OpenProject);
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        }
        (close, replacement)
    }
}
