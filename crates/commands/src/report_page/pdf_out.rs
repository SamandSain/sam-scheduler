//! The PDF of laid-out pages: pdf-writer with the built-in Helvetica in WinAnsi, as the Report Wizard's PDF does.
use super::text::{text_width, winansi};
use super::{Mark, PageMarks, TextAlign};
use pdf_writer::{Content, Name, Pdf, Rect, Ref, Str, TextStr};

const F1: &[u8] = b"F1";
const F2: &[u8] = b"F2";

fn rgb(c: [u8; 3]) -> (f32, f32, f32) {
    (f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0)
}

/// The PDF bytes of `pages`, one PDF page each, titled `title`.
pub fn pdf(pages: &[PageMarks], title: &str) -> Vec<u8> {
    let (catalog, tree, f1, f2, info) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4), Ref::new(5));
    let page_refs: Vec<(Ref, Ref)> = pages.iter().enumerate().map(|(i, _)| (Ref::new(6 + 2 * i as i32), Ref::new(7 + 2 * i as i32))).collect();
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.document_info(info).title(TextStr(title)).creator(TextStr("SAM Scheduler"));
    pdf.pages(tree).kids(page_refs.iter().map(|p| p.0)).count(pages.len() as i32);
    for (marks, (page_ref, content_ref)) in pages.iter().zip(&page_refs) {
        let ph = marks.height;
        let mut c = Content::new();
        for mark in &marks.marks {
            match mark {
                Mark::Rect { x, y, w, h, fill } => {
                    let (r, g, b) = rgb(*fill);
                    c.set_fill_rgb(r, g, b);
                    c.rect(*x, ph - y - h, *w, *h).fill_nonzero();
                }
                Mark::Line { x1, y1, x2, y2, color, width } => {
                    let (r, g, b) = rgb(*color);
                    c.save_state();
                    c.set_stroke_rgb(r, g, b);
                    c.set_line_width(*width);
                    c.move_to(*x1, ph - y1);
                    c.line_to(*x2, ph - y2);
                    c.stroke();
                    c.restore_state();
                }
                Mark::Text { x, y, size, bold, color, align, text } => {
                    let (r, g, b) = rgb(*color);
                    let width = text_width(text, *size, *bold);
                    let left = match align {
                        TextAlign::Left => *x,
                        TextAlign::Center => x - width / 2.0,
                        TextAlign::Right => x - width,
                    };
                    c.set_fill_rgb(r, g, b);
                    c.begin_text();
                    c.set_font(Name(if *bold { F2 } else { F1 }), *size);
                    c.set_text_matrix([1., 0., 0., 1., left, ph - y]);
                    c.show(Str(&winansi(text)));
                    c.end_text();
                }
                Mark::Clip { x, y, w, h } => {
                    c.save_state();
                    c.rect(*x, ph - y - h, *w, *h).clip_nonzero().end_path();
                }
                Mark::EndClip => {
                    c.restore_state();
                }
            }
        }
        pdf.stream(*content_ref, &c.finish());
        let mut page = pdf.page(*page_ref);
        page.parent(tree).media_box(Rect::new(0., 0., marks.width, ph)).contents(*content_ref);
        page.resources().fonts().pair(Name(F1), f1).pair(Name(F2), f2);
    }
    pdf.finish()
}
