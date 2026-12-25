//! The report page writer: a table longer than a page repeats its header and never ends a page on a band; the PDF starts
//! with %PDF and has the page count the layout says; the footer numbers pages across pages. Written now, run at the end.
use sam_commands::report_page::{Align, Cell, Column, Figure, Mark, Page, PageMarks, Paper, PaperSize, Row, Tone, lay_out, pdf};

fn long_page(bands: usize, per_band: usize) -> Page {
    let mut page = Page::new("Long report", "Invented Project \u{00B7} INV-1", "04-May-27");
    page.meta.push("Data date 03-May-27".into());
    page.table.columns = vec![
        Column { title: "Activity".into(), share: 1.0, align: Align::Left, ticks: vec![] },
        Column { title: "Name".into(), share: 3.0, align: Align::Left, ticks: vec![] },
    ];
    for b in 0..bands {
        page.table.rows.push(Row::Band { label: format!("Band {b}") });
        for r in 0..per_band {
            page.table.rows.push(Row::Cells { cells: vec![Cell::Text(format!("Row {b}-{r}")), Cell::Text(format!("Work item {r}"))] });
        }
    }
    page
}

fn texts(page: &PageMarks) -> Vec<(f32, String)> {
    page.marks
.iter()
.filter_map(|m| match m {
            Mark::Text { y, text, .. } => Some((*y, text.clone())),
            _ => None,
        })
.collect()
}

#[test]
fn the_header_repeats_and_a_band_never_ends_a_page() {
    for per_band in [3, 7, 11, 19] {
        let pages = lay_out(&[long_page(40, per_band)], Paper { size: PaperSize::A4, landscape: false });
        assert!(pages.len() > 1, "the table must run over one page");
        for marks in &pages {
            let all = texts(marks);
            assert_eq!(all.iter().filter(|(_, t)| t == "Activity").count(), 1, "the table header is on every page");
            let last = all.iter().filter(|(_, t)| t.starts_with("Band ") || t.starts_with("Row ")).max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()).unwrap();
            assert!(last.1.starts_with("Row "), "a page ended on {}", last.1);
        }
        let last_page = texts(pages.last().unwrap());
        assert!(last_page.iter().any(|(_, t)| t.starts_with(&format!("Page {} of {}", pages.len(), pages.len()))));
    }
}

#[test]
fn pages_are_numbered_across_several_pages() {
    let marks = lay_out(&[long_page(30, 10), long_page(2, 2)], Paper::default());
    let total = marks.len();
    for (i, page) in marks.iter().enumerate() {
        assert!(texts(page).iter().any(|(_, t)| t.starts_with(&format!("Page {} of {total}", i + 1))), "page {} carries Page n of m", i + 1);
    }
}

#[test]
fn the_pdf_starts_with_pdf_and_has_the_laid_out_page_count() {
    let marks = lay_out(&[long_page(40, 9)], Paper { size: PaperSize::Letter, landscape: true });
    let bytes = pdf(&marks, "Long report");
    assert!(bytes.starts_with(b"%PDF"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(&format!("/Count {}", marks.len())));
    assert!(marks.len() > 1);
}

fn named_page(names: &[&str]) -> Page {
    let mut page = Page::new("Names", "Invented Project \u{00B7} INV-1", "04-May-27");
    page.table.columns = vec![
        Column { title: "Activity".into(), share: 1.0, align: Align::Left, ticks: vec![] },
        Column { title: "Name".into(), share: 3.0, align: Align::Left, ticks: vec![] },
    ];
    for (i, n) in names.iter().enumerate() {
        page.table.rows.push(Row::Cells { cells: vec![Cell::Text(format!("A{i}")), Cell::Text((*n).to_owned())] });
    }
    page
}

fn lower_hex_has(bytes: &[u8], needle: &str) -> bool {
    let text: String = bytes.iter().map(|b| if b.is_ascii() { (*b as char).to_ascii_lowercase() } else { ' ' }).collect();
    text.contains(needle)
}

#[test]
fn arabic_and_hebrew_names_are_drawn_in_the_pdf_not_printed_as_question_marks() {
    let arabic = "\u{0627}\u{062E}\u{062A}\u{0628}\u{0627}\u{0631} \u{0627}\u{0644}\u{0645}\u{0648}\u{0642}\u{0639}";
    let hebrew = "\u{05D1}\u{05D3}\u{05D9}\u{05E7}\u{05D4} \u{05D0}\u{05EA}\u{05E8}";
    let marks = lay_out(&[named_page(&[arabic, hebrew, "Plain Latin name"])], Paper::default());
    let bytes = pdf(&marks, "Names");
    assert!(bytes.starts_with(b"%PDF"));
    // The fonts that hold the letters are embedded, and the PDF carries each letter's code point for search and copy.
    assert!(lower_hex_has(&bytes, "notosansarabic-regular"), "the Arabic font is embedded");
    assert!(lower_hex_has(&bytes, "notosanshebrew-regular"), "the Hebrew font is embedded");
    assert!(lower_hex_has(&bytes, "fontfile2"));
    assert!(lower_hex_has(&bytes, "0627"), "an Arabic alef is in the text map");
    assert!(lower_hex_has(&bytes, "05d1"), "a Hebrew bet is in the text map");
    // The old output drew every such letter as '?': a run of them in a shown string.
    assert!(!lower_hex_has(&bytes, "(??"), "no run of question marks stands in for the letters");
    // The Latin name still prints through the built-in font.
    assert!(lower_hex_has(&bytes, "(plain latin name)"));
}

#[test]
fn a_latin_only_pdf_embeds_no_font() {
    let marks = lay_out(&[named_page(&["Plain Latin name", "Caf\u{00E9} \u{2013} d\u{00E9}j\u{00E0}"])], Paper::default());
    let bytes = pdf(&marks, "Names");
    assert!(!lower_hex_has(&bytes, "fontfile2"));
    assert!(!lower_hex_has(&bytes, "notosans"));
}

#[test]
fn a_pdf_with_empty_boxes_is_reported_in_the_commands_own_output() {
    use sam_commands::report_page::take_missing_letters_note;
    let _ = take_missing_letters_note();
    // Hebrew is held by an embedded font: no note.
    let _ = pdf(&lay_out(&[named_page(&["\u{05D1}\u{05D3}\u{05D9}\u{05E7}\u{05D4}"])], Paper::default()), "Names");
    assert!(take_missing_letters_note().is_none());
    // Chinese is in no embedded font: the PDF shows boxes, and the command is told.
    let _ = pdf(&lay_out(&[named_page(&["\u{4e2d}\u{6587}"])], Paper::default()), "Names");
    let note = take_missing_letters_note().expect("a note for the missing script");
    assert!(note.contains("empty boxes"));
    assert!(take_missing_letters_note().is_none(), "the note is given once");
}

/// Read each marked-content span's /ActualText in drawing order.
fn actual_texts(bytes: &[u8]) -> Vec<String> {
    let key = b"/ActualText";
    let mut out = Vec::new();
    let mut i = 0;
    while i + key.len() < bytes.len() {
        if &bytes[i..i + key.len()] != key {
            i += 1;
            continue;
        }
        i += key.len();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b'(') {
            let end = bytes[i..].iter().position(|b| *b == b')').unwrap() + i;
            out.push(String::from_utf8(bytes[i + 1..end].to_vec()).unwrap());
            i = end;
        } else if bytes.get(i) == Some(&b'<') {
            let end = bytes[i..].iter().position(|b| *b == b'>').map_or(bytes.len(), |p| i + p);
            let hex: Vec<u8> = bytes[i + 1..end].iter().copied().filter(|b| b.is_ascii_hexdigit()).collect();
            let units: Vec<u16> = hex.chunks(4).filter(|c| c.len() == 4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
            let units = if units.first() == Some(&0xFEFF) { &units[1..] } else { &units[..] };
            out.push(String::from_utf16_lossy(units));
            i = end;
        }
    }
    out
}

#[test]
fn arabic_hebrew_and_latin_names_read_back_as_the_names_in_logical_order() {
    let names = [
        "\u{0639}\u{0645}\u{0644} \u{062C}\u{062F}\u{064A}\u{062F}",           // new task
        "\u{0645}\u{0631}\u{0627}\u{062C}\u{0639}\u{0629}",                   // review
        "\u{05D1}\u{05D3}\u{05D9}\u{05E7}\u{05D4} \u{05D0}\u{05EA}\u{05E8}",  // Hebrew
        "Task \u{0639}\u{0645}\u{0644} 12",                                   // mixed with digits
        "\u{041F}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{03A9}\u{03BC}\u{03AD}\u{03B3}\u{03B1}", // Cyrillic, Greek
    ];
    let marks = lay_out(&[named_page(&[names[0], names[1], names[2], names[3], names[4], "Plain Latin name"])], Paper::default());
    let bytes = pdf(&marks, "Names");
    let spans = actual_texts(&bytes);
    assert_eq!(spans, names);
    assert!(lower_hex_has(&bytes, "/cidtogidmap"));
    assert!(!lower_hex_has(&bytes, "/cidtogidmap /identity"));
}

#[test]
fn a_latin_only_pdf_has_no_replacement_text() {
    let marks = lay_out(&[named_page(&["Plain Latin name", "Caf\u{00E9} d\u{00E9}j\u{00E0}"])], Paper::default());
    assert!(!lower_hex_has(&pdf(&marks, "Names"), "actualtext"));
}

/// Decode the small fixtures' shown strings through ToUnicode, independent of
/// ActualText. Fonts are written in resource number order. All codes here fit
/// in 0..=32, so the writer uses escaped literals even in positioned arrays.
fn shown_runs(bytes: &[u8], fonts: &[&str]) -> Vec<Vec<String>> {
    use std::collections::BTreeMap;
    let pdf = String::from_utf8_lossy(bytes);
    let mut maps = BTreeMap::new();
    for (font, cmap) in fonts.iter().zip(pdf.split("begincmap").skip(1)) {
        let mut map = BTreeMap::new();
        for range in cmap.split("beginbfchar").skip(1) {
            for entry in range.split("endbfchar").next().unwrap().lines() {
                let mut fields = entry.split_whitespace();
                let Some(code) = fields.next() else { continue };
                let code = u16::from_str_radix(code.trim_matches(['<', '>']), 16).unwrap();
                assert!((1..=32).contains(&code));
                let hex = fields.next().unwrap().trim_matches(['<', '>']);
                let units: Vec<u16> = (0..hex.len()).step_by(4)
.map(|i| u16::from_str_radix(&hex[i..i + 4], 16).unwrap()).collect();
                let text = String::from_utf16(&units).unwrap();
                assert_eq!(code == 32, text == " ");
                let mut content = pdf_writer::Content::new();
                content.show(pdf_writer::Str(&code.to_be_bytes()));
                let shown = content.finish();
                let literal = std::str::from_utf8(&shown).unwrap().split_once('(').unwrap().1.split(')').next().unwrap();
                map.insert(literal.to_owned(), text);
            }
        }
        maps.insert(*font, map);
    }
    let span = pdf.split_once("/ActualText").unwrap().1.split("EMC").next().unwrap();
    assert!(!span.contains(" Tr"), "all text must be visible");
    span.split("BT").skip(1).map(|run| {
        let mut font = "";
        let mut decoded = Vec::new();
        for line in run.split("ET").next().unwrap().lines() {
            if line.ends_with(" Tf") {
                font = line.split_whitespace().next().unwrap();
            } else if line.ends_with(" Tj") || line.ends_with(" TJ") {
                for item in line.split('(').skip(1) {
                    let mut rest = item.split(')').next().unwrap();
                    while !rest.is_empty() {
                        let (tail, text) = maps[font].iter().find_map(|(code, text)| {
                            rest.strip_prefix(code.as_str()).map(|tail| (tail, text))
                        }).expect("every shown code has a mapping");
                        decoded.push(text.clone());
                        rest = tail;
                    }
                }
            }
        }
        decoded
    }).collect()
}

#[test]
fn shared_arabic_shapes_map_to_their_own_letters_without_extra_text_codes() {
    let name = "بتثجحخلامُ";
    let bytes = pdf(&lay_out(&[named_page(&[name])], Paper::default()), "Letters");
    let runs = shown_runs(&bytes, &["/U2"]);
    assert_eq!(runs.len(), 1);
    assert!(runs[0].iter().any(|s| s.chars().count() > 1), "a cluster keeps its full spelling");
    assert_eq!(runs[0].iter().rev().map(String::as_str).collect::<String>(), name);
}

#[test]
fn right_to_left_word_breaks_use_the_fonts_space_in_the_text_stream() {
    for (name, font, lang) in [("تقديم رسومات الصلب", "/U2", "ar"), ("הקמת האתר", "/U4", "he")] {
        let bytes = pdf(&lay_out(&[named_page(&[name])], Paper::default()), "Word spaces");
        assert_eq!(actual_texts(&bytes), [name]);
        assert!(String::from_utf8_lossy(&bytes).contains(&format!("/Lang ({lang})")));
        let runs = shown_runs(&bytes, &[font]);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].concat(), name.chars().rev().collect::<String>());
    }
}

#[test]
fn mixed_names_keep_one_span_around_visual_direction_runs() {
    let name = "عمل جديد 12 لا لأ لإ Phase 2";
    let bytes = pdf(&lay_out(&[named_page(&[name])], Paper::default()), "Mixed");
    assert_eq!(actual_texts(&bytes), [name]);
    let runs = shown_runs(&bytes, &["/U0", "/U2"]);
    assert_eq!(runs.len(), 4);
    assert_eq!(runs[0].concat(), "Phase 2");
    assert_eq!(runs[1].iter().rev().map(String::as_str).collect::<String>(), " لا لأ لإ ");
    assert_eq!(runs[2].concat(), "12");
    assert_eq!(runs[3].iter().rev().map(String::as_str).collect::<String>(), "عمل جديد ");

    let name = "Site 2 הקמת האתר";
    let bytes = pdf(&lay_out(&[named_page(&[name])], Paper::default()), "Mixed");
    assert_eq!(actual_texts(&bytes), [name]);
    let runs = shown_runs(&bytes, &["/U0", "/U4"]);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].concat(), "Site 2 ");
    assert_eq!(runs[1].concat(), "הקמת האתר".chars().rev().collect::<String>());

    let name = "حدث جديد עברית Δ";
    let bytes = pdf(&lay_out(&[named_page(&[name])], Paper::default()), "Mixed");
    assert_eq!(actual_texts(&bytes), [name]);
    assert!(!lower_hex_has(&bytes, "/lang "));
    let runs = shown_runs(&bytes, &["/U0", "/U2", "/U4"]);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].concat(), "Δ");
    assert_eq!(runs[1].concat(), "حدث جديد עברית ".chars().rev().collect::<String>());
}

/// A long note is printed whole, line under line, and the table still starts below it; a long figure is set smaller, not cut.
#[test]
fn a_long_note_wraps_and_a_long_figure_is_set_smaller() {
    let sentence = "Link each open activity to the work that must happen before it and to the work that waits for it. ";
    let mut page = Page::new("Schedule Health", "Invented \u{b7} INV", "04-May-27");
    page.figures = vec![Figure { label: "Result".into(), value: "11 of 13 counted checks pass".into(), note: None, tone: Tone::Plain }; 4];
    page.notes = vec![sentence.repeat(12)];
    page.table.columns = vec![Column { title: "Activity".into(), share: 1.0, align: Align::Left, ticks: vec![] }];
    page.table.rows = (0..40).map(|n| Row::Cells { cells: vec![Cell::Text(format!("A{n}"))] }).collect();
    for landscape in [true, false] {
        let paper = Paper { size: PaperSize::A4, landscape };
        let marks = lay_out(&[page.clone()], paper);
        let texts: Vec<(f32, String)> = marks[0].marks.iter().filter_map(|m| match m { Mark::Text { y, text, .. } => Some((*y, text.clone())), _ => None }).collect();
        let printed = texts.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert!(printed.contains(sentence.repeat(12).trim()), "the whole note is on the page: {printed}");
        assert!(texts.iter().any(|(_, t)| t == "11 of 13 counted checks pass"), "the figure is whole");
        let note_end = texts.iter().filter(|(_, t)| t.ends_with("waits for it.") || t.contains("activity to the work")).map(|(y, _)| *y).fold(0.0, f32::max);
        let head = texts.iter().find(|(_, t)| t == "Activity").unwrap().0;
        assert!(head > note_end, "the table starts under the note");
        let rows: usize = marks.iter().flat_map(|p| &p.marks).filter(|m| matches!(m, Mark::Text { text, .. } if text.starts_with('A') && text[1..].parse::<usize>().is_ok())).count();
        assert_eq!(rows, 40, "every row is printed once");
        let (_, height) = paper.points();
        assert!(texts.iter().all(|(y, _)| *y <= height - 30.0), "nothing runs off the page");
    }
}
