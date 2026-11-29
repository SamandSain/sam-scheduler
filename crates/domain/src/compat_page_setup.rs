//! INTERFACE-021). The 22.12 release's built-in layouts keep them under
//! `PageSetup`: `margins` (inches), `header` and `footer` (sections whose `text_logo` holds HTML text with fields
//! such as [page_number], [total_pages] and [date]), `page` (orientation, Windows paper size number, scale, fit to
//! pages) and `CustomSettings` (whether the table and the Gantt chart print).
//!
//! `read` maps them onto SAM's `PageSetup` and names what SAM's page setup cannot hold; `write` gives the same
//! as Windows DMORIENT), the paper numbers (Windows DMPAPER: 1 Letter, 3 Tabloid, 5 Legal, 8 A3, 9 A4), that
//! reads SAM's minimal HTML header and footer, and the standard treatment of the margins SAM writes all equal.
use crate::compat_layout::Node;
use crate::page_setup::{Band, Fit, IncludeOn, Margins, PageSetup, Paper, Part, Revision, Section, SectionContent};

/// Windows paper number of a SAM paper.
pub fn paper_number(paper: Paper) -> u16 {
    match paper {
        Paper::Letter => 1,
        Paper::Tabloid => 3,
        Paper::Legal => 5,
        Paper::A3 => 8,
        Paper::A4 => 9,
    }
}

fn paper_of(number: &str) -> Option<Paper> {
    Some(match number.trim() {
        "1" => Paper::Letter,
        "3" => Paper::Tabloid,
        "5" => Paper::Legal,
        "8" => Paper::A3,
        "9" => Paper::A4,
        _ => return None,
    })
}

/// The plain text of the standard HTML header or footer text, with its fields as SAM's.
fn plain(html: &str, notes: &mut Vec<String>, what: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">");
    let mut text = String::new();
    let mut rest = out.as_str();
    while let Some(open) = rest.find('[') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            text.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let field = after[..close].trim().to_ascii_lowercase();
        match field.as_str() {
            "page_number" | "page" => text.push_str("{page}"),
            "total_pages" | "pages" => text.push_str("{pages}"),
            "date" => text.push_str("{date}"),
            "project_name" | "project_id" | "project" => text.push_str("{project}"),
            other => notes.push(format!("The {what} field [{other}] is not one SAM prints; it was left out.")),
        }
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    // Braces are SAM's field markers; text that holds them keeps the words without them.
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let mut kept = String::new();
    let mut i = 0;
    let bytes: Vec<char> = text.chars().collect();
    while i < bytes.len() {
        if bytes[i] == '{' {
            let word: String = bytes[i + 1..].iter().take_while(|c| **c != '}').collect();
            if ["page", "pages", "date", "project"].contains(&word.as_str()) && bytes.get(i + 1 + word.chars().count()) == Some(&'}') {
                kept.push('{');
                kept.push_str(&word);
                kept.push('}');
                i += word.chars().count() + 2;
                continue;
            }
            i += 1;
            continue;
        }
        if bytes[i] != '}' {
            kept.push(bytes[i]);
        }
        i += 1;
    }
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The standard layout text escapes a byte as a backslash and two hex digits (\5c a backslash, \0d\0a a line break, \a9
/// the copyright sign in its built-in footer); these are the characters again (Latin-1).
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let hex: String = chars.clone().take(2).collect();
            if hex.len() == 2 && hex.chars().all(|h| h.is_ascii_hexdigit()) && let Ok(byte) = u8::from_str_radix(&hex, 16) {
                out.push(char::from(byte));
                chars.next();
                chars.next();
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Text for the standard layout text: the characters its node syntax uses, control characters and Latin-1 letters escaped
/// as the standard behaviour does (backslash and two hex digits); anything beyond Latin-1 as an HTML character reference.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '|' | '(' | ')' => out.push_str(&format!("\\{:02x}", c as u32)),
            c if (c as u32) < 0x20 || (0x7F..=0xFF).contains(&(c as u32)) => out.push_str(&format!("\\{:02x}", c as u32)),
            c if (c as u32) > 0xFF => out.push_str(&format!("&#{};", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// A plain field (revision box text, picture path) for the standard layout text: `escape` with '&' kept as "&amp;", so the
/// character references `escape` writes for characters beyond Latin-1 read back exactly (review 14: an em dash or a
/// Cyrillic folder name did not survive SAM's own export and re-import).
fn escape_plain(text: &str) -> String {
    escape(&text.replace('&', "&amp;"))
}

/// A plain field back from the standard layout text: `unescape`, then "&#N;", "&#xN;" and "&amp;" as their characters.
fn unescape_plain(text: &str) -> String {
    let text = unescape(text);
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let decoded = tail.find(';').filter(|end| *end <= 10).and_then(|end| {
            let body = &tail[1..end];
            let c = if body == "amp" {
                Some('&')
            } else if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = body.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                None
            };
            c.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A header or footer's sections as SAM's Band (None when the band has no section list or no height).
fn read_band(node: Option<&Node>) -> Option<Band> {
    let node = node?;
    let list = node.find("section_list")?;
    let height = inches(node, "height").unwrap_or(0.5);
    if height <= 0. {
        return None;
    }
    let count = list.attr("section_count").and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(list.children.len()).clamp(1, crate::page_setup::MAX_SECTIONS);
    let sections = list
.children
.iter()
.take(count)
.map(|item| {
            let width = item.attr("width").and_then(|w| w.trim().parse::<u16>().ok()).filter(|w| *w > 0).unwrap_or(194);
            let content = match item.attr("section_type").map(str::trim) {
                Some("text_logo") => SectionContent::Text {
                    html: item.find("text_logo").and_then(|t| t.attr("memo_text")).map(unescape).unwrap_or_default(),
                },
                Some("legend") => match item.attr("legend_type").map(str::trim) {
                    Some("activity_network") => SectionContent::NetworkLegend,
                    _ => SectionContent::GanttLegend,
                },
                // carry only an empty revision box under each section).
                Some("revision_box") => {
                    let boxed = item.find("revision_box");
                    let rows = boxed
.and_then(|b| b.find("revision_item_list"))
.map(|l| {
                            l.children
.iter()
.map(|r| Revision {
                                    date: r.attr("date").map(unescape_plain).unwrap_or_default(),
                                    revision: r.attr("revision").map(unescape_plain).unwrap_or_default(),
                                    checked: r.attr("checked").map(unescape_plain).unwrap_or_default(),
                                    approved: r.attr("approved").map(unescape_plain).unwrap_or_default(),
                                })
.take(crate::page_setup::MAX_REVISIONS)
.collect()
                        })
.unwrap_or_default();
                    SectionContent::RevisionBox { title: boxed.and_then(|b| b.attr("title")).map(unescape_plain).unwrap_or_default(), rows }
                }
                Some("picture" | "image" | "stored_image") => {
                    let picture = item.find("picture");
                    SectionContent::Picture {
                        path: picture.and_then(|p| p.attr("file_name").or_else(|| p.attr("image_file_name"))).map(unescape_plain).unwrap_or_default(),
                        resize: picture.and_then(|p| p.attr("resize")) != Some("N"),
                    }
                }
                _ => SectionContent::None,
            };
            Section { width, content }
        })
.collect();
    Some(Band {
        include_on: node.attr("include_on").and_then(IncludeOn::from_compat).unwrap_or_default(),
        height_in: height.clamp(0.1, 2.75),
        dividers: node.attr("show_delimiters").map(str::trim) != Some("N"),
        sections,
    })
}

fn band(node: Option<&Node>, notes: &mut Vec<String>, what: &str) -> String {
    let Some(node) = node else { return String::new() };
    let mut parts = Vec::new();
    fn sections<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
        if n.attr("section_type").is_some() {
            out.push(n);
        }
        for c in &n.children {
            sections(c, out);
        }
    }
    let mut list = Vec::new();
    sections(node, &mut list);
    for section in list {
        match section.attr("section_type") {
            Some("text_logo") => {
                if let Some(text) = section.find("text_logo").and_then(|t| t.attr("memo_text")) {
                    let line = plain(&unescape(text), notes, what);
                    if !line.is_empty() {
                        parts.push(line);
                    }
                }
            }
            Some("none") | Some("") => {}
            Some(other) => notes.push(format!("The {what} section \"{other}\" (a legend, revision box or picture) is not one SAM prints.")),
            None => {}
        }
    }
    let mut text = parts.join("   ");
    if text.chars().count() > 200 {
        notes.push(format!("The {what} text was cut to SAM's 200 characters."));
        text = text.chars().take(200).collect();
    }
    text
}

/// Delphi's day 0 (30 Dec 1899): The standard behaviour keeps a fixed Page Setup date as days since then, the time as the fraction.
fn delphi_epoch() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default()
}

/// An Options-tab timescale date as SAM's: the relative date kept, a Delphi date number as YYYY-MM-DD.
fn timescale_date(value: &str, notes: &mut Vec<String>, what: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if crate::layouts::TIMESCALE_TOKENS.iter().any(|(token, _)| *token == value) {
        return Some(value.to_owned());
    }
    match value.parse::<f64>().ok().filter(|d| d.is_finite() && (1.0..2_958_466.).contains(d)) {
        Some(days) => delphi_epoch().checked_add_days(chrono::Days::new(days.floor() as u64)).map(|d| d.format("%Y-%m-%d").to_string()),
        None => {
            notes.push(format!("The {what} {value} is not a date SAM reads; the printed activities' dates are used."));
            None
        }
    }
}

/// SAM's Page Setup timescale date as expected: the relative date, or a Delphi date number.
fn compat_timescale_date(value: &str) -> String {
    match chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        Ok(day) => (day - delphi_epoch()).num_days().to_string(),
        Err(_) => esc(value),
    }
}

fn inches(node: &Node, key: &str) -> Option<f32> {
    node.attr(key).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.)
}

/// SAM's page setup from layout text's `PageSetup`, or None when the layout has none. `table_only` is for the
/// Projects, WBS and Assignments windows, which print a table.
pub fn read(roots: &[Node], table_only: bool) -> Option<(PageSetup, Vec<String>)> {
    let page_setup = roots.iter().find_map(|r| r.find("PageSetup"))?;
    let mut notes = Vec::new();
    let mut setup = PageSetup::default();
    // The standard behaviour keeps one page setup per view of the layout (Grid, Network, Gantt); the Activities print is the Gantt's, a
    // table window's the Grid's. A part the chosen view lacks is read from the next view that has it.
    let order: &[&str] = if table_only { &["Grid", "Gantt"] } else { &["Gantt", "Grid"] };
    let views: Vec<&Node> = order.iter().filter_map(|name| page_setup.children.iter().find(|c| c.name == *name)).collect();
    let part = |name: &str| views.iter().find_map(|v| v.find(name)).or_else(|| page_setup.find(name));
    if let Some(page) = part("page") {
        match page.attr("paper_size").map(paper_of) {
            Some(Some(paper)) => setup.paper = paper,
            Some(None) => notes.push(format!(
                "The paper size {} is not one SAM offers; A4 is used.",
                page.attr("paper_size").unwrap_or_default()
)),
            // No paper number: the page's width and length in inches name it.
            None => {
                let inch = |k: &str| inches(page, k).map(|v| (v * 10.).round() as i32);
                let mut dims = [inch("width").unwrap_or(0), inch("length").unwrap_or(0)];
                dims.sort_unstable();
                if let Some(paper) = match dims {
                    [85, 110] => Some(Paper::Letter),
                    [85, 140] => Some(Paper::Legal),
                    [110, 170] => Some(Paper::Tabloid),
                    [83, 117] => Some(Paper::A4),
                    [117, 165] => Some(Paper::A3),
                    _ => None,
                } {
                    setup.paper = paper;
                }
            }
        }
        match page.attr("orientation").map(str::trim) {
            Some("1") => setup.landscape = false,
            Some("2") => setup.landscape = true,
            Some(other) => notes.push(format!("The orientation {other} is not known to SAM; landscape is used.")),
            None => {}
        }
        let number = |key: &str| page.attr(key).and_then(|v| v.trim().parse::<i64>().ok());
        // The standard behaviour writes use_fit_to as 1 or Y (both seen in the 22.12 seed). Its built-in layouts keep use_fit_to 1 with
        // fit_to_x 0, fit_to_y 0 and fit_to_page 1: no "Fit to 0 pages wide by 0 tall" exists, so that is the Page
        // tab's third choice, Fit timescale to 1 page(s) wide (printlane,; unverified until the capture).
        if matches!(page.attr("use_fit_to").map(str::trim), Some("1" | "Y" | "y")) {
            let (x, y) = (number("fit_to_x").unwrap_or(0), number("fit_to_y").unwrap_or(0));
            setup.fit = if x > 0 || y > 0 {
                Fit::Pages { wide: x.clamp(1, 50) as u16, tall: y.clamp(1, 50) as u16 }
            } else {
                Fit::Timescale { wide: number("fit_to_page").unwrap_or(1).clamp(1, 50) as u16 }
            };
        } else if let Some(scale) = number("scale") {
            if !(10..=400).contains(&scale) {
                notes.push(format!("The scale {scale}% is outside SAM's 10% to 400%; the nearest is used."));
            }
            setup.fit = Fit::Percent(scale.clamp(10, 400) as u16);
        }
    }
    if let Some(margins) = part("margins") {
        let side = |k: &str| inches(margins, k).map(|v| (v * 25.4).clamp(0., 100.));
        let sides: Vec<f32> = ["left", "top", "right", "bottom"].iter().filter_map(|k| side(k)).collect();
        if let Some(widest) = sides.iter().copied().reduce(f32::max) {
            setup.margin_mm = widest.clamp(5., 50.);
            // The standard Margins tab keeps each side; the header and footer distances (unverified key names) default to the
            // top and bottom margins.
            if sides.len() == 4 && sides.iter().any(|s| (s - widest).abs() > 0.03 || !(5. ..=50.).contains(s)) {
                let (top, bottom) = (side("top").unwrap_or(widest), side("bottom").unwrap_or(widest));
                setup.margins = Some(Margins {
                    top,
                    bottom,
                    left: side("left").unwrap_or(widest),
                    right: side("right").unwrap_or(widest),
                    header: side("header_margin").unwrap_or(top).min(top),
                    footer: side("footer_margin").unwrap_or(bottom).min(bottom),
                });
            }
        }
    }
    // The sections are kept whole; the one-line text stays for SAM's other printouts, its notes are not needed.
    let mut quiet = Vec::new();
    setup.header_band = read_band(part("header"));
    setup.footer_band = read_band(part("footer"));
    setup.header = band(part("header"), if setup.header_band.is_some() { &mut quiet } else { &mut notes }, "header");
    setup.footer = band(part("footer"), if setup.footer_band.is_some() { &mut quiet } else { &mut notes }, "footer");
    // SAM's own one-line header or footer (band_text) reads back as that text, not as sections.
    if setup.header_band.as_ref() == Some(&simple_band(&setup.header)) {
        setup.header_band = None;
    }
    if setup.footer_band.as_ref() == Some(&simple_band(&setup.footer)) {
        setup.footer_band = None;
    }
    if let Some(custom) = part("CustomSettings") {
        setup.grid_lines = custom.attr("show_grid_lines") != Some("N");
        setup.all_columns = custom.attr("show_all_cols") != Some("N");
        setup.break_on_group = custom.attr("break_on_group") == Some("Y");
        // Options tab: Timescale Start and Finish, a relative date (PS, PF,...) or a Delphi date number.
        setup.timescale_start = custom.attr("start_date").and_then(|v| timescale_date(v, &mut notes, "Timescale Start"));
        setup.timescale_finish = custom.attr("end_date").and_then(|v| timescale_date(v, &mut notes, "Timescale Finish"));
        let grid = custom.attr("show_grid") != Some("N");
        let gantt = custom.attr("show_gantt") == Some("Y");
        setup.part = match (grid, gantt) {
            (true, true) => Part::TableAndChart,
            (false, true) => Part::ChartOnly,
            _ => Part::TableOnly,
        };
        for (key, what) in [("show_dategraph", "the date graph"), ("show_resourcespread", "the resource spreadsheet"), ("show_tracelogic", "Trace Logic")] {
            if custom.attr(key) == Some("Y") {
                notes.push(format!("The layout prints {what}; SAM's printout does not."));
            }
        }
    }
    if table_only && setup.part != Part::TableOnly {
        notes.push("This window prints its table only.".into());
        setup.part = Part::TableOnly;
    }
    if setup.validate().is_err() {
        notes.push("The page settings could not all be kept; SAM's defaults are used.".into());
        setup = PageSetup { part: if table_only { Part::TableOnly } else { Part::TableAndChart }, ..PageSetup::default() };
    }
    Some((setup, notes))
}

fn esc(v: &str) -> String {
    v.replace(['|', '(', ')'], " ")
}

/// header or footer HTML for SAM text, with SAM's fields as the standard.
fn html(text: &str) -> String {
    let words = esc(text)
.replace('&', "&amp;")
.replace('<', "&lt;")
.replace('>', "&gt;")
.replace("{pages}", "[total_pages]")
.replace("{page}", "[page_number]")
.replace("{date}", "[date]")
.replace("{project}", "[project_name]");
    format!("<HTML><BODY><P align=left><FONT face=Arial size=1>{words}</FONT></P></BODY></HTML>")
}

/// One header or footer of the standard layout text from SAM's sections.
fn band_sections(name: &str, band: &Band) -> String {
    let items: String = band
.sections
.iter()
.enumerate()
.map(|(i, section)| {
            let (kind, legend, body) = match &section.content {
                SectionContent::None => ("none", "gantt", String::new()),
                SectionContent::Text { html } => ("text_logo", "gantt", format!("(0||text_logo(memo_text|{})())", escape(html))),
                SectionContent::GanttLegend => ("legend", "gantt", "(0||gantt_legend()())".into()),
                SectionContent::NetworkLegend => ("legend", "activity_network", String::new()),
                SectionContent::RevisionBox { title, rows } => {
                    let list: String = rows
.iter()
.enumerate()
.map(|(k, r)| format!("(0||item{}(date|{}|revision|{}|checked|{}|approved|{})())", k + 1, escape_plain(&r.date), escape_plain(&r.revision), escape_plain(&r.checked), escape_plain(&r.approved)))
.collect();
                    (
                        "revision_box",
                        "gantt",
                        format!(
                            "(0||revision_box(title|{})((0||revision_item_list(count|{})({list}))(0||table_head()((0||columns(count|4)((0||item1(width|16)())(0||item2(width|52)())(0||item3(width|16)())(0||item4(width|16)())))))))",
                            escape_plain(title),
                            rows.len()
),
)
                }
                SectionContent::Picture { path, resize } => ("picture", "gantt", format!("(0||picture(file_name|{}|resize|{})())", escape_plain(path), if *resize { "Y" } else { "N" })),
            };
            format!("(0||item{}(section_type|{kind}|legend_type|{legend}|width|{})({body}))", i + 1, section.width)
        })
.collect();
    format!(
        "(0||{name}(max_height|2.75|height|{:.3}|include_on|{}|show_delimiters|{})((0||section_list(section_count|{}|item_index|0)({items}))))",
        band.height_in,
        band.include_on.compat(),
        if band.dividers { "Y" } else { "N" },
        band.sections.len()
)
}

/// The band SAM's one-line text writes (band_text), as read back.
fn simple_band(text: &str) -> Band {
    Band { include_on: IncludeOn::AllPages, height_in: 0.25, dividers: true, sections: vec![Section { width: 194, content: SectionContent::Text { html: html(text) } }] }
}

fn band_text(name: &str, text: &str) -> String {
    if text.is_empty() {
        return format!("(0||{name}(height|0|include_on|all_pages)())");
    }
    format!(
        "(0||{name}(height|0.25|include_on|all_pages)((0||section_list(section_count|1|item_index|1)((0||item1(section_type|text_logo|width|194)((0||text_logo(memo_text|{})())))))))",
        html(text)
)
}

/// The `PageSetup` node of layout text for a SAM page setup.
pub fn write(setup: &PageSetup) -> String {
    let m = setup.margins_mm();
    let inch = |mm: f32| format!("{:.3}", mm / 25.4);
    let margins = format!("left|{}|top|{}|right|{}|bottom|{}", inch(m.left), inch(m.top), inch(m.right), inch(m.bottom));
    let header = setup.header_band.as_ref().map_or_else(|| band_text("header", &setup.header), |b| band_sections("header", b));
    let footer = setup.footer_band.as_ref().map_or_else(|| band_text("footer", &setup.footer), |b| band_sections("footer", b));
    let yes = |b: bool| if b { "Y" } else { "N" };
    let options = format!("show_all_cols|{}|show_grid_lines|{}|break_on_group|{}|", yes(setup.all_columns), yes(setup.grid_lines), yes(setup.break_on_group));
    let (scale, fit_x, fit_y, use_fit, fit_page) = match setup.fit {
        Fit::Percent(p) => (p, 0, 0, 0, 1),
        Fit::Pages { wide, tall } => (100, wide, tall, 1, 1),
        Fit::Timescale { wide } => (100, 0, 0, 1, wide),
    };
    let dates: String = [("start_date", &setup.timescale_start), ("end_date", &setup.timescale_finish)]
.iter()
.filter_map(|(key, value)| value.as_deref().map(|v| format!("{key}|{}|", compat_timescale_date(v))))
.collect();
    let (grid, gantt) = match setup.part {
        Part::TableAndChart => ("Y", "Y"),
        Part::TableOnly => ("Y", "N"),
        Part::ChartOnly => ("N", "Y"),
    };
    format!(
        "(0||PageSetup()((0||Gantt(layout_type|gantt|activate_from_preview|Y)((0||margins({margins})()){header}{footer}(0||page(orientation|{}|paper_size|{}|scale|{scale}|fit_to_x|{fit_x}|fit_to_y|{fit_y}|fit_to_page|{fit_page}|use_fit_to|{use_fit})())(0||CustomSettings({dates}{options}show_grid|{grid}|show_gantt|{gantt})())))))",
        if setup.landscape { 2 } else { 1 },
        paper_number(setup.paper),
)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_layout::parse;
    use crate::page_setup::Order;

    #[test]
    fn compat_page_settings_read_into_sam_page_setup() {
        let text = "(0||(view_name|L|view_type|VP_ACT)((0||PageSetup()((0||Gantt(layout_type|gantt)((40000001||margins(left|0.5|top|0.5|right|0.75|bottom|0.5)())(40000001||footer(height|0.5)((0||section_list(section_count|2)((0||item1(section_type|legend)())(0||item2(section_type|text_logo)((0||text_logo(memo_text|<HTML><BODY><P align=center><FONT face=Arial size=1>Page [page_number] of [total_pages] [time]</FONT></P></BODY></HTML>)())))))))(0||page(orientation|1|paper_size|5|scale|80|fit_to_x|0|fit_to_y|0|use_fit_to|0)())(0||CustomSettings(show_grid|N|show_gantt|Y|show_tracelogic|Y)())))))))";
        let roots = parse(text).unwrap();
        let (setup, notes) = read(&roots, false).unwrap();
        assert_eq!(setup.paper, Paper::Legal);
        assert!(!setup.landscape);
        assert_eq!(setup.fit, Fit::Percent(80));
        assert!((setup.margin_mm - 19.05).abs() < 0.01);
        assert_eq!(setup.footer, "Page {page} of {pages}");
        assert_eq!(setup.header, "");
        assert_eq!(setup.part, Part::ChartOnly);
        // The footer's sections print whole (printlane batch 3): the Gantt Chart Legend and the text with [time].
        let footer = setup.footer_band.as_ref().unwrap();
        assert_eq!(footer.sections.len(), 2);
        assert_eq!(footer.sections[0].content, SectionContent::GanttLegend);
        assert!(matches!(&footer.sections[1].content, SectionContent::Text { html } if html.contains("[time]")));
        assert!((footer.height_in - 0.5).abs() < 0.001);
        assert!(!notes.iter().any(|n| n.contains("[time]") || n.contains("legend")), "{notes:?}");
        // Separate sides are kept (the standard Margins tab).
        let m = setup.margins.unwrap();
        assert!((m.right - 19.05).abs() < 0.01 && (m.left - 12.7).abs() < 0.01);
        assert!(notes.iter().any(|n| n.contains("Trace Logic")));
        let (table, _) = read(&roots, true).unwrap();
        assert_eq!(table.part, Part::TableOnly);
    }

    #[test]
    fn written_page_setup_reads_back() {
        let setup = PageSetup {
            paper: Paper::A3,
            landscape: true,
            margin_mm: 15.,
            fit: Fit::Pages { wide: 2, tall: 3 },
            order: Order::DownThenOver,
            part: Part::TableAndChart,
            header: "{project} printed {date}".into(),
            footer: "Page {page} of {pages}".into(),
            timescale_start: Some("PS".into()),
            timescale_finish: Some("2027-03-31".into()),
..PageSetup::default()
        };
        let text = format!("(0||(view_name|L|view_type|VP_ACT)({}))", write(&setup));
        let roots = parse(&text).unwrap();
        let (back, notes) = read(&roots, false).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.paper, setup.paper);
        assert_eq!(back.landscape, setup.landscape);
        assert!((back.margin_mm - setup.margin_mm).abs() < 0.05);
        assert_eq!(back.fit, setup.fit);
        assert_eq!(back.part, setup.part);
        assert_eq!(back.header, setup.header);
        assert_eq!(back.footer, setup.footer);
        assert_eq!((back.timescale_start.as_deref(), back.timescale_finish.as_deref()), (Some("PS"), Some("2027-03-31")));
        // Fit timescale to N pages wide keeps its page count.
        let fitted = PageSetup { fit: Fit::Timescale { wide: 2 }, ..PageSetup::default() };
        let text = format!("(0||(view_name|L|view_type|VP_ACT)({}))", write(&fitted));
        assert_eq!(read(&parse(&text).unwrap(), false).unwrap().0.fit, Fit::Timescale { wide: 2 });
    }

    /// The 22.12 release's built-in layouts keep use_fit_to 1, fit_to_x 0, fit_to_y 0, fit_to_page 1 and a Delphi date number
    /// for the Options tab's fixed Timescale Start (Classic Schedule Layout's page text, run5 seed).
    #[test]
    fn compat_seed_page_fit_is_fit_timescale_and_delphi_dates_read() {
        let text = "(0||(view_name|L|view_type|VP_ACT)((0||PageSetup()((0||Gantt(layout_type|gantt)((40000001||page(fit_to_x|0|use_fit_to|1|orientation|2|length|8.5|width|11|paper_size|1|scale|100|fit_to_y|0|fit_to_page|1)())(0||CustomSettings(start_date|39960|end_date|PF|show_all_cols|Y|show_grid|Y|show_gantt|Y)())))))))";
        let (setup, notes) = read(&parse(text).unwrap(), false).unwrap();
        assert_eq!(setup.fit, Fit::Timescale { wide: 1 });
        assert_eq!(setup.timescale_start.as_deref(), Some("2009-05-27"));
        assert_eq!(setup.timescale_finish.as_deref(), Some("PF"));
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn an_activities_layout_keeps_its_page_setup_through_compat_text_and_json() {
        use crate::layouts::ActivityLayout;
        let mut layout = ActivityLayout { page: Some(PageSetup { paper: Paper::Letter, landscape: false, ..PageSetup::default() }), ..Default::default() };
        layout.version = crate::layouts::LAYOUT_VERSION;
        assert!(layout.uses_version_5());
        let text = crate::compat_layout::write("Printed", &layout);
        let facts = crate::compat_layout::facts(&text).unwrap();
        let (back, notes) = crate::compat_layout::to_layout(&facts);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.page, layout.page);
        let json = serde_json::to_value(&back).unwrap();
        let again: ActivityLayout = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(again.page, layout.page);
        let mut old = json;
        old["version"] = serde_json::json!(4);
        assert!(serde_json::from_value::<ActivityLayout>(old).unwrap_err().to_string().contains("page setup"));
        let bad = ActivityLayout { page: Some(PageSetup { margin_mm: 1., ..PageSetup::default() }), version: crate::layouts::LAYOUT_VERSION, ..Default::default() };
        assert!(bad.validate().unwrap_err().contains("Page setup"));
    }

    #[test]
    fn builtin_activity_layouts_carry_compat_paper_and_fit() {
        let all = crate::compat_layout::builtin();
        assert!(all.iter().all(|(_, layout, _)| layout.page.as_ref().is_some_and(|p| p.paper == Paper::Letter && p.landscape)));
        // The standard use_fit_to 1 with fit_to_page 1: Fit timescale to 1 page wide (printlane).
        assert!(all.iter().all(|(_, layout, _)| layout.page.as_ref().is_some_and(|p| p.fit == Fit::Timescale { wide: 1 })));
    }

    /// The 22.12 release's Classic Schedule Layout page text (run5 seed, shortened): the Grid's old-style header comes first,
    /// the Gantt's sections are the Activities print's; the footer's \0d\0a and \a9 escapes are read as characters.
    #[test]
    fn the_gantt_page_setup_is_read_with_its_sections_and_options() {
        let text = "(0||(view_name|L|view_type|VP_ACT)((0||PageSetup()((0||Grid()((0||header()((0||left(mode|T|text|[project_name])())))))(0||Gantt(layout_type|gantt|activate_from_preview|N)((40000001||page(fit_to_x|0|use_fit_to|1|orientation|2|length|8.5|width|11|paper_size|1|scale|100|fit_to_y|0|fit_to_page|1)())(40000001||header(max_height|2.125|height|0.5|include_on|all_pages)((0||section_list(section_count|3|item_index|0)((0||item1(section_type|text_logo|legend_type|gantt|width|194)((0||text_logo(memo_text|<HTML><BODY><P align=left><FONT face=Arial size=1>[project_name]</FONT></P></BODY></HTML>)())))(0||item2(section_type|text_logo|legend_type|gantt|width|194)((0||text_logo(memo_text|<P align=center>[layout_name]</P>)())))(0||item3(section_type|text_logo|legend_type|gantt|width|194)((0||text_logo(memo_text|<P align=right>[date] [time]</P>)())))))))(0||CustomSettings(start_date|PS|end_date|PF|show_all_cols|Y|show_grid|Y|show_gantt|Y|break_on_group|N|show_grid_lines|N)())(40000001||margins(top|0.5|bottom|0.5|left|0.5|right|0.5)())(40000001||footer(max_height|2.125|height|0.5|include_on|all_pages)((0||section_list(section_count|1|item_index|0)((0||item1(section_type|text_logo|legend_type|gantt|width|194)((0||text_logo(memo_text|<P align=right>\\a9 the database\\0d\\0a</P>)())))))))))))))";
        let (setup, notes) = read(&parse(text).unwrap(), false).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let header = setup.header_band.as_ref().unwrap();
        assert_eq!(header.sections.len(), 3);
        assert!(matches!(&header.sections[2].content, SectionContent::Text { html } if html.contains("[date] [time]")));
        let footer = setup.footer_band.as_ref().unwrap();
        assert!(matches!(&footer.sections[0].content, SectionContent::Text { html } if html.contains("\u{a9} the database\r\n")));
        assert!(!setup.grid_lines && setup.all_columns && !setup.break_on_group);
        assert_eq!((setup.timescale_start.as_deref(), setup.timescale_finish.as_deref()), (Some("PS"), Some("PF")));
        assert!(setup.margins.is_none());
        // Written back and read again, the sections, options and margins stay.
        let again = format!("(0||(view_name|L|view_type|VP_ACT)({}))", write(&setup));
        let (back, notes) = read(&parse(&again).unwrap(), false).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.header_band, setup.header_band);
        assert_eq!(back.footer_band, setup.footer_band);
        assert_eq!((back.grid_lines, back.all_columns, back.break_on_group), (false, true, false));
    }

    #[test]
    fn revision_box_picture_and_include_on_round_trip() {
        let band = Band {
            include_on: IncludeOn::LastPage,
            height_in: 1.25,
            dividers: false,
            sections: vec![
                Section { width: 300, content: SectionContent::RevisionBox { title: "REVISIONS (A|B)".into(), rows: vec![Revision { date: "16-Jul-26".into(), revision: "Rev 1: baseline".into(), checked: "FA".into(), approved: "GIP".into() }] } },
                Section { width: 100, content: SectionContent::Picture { path: "D:\\Logos\\gip.jpg".into(), resize: true } },
                Section { width: 194, content: SectionContent::NetworkLegend },
            ],
        };
        let setup = PageSetup { footer_band: Some(band.clone()), margins: Some(Margins { top: 20., bottom: 15., left: 10., right: 10., header: 20., footer: 15. }), ..PageSetup::default() };
        let text = format!("(0||(view_name|L|view_type|VP_ACT)({}))", write(&setup));
        let (back, notes) = read(&parse(&text).unwrap(), false).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.footer_band, Some(band));
        let m = back.margins.unwrap();
        assert!((m.top - 20.).abs() < 0.05 && (m.bottom - 15.).abs() < 0.05 && (m.left - 10.).abs() < 0.05);
        assert_eq!(unescape(&escape("a|b(c)\\d\u{e9}\n")), "a|b(c)\\d\u{e9}\n");
        // Plain fields keep characters beyond Latin-1 and a typed "&#65;" (review 14).
        for text in ["Rev 2 \u{2014} issued", "D:\\\u{41f}\u{440}\u{43e}\u{435}\u{43a}\u{442}\\logo.jpg", "&#65; & &amp;"] {
            assert_eq!(unescape_plain(&escape_plain(text)), text);
        }
    }

    #[test]
    fn a_layout_without_page_settings_reads_none() {
        let roots = parse("(0||(view_name|L|view_type|VP_ACT)((0||TaskColumns()())))").unwrap();
        assert!(read(&roots, false).is_none());
    }
}
