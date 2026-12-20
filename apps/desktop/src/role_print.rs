//! Roles, General tab, Print: the selected role's details as a one-page PDF sent to a Windows printer.
use crate::print::{Ink, PageSetup, F1, F2, MM};
use pdf_writer::{Content, Name, Pdf, Rect, Ref};
use sam_domain::resource_details::RoleRow;

/// The printed lines of one role: (text, bold).
pub fn lines(row: &RoleRow, resource_label: &dyn Fn(&str) -> String) -> Vec<(String, bool)> {
    let mut out = vec![(format!("Role {}", row.id), true), (format!("Role Name: {}", row.name), false)];
    if let Some(parent) = &row.parent_id {
        out.push((format!("Parent role: {parent}"), false));
    }
    if !row.children.is_empty() {
        out.push((format!("Child roles: {}", row.children.join(", ")), false));
    }
    out.push((format!("Dated rates: {}", row.rate_count), false));
    if !row.qualifications.is_empty() {
        out.push(("Resources".into(), true));
        for q in &row.qualifications {
            let primary = if q.primary { " (primary role)" } else { "" };
            out.push((format!("    {}  {}{primary}", resource_label(&q.resource_id), q.proficiency.label()), false));
        }
    }
    if !row.demands.is_empty() {
        out.push(("Role demands".into(), true));
        for d in &row.demands {
            out.push((format!("    {}  planned {}  remaining {}", d.activity_id, crate::rate_display::units(&d.planned_hours), crate::rate_display::units(&d.remaining_hours)), false));
        }
    }
    out
}

/// A portrait PDF (as many pages as the lines need) with the lines top to bottom.
pub fn pdf(lines: &[(String, bool)], setup: &PageSetup) -> (Vec<u8>, usize) {
    let (width, height) = setup.page_pt();
    let margin = setup.margin_mm * MM;
    let step = 16.;
    let per_page = (((height - 2. * margin) / step) as usize).max(1);
    let chunks: Vec<&[(String, bool)]> = if lines.is_empty() { vec![&[][..]] } else { lines.chunks(per_page).collect() };
    let mut pdf = Pdf::new();
    let mut ink = Ink::default();
    let (catalog, tree, normal, bold) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
    pdf.catalog(catalog).pages(tree);
    let ids: Vec<_> = (0..chunks.len() as i32).map(|i| Ref::new(10 + i * 2)).collect();
    let font_base = 10 + 2 * chunks.len() as i32;
    pdf.pages(tree).count(chunks.len() as i32).kids(ids.iter().copied());
    pdf.type1_font(normal).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(bold).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    for (i, (id, chunk)) in ids.iter().zip(&chunks).enumerate() {
        let mut content = Content::new();
        for (n, (line, strong)) in chunk.iter().enumerate() {
            let font: &'static [u8] = if *strong { F2 } else { F1 };
            ink.draw(&mut content, font, 11., margin, height - margin - 11. - n as f32 * step, false, line);
        }
        let stream = Ref::new(11 + i as i32 * 2);
        pdf.stream(stream, &content.finish());
        let mut page = pdf.page(*id);
        page.parent(tree).media_box(Rect::new(0., 0., width, height)).contents(stream);
        let mut resources = page.resources();
        let mut fonts = resources.fonts();
        fonts.pair(Name(F1), normal).pair(Name(F2), bold);
        ink.fonts(&mut fonts, font_base);
    }
    ink.write(&mut pdf, font_base);
    (pdf.finish(), chunks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_prints_its_id_name_and_parent() {
        let row = RoleRow {
            id: "PM".into(), name: "Project Manager".into(), parent_id: Some("MGT".into()), children: vec![],
            rate_count: 0, qualifications: vec![], links: vec![], demands: vec![],
        };
        let rows = lines(&row, &|id| id.to_string());
        assert_eq!(rows[0].0, "Role PM");
        assert!(rows.iter().any(|(t, _)| t == "Parent role: MGT"));
        let (bytes, pages) = pdf(&rows, &PageSetup::default());
        assert_eq!(pages, 1);
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn a_role_with_arabic_and_hebrew_names_prints_their_letters() {
        let lines = vec![
            ("Role PM".to_string(), true),
            ("Role Name: \u{0627}\u{062E}\u{062A}\u{0628}\u{0627}\u{0631} \u{0627}\u{0644}\u{0645}\u{0648}\u{0642}\u{0639}".to_string(), false),
            ("Parent role: \u{05D1}\u{05D3}\u{05D9}\u{05E7}\u{05D4} \u{05D0}\u{05EA}\u{05E8}".to_string(), false),
        ];
        let (bytes, _) = pdf(&lines, &PageSetup::default());
        crate::print::tests::assert_arabic_and_hebrew_held(&bytes);
    }
}
