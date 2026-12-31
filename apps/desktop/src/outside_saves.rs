//! Saves made by another program: an agent or a command-line user can save the project the
//! desktop has open. SQLite stops the desktop overwriting it silently (its next save is refused for a stale
//! revision), but until now the desktop said nothing until that refusal. Every couple of seconds the desktop reads
//! the head revision of each open local project; a head newer than the one the window holds means another program
//! saved it, because the window's own saves move its revision with them. A notice strip then says so and offers
//! Reload, which is the ordinary Refresh (so unsaved edits get the usual Save or Discard question first).
//! Shared (server) projects are not watched here: their saves already surface through the server's revision answers.
use crate::lang::told;
use crate::app::{Action, App};
use eframe::egui;
use std::time::Duration;

/// How often the head revisions are read.
const EVERY: Duration = Duration::from_secs(2);

/// One open project whose saved head is ahead of the window's copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Newer {
    pub project: String,
    pub head: i64,
    pub held: i64,
}

#[derive(Default)]
pub(crate) struct Watch {
    next: f64,
    pub(crate) newer: Vec<Newer>,
}

/// The open projects whose head (from `heads`, project id to revision) is newer than the held revision.
pub(crate) fn newer_than_held(held: &[(String, i64)], heads: &[(String, i64)]) -> Vec<Newer> {
    held.iter()
.filter_map(|(id, held)| {
            let head = heads.iter().find(|(h, _)| h == id)?.1;
            (head > *held).then(|| Newer { project: id.clone(), head, held: *held })
        })
.collect()
}

/// The one-line notice for the strip.
pub(crate) fn notice(newer: &[Newer], unsaved: bool) -> String {
    let names = newer.iter().map(|n| format!("{} (saved revision {}, this window shows {})", n.project, n.head, n.held)).collect::<Vec<_>>();
    let tail = if unsaved {
        " Your unsaved edits here cannot be saved over the newer copy; Reload asks whether to save or discard them first."
    } else {
        " Reload to see the change."
    };
    format!("Another program saved {}.{tail}", names.join(", "))
}

impl App {
    /// Reads the open projects' heads at most every two seconds and keeps `outside_saves.newer` current.
    pub(crate) fn watch_outside_saves(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(EVERY);
        if now < self.outside_saves.next {
            return;
        }
        self.outside_saves.next = now + EVERY.as_secs_f64();
        if self.lan.active() {
            self.outside_saves.newer.clear();
            return;
        }
        let Some(store) = self.store.as_ref() else {
            self.outside_saves.newer.clear();
            return;
        };
        let held: Vec<(String, i64)> = self
.session
.iter()
.chain(self.open_projects.other.values())
.map(|s| (s.document().input.project.id.clone(), s.revision()))
.collect();
        if held.is_empty() {
            self.outside_saves.newer.clear();
            return;
        }
        // A failed read (a lock held by the other program) is not news: keep what is shown and read again.
        let Ok(rows) = store.list() else { return };
        let heads: Vec<(String, i64)> = rows.into_iter().map(|r| (r.id, r.revision)).collect();
        self.outside_saves.newer = newer_than_held(&held, &heads);
    }

    /// The notice strip under the toolbars; nothing when no open project moved.
    pub(crate) fn outside_saves_strip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.outside_saves.newer.is_empty() {
            return;
        }
        let text = notice(&self.outside_saves.newer, self.dirty());
        let mut reload = false;
        egui::Panel::top("outside-saves")
.frame(egui::Frame::NONE.fill(crate::theme::COPPER_TINT).inner_margin(egui::Margin::symmetric(6, 3)))
.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(crate::theme::COPPER_TEXT, told(text));
                    reload = ui.add(crate::kit::cmd("Reload")).clicked();
                });
            });
        if reload {
            self.request(Action::Refresh, ctx);
            self.outside_saves.next = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_head_ahead_of_the_held_revision_is_news() {
        let held = vec![("A".to_string(), 3), ("B".to_string(), 5)];
        let heads = vec![("A".to_string(), 4), ("B".to_string(), 5), ("C".to_string(), 9)];
        assert_eq!(newer_than_held(&held, &heads), vec![Newer { project: "A".into(), head: 4, held: 3 }]);
        assert!(newer_than_held(&held, &[]).is_empty());
    }

    #[test]
    fn the_notice_names_the_project_and_warns_about_unsaved_edits() {
        let newer = vec![Newer { project: "A".into(), head: 4, held: 3 }];
        assert!(notice(&newer, false).contains("A (saved revision 4, this window shows 3)"));
        assert!(notice(&newer, true).contains("unsaved edits"));
    }

    /// The notice is two sentences put together: both are said in the person's language, and the project's ID stays.
    #[test]
    fn the_whole_notice_is_said_in_every_language() {
        let newer = vec![Newer { project: "A-7".into(), head: 4, held: 3 }];
        for language in crate::lang::LANGUAGES.iter().filter(|l| **l != crate::lang::ENGLISH) {
            crate::lang::speak(language.code);
            for unsaved in [false, true] {
                let said = crate::lang::told(notice(&newer, unsaved)).into_owned();
                assert!(said.contains("A-7") && !["Another", "saved", "window", "Your", "Reload", "change"].iter().any(|word| said.contains(word)), "{}: {said}", language.code);
            }
        }
        crate::lang::speak("en");
    }
}
