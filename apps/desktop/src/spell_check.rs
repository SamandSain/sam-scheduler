//! Edit > Spell Check (F7): check the activity names of the open project against an English
//! dictionary and correct them one word at a time.
//!
//! The dictionary is the SCOWL en_US Hunspell pair in `apps/desktop/assets/spell/` read by the
//! `spellbook` crate. Accepted replacements are staged in the dialog, then applied together
//! through the Global Change preview and apply route (`Session::preview_global_names` /
//! `apply_global_names_preview`), the same reviewed route as Edit > Replace, so a Spell Check is
//! one undoable step, including on imported schedules.
//!
//! Eligible text: activity names. Skipped: activity IDs, WBS names, notes and any text with
//! digits, e-mail addresses, web addresses, underscores or only capital letters (codes and
//! acronyms such as HVAC). Words of one letter are skipped.

use crate::lang::{tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::{GlobalNameChange, GlobalNamesPreview, Session};
use spellbook::Dictionary;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

const AFF: &str = include_str!("../assets/spell/en_US.aff");
const DIC: &str = include_str!("../assets/spell/en_US.dic");

/// The English dictionary, parsed once on first use.
fn dictionary() -> &'static Dictionary {
    static DICT: OnceLock<Dictionary> = OnceLock::new();
    DICT.get_or_init(|| Dictionary::new(AFF, DIC).expect("the bundled en_US dictionary parses"))
}

/// Words the user added with "Add to dictionary" (lowercase). Kept for the running program only.
fn added_words() -> &'static Mutex<BTreeSet<String>> {
    static ADDED: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    ADDED.get_or_init(|| Mutex::new(BTreeSet::new()))
}

fn is_added(word: &str) -> bool {
    added_words().lock().map(|set| set.contains(&word.to_lowercase())).unwrap_or(false)
}

fn add_word(word: &str) {
    if let Ok(mut set) = added_words().lock() { set.insert(word.to_lowercase()); }
}

/// Typographic apostrophes are checked as plain ones.
fn plain(word: &str) -> String {
    word.replace('\u{2019}', "'")
}

/// Whether the dictionary knows `word` (or the user added it).
pub fn is_known(word: &str) -> bool {
    let word = plain(word);
    dictionary().check(&word) || is_added(&word)
}

/// Suggested corrections for `word`, best first, at most eight.
pub fn suggestions(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    dictionary().suggest(&plain(word), &mut out);
    out.truncate(8);
    out
}

/// Byte ranges of the words in `text` that are eligible for checking. A word is a run of
/// letters, with apostrophes between letters; hyphenated words give one range per part.
pub fn word_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut chunk_start = None;
    let push_chunk = |from: usize, to: usize, out: &mut Vec<(usize, usize)>| {
        let chunk = &text[from..to];
        if chunk.contains('@') || chunk.contains("://") || chunk.contains('_') || chunk.chars().any(|c| c.is_ascii_digit()) {
            return;
        }
        let chars: Vec<(usize, char)> = chunk.char_indices().map(|(i, c)| (from + i, c)).collect();
        let mut i = 0;
        while i < chars.len() {
            if !chars[i].1.is_alphabetic() { i += 1; continue; }
            let start = chars[i].0;
            let mut j = i;
            while j < chars.len() {
                let c = chars[j].1;
                let inner_apostrophe = (c == '\'' || c == '\u{2019}')
                    && j > i && j + 1 < chars.len() && chars[j + 1].1.is_alphabetic();
                if c.is_alphabetic() || inner_apostrophe { j += 1 } else { break }
            }
            let end = if j < chars.len() { chars[j].0 } else { to };
            let word = &text[start..end];
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            let all_caps = letters >= 2 && !word.chars().any(|c| c.is_lowercase());
            if letters >= 2 && !all_caps { out.push((start, end)); }
            i = j;
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = chunk_start.take() { push_chunk(s, i, &mut out); }
        } else if chunk_start.is_none() {
            chunk_start = Some(i);
        }
    }
    if let Some(s) = chunk_start { push_chunk(s, text.len(), &mut out); }
    out
}

/// A word not found in the dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    /// Index into the staged names.
    pub index: usize,
    pub start: usize,
    pub end: usize,
    pub word: String,
}

/// One activity name being checked: its original text and the text with accepted corrections.
#[derive(Debug, Clone)]
pub struct Staged {
    pub id: String,
    pub original: String,
    pub current: String,
}

/// Words and occurrences the user chose to skip.
#[derive(Debug, Default, Clone)]
pub struct Skips {
    /// Lowercase words skipped everywhere (Ignore All).
    pub all: BTreeSet<String>,
    /// (activity ID, lowercase word) skipped in that name only (Ignore).
    pub once: BTreeSet<(String, String)>,
}

/// The first unknown word, in project order, that has not been skipped.
pub fn next_misspelling(names: &[Staged], skips: &Skips) -> Option<Misspelling> {
    for (index, staged) in names.iter().enumerate() {
        for (start, end) in word_ranges(&staged.current) {
            let word = &staged.current[start..end];
            let lower = word.to_lowercase();
            if skips.all.contains(&lower) || skips.once.contains(&(staged.id.clone(), lower)) { continue; }
            if !is_known(word) {
                return Some(Misspelling { index, start, end, word: word.to_string() });
            }
        }
    }
    None
}

/// `text` with the byte range replaced.
pub fn splice(text: &str, start: usize, end: usize, with: &str) -> String {
    format!("{}{}{}", &text[..start], with, &text[end..])
}

/// `text` with every eligible word equal to `word` (same case) replaced; `None` when none match.
pub fn replace_all_words(text: &str, word: &str, with: &str) -> Option<String> {
    let mut out = text.to_string();
    let mut hit = false;
    for (start, end) in word_ranges(text).into_iter().rev() {
        if &text[start..end] == word {
            out = splice(&out, start, end, with);
            hit = true;
        }
    }
    hit.then_some(out)
}

#[derive(Debug)]
pub struct Draft {
    names: Vec<Staged>,
    skips: Skips,
    /// The word being asked about; `None` once the check is complete.
    current: Option<Misspelling>,
    /// The "Change to" text for the current word.
    replacement: String,
    suggestions: Vec<String>,
    started: bool,
    /// Number of corrections accepted (Change counts one, Change All counts every name changed).
    corrections: usize,
    preview: Option<GlobalNamesPreview>,
    /// The Projects window's Spell Check: it reads project names (r8 look).
    projects: bool,
}

impl Draft {
    pub fn new(session: &Session) -> Self {
        let doc = session.document();
        let names = doc.input.activities.iter().map(|a| {
            let name = doc.activity_names.get(&a.id).cloned().unwrap_or_default();
            Staged { id: a.id.clone(), original: name.clone(), current: name }
        }).collect();
        Self { names, skips: Skips::default(), current: None, replacement: String::new(), suggestions: Vec::new(), started: false, corrections: 0, preview: None, projects: false }
    }

    /// The standard Edit > Spell Check in the Projects window checks the listed projects' names (no project need be open).
    pub fn for_projects(projects: &[(String, String)]) -> Self {
        let names = projects.iter().map(|(id, name)| Staged { id: id.clone(), original: name.clone(), current: name.clone() }).collect();
        Self { names, skips: Skips::default(), current: None, replacement: String::new(), suggestions: Vec::new(), started: false, corrections: 0, preview: None, projects: true }
    }

    /// Looks for the next unknown word and loads its suggestions.
    fn advance(&mut self) {
        self.started = true;
        self.current = next_misspelling(&self.names, &self.skips);
        self.suggestions = self.current.as_ref().map(|m| suggestions(&m.word)).unwrap_or_default();
        self.replacement = self.suggestions.first().cloned().unwrap_or_default();
    }

    fn changed(&self) -> Vec<GlobalNameChange> {
        self.names.iter().filter(|s| s.current != s.original).map(|s| GlobalNameChange {
            activity_id: s.id.clone(), old_name: s.original.clone(), new_name: s.current.clone(),
        }).collect()
    }

    fn change(&mut self) {
        let Some(m) = self.current.take() else { return };
        let with = self.replacement.trim().to_string();
        if with.is_empty() { self.current = Some(m); return; }
        let staged = &mut self.names[m.index];
        staged.current = splice(&staged.current, m.start, m.end, &with);
        let id = staged.id.clone();
        // A replacement the user typed is not asked about again in the same name.
        self.skips.once.insert((id, with.to_lowercase()));
        self.corrections += 1;
        self.advance();
    }

    fn change_all(&mut self) {
        let Some(m) = self.current.take() else { return };
        let with = self.replacement.trim().to_string();
        if with.is_empty() { self.current = Some(m); return; }
        for staged in &mut self.names {
            if let Some(next) = replace_all_words(&staged.current, &m.word, &with) {
                staged.current = next;
                self.skips.once.insert((staged.id.clone(), with.to_lowercase()));
                self.corrections += 1;
            }
        }
        self.advance();
    }

    fn ignore(&mut self) {
        if let Some(m) = self.current.take() {
            let id = self.names[m.index].id.clone();
            self.skips.once.insert((id, m.word.to_lowercase()));
        }
        self.advance();
    }

    fn ignore_all(&mut self) {
        if let Some(m) = self.current.take() { self.skips.all.insert(m.word.to_lowercase()); }
        self.advance();
    }

    fn add_to_dictionary(&mut self) {
        if let Some(m) = self.current.take() { add_word(&m.word); }
        self.advance();
    }
}

impl App {
    pub(crate) fn spell_check_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, if draft.projects { "Spell Check — project names" } else { "Spell Check — activity names" });
        if draft.projects {
            ui.label(tr("Checks the names of the projects listed. A corrected name is saved in the project itself."));
        } else {
        ui.label(tr("Checks activity names. IDs, WBS names, notes, codes and capitalized acronyms are not checked. Corrections are shown for review first and can be undone in one step; Commit saves them."));
        }
        let mut outcome = None;
        if !draft.started { draft.advance(); }
        if let Some(preview) = &draft.preview {
            crate::theme::strong(ui, tr("Preview: review each change before applying"));
            if preview.removes_accepted_leveling() {
                crate::theme::strong(ui, tr("Applying these changes removes the accepted leveling scenario. Undo restores it before Commit."));
            }
            egui::ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for row in preview.rows() {
                    ui.label(format!("{}: {} → {}", row.activity_id, row.old_name, row.new_name));
                }
            });
            // Window rule 2: the window's commands in its column at the right (r18 walk: a row in the body, Cancel under it).
            let need = crate::dialogs::column_text_width(ui, "Back to spell check");
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Apply corrections")).clicked() {
                let receipt = draft.preview.take().expect("preview exists");
                let count = receipt.rows().len();
                let shared = self.lan.active();
                outcome = Some(self.apply_global_names_preview(receipt).map(|()| if shared { format!("Review the {count} corrected activity names and confirm them to save.") } else { format!("{count} activity names corrected; Commit to save.") }));
            }
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Back to spell check")).clicked() { draft.preview = None; }
        } else if let Some(found) = draft.current.clone() {
            crate::theme::strong(ui, trs(format!("Not in dictionary: {}", found.word)));
            ui.label(format!("{}: {}", draft.names[found.index].id, draft.names[found.index].current));
            let label = ui.label(tr("Change to"));
            ui.add(egui::TextEdit::singleline(&mut draft.replacement).desired_width(crate::kit::within(ui, 280.))).labelled_by(label.id);
            if draft.suggestions.is_empty() {
                ui.label(tr("No suggestions"));
            } else {
                ui.label(tr("Suggestions"));
                let suggestions = draft.suggestions.clone();
                // Window rule 10: the suggestions in a framed list the field's width (they were bare rows).
                crate::kit::list_frame(ui, "spell-suggestions", egui::vec2(280., 140.), |ui| {
                    for s in suggestions {
                        if crate::file_grid::row(ui, draft.replacement == s, &s).clicked() { draft.replacement = s; }
                    }
                });
            }
            let can_change = !draft.replacement.trim().is_empty() && draft.replacement.trim() != found.word;
            // Window rule 2: Change, Change All, Ignore, Ignore All and Add in the window's column (r18 walk: a strip in the body).
            let need = crate::dialogs::column_text_width(ui, "Add to dictionary");
            if crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(can_change, crate::kit::cmd("Change"))).clicked() { draft.change(); }
            if crate::dialogs::column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(can_change, crate::kit::cmd("Change All"))).clicked() { draft.change_all(); }
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Ignore")).clicked() { draft.ignore(); }
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Ignore All")).clicked() { draft.ignore_all(); }
            if crate::dialogs::column_button_for(ui, need, crate::kit::cmd("Add to dictionary")).clicked() { draft.add_to_dictionary(); }
        } else {
            let changes = draft.changed();
            if draft.names.is_empty() {
                ui.label(if draft.projects { tr("Spell check complete. No projects are listed.") } else { tr("Spell check complete. The project has no activities.") });
            } else if changes.is_empty() {
                ui.label(tr("Spell check complete. No changes."));
            } else if draft.projects {
                ui.label(trs(format!("Spell check complete. {} project names to correct:", changes.len())));
                for change in &changes {
                    ui.label(format!("{}: {} → {}", change.activity_id, change.old_name, change.new_name));
                }
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Change project names"), crate::kit::cmd("Change project names")).clicked() {
                    let names: Vec<(String, String)> = changes.iter().map(|c| (c.activity_id.clone(), c.new_name.clone())).collect();
                    outcome = Some(self.apply_project_names(&names));
                }
            } else {
                ui.label(trs(format!("Spell check complete. {} activity names changed.", changes.len())));
                if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Preview corrections"), crate::kit::cmd("Preview corrections")).clicked() {
                    match self.session.as_ref().ok_or("No project is open".to_string()).and_then(|s| s.preview_global_names(changes)) {
                        Ok(preview) => draft.preview = Some(preview),
                        Err(error) => outcome = Some(Err(error)),
                    }
                }
            }
        }
        let cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        (cancel, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::Command;

    fn staged(items: &[(&str, &str)]) -> Vec<Staged> {
        items.iter().map(|(id, name)| Staged { id: (*id).into(), original: (*name).into(), current: (*name).into() }).collect()
    }

    fn words<'a>(text: &'a str) -> Vec<&'a str> {
        word_ranges(text).into_iter().map(|(s, e)| &text[s..e]).collect()
    }

    #[test]
    fn eligible_words_skip_codes_acronyms_and_addresses() {
        assert_eq!(words("Pour slab, don't pause"), ["Pour", "slab", "don't", "pause"]);
        assert_eq!(words("Install HVAC unit A"), ["Install", "unit"], "acronyms and single letters are skipped");
        assert_eq!(words("Level 3 slab B2x"), ["Level", "slab"], "chunks with digits are skipped");
        assert_eq!(words("Email a1@x.com now"), ["Email", "now"]);
        assert_eq!(words("See http://x.y/z_q ok"), ["See", "ok"]);
        assert_eq!(words("steel-framed roof"), ["steel", "framed", "roof"]);
    }

    #[test]
    fn dictionary_knows_english_and_flags_typos_with_suggestions() {
        assert!(is_known("concrete"));
        assert!(is_known("Concrete"));
        assert!(!is_known("concrette"));
        assert!(suggestions("concrette").iter().any(|s| s == "concrete"), "a near miss is suggested");
    }

    #[test]
    fn next_misspelling_walks_names_in_project_order_and_honours_ignores() {
        let names = staged(&[("A", "Pour concrette slab"), ("B", "Erect stell frame"), ("C", "Pour concrette wall")]);
        let first = next_misspelling(&names, &Skips::default()).unwrap();
        assert_eq!((first.index, first.word.as_str()), (0, "concrette"));
        let mut skips = Skips::default();
        skips.once.insert(("A".into(), "concrette".into()));
        let second = next_misspelling(&names, &skips).unwrap();
        assert_eq!((second.index, second.word.as_str()), (1, "stell"));
        skips.all.insert("stell".into());
        let third = next_misspelling(&names, &skips).unwrap();
        assert_eq!((third.index, third.word.as_str()), (2, "concrette"));
        skips.all.insert("concrette".into());
        assert!(next_misspelling(&names, &skips).is_none());
    }

    #[test]
    fn splice_and_replace_all_change_whole_words_only() {
        assert_eq!(splice("Pour concrette slab", 5, 14, "concrete"), "Pour concrete slab");
        assert_eq!(replace_all_words("concrette and concrette", "concrette", "concrete").as_deref(), Some("concrete and concrete"));
        assert_eq!(replace_all_words("concrettes", "concrette", "concrete"), None, "a longer word is not a match");
        assert_eq!(replace_all_words("Concrette", "concrette", "concrete"), None, "Change All keeps the case of the word asked about");
    }

    fn session_with(names: &[(&str, &str)]) -> Session {
        let mut s = Session::new(sam_commands::new_document("SC", "Spell check", "2152-01-01 08:00").unwrap()).unwrap();
        for (id, name) in names {
            s.execute(Command::UpsertActivity { previous_id: None, id: (*id).into(), name: (*name).into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        }
        s
    }

    #[test]
    fn change_ignore_and_add_stage_corrections_that_apply_as_one_undo_step() {
        let mut s = session_with(&[("A", "Pour concrette slab"), ("B", "Erect stell frame"), ("C", "Pour concrette wall"), ("D", "Zorbulate flange")]);
        let mut draft = Draft::new(&s);
        draft.advance();
        assert_eq!(draft.current.as_ref().unwrap().word, "concrette");
        draft.replacement = "concrete".into();
        draft.change_all();
        assert_eq!(draft.current.as_ref().unwrap().word, "stell", "Change All fixed A and C");
        draft.replacement = "steel".into();
        draft.change();
        assert_eq!(draft.current.as_ref().unwrap().word, "Zorbulate");
        draft.add_to_dictionary();
        assert!(draft.current.is_none(), "the check is complete");
        assert!(is_known("zorbulate"), "an added word is known");
        let changes = draft.changed();
        assert_eq!(changes.iter().map(|c| c.activity_id.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        let preview = s.preview_global_names(changes).unwrap();
        s.apply_global_names_preview(preview).unwrap();
        assert_eq!(s.document().activity_names["A"], "Pour concrete slab");
        assert_eq!(s.document().activity_names["B"], "Erect steel frame");
        assert_eq!(s.document().activity_names["C"], "Pour concrete wall");
        assert_eq!(s.document().activity_names["D"], "Zorbulate flange", "an added word is left alone");
        assert!(s.undo(), "the whole Spell Check undoes as one step");
        assert_eq!(s.document().activity_names["A"], "Pour concrette slab");
        assert_eq!(s.document().activity_names["C"], "Pour concrette wall");
    }

    #[test]
    fn ignore_leaves_the_name_unchanged_and_ignore_all_skips_every_occurrence() {
        let s = session_with(&[("A", "Pour qwertyuiop"), ("B", "Place qwertyuiop"), ("C", "Cure xqzvb")]);
        let mut draft = Draft::new(&s);
        draft.advance();
        draft.ignore();
        assert_eq!((draft.current.as_ref().unwrap().word.as_str(), draft.names[draft.current.as_ref().unwrap().index].id.as_str()), ("qwertyuiop", "B"), "Ignore skips only that name");
        draft.ignore_all();
        assert_eq!(draft.current.as_ref().unwrap().word, "xqzvb");
        draft.ignore();
        assert!(draft.current.is_none());
        assert!(draft.changed().is_empty(), "ignoring changes nothing");
    }

    #[test]
    fn an_empty_replacement_is_refused_and_a_stale_preview_is_refused() {
        let mut s = session_with(&[("A", "Pour concrette")]);
        let mut draft = Draft::new(&s);
        draft.advance();
        draft.replacement = "   ".into();
        draft.change();
        assert_eq!(draft.current.as_ref().unwrap().word, "concrette", "a blank replacement does not change the name");
        assert!(draft.changed().is_empty());
        draft.replacement = "concrete".into();
        draft.change();
        let preview = s.preview_global_names(draft.changed()).unwrap();
        s.execute(Command::UpsertActivity { previous_id: Some("A".into()), id: "A".into(), name: "Other".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        assert!(s.apply_global_names_preview(preview).is_err(), "a Preview taken before another edit is refused");
        assert_eq!(s.document().activity_names["A"], "Other");
    }
}
