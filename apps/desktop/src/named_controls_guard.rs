//! no name is a defect in every window, so it is stopped where it is built).
//!
//! A raw `egui::ComboBox::from_id_salt(..)` / `ComboBox::new(..)` statement must name its drop-down in the same
//! statement: `.response.accessible_name(..)`, `.labelled_by(..)`, `.widget_info(..)` with a label, or `ComboBox::from_label(..)` (egui names that one
//! after its label). The named helpers (`assignment_codes_ui::choose`, `enterprise_codes_ui::choose`,
//! `compat_fields::commit_choice` / `choice_row`, `docked_views::pick`) do this once for their callers.
//! The test reads this crate's own sources, so it fails with the file and line of the first nameless drop-down.

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// The statement or expression that starts at `start`: up to the first `;` at bracket depth 0, or the first
    /// closer that has no opener inside it.
    fn statement(text: &str, start: usize) -> &str {
        let bytes = text.as_bytes();
        let mut depth = 0i32;
        let mut i = start;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'"' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                }
                b'\'' if i + 2 < bytes.len() && (bytes[i + 2] == b'\'' || (bytes[i + 1] == b'\\' && bytes.get(i + 3) == Some(&b'\''))) => {
                    i += if bytes[i + 1] == b'\\' { 4 } else { 3 };
                    continue;
                }
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => {
                    depth -= 1;
                    if depth < 0 {
                        return &text[start..i];
                    }
                }
                b';' if depth == 0 => return &text[start..=i],
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        &text[start..]
    }

    fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("the desktop source folder") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn every_raw_combo_box_names_itself() {
        let mut files = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        // The drawing code the desktop shares with the browser build.
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/ui-kit/src"), &mut files);
        let mut nameless = Vec::new();
        for path in files {
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            // Tests and this guard build drop-downs only to look at them.
            if file.contains("headless") || file == "named_controls_guard.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source file");
            for opener in ["ComboBox::from_id_salt(", "ComboBox::from_id_source(", "ComboBox::new("] {
                let mut from = 0;
                while let Some(found) = text[from..].find(opener) {
                    let start = from + found;
                    from = start + opener.len();
                    let statement = statement(&text, start);
                    if !(statement.contains("accessible_name") || statement.contains("labelled_by") || statement.contains("widget_info")) {
                        let line = text[..start].matches('\n').count() + 1;
                        nameless.push(format!("{file}:{line}"));
                    }
                }
            }
        }
        assert!(nameless.is_empty(), "drop-downs with no accessible name (add .response.accessible_name(..) or .labelled_by(..)): {nameless:?}");
    }
}
