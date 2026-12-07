//! The report page writer: a table longer than a page repeats its header and never ends a page on a band; the PDF starts
//! with %PDF and has the page count the layout says; the footer numbers pages across pages. Written now, run at the end.
use sam_commands::report_page::{Align, Cell, Column, Mark, Page, PageMarks, Paper, PaperSize, Row, lay_out, pdf};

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
