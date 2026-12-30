//! Page settings shared by the renderer and saved layouts.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A4,
    A3,
    Letter,
    Legal,
    Tabloid,
}
impl Paper {
    pub const ALL: [Paper; 5] = [Paper::A4, Paper::A3, Paper::Letter, Paper::Legal, Paper::Tabloid];
    pub fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::Letter => "Letter",
            Self::Legal => "Legal",
            Self::Tabloid => "Tabloid",
        }
    }
    /// Portrait width and height in points.
    pub fn size_pt(self) -> (f32, f32) {
        match self {
            Self::A4 => (595.28, 841.89),
            Self::A3 => (841.89, 1190.55),
            Self::Letter => (612., 792.),
            Self::Legal => (612., 1008.),
            Self::Tabloid => (792., 1224.),
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    DownThenOver,
    OverThenDown,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Scale to this percent of the sheet (10 to 400).
    Percent(u16),
    /// Shrink to fit this many pages wide and tall; never enlarges past 100%.
    Pages { wide: u16, tall: u16 },
    /// The standard "Fit timescale to page(s) wide" (Page tab; the standard help: "compress spacing and set the number of pages
    /// wide"): the table prints at its normal size and the timescale is spaced so table and chart fill this many pages
    /// across. The standard behaviour keeps it as use_fit_to 1 with fit_to_page (printlane,; unverified until the Page Setup capture).
    Timescale { wide: u16 },
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    TableAndChart,
    TableOnly,
    ChartOnly,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PageSetup {
    pub paper: Paper,
    pub landscape: bool,
    /// Margin on all four sides, in millimetres (5 to 50).
    pub margin_mm: f32,
    pub fit: Fit,
    pub order: Order,
    pub part: Part,
    /// Header and footer text; {project}, {page}, {pages} and {date} are replaced.
    pub header: String,
    pub footer: String,
    /// The standard Options tab Timescale Start and Timescale Finish: YYYY-MM-DD or one of the standard relative dates (PS, PF, DD,
    /// CD, CW, CM). Omitted: the earliest start and the latest finish of the activities printed (printlane,).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timescale_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timescale_finish: Option<String>,
    /// The standard Margins tab: each side and the header's and footer's distance from the paper's edge. Omitted: `margin_mm`
    /// on every side, the header and footer inside it (printlane batch 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margins: Option<Margins>,
    /// The standard Header and Footer tabs: Divide into section(s), Include on, Height, Define Header (each section's
    /// content) and Show Section Divider Lines. Omitted: the one-line `header` / `footer` text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_band: Option<Band>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_band: Option<Band>,
    /// The printed code and field columns stand after this column (tender items beside the activity's name). Omitted: last, as on
    /// the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields_after: Option<crate::layouts::ActivityColumn>,
    /// The standard Options tab, Print: Grid Lines (on) and All Columns (on); Page Settings: Break Page Every Group (off).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub grid_lines: bool,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub all_columns: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub break_on_group: bool,
    /// The colour behind the column titles and the timescale, #RRGGBB. Omitted: white, as the reference prints them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_color: Option<String>,
}
fn yes() -> bool {
    true
}
fn is_yes(value: &bool) -> bool {
    *value
}

/// The standard Margins tab, in millimetres: Top and Bottom to the printed layout (header and footer not included), Header
/// and Footer to the header's and footer's outer edge.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Margins {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub header: f32,
    pub footer: f32,
}
impl Margins {
    /// One margin on every side, the header and footer at it.
    pub fn even(mm: f32) -> Self {
        Self { top: mm, bottom: mm, left: mm, right: mm, header: mm, footer: mm }
    }
}

/// Which pages a header or footer prints on (the standard Include on: First Page, Last Page, All Pages, No Pages).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IncludeOn {
    #[default]
    AllPages,
    FirstPage,
    LastPage,
    NoPages,
}
impl IncludeOn {
    pub const ALL: [IncludeOn; 4] = [Self::AllPages, Self::FirstPage, Self::LastPage, Self::NoPages];
    pub fn label(self) -> &'static str {
        match self {
            Self::AllPages => "All Pages",
            Self::FirstPage => "First Page",
            Self::LastPage => "Last Page",
            Self::NoPages => "No Pages",
        }
    }
    /// The standard word in its layout text (all_pages is in the standard built-in layouts; the others unverified until a capture).
    pub fn compat(self) -> &'static str {
        match self {
            Self::AllPages => "all_pages",
            Self::FirstPage => "first_page",
            Self::LastPage => "last_page",
            Self::NoPages => "no_pages",
        }
    }
    pub fn from_compat(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.compat().eq_ignore_ascii_case(word.trim()))
    }
    /// Whether page `page` (1-based) of `pages` carries the band.
    pub fn prints_on(self, page: usize, pages: usize) -> bool {
        match self {
            Self::AllPages => true,
            Self::FirstPage => page == 1,
            Self::LastPage => page == pages,
            Self::NoPages => false,
        }
    }
}

/// A header or footer of the standard Page Setup.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Band {
    pub include_on: IncludeOn,
    /// Height in inches (the standard Height box; its built-in layouts use 0.25 and 0.5, at most 2.75).
    pub height_in: f32,
    /// Show Section Divider Lines.
    pub dividers: bool,
    /// One to five sections, left to right.
    pub sections: Vec<Section>,
}
impl Default for Band {
    fn default() -> Self {
        Self { include_on: IncludeOn::AllPages, height_in: 0.5, dividers: true, sections: vec![Section::default()] }
    }
}
/// One section of a header or footer: its share of the band's width and what it shows.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// The standard section width; sections share the band's width in proportion (the standard three-section bands keep 194 each).
    pub width: u16,
    pub content: SectionContent,
}
impl Default for Section {
    fn default() -> Self {
        Self { width: 194, content: SectionContent::None }
    }
}
/// What a header or footer section shows (the standard Define Header / Define Footer subject areas).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SectionContent {
    None,
    /// Text/Logo: The standard HTML text, with the standard fields in square brackets ([project_name], [page_number],...).
    Text { html: String },
    /// Gantt Chart Legend: the bars the layout shows.
    GanttLegend,
    /// Activity Network Legend.
    NetworkLegend,
    /// Revision Box: a title over a table of Date, Revision, Checked and Approved.
    RevisionBox { title: String, rows: Vec<Revision> },
    /// Picture: an image file, resized to fit the section when `resize` (Resize Picture to Fit the Section).
    Picture { path: String, resize: bool },
}
impl SectionContent {
    /// The subject areas in the standard order, with their names.
    pub const NAMES: [&'static str; 6] = ["None", "Gantt Chart Legend", "Activity Network Legend", "Text/Logo", "Revision Box", "Picture"];
    pub fn name(&self) -> &'static str {
        match self {
            Self::None => Self::NAMES[0],
            Self::GanttLegend => Self::NAMES[1],
            Self::NetworkLegend => Self::NAMES[2],
            Self::Text { .. } => Self::NAMES[3],
            Self::RevisionBox { .. } => Self::NAMES[4],
            Self::Picture { .. } => Self::NAMES[5],
        }
    }
    /// A fresh section of the named subject area.
    pub fn named(name: &str) -> Self {
        match name {
            "Gantt Chart Legend" => Self::GanttLegend,
            "Activity Network Legend" => Self::NetworkLegend,
            "Text/Logo" => Self::Text { html: String::new() },
            "Revision Box" => Self::RevisionBox { title: "REVISIONS".into(), rows: Vec::new() },
            "Picture" => Self::Picture { path: String::new(), resize: true },
            _ => Self::None,
        }
    }
}
/// One row of a Revision Box.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Revision {
    pub date: String,
    pub revision: String,
    pub checked: String,
    pub approved: String,
}

/// The longest Text/Logo HTML a section keeps, and the most revision rows.
pub const MAX_SECTION_HTML: usize = 16_000;
pub const MAX_REVISIONS: usize = 50;
pub const MAX_SECTIONS: usize = 5;

/// One paragraph of a Text/Logo section: The standard behaviour keeps HTML from its editor; SAM prints its paragraphs.
#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub align: Align,
    /// Text size in points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub text: String,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}
impl Align {
    pub const ALL: [Align; 3] = [Self::Left, Self::Center, Self::Right];
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
    fn html(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}
/// HTML font size 1 to 7 in points (8, 10, 12, 14, 18, 24, 36), as the standard editor writes FONT size.
fn html_size(n: i32) -> f32 {
    match n.clamp(1, 7) {
        1 => 8.,
        2 => 10.,
        3 => 12.,
        4 => 14.,
        5 => 18.,
        6 => 24.,
        _ => 36.,
    }
}
fn size_number(pt: f32) -> i32 {
    [8., 10., 12., 14., 18., 24., 36.].iter().position(|s| pt <= *s + 1.).map_or(7, |i| i as i32 + 1)
}
fn entity(name: &str) -> Option<char> {
    Some(match name.to_ascii_lowercase().as_str() {
        "nbsp" => ' ',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        n if n.starts_with("#x") => char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?,
        n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?,
        _ => return None,
    })
}
/// An attribute of a tag, case-insensitive, quotes optional (the standard editor writes align=center and face=Arial).
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|i| i + from) {
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric();
        let rest = tag[at + name.len()..].trim_start();
        if before_ok && rest.starts_with('=') {
            let value = rest[1..].trim_start();
            let (quote, body) = match value.chars().next() {
                Some(q @ ('"' | '\'')) => (Some(q), &value[1..]),
                _ => (None, value),
            };
            let end = match quote {
                Some(q) => body.find(q).unwrap_or(body.len()),
                None => body.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(body.len()),
            };
            return Some(body[..end].to_owned());
        }
        from = at + name.len();
    }
    None
}
/// The paragraphs of the standard Text/Logo HTML: P and DIV start paragraphs, BR breaks a line; FONT size and style
/// font-size set the size, B / STRONG bold, I / EM italic; other tags are read for their text only.
pub fn paragraphs(html: &str) -> Vec<Paragraph> {
    let mut out: Vec<Paragraph> = Vec::new();
    let base = Paragraph { align: Align::Left, size: 8., bold: false, italic: false, text: String::new() };
    let mut current = base.clone();
    let (mut sizes, mut bold, mut italic): (Vec<f32>, usize, usize) = (Vec::new(), 0, 0);
    let mut skip = 0usize;
    let flush = |current: &mut Paragraph, out: &mut Vec<Paragraph>, keep_empty: bool| {
        let text = current.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() || keep_empty {
            out.push(Paragraph { text, ..current.clone() });
        }
        current.text.clear();
    };
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('<') {
            let Some(end) = after.find('>') else { break };
            let tag = &after[..end];
            rest = &after[end + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
            match (name.as_str(), closing) {
                ("head" | "style" | "script" | "title", false) => skip += 1,
                ("head" | "style" | "script" | "title", true) => skip = skip.saturating_sub(1),
                ("p" | "div", false) => {
                    flush(&mut current, &mut out, false);
                    current.align = match attribute(tag, "align").map(|a| a.to_ascii_lowercase()).as_deref() {
                        Some("center") => Align::Center,
                        Some("right") => Align::Right,
                        _ => Align::Left,
                    };
                }
                ("p" | "div", true) => flush(&mut current, &mut out, false),
                ("br", _) => flush(&mut current, &mut out, true),
                ("font" | "span", false) => {
                    let size = attribute(tag, "size")
.and_then(|s| s.trim().parse::<i32>().ok())
.map(html_size)
.or_else(|| {
                            let style = attribute(tag, "style")?.to_ascii_lowercase();
                            let at = style.find("font-size")?;
                            let value: String = style[at + 9..].trim_start_matches([':', ' ']).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                            value.parse::<f32>().ok().filter(|v| (4. ..=96.).contains(v))
                        });
                    sizes.push(size.unwrap_or(*sizes.last().unwrap_or(&base.size)));
                    current.size = *sizes.last().unwrap_or(&base.size);
                }
                ("font" | "span", true) => {
                    sizes.pop();
                    if current.text.trim().is_empty() {
                        current.size = *sizes.last().unwrap_or(&base.size);
                    }
                }
                ("b" | "strong", false) => {
                    bold += 1;
                    current.bold = true;
                }
                ("b" | "strong", true) => bold = bold.saturating_sub(1),
                ("i" | "em", false) => {
                    italic += 1;
                    current.italic = true;
                }
                ("i" | "em", true) => italic = italic.saturating_sub(1),
                _ => {}
            }
            if current.text.trim().is_empty() {
                current.bold = bold > 0;
                current.italic = italic > 0;
            }
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        if skip == 0 {
            let mut text = &rest[..end];
            while let Some(amp) = text.find('&') {
                current.text.push_str(&text[..amp]);
                let tail = &text[amp + 1..];
                match tail.find(';').filter(|i| *i <= 8).and_then(|i| entity(&tail[..i]).map(|c| (c, i))) {
                    Some((c, i)) => {
                        current.text.push(c);
                        text = &tail[i + 1..];
                    }
                    None => {
                        current.text.push('&');
                        text = tail;
                    }
                }
            }
            current.text.push_str(text);
        }
        rest = &rest[end..];
    }
    flush(&mut current, &mut out, false);
    while out.last().is_some_and(|p| p.text.is_empty()) {
        out.pop();
    }
    out
}
/// Text/Logo HTML in the form the standard editor writes, for paragraphs SAM edits.
pub fn html_of(paragraphs: &[Paragraph]) -> String {
    let mut body = String::new();
    for p in paragraphs {
        let text = p.text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut inner = format!("<FONT face=Arial size={}>{text}</FONT>", size_number(p.size));
        if p.italic {
            inner = format!("<EM>{inner}</EM>");
        }
        if p.bold {
            inner = format!("<STRONG>{inner}</STRONG>");
        }
        body.push_str(&format!("<P align={}>{inner}</P>", p.align.html()));
    }
    format!("<HTML><BODY>{body}</BODY></HTML>")
}

/// The standard fields a Text/Logo section can hold, with SAM's names for them.
/// Project Start, Project Finish and Program are SAM's own: contracts ask for them on the sheet (28 Dec 2026).
pub const TEXT_FIELDS: [(&str, &str); 13] = [
    ("project_name", "Project Name"),
    ("project_id", "Project ID"),
    ("layout_name", "Layout Name"),
    ("filter_list", "Filter List"),
    ("data_date", "Data Date"),
    ("project_start", "Project Start"),
    ("project_finish", "Project Finish"),
    ("program", "Program and Version"),
    ("date", "Date"),
    ("time", "Time"),
    ("page_number", "Page Number"),
    ("total_pages", "Total Pages"),
    ("caption", "Caption"),
];

fn check_band(name: &str, band: &Band) -> Result<(), String> {
    if !(0.1..=2.75).contains(&band.height_in) {
        return Err(format!("The {name} height is 0.1 to 2.75 inches."));
    }
    if band.sections.is_empty() || band.sections.len() > MAX_SECTIONS {
        return Err(format!("The {name} is divided into 1 to {MAX_SECTIONS} sections."));
    }
    for section in &band.sections {
        if section.width == 0 {
            return Err(format!("A {name} section has no width."));
        }
        let short = |what: &str, text: &str, max: usize| -> Result<(), String> {
            if text.chars().count() > max || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
                return Err(format!("The {name}'s {what} is longer than {max} characters or holds a control character."));
            }
            Ok(())
        };
        match &section.content {
            SectionContent::Text { html } => short("text", html, MAX_SECTION_HTML)?,
            SectionContent::RevisionBox { title, rows } => {
                short("revision box title", title, 200)?;
                if rows.len() > MAX_REVISIONS {
                    return Err(format!("A revision box keeps at most {MAX_REVISIONS} rows."));
                }
                for r in rows {
                    for v in [&r.date, &r.revision, &r.checked, &r.approved] {
                        short("revision box", v, 200)?;
                    }
                }
            }
            SectionContent::Picture { path, .. } => short("picture file", path, 1024)?,
            _ => {}
        }
    }
    Ok(())
}
/// A validated page setup never holds a NaN margin (`validate` refuses one), so equality is total; layouts that
/// keep a page setup compare as whole values.
impl Eq for PageSetup {}
impl Default for PageSetup {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            landscape: true,
            margin_mm: 12.7,
            // The standard built-in layouts print with Fit timescale to 1 page wide (use_fit_to 1, fit_to_page 1).
            fit: Fit::Timescale { wide: 1 },
            order: Order::DownThenOver,
            part: Part::TableAndChart,
            header: "{project}".into(),
            footer: "Page {page} of {pages}".into(),
            timescale_start: None,
            timescale_finish: None,
            margins: None,
            header_band: None,
            footer_band: None,
            grid_lines: true,
            all_columns: true,
            break_on_group: false,
            heading_color: None,
            fields_after: None,
        }
    }
}
const TOKENS: [&str; 4] = ["project", "page", "pages", "date"];
fn day(text: &str) -> Option<chrono::NaiveDate> {
    (text.len() == 10 && text.is_ascii()).then(|| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()).flatten()
}
/// A Page Setup timescale date: a written date or one of the time scale's relative dates.
pub fn timescale_text_ok(text: &str) -> bool {
    day(text).is_some() || crate::layouts::TIMESCALE_TOKENS.iter().any(|(token, _)| *token == text)
}
fn check_text(name: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > 200 {
        return Err(format!("The {name} is longer than 200 characters."));
    }
    if text.chars().any(char::is_control) {
        return Err(format!("The {name} holds a control character."));
    }
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after.find('}').ok_or_else(|| format!("The {name} has a '{{' with no closing '}}'."))?;
        if !TOKENS.contains(&&after[..close]) {
            return Err(format!(
                "The {name} has an unknown field {{{}}}. SAM offers {{project}}, {{page}}, {{pages}} and {{date}}.",
                &after[..close]
));
        }
        rest = &after[close + 1..];
    }
    Ok(())
}
impl PageSetup {
    pub fn validate(&self) -> Result<(), String> {
        if !(5. ..=50.).contains(&self.margin_mm) {
            return Err("Margins are 5 to 50 millimetres.".into());
        }
        match self.fit {
            Fit::Percent(p) if !(10..=400).contains(&p) => return Err("Scale is 10% to 400%.".into()),
            Fit::Pages { wide, tall } if !(1..=50).contains(&wide) || !(1..=50).contains(&tall) => {
                return Err("Fit to pages takes 1 to 50 pages wide and 1 to 50 tall.".into())
            }
            Fit::Timescale { wide } if !(1..=50).contains(&wide) => {
                return Err("Fit timescale takes 1 to 50 pages wide.".into())
            }
            _ => {}
        }
        for (name, value) in [("Timescale Start", &self.timescale_start), ("Timescale Finish", &self.timescale_finish)] {
            if let Some(v) = value
                && !timescale_text_ok(v)
            {
                return Err(format!("The {name} must be written YYYY-MM-DD and be a real date, or be PS, PF, DD, CD, CW or CM ({v:?} is not)."));
            }
        }
        if let (Some(a), Some(b)) = (self.timescale_start.as_deref().and_then(day), self.timescale_finish.as_deref().and_then(day))
            && b < a
        {
            return Err("The Timescale Finish must not be before the Timescale Start.".into());
        }
        if let Some(m) = &self.margins {
            for (side, mm) in [("top", m.top), ("bottom", m.bottom), ("left", m.left), ("right", m.right), ("header", m.header), ("footer", m.footer)] {
                if !(0. ..=100.).contains(&mm) {
                    return Err(format!("The {side} margin is 0 to 100 millimetres."));
                }
            }
            // The standard Margins tab: the header margin cannot exceed the top margin, the footer margin the bottom.
            if m.header > m.top || m.footer > m.bottom {
                return Err("The header margin cannot exceed the top margin, nor the footer margin the bottom margin.".into());
            }
        }
        for (name, band) in [("header", &self.header_band), ("footer", &self.footer_band)] {
            if let Some(band) = band {
                check_band(name, band)?;
            }
        }
        check_text("header", &self.header)?;
        check_text("footer", &self.footer)
    }
    /// The page setup an Activities layout without its own prints with: The standard built-in layouts' header (project
    /// name, layout name, date and time) and footer (Gantt Chart Legend, Page n of N, the filters), each three
    /// sections of 0.5 inch (VP_ACT-Classic-Schedule-Layout's PageSetup text, run5 seed; the standard own footer line left
    /// out), on SAM's default paper and fit.
    pub fn compat_default() -> Self {
        let text = |align: Align, text: &str| Section {
            width: 194,
            content: SectionContent::Text { html: html_of(&[Paragraph { align, size: 8., bold: false, italic: false, text: text.into() }]) },
        };
        Self {
            header_band: Some(Band {
                include_on: IncludeOn::AllPages,
                height_in: 0.5,
                dividers: true,
                sections: vec![text(Align::Left, "[project_name]"), text(Align::Center, "[layout_name]"), text(Align::Right, "[date] [time]")],
            }),
            footer_band: Some(Band {
                include_on: IncludeOn::AllPages,
                height_in: 0.5,
                dividers: true,
                sections: vec![Section { width: 194, content: SectionContent::GanttLegend }, text(Align::Center, "Page [page_number] of [total_pages]"), text(Align::Right, "[filter_list]")],
            }),
..Self::default()
        }
    }
    /// The page's margins in millimetres: The standard when set, else SAM's one margin on every side.
    pub fn margins_mm(&self) -> Margins {
        self.margins.unwrap_or_else(|| Margins::even(self.margin_mm))
    }
    /// Page size in points after orientation.
    pub fn page_pt(&self) -> (f32, f32) {
        let (w, h) = self.paper.size_pt();
        if self.landscape { (h, w) } else { (w, h) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 22.12 release's built-in footer text (Classic Schedule Layout) and a title block as the standard editor writes it.
    #[test]
    fn text_logo_html_reads_into_paragraphs() {
        let footer = "<HTML><HEAD><BASE href=\"file://C:/Temp/\"></HEAD>\r\n<BODY bgColor=#ffffff>\r\n<P align=left><FONT face=Arial size=1>[filter_list]</FONT></P>\r\n<P align=right><FONT face=Arial size=1>&copy; the standard behaviour<BR></FONT></P></BODY></HTML>";
        let p = paragraphs(footer);
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!((p[0].align, p[0].text.as_str(), p[0].size), (Align::Left, "[filter_list]", 8.));
        assert_eq!((p[1].align, p[1].text.as_str()), (Align::Right, "\u{a9} the standard behaviour"));
        let title = "<P align=center><STRONG><FONT size=4>Riverside Footbridge</FONT></STRONG></P><P align=center><FONT size=2>Deck &amp; Ramps</FONT></P>";
        let p = paragraphs(title);
        assert_eq!((p[0].align, p[0].bold, p[0].size, p[0].text.as_str()), (Align::Center, true, 14., "Riverside Footbridge"));
        assert_eq!((p[1].bold, p[1].size, p[1].text.as_str()), (false, 10., "Deck & Ramps"));
        // SAM's own HTML reads back the same.
        assert_eq!(paragraphs(&html_of(&p)), p);
        assert!(paragraphs("<span style=\"font-size: 20pt\">Big</span>")[0].size == 20.);
    }

    #[test]
    fn bands_and_margins_are_checked_in_words() {
        let mut s = PageSetup { header_band: Some(Band::default()), ..PageSetup::default() };
        assert!(s.validate().is_ok());
        s.header_band.as_mut().unwrap().sections = vec![Section::default(); 6];
        assert!(s.validate().unwrap_err().contains("1 to 5 sections"));
        s.header_band = Some(Band { height_in: 4., ..Band::default() });
        assert!(s.validate().unwrap_err().contains("height"));
        s.header_band = None;
        s.margins = Some(Margins { header: 20., ..Margins::even(10.) });
        assert!(s.validate().unwrap_err().contains("header margin"));
        s.margins = Some(Margins::even(10.));
        assert!(s.validate().is_ok());
        assert_eq!(s.margins_mm().left, 10.);
        assert_eq!(PageSetup::default().margins_mm(), Margins::even(12.7));
    }

    #[test]
    fn compat_default_has_reference_header_and_footer_sections() {
        let compat = PageSetup::compat_default();
        assert!(compat.validate().is_ok());
        let header = compat.header_band.as_ref().unwrap();
        assert_eq!(header.sections.len(), 3);
        let texts: Vec<String> = header.sections.iter().filter_map(|s| match &s.content { SectionContent::Text { html } => Some(paragraphs(html)[0].text.clone()), _ => None }).collect();
        assert_eq!(texts, ["[project_name]", "[layout_name]", "[date] [time]"]);
        assert_eq!(compat.footer_band.as_ref().unwrap().sections[0].content, SectionContent::GanttLegend);
        // SAM's plain default keeps no sections, so saved setups read and write as before.
        assert!(PageSetup::default().header_band.is_none());
    }

    #[test]
    fn include_on_picks_its_pages() {
        assert!(IncludeOn::AllPages.prints_on(3, 5));
        assert!(IncludeOn::FirstPage.prints_on(1, 5) && !IncludeOn::FirstPage.prints_on(2, 5));
        assert!(IncludeOn::LastPage.prints_on(5, 5) && !IncludeOn::LastPage.prints_on(4, 5));
        assert!(!IncludeOn::NoPages.prints_on(1, 1));
        assert_eq!(IncludeOn::from_compat("all_pages"), Some(IncludeOn::AllPages));
    }

    /// A page setup saved before batch 3 reads unchanged and writes the same JSON (new fields are left out at their
    /// defaults).
    #[test]
    fn older_page_setups_read_and_write_unchanged() {
        let old = serde_json::json!({"paper": "Letter", "landscape": true, "margin_mm": 12.5, "fit": {"Percent": 100}, "order": "DownThenOver", "part": "TableAndChart", "header": "{project}", "footer": "Page {page} of {pages}"});
        let read: PageSetup = serde_json::from_value(old.clone()).unwrap();
        assert!(read.grid_lines && read.all_columns && !read.break_on_group && read.header_band.is_none());
        assert_eq!(serde_json::to_value(&read).unwrap(), old);
    }
}
