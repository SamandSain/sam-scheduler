//! Edit > Replace as the 25.12 release draws it: "Replace" with Find what: and
//! Replace with:, Match whole word only and Match case, and Find Next, Replace, Replace All and Cancel beside them
//! (Find Next, Replace and Replace All greyed until there is text to find). It searches activity names.
//!
//! Replace and Replace All stage their edits through the Global Change preview and apply route
//! (`Session::preview_global_names` / `apply_global_names_preview`), so each press is one reviewed, undoable step and
//! checks for unfinished drafts. It changes activity names only, including those on imported schedules.
use crate::lang::tr;
use crate::grid_role::CellWidth;

use crate::app::App;
use eframe::egui;
use sam_commands::{GlobalNameChange, Session};

/// One activity whose name contains the search text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: String,
    pub old: String,
    pub new: String,
}

/// Replaces every occurrence of `find` in `name`; `None` when nothing matches or the result equals the old name.
/// Case-insensitive unless `match_case`; with `whole_word` an occurrence counts only when no letter or digit touches
/// it on either side (the standard Match whole word only).
pub fn replace_in(name: &str, find: &str, with: &str, match_case: bool, whole_word: bool) -> Option<String> {
    if find.is_empty() { return None; }
    let hay: Vec<char> = name.chars().collect();
    let needle: Vec<char> = find.chars().collect();
    let same = |a: char, b: char| if match_case { a == b } else { a.to_lowercase().eq(b.to_lowercase()) };
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut out = String::new();
    let (mut i, mut hit) = (0, false);
    while i < hay.len() {
        let here = i + needle.len() <= hay.len() && needle.iter().enumerate().all(|(k, n)| same(hay[i + k], *n));
        let bounded = !whole_word || (!word(i.checked_sub(1).and_then(|p| hay.get(p))) && !word(hay.get(i + needle.len())));
        if here && bounded {
            out.push_str(with);
            i += needle.len();
            hit = true;
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    (hit && out != name).then_some(out)
}

/// Activities (in project order) whose names change, with the changed name.
pub fn hits(session: &Session, find: &str, with: &str, match_case: bool, whole_word: bool) -> Vec<Hit> {
    let doc = session.document();
    doc.input.activities.iter().filter_map(|a| {
        let old = doc.activity_names.get(&a.id)?;
        replace_in(old, find, with, match_case, whole_word).map(|new| Hit { id: a.id.clone(), old: old.clone(), new })
    }).collect()
}

/// The ID of the next hit after `selected` in project order, wrapping round; the first hit when `selected` is none.
pub fn next_hit(found: &[Hit], selected: &str) -> Option<String> {
    if found.is_empty() { return None; }
    let next = found.iter().position(|h| h.id == selected).map_or(0, |i| (i + 1) % found.len());
    Some(found[next].id.clone())
}

#[derive(Debug)]
pub struct Draft {
    find: String,
    with: String,
    whole_word: bool,
    match_case: bool,
    /// The Projects window's Replace reads project names (r8 look).
    projects: bool,
}

impl Draft {
    /// `find` starts from the quick-find text so Replace follows the Find toolbar.
    pub fn new(find: &str) -> Self {
        Self { find: find.to_string(), with: String::new(), whole_word: false, match_case: false, projects: false }
    }

    /// Edit > Replace in the Projects window: the listed projects' names, no project need be open.
    pub fn for_projects(find: &str) -> Self {
        Self { projects: true, ..Self::new(find) }
    }
}

/// What a button of the window asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    FindNext,
    Replace,
    ReplaceAll,
}

impl App {
    pub(crate) fn find_replace_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Replace");
        let mut press = None;
        let mut cancel = false;
        let can_find = !draft.find.is_empty() && (self.session.is_some() || draft.projects);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                egui::Grid::new("replace-fields").num_columns(2).spacing([6., 8.]).show(ui, |ui| {
                    let what = ui.label(tr("Find what:"));
                    let first = ui.add(egui::TextEdit::singleline(&mut draft.find).cell_width(171.)).labelled_by(what.id);
                    crate::kit::first_field(ui, &first);
                    ui.end_row();
                    let with = ui.label(tr("Replace with:"));
                    ui.add(egui::TextEdit::singleline(&mut draft.with).cell_width(171.)).labelled_by(with.id);
                    ui.end_row();
                });
                ui.add_space(crate::layout::SP_SM);
                // The standard Edit > Replace is Windows' own Replace dialog: both options are check boxes (its template's auto
                ui.checkbox(&mut draft.whole_word, tr("Match whole word only"));
                ui.checkbox(&mut draft.match_case, tr("Match case"));
            });
            ui.add_space(crate::layout::SP_SM);
            ui.vertical(|ui| {
                let size = egui::vec2(crate::dialogs::column_text_width(ui, "Replace All").max(75.), 23.);
                // One width, 75, as the standard.
                ui.spacing_mut().button_padding.x = 2.;
                for (caption, p) in [("Find Next", Press::FindNext), ("Replace", Press::Replace), ("Replace All", Press::ReplaceAll)] {
                    if crate::dialogs::side_button(ui, can_find, crate::kit::cmd(caption).min_size(size)).clicked() {
                        press = Some(p);
                    }
                }
                cancel = crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked();
            });
        });
        let outcome = press.map(|p| self.replace_press(draft, p));
        (cancel, outcome)
    }

    /// Find Next selects the next activity whose name matches. Replace changes the selected activity's name when it
    /// matches, then finds the next (when it does not, it finds first, as the standard does). Replace All changes every
    /// matching name in one step.
    fn replace_press(&mut self, draft: &Draft, press: Press) -> Result<String, String> {
        if draft.projects {
            return self.replace_press_projects(draft, press);
        }
        let session = self.session.as_ref().ok_or("No project is open")?;
        let found = hits(session, &draft.find, &draft.with, draft.match_case, draft.whole_word);
        if found.is_empty() {
            return Ok(format!("No activity name contains \"{}\".", draft.find));
        }
        let chosen: Vec<&Hit> = match press {
            Press::FindNext => Vec::new(),
            Press::Replace => found.iter().filter(|h| h.id == self.selected).collect(),
            Press::ReplaceAll => found.iter().collect(),
        };
        let mut message = None;
        if !chosen.is_empty() {
            let changes: Vec<GlobalNameChange> = chosen.iter().map(|h| GlobalNameChange {
                activity_id: h.id.clone(), old_name: h.old.clone(), new_name: h.new.clone(),
            }).collect();
            let count = changes.len();
            let preview = session.preview_global_names(changes)?;
            let leveling = preview.removes_accepted_leveling();
            self.apply_global_names_preview(preview)?;
            let names = if count == 1 { "1 activity name".to_owned() } else { format!("{count} activity names") };
            message = Some(if self.lan.active() {
                format!("Review the change to {names} and confirm it to save it.")
            } else if leveling {
                format!("Replaced {names}; the accepted leveling scenario was removed (Undo restores it). Commit saves the project.")
            } else {
                format!("Replaced {names}. Commit saves the project.")
            });
        }
        if press == Press::ReplaceAll {
            return Ok(message.unwrap_or_default());
        }
        // Find Next, and Replace after its change: the next activity whose name still matches.
        let session = self.session.as_ref().ok_or("No project is open")?;
        let left = hits(session, &draft.find, &draft.with, draft.match_case, draft.whole_word);
        match next_hit(&left, &self.selected) {
            Some(id) => {
                if self.select_activity(id.clone()) {
                    self.selected_activities = std::iter::once(id.clone()).collect();
                    self.find_scroll_to = Some(id.clone());
                }
                Ok(message.map_or_else(|| format!("Found {id}."), |m| format!("{m} Found {id}.")))
            }
            None => Ok(message.unwrap_or_else(|| format!("No activity name contains \"{}\".", draft.find))),
        }
    }
}

impl App {
    /// The Projects window's Find Next / Replace / Replace All over project names. Find Next selects the next
    /// matching project row. A name is written in its own project: the open project through its own edit, the others
    /// through `rename_closed_projects` (opened, changed and saved one by one).
    fn replace_press_projects(&mut self, draft: &Draft, press: Press) -> Result<String, String> {
        let found: Vec<Hit> = self.projects.items.iter().filter(|r| !r.group).filter_map(|r| {
            replace_in(&r.name, &draft.find, &draft.with, draft.match_case, draft.whole_word).map(|new| Hit { id: r.id.clone(), old: r.name.clone(), new })
        }).collect();
        if found.is_empty() {
            return Ok(format!("No project name contains \"{}\".", draft.find));
        }
        let open_id = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let mut message = None;
        if press != Press::FindNext {
            let chosen: Vec<&Hit> = found.iter().filter(|h| press == Press::ReplaceAll || h.id == self.selected_project).collect();
            let mut changed = 0;
            let mut skipped = Vec::new();
            let mut closed = Vec::new();
            for hit in chosen {
                if open_id.as_deref() == Some(hit.id.as_str()) {
                    self.commit_project_name(&hit.new)?;
                    changed += 1;
                } else {
                    closed.push((hit.id.clone(), hit.new.clone()));
                }
            }
            if !closed.is_empty() {
                let (done, left) = self.rename_closed_projects(&closed);
                changed += done;
                skipped = left;
            }
            let mut text = format!("Replaced {changed} project name(s).");
            if !skipped.is_empty() {
                text.push_str(&format!(" Not changed: {}.", skipped.join("; ")));
            }
            message = Some(text);
        }
        if press == Press::ReplaceAll {
            return Ok(message.unwrap_or_default());
        }
        let next = next_hit(&found, &self.selected_project).unwrap_or_default();
        self.selected_project = next.clone();
        self.selected_projects = std::iter::once(next.clone()).collect();
        Ok(message.map_or_else(|| format!("Found {next}."), |m| format!("{m} Found {next}.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::Command;

    #[test]
    fn replace_in_matches_case_rules_and_all_occurrences() {
        assert_eq!(replace_in("Pour slab, pour wall", "pour", "Cast", false, false).as_deref(), Some("Cast slab, Cast wall"));
        assert_eq!(replace_in("Pour slab, pour wall", "pour", "Cast", true, false).as_deref(), Some("Pour slab, Cast wall"));
        assert_eq!(replace_in("Pour", "x", "y", false, false), None);
        assert_eq!(replace_in("Pour", "", "y", false, false), None);
        assert_eq!(replace_in("Pour", "pour", "Pour", false, false), None, "an unchanged name is not a hit");
        assert_eq!(replace_in("a.b", ".", "-", true, false).as_deref(), Some("a-b"), "find text is literal, not a pattern");
        assert_eq!(replace_in("aaa", "aa", "b", true, false).as_deref(), Some("ba"), "matches do not overlap");
    }

    #[test]
    fn match_whole_word_only_skips_parts_of_words() {
        assert_eq!(replace_in("Pour footing, footings", "footing", "base", false, true).as_deref(), Some("Pour base, footings"));
        assert_eq!(replace_in("Footing", "foot", "x", false, true), None, "a match inside a word is not a whole word");
        assert_eq!(replace_in("Slab-2 slab2", "slab", "Deck", false, true).as_deref(), Some("Deck-2 slab2"), "a hyphen bounds a word, a digit does not");
        assert_eq!(replace_in("Footing", "foot", "x", false, false).as_deref(), Some("xing"), "off, a part of a word matches");
    }

    #[test]
    fn next_hit_wraps_after_the_selected_activity() {
        let hit = |id: &str| Hit { id: id.into(), old: String::new(), new: String::new() };
        let found = [hit("A"), hit("C")];
        assert_eq!(next_hit(&found, "").as_deref(), Some("A"));
        assert_eq!(next_hit(&found, "A").as_deref(), Some("C"));
        assert_eq!(next_hit(&found, "C").as_deref(), Some("A"));
        assert_eq!(next_hit(&found, "B").as_deref(), Some("A"), "a selected activity without a match starts at the first");
        assert_eq!(next_hit(&[], "A"), None);
    }

    fn session_with(names: &[(&str, &str)]) -> Session {
        let mut s = Session::new(sam_commands::new_document("FR", "Find replace", "2152-01-01 08:00").unwrap()).unwrap();
        for (id, name) in names {
            s.execute(Command::UpsertActivity { previous_id: None, id: (*id).into(), name: (*name).into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        }
        s
    }

    fn changes_of(found: &[Hit]) -> Vec<GlobalNameChange> {
        found.iter().map(|h| GlobalNameChange { activity_id: h.id.clone(), old_name: h.old.clone(), new_name: h.new.clone() }).collect()
    }

    #[test]
    fn replace_is_one_undo_step_and_one_or_many_matches() {
        let mut s = session_with(&[("A", "Pour slab"), ("B", "Pour wall"), ("C", "Erect steel")]);
        let found = hits(&s, "pour", "Cast", false, false);
        assert_eq!(found.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        let preview = s.preview_global_names(changes_of(&found)).unwrap();
        s.apply_global_names_preview(preview).unwrap();
        assert_eq!(s.document().activity_names["A"], "Cast slab");
        assert_eq!(s.document().activity_names["B"], "Cast wall");
        assert_eq!(s.document().activity_names["C"], "Erect steel");
        assert!(s.undo(), "the whole Replace undoes as one step");
        assert_eq!(s.document().activity_names["A"], "Pour slab");
        assert_eq!(s.document().activity_names["B"], "Pour wall");
        assert!(s.redo());
        assert_eq!(s.document().activity_names["B"], "Cast wall");
    }

    #[test]
    fn replace_refuses_an_empty_result_name_and_stale_preview() {
        let mut s = session_with(&[("A", "Pour")]);
        let found = hits(&s, "Pour", "", true, false);
        assert_eq!(found.len(), 1);
        assert!(s.preview_global_names(changes_of(&found)).is_err(), "an activity cannot end up with no name");
        let preview = s.preview_global_names(vec![GlobalNameChange { activity_id: "A".into(), old_name: "Pour".into(), new_name: "Cast".into() }]).unwrap();
        s.execute(Command::UpsertActivity { previous_id: Some("A".into()), id: "A".into(), name: "Other".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        assert!(s.apply_global_names_preview(preview).is_err(), "a Preview taken before another edit is refused");
        assert_eq!(s.document().activity_names["A"], "Other");
    }
}
