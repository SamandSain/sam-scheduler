//! Edit > Find: The standard Find dialog, with Find what, Match case, Match whole word only, a direction
//! (Up or Down), Find Next and Cancel. It searches activity IDs and names in the order of the activities table, from
//! the selected activity, and selects and scrolls to the match like the toolbar's Find Next. The toolbar's Find box
//! (quick find) is unchanged.
use crate::lang::{told, tr};
use crate::app::App;
use eframe::egui;

#[derive(Debug, Default)]
pub struct Draft {
    text: String,
    match_case: bool,
    whole_word: bool,
    up: bool,
    message: String,
}

impl Draft {
    pub fn new(text: &str) -> Self {
        Self { text: text.to_owned(), ..Self::default() }
    }
}

/// True when `field` matches `needle` under the options: a substring, or with `whole_word` the whole field or a
/// whole word of it (a run of letters and digits).
pub fn matches(field: &str, needle: &str, match_case: bool, whole_word: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    let (field, needle) = if match_case { (field.to_owned(), needle.to_owned()) } else { (field.to_lowercase(), needle.to_lowercase()) };
    if !whole_word {
        return field.contains(&needle);
    }
    field == needle || field.split(|c: char| !c.is_alphanumeric()).any(|word| word == needle)
}

/// Index in `hits` (true = row matches) of the next match after `from` in the direction, wrapping round; `from`
/// None starts at the first (Down) or last (Up) row.
pub fn next_match(hits: &[bool], from: Option<usize>, up: bool) -> Option<usize> {
    let n = hits.len();
    if n == 0 {
        return None;
    }
    (1..=n)
.map(|step| match (from, up) {
            (Some(i), false) => (i + step) % n,
            (Some(i), true) => (i + n - step % n) % n,
            (None, false) => step - 1,
            (None, true) => n - step,
        })
.find(|&i| hits[i])
}

impl App {
    pub(crate) fn find_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Find");
        // r18: the reference's Find box (r16-atlas captures\find): "Find what:" and its field on one line, the two check
        // boxes with the Direction box beside them, Find Next and Cancel in a column at the right, one width. It was a
        // field across the whole screen with the options under it.
        let mut find_next = false;
        let mut cancel = false;
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::row(ui, |ui| {
                    let what = ui.label(tr("Find what:"));
                    let first = ui.add(egui::TextEdit::singleline(&mut draft.text).desired_width(crate::kit::within(ui, 190.))).labelled_by(what.id);
                    crate::kit::first_field(ui, &first);
                });
                ui.add_space(crate::layout::SP_SM);
                crate::kit::beside(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.checkbox(&mut draft.whole_word, tr("Match whole word only"));
                        ui.checkbox(&mut draft.match_case, tr("Match case"));
                    });
                    ui.add_space(crate::layout::SP_SM);
                    crate::layout::section(ui, "Direction", |ui| {
                        crate::kit::row(ui, |ui| {
                            ui.radio_value(&mut draft.up, true, tr("Up"));
                            ui.radio_value(&mut draft.up, false, tr("Down"));
                        });
                    });
                });
            });
            ui.add_space(crate::layout::SP_SM);
            ui.vertical(|ui| {
                let size = egui::vec2(75., 23.);
                ui.spacing_mut().button_padding.x = 2.;
                find_next = crate::dialogs::side_button(ui, !draft.text.is_empty(), crate::kit::cmd("Find Next").min_size(size)).clicked();
                cancel = crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked();
            });
        });
        let mut outcome = None;
        if find_next {
            let hits: Vec<(String, bool)> = {
                let names = self.session.as_ref().map(|s| &s.document().activity_names);
                self.activity_rows
.items
.iter()
.filter(|r| !r.group)
.map(|r| {
                        let name = names.and_then(|n| n.get(&r.id)).map(String::as_str).unwrap_or("");
                        let hit = matches(&r.id, &draft.text, draft.match_case, draft.whole_word)
                            || matches(name, &draft.text, draft.match_case, draft.whole_word);
                        (r.id.clone(), hit)
                    })
.collect()
            };
            let flags: Vec<bool> = hits.iter().map(|h| h.1).collect();
            let from = hits.iter().position(|h| h.0 == self.selected);
            draft.message = match next_match(&flags, from, draft.up) {
                Some(i) => {
                    let id = hits[i].0.clone();
                    if self.select_activity(id.clone()) {
                        self.selected_activities = std::iter::once(id.clone()).collect();
                        self.find_scroll_to = Some(id.clone());
                        outcome = Some(Ok(format!("Found {id}.")));
                    }
                    format!("Found {id}.")
                }
                None => "No activity matches.".to_owned(),
            };
        }
        if !draft.message.is_empty() {
            ui.label(told(&draft.message));
        }
        (cancel, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::{matches, next_match};

    #[test]
    fn options_decide_what_matches() {
        assert!(matches("Pour Footing", "footing", false, false));
        assert!(!matches("Pour Footing", "footing", true, false));
        assert!(matches("Pour Footing", "Foot", false, false));
        assert!(!matches("Pour Footing", "Foot", false, true));
        assert!(matches("Pour Footing", "footing", false, true));
        assert!(!matches("Pour Footing", "", false, false));
    }

    #[test]
    fn next_match_wraps_in_both_directions() {
        let hits = [true, false, true, false];
        assert_eq!(next_match(&hits, Some(0), false), Some(2));
        assert_eq!(next_match(&hits, Some(2), false), Some(0));
        assert_eq!(next_match(&hits, Some(0), true), Some(2));
        assert_eq!(next_match(&hits, Some(2), true), Some(0));
        assert_eq!(next_match(&hits, None, false), Some(0));
        assert_eq!(next_match(&hits, None, true), Some(2));
        assert_eq!(next_match(&[false, false], Some(0), false), None);
        assert_eq!(next_match(&[true], Some(0), false), Some(0));
    }
}
