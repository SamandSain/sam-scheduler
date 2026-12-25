//! The HTML page of a [`Page`]: one page to read, print or send, in the same look as the printed one.
use super::{Align, Bar, Cell, Page, Row, Tone};

const STYLE: &str = "body{font-family:\"Segoe UI\",\"Helvetica Neue\",Arial,sans-serif;font-size:12px;color:#1d2b36;margin:24px}\
.tb{display:flex;justify-content:space-between;align-items:flex-start;gap:16px}h1{margin:0 0 2px;font-size:20px}.sub,.meta{color:#5b6b78}.meta{text-align:right;font-size:11px}\
.figs{display:flex;gap:10px;margin:10px 0}.fig{border:1px solid #c9d6df;border-radius:3px;padding:6px 10px;min-width:120px}.fig span{color:#5b6b78;font-size:11px}.fig b{display:block;font-size:18px;margin-top:2px}.fig i{display:block;color:#5b6b78;font-size:10px;font-style:normal}\
table{border-collapse:collapse;width:100%;margin-top:8px}th{background:#eef3f7;text-align:left;padding:4px 6px;border-bottom:1px solid #5b6b78;font-size:11px}td{padding:3px 6px;border-bottom:1px solid #e1e8ee;white-space:nowrap}\
td.r,th.r{text-align:right}td.c,th.c{text-align:center}tr.band td{background:#dfeaf2;font-weight:600}.bad{color:#a8392f;font-weight:600}.good{color:#2e6e4f}.note{color:#5b6b78;font-size:10px}\
.bars{display:grid;align-items:center;min-width:240px}.ticks{font-size:9px;text-align:center;font-weight:400}.bars span{display:block}.foot{display:flex;justify-content:space-between;margin-top:14px;color:#5b6b78;font-size:11px;border-top:1px solid #e1e8ee;padding-top:6px}";

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn class_of(align: Align) -> &'static str {
    match align {
        Align::Left => "",
        Align::Right => " class=\"r\"",
        Align::Center => " class=\"c\"",
    }
}

fn tone_class(tone: Tone) -> &'static str {
    match tone {
        Tone::Plain => "",
        Tone::Red => "bad",
        Tone::Green => "good",
    }
}

fn bar_html(bar: &Bar) -> String {
    let of = bar.of_days.max(1);
    let colour = if bar.critical { "#c0392b" } else { "#2f86c6" };
    let mut cells = String::new();
    for d in 0..of {
        let inside = d >= bar.first_day && d < bar.first_day + bar.days;
        let mut style = String::new();
        if inside {
            let share = (d - bar.first_day + 1) as f32 / bar.days.max(1) as f32;
            let c = if bar.done > 0.0 && share <= bar.done { "#1b3a4f" } else { colour };
            style.push_str(&format!("background:{c};height:8px;margin:0 -1px;border-radius:1px;"));
        }
        if let Some(b) = bar.baseline {
            if d >= b.first_day && d < b.first_day + b.days {
                style.push_str(&format!("box-shadow:0 5px 0 -1px #9aa7b1;{}", if inside { "" } else { "height:2px;background:#9aa7b1;margin-top:10px;" }));
            }
        }
        cells.push_str(&format!("<span style=\"{style}\"></span>"));
    }
    format!("<div class=\"bars\" style=\"grid-template-columns:repeat({of},minmax(0,1fr))\">{cells}</div>")
}

/// The page as one HTML document.
pub fn html(page: &Page) -> String {
    html_document(std::slice::from_ref(page))
}

/// Several pages as one standalone HTML file, each starting a new printed page.
pub fn html_document(pages: &[Page]) -> String {
    let title = pages.first().map(|p| p.title.as_str()).unwrap_or_else(|| sam_lang::tr("Report"));
    let mut out = format!("<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title><style>{STYLE}</style></head><body>", sam_lang::spoken(), esc(title));
    for (i, page) in pages.iter().enumerate() {
        if i > 0 {
            out.push_str("<div style=\"break-before:page;margin-top:40px\"></div>");
        }
        body(page, &mut out);
    }
    out.push_str("</body></html>");
    out
}

fn body(page: &Page, out: &mut String) {
    out.push_str(&format!("<div class=\"tb\"><div><h1>{}</h1><div class=\"sub\">{}</div></div><div class=\"meta\">{}</div></div>", esc(&page.title), esc(&page.project_line), page.meta.iter().map(|m| esc(m)).collect::<Vec<_>>().join("<br>")));
    if !page.figures.is_empty() {
        out.push_str("<div class=\"figs\">");
        for f in &page.figures {
            out.push_str(&format!("<div class=\"fig\"><span>{}</span><b class=\"{}\">{}</b>{}</div>", esc(&f.label), tone_class(f.tone), esc(&f.value), f.note.as_ref().map(|n| format!("<i>{}</i>", esc(n))).unwrap_or_default()));
        }
        out.push_str("</div>");
    }
    for note in &page.notes {
        out.push_str(&format!("<p>{}</p>", esc(note)));
    }
    let columns = &page.table.columns;
    if !columns.is_empty() {
        let total: f32 = columns.iter().map(|c| c.share.max(0.01)).sum();
        out.push_str("<table><thead><tr>");
        for c in columns {
            let width = (c.share.max(0.01) / total * 100.0).round();
            let ticks = if c.ticks.is_empty() {
                String::new()
            } else {
                format!("<div class=\"bars ticks\" style=\"grid-template-columns:repeat({},minmax(0,1fr))\">{}</div>", c.ticks.len(), c.ticks.iter().map(|t| format!("<span>{}</span>", esc(t))).collect::<String>())
            };
            out.push_str(&format!("<th{} style=\"width:{width}%\">{}{ticks}</th>", class_of(c.align), esc(&c.title)));
        }
        out.push_str("</tr></thead><tbody>");
        for row in &page.table.rows {
            match row {
                Row::Band { label } => out.push_str(&format!("<tr class=\"band\"><td colspan=\"{}\">{}</td></tr>", columns.len(), esc(label))),
                Row::Cells { cells } => {
                    out.push_str("<tr>");
                    for (i, c) in columns.iter().enumerate() {
                        let cell = cells.get(i).unwrap_or(&Cell::Empty);
                        let inner = match cell {
                            Cell::Empty => String::new(),
                            Cell::Text(t) | Cell::Date(t) | Cell::Number(t) => esc(t),
                            Cell::Mark { text, tone } => format!("<span class=\"{}\">{}</span>", tone_class(*tone), esc(text)),
                            Cell::Note(t) => format!("<span class=\"note\">{}</span>", esc(t)),
                            Cell::Bar(b) => bar_html(b),
                        };
                        out.push_str(&format!("<td{}>{inner}</td>", class_of(c.align)));
                    }
                    out.push_str("</tr>");
                }
            }
        }
        out.push_str("</tbody></table>");
    }
    out.push_str(&format!("<div class=\"foot\"><span>{}</span><span>{}</span></div>", esc(&page.footer), esc(&sam_lang::trs(format!("Printed {}", page.printed)))));
}
