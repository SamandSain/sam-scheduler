//! Import > File encoding: what an XER is written in. SAM finds it by the letters of the file (sam_exchange::code_page); under the choice stand
//! the first names of the file as they would come in, so that a person sees whether it is right before anything is imported (31 Dec 2026).
use crate::lang::{tr, trs};
use eframe::egui;
use sam_exchange::code_page::{self, PAGES, Page, WESTERN_CHOSEN};
use std::borrow::Cow;

/// The names as the import takes them: SAM's own judgement first, as it has always been called.
pub(crate) const CHOICES: [&str; 15] = ["windows1252", "utf8", WESTERN_CHOSEN, "windows1256", "windows1251", "windows1254", "windows1250", "windows1253", "windows1255", "windows1257", "windows874", "gb18030", "big5", "shift_jis", "euc_kr"];

pub(crate) fn caption(name: &str) -> Cow<'static, str> {
    match name {
        "windows1252" => tr("Automatic").into(),
        "utf8" => "UTF-8".into(),
        WESTERN_CHOSEN => with_page(PAGES[0]).into(),
        _ => Page::parse(name).map_or(Cow::Borrowed(""), |page| with_page(page).into()),
    }
}
fn with_page(page: Page) -> String { format!("{} ({})", tr(page.says), page.shown) }

/// Enough of a file to see its first names; its letters are judged by no more either.
const START: usize = 4 << 20;

#[derive(Clone, Default)]
struct Seen { path: String, encoding: String, letters: Option<&'static str>, names: Vec<String> }

/// The letters to choose from, "File encoding" beside them.
pub(crate) fn choose(ui: &mut egui::Ui, encoding: &mut String) {
    crate::layout::form_grid("xer-import").show(ui, |ui| {
        let label = ui.label(tr("File encoding"));
        egui::ComboBox::from_id_salt("encoding").width(crate::kit::within(ui, 310.)).selected_text(caption(encoding)).show_ui(ui, |ui| {
            for name in CHOICES { ui.selectable_value(encoding, name.into(), caption(name)); }
        }).response.labelled_by(label.id);
        ui.end_row();
    });
}

/// The last step of File > Import, where everybody passes: nothing for most files; for one with letters its code page decides about, what
/// SAM reads, the first names and the choice (0.5.10 showed them behind Options only).
pub(crate) fn ask(ui: &mut egui::Ui, path: &str, encoding: &mut String) {
    let seen = seen(ui, path, encoding);
    // An English file with a curly quote or a dash in a name is nothing to ask about.
    let letters = seen.names.iter().any(|name| name.chars().any(|c| c.is_alphabetic() && !c.is_ascii()));
    if !letters && encoding.as_str() == CHOICES[0] { return; }
    ui.add_space(crate::layout::SP_SM);
    choose(ui, encoding);
    names(ui, path, encoding);
}

/// The file is read once for each choice.
fn seen(ui: &egui::Ui, path: &str, encoding: &str) -> Seen {
    let key = egui::Id::new("xer-first-names");
    let mut seen = ui.data(|d| d.get_temp::<Seen>(key)).unwrap_or_default();
    if (seen.path.as_str(), seen.encoding.as_str()) != (path, encoding) {
        seen = look(path, encoding);
        ui.data_mut(|d| d.insert_temp(key, seen.clone()));
    }
    seen
}

/// The first names of the chosen file, when it holds letters its code page decides about.
pub(crate) fn names(ui: &mut egui::Ui, path: &str, encoding: &str) {
    let seen = seen(ui, path, encoding);
    if seen.names.is_empty() { return; }
    if let Some(letters) = seen.letters { ui.label(trs(format!("SAM reads {} in this file.", letters))); }
    // Each on a line of its own: names that run from right to left would change places in one line.
    ui.label(tr("Names in the file:"));
    for name in &seen.names { ui.add(egui::Label::new(egui::RichText::new(name).color(crate::theme::SECONDARY)).truncate()); }
}

fn look(path: &str, encoding: &str) -> Seen {
    let mut seen = Seen { path: path.to_owned(), encoding: encoding.to_owned(), ..Seen::default() };
    let Some(bytes) = start_of(path) else { return seen };
    // The last letter may be cut in two where the start ends.
    let whole = match std::str::from_utf8(&bytes) { Ok(_) => true, Err(e) => e.error_len().is_none() };
    if bytes.is_ascii() || whole || !bytes.starts_with(b"ERMHDR") { return seen; }
    let page = match encoding {
        "windows1252" | "utf8" => { let page = code_page::page_of(&bytes); seen.letters = Some(page.says); page }
        WESTERN_CHOSEN => PAGES[0],
        name => match Page::parse(name) { Some(page) => page, None => return seen },
    };
    seen.names = code_page::names(&bytes, page, 3);
    seen
}

fn start_of(path: &str) -> Option<Vec<u8>> {
    if !path.rsplit('.').next().is_some_and(|ending| ending.eq_ignore_ascii_case("xer")) { return None; }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path).ok()?.take(START as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut bytes = crate::files::read_xer(std::path::Path::new(path)).ok()?;
        bytes.truncate(START);
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_names_are_read_as_they_would_come_in() {
        for name in CHOICES { assert!(!caption(name).is_empty() && code_page::known(name).is_ok(), "{name}"); }
        assert_eq!((caption("windows1252").into_owned(), caption("windows1256").into_owned()), ("Automatic".to_owned(), "Arabic or Persian letters (Windows-1256)".to_owned()));
        let dir = crate::test_dir::TestDir::new();
        let file = dir.join("jobs.xer");
        // "\u{62a}..." as the code page for Arabic writes it.
        let mut bytes = b"ERMHDR\t19.12\r\n%T\tTASK\r\n%F\ttask_id\ttask_name\r\n%R\t1\t".to_vec();
        bytes.extend([0xca, 0xcc, 0xe5, 0xed, 0xd2, 0x20, 0xc7, 0xe1, 0xe3, 0xe6, 0xde, 0xda]);
        bytes.extend(b"\r\n%R\t2\t");
        bytes.extend([0xd5, 0xc8, 0x20, 0xc7, 0xe1, 0xce, 0xd1, 0xd3, 0xc7, 0xe4, 0xc9]);
        bytes.extend(b"\r\n%E\r\n");
        std::fs::write(&file, &bytes).unwrap();
        let path = file.to_string_lossy();
        let seen = look(&path, "windows1252");
        assert_eq!((seen.letters, seen.names.first().map(String::as_str)), (Some("Arabic or Persian letters"), Some("\u{62a}\u{62c}\u{647}\u{64a}\u{632} \u{627}\u{644}\u{645}\u{648}\u{642}\u{639}")));
        let western = look(&path, WESTERN_CHOSEN);
        assert!(western.letters.is_none() && western.names != seen.names);
        std::fs::write(&file, "ERMHDR\t19.12\r\n%R\t1\tPour slab\r\n").unwrap();
        assert!(look(&path, "windows1252").names.is_empty(), "nothing to ask about");
    }
}
