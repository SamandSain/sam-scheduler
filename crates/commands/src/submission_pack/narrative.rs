//! The narrative draft (Word): a.docx written as WordprocessingML straight into a zip. The facts are filled in from the
//! project and the pack's own files (finish movement since the compared submission, the longest path's first activities,
//! the health summary and the checks that fail, the milestones); every place the planner writes is a
//! "[Write here:...]" line of its own, never inside a fact. A fact without a source in the project or the pack is not
//! written: when the source is missing the paragraph says what is missing instead.
use crate::Result;
use crate::schedule_health::report::date_text;
use sam_lang::{told, tr, trs};
use std::io::Write;

/// What the compared submission contributes.
pub(super) struct ComparedFacts {
    pub name: String,
    /// `YYYY-MM-DD`.
    pub data_date: String,
    pub finish: Option<String>,
    /// How far the finish moved (positive: later) and in which days.
    pub movement: Option<(i64, &'static str)>,
    pub changes: usize,
}

pub(super) struct MilestoneFact {
    pub id: String,
    pub name: String,
    pub forecast: String,
    pub baseline: Option<String>,
    pub status: String,
}

pub(super) struct HealthFacts {
    /// "9 of 14 checks pass".
    pub line: String,
    /// "3 Lags: 41 of 512 relationships (8.0%), target under 5%".
    pub fails: Vec<String>,
    pub deliberate_line: String,
}

pub(super) struct Facts {
    pub project_name: String,
    pub project_id: String,
    pub pack_name: String,
    /// `YYYY-MM-DD`.
    pub data_date: String,
    pub finish: Option<String>,
    pub compared: Option<ComparedFacts>,
    /// The longest path's first activities: id, name, finish (`YYYY-MM-DD`).
    pub path: Vec<(String, String, String)>,
    pub path_basis: String,
    pub health: Option<HealthFacts>,
    pub milestones: Vec<MilestoneFact>,
}

/// The planner's lines.
fn write_here(what: &str) -> String {
    trs(format!("[Write here: {what}]"))
}

/// One part of the document.
enum Block {
    Title(String),
    Heading(String),
    Fact(String),
    Bullet(String),
    Write(String),
    Table(Vec<Vec<String>>),
}

fn movement_words(c: &ComparedFacts, now_finish: &str) -> String {
    let base = trs(format!("At {} (data date {}) the project finish was {}.", c.name, date_text(&c.data_date), c.finish.as_deref().map(date_text).unwrap_or_default()));
    let now = date_text(now_finish);
    let moved = trs(match c.movement {
        Some((0, _)) => format!("It is {now} now: the finish did not move."),
        Some((n, unit)) if n > 0 => format!("It is {now} now: the finish moved {n} {unit} later."),
        Some((n, unit)) => format!("It is {now} now: the finish moved {} {unit} earlier.", -n),
        None => format!("It is {now} now."),
    });
    format!("{base} {moved}")
}

/// The document's blocks.
fn blocks(f: &Facts) -> Vec<Block> {
    let mut b = vec![
        Block::Title(trs(format!("Schedule update narrative: {} ({})", f.project_name, f.pack_name))),
        Block::Fact(trs(format!("{} \u{00B7} data date {}. Facts below are filled in from the project and this pack; the lines in square brackets are for you to write.", f.project_id, date_text(&f.data_date)))),
        Block::Heading(tr("Summary").into()),
        Block::Write(tr("the update in two or three sentences: where the project stands and what the reader should take from it").into()),
        Block::Heading(tr("Finish").into()),
    ];
    match (&f.finish, &f.compared) {
        (Some(now), Some(c)) if c.finish.is_some() => b.push(Block::Fact(movement_words(c, now))),
        (Some(now), Some(c)) => b.push(Block::Fact(trs(format!("The project finish is {}. The finish of {} could not be read from its file, so the movement since it is not stated.", date_text(now), c.name)))),
        (Some(now), None) => b.push(Block::Fact(trs(format!("The project finish is {}. This is the first submission, so there is no earlier finish to compare with.", date_text(now))))),
        (None, _) => b.push(Block::Fact(tr("The project has not been scheduled, so no finish is stated.").into())),
    }
    if let Some(c) = &f.compared {
        b.push(Block::Fact(trs(format!("{} changes since {} are listed in the Changes file of this pack.", c.changes, c.name))));
    }
    b.push(Block::Write(tr("what moved the finish, and what you are doing about it").into()));
    b.push(Block::Heading(tr("Critical path").into()));
    if f.path.is_empty() {
        b.push(Block::Fact(tr("No longest path is available: the project has not been scheduled.").into()));
    } else {
        b.push(Block::Fact(trs(format!("The longest path ({}) starts with:", told(&f.path_basis)))));
        for (id, name, finish) in &f.path {
            b.push(Block::Bullet(trs(format!("{id} {name}, finish {}", date_text(finish)))));
        }
    }
    b.push(Block::Write(tr("the risks on the critical path and how they are managed").into()));
    b.push(Block::Heading(tr("Schedule health").into()));
    match &f.health {
        Some(h) => {
            b.push(Block::Fact(trs(format!("{} (the 14 standard schedule checks; the Schedule Health report in this pack has the items and how each is fixed).", h.line))));
            for fail in &h.fails {
                b.push(Block::Bullet(fail.clone()));
            }
            if !h.deliberate_line.is_empty() {
                b.push(Block::Fact(told(&h.deliberate_line).into()));
            }
        }
        None => b.push(Block::Fact(tr("Schedule Health was not included in this pack.").into())),
    }
    b.push(Block::Write(tr("why any failing check is acceptable, or when it will be fixed").into()));
    b.push(Block::Heading(tr("Milestones").into()));
    if f.milestones.is_empty() {
        b.push(Block::Fact(tr("The project has no milestones.").into()));
    } else {
        let mut rows = vec![["Activity", "Name", "Baseline", "Forecast", "Status"].iter().map(|h| tr(h).to_owned()).collect::<Vec<_>>()];
        for m in &f.milestones {
            rows.push(vec![m.id.clone(), m.name.clone(), m.baseline.as_deref().map(|d| sam_lang::day(date_text(d))).unwrap_or_default(), sam_lang::day(date_text(&m.forecast)), tr(&m.status).into()]);
        }
        b.push(Block::Table(rows));
    }
    b.push(Block::Write(tr("what the late milestones mean for the contract and who has been told").into()));
    b.push(Block::Heading(tr("Next period").into()));
    b.push(Block::Write(tr("the work planned for the next period and anything you need from the reader").into()));
    b
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn para(style: Option<&str>, text: &str, italic: bool) -> String {
    let style = style.map(|s| format!("<w:pPr><w:pStyle w:val=\"{s}\"/></w:pPr>")).unwrap_or_default();
    let run_props = if italic { "<w:rPr><w:i/></w:rPr>" } else { "" };
    format!("<w:p>{style}<w:r>{run_props}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", esc(text))
}

fn table(rows: &[Vec<String>]) -> String {
    let mut x = String::from("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders>");
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        x.push_str(&format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"9AA7B1\"/>"));
    }
    x.push_str("</w:tblBorders></w:tblPr>");
    for (n, row) in rows.iter().enumerate() {
        x.push_str("<w:tr>");
        for cell in row {
            let bold = if n == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" };
            x.push_str(&format!("<w:tc><w:p><w:r>{bold}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>", esc(cell)));
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
    x.push_str("<w:p/>");
    x
}

fn document_xml(f: &Facts) -> String {
    let mut body = String::new();
    for block in blocks(f) {
        body.push_str(&match block {
            Block::Title(t) => para(Some("Title"), &t, false),
            Block::Heading(t) => para(Some("Heading1"), &t, false),
            Block::Fact(t) => para(None, &t, false),
            Block::Bullet(t) => para(Some("ListBullet"), &t, false),
            Block::Write(t) => para(None, &write_here(&t), true),
            Block::Table(rows) => table(&rows),
        });
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
)
}

const STYLES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\"/><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"240\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"40\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"ListBullet\"><w:name w:val=\"List Bullet\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:ind w:left=\"360\" w:hanging=\"360\"/></w:pPr></w:style>\
<w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/></w:style>\
</w:styles>";

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>";

const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";

const DOCUMENT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";

/// The narrative draft as a.docx.
pub(super) fn docx(f: &Facts) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default());
    let parts: [(&str, String); 5] = [
        ("[Content_Types].xml", CONTENT_TYPES.to_owned()),
        ("_rels/.rels", ROOT_RELS.to_owned()),
        ("word/document.xml", document_xml(f)),
        ("word/_rels/document.xml.rels", DOCUMENT_RELS.to_owned()),
        ("word/styles.xml", STYLES.to_owned()),
    ];
    for (name, text) in parts {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}
