//! Project website output (INTERFACE-024): Tools > Publish > Project Website. Builds a small
//! static website from the open project: a home page, the Activities table (the selected layout),
//! each chosen saved report (INTERFACE-020) and the issues log, as plain HTML and one stylesheet.
//! Every table is drawn from the `ReportSheet` the PDF and CSV already share, so the website, the
//! PDF and the CSV show the same rows. The output has no scripts and no external references.
//! Reads inputs and ordinary CPM only; it writes only the files in the chosen new folder. SAM's own
//! specification from the database 22.12 help: The standard Publish Project Website
//! wizard offers more sections (resources, WBS pages, notebook topics, spreadsheets) than SAM's
//! first part; no parity claim.
use crate::{write_new, Result, Session};
use crate::{sheet_from, ReportSheet, SheetRow};
use sam_domain::layouts::ActivityLayout;
use sam_domain::project_issues::{self, ProjectIssue};
use sam_domain::reports::ReportDefinition;
use sam_lang::{told, tr, trs};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_TITLE_BYTES: usize = 120;
pub const MAX_DESCRIPTION_BYTES: usize = 500;
/// A website over this many bytes is refused rather than written.
pub const MAX_WEBSITE_BYTES: usize = 64 * 1024 * 1024;
const SCHEMA: &str = "sam_project_website_v1";

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WebsiteOptions {
    /// The home page heading and the browser title.
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Include the Activities page (the project's selected layout).
    #[serde(default = "yes")]
    pub activities: bool,
    /// Saved report names to publish; absent publishes every saved report, empty publishes none.
    #[serde(default)]
    pub reports: Option<Vec<String>>,
    /// Include the issues log.
    #[serde(default = "yes")]
    pub issues: bool,
    /// UI-07: include the WBS page (each element, its parent and its activity count).
    #[serde(default)]
    pub wbs: bool,
    /// UI-07: include the Work Products & Documents page (details and assignments; locations are never published).
    #[serde(default)]
    pub documents: bool,
    /// UI-07 Web Site Display Properties: the colours of the pages.
    #[serde(default)]
    pub display: SiteDisplay,
    /// UI-07 Graphics tab, Select Activity Layouts to Publish (gap audit item 12): saved activity layouts, each
    /// published as its own table page. Empty (the default, never written) publishes none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layouts: Vec<String>,
    /// UI-07 Graphics tab, Select Tracking Layouts to Publish: saved Tracking layouts, each its own table page
    /// from the stored summary (CONTROLS-007).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracking_layouts: Vec<String>,
}

/// The website's colours. `scheme` names the built-in scheme
/// the colours started from; any colour may then be changed. Colours are `#rrggbb`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SiteDisplay {
    pub scheme: String,
    /// Banner background and navigation link colour.
    pub banner: String,
    /// Navigation bar background.
    pub navigation: String,
    /// Table heading background.
    pub table_heading: String,
}

/// SAM's built-in schemes: (name, banner, navigation, table heading). The first is the default.
pub const SCHEMES: [(&str, &str, &str, &str); 4] = [
    ("Standard", "#1f3b5c", "#e8edf3", "#dde5ee"),
    ("Slate", "#3a3f44", "#e9eaeb", "#dcdee0"),
    ("Forest", "#24543a", "#e6efe9", "#d6e6dc"),
    ("High contrast", "#000000", "#ffffff", "#e0e0e0"),
];

impl Default for SiteDisplay {
    fn default() -> Self {
        Self::scheme(SCHEMES[0].0).unwrap_or_else(|| Self { scheme: String::new(), banner: String::new(), navigation: String::new(), table_heading: String::new() })
    }
}

impl SiteDisplay {
    /// The colours of a built-in scheme by name.
    pub fn scheme(name: &str) -> Option<Self> {
        SCHEMES.iter().find(|(n, ..)| *n == name).map(|(n, b, nav, th)| Self {
            scheme: (*n).into(), banner: (*b).into(), navigation: (*nav).into(), table_heading: (*th).into(),
        })
    }
    pub fn validate(&self) -> Result<()> {
        if self.scheme.len() > 64 || self.scheme.chars().any(char::is_control) {
            return Err("The display scheme name is at most 64 bytes without control characters.".into());
        }
        for (label, colour) in [("Banner", &self.banner), ("Navigation", &self.navigation), ("Table heading", &self.table_heading)] {
            let b = colour.as_bytes();
            if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
                return Err(format!("{label} colour must be #rrggbb."));
            }
        }
        Ok(())
    }
    /// The stylesheet with these colours; the default scheme gives the original stylesheet byte for byte.
    fn style(&self) -> String {
        STYLE.replace("#1f3b5c", &self.banner).replace("#e8edf3", &self.navigation).replace("#dde5ee", &self.table_heading)
    }
}

impl WebsiteOptions {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: String::new(),
            activities: true,
            reports: None,
            issues: true,
            wbs: false,
            documents: false,
            display: SiteDisplay::default(),
            layouts: Vec::new(),
            tracking_layouts: Vec::new(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        self.display.validate()?;
        if self.title.trim().is_empty() || self.title.trim() != self.title {
            return Err("A website needs a title without outer whitespace.".into());
        }
        if self.title.len() > MAX_TITLE_BYTES || self.title.chars().any(char::is_control) {
            return Err(format!("The title is at most {MAX_TITLE_BYTES} bytes without control characters."));
        }
        if self.description.len() > MAX_DESCRIPTION_BYTES || self.description.chars().any(|c| c.is_control() && c != '\n') {
            return Err(format!("The description is at most {MAX_DESCRIPTION_BYTES} bytes without control characters."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct WebsiteFile {
    /// Relative path inside the website folder, forward slashes.
    pub path: String,
    pub html: String,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Website {
    pub schema: &'static str,
    pub title: String,
    pub project_name: String,
    pub data_date: String,
    /// The pages in menu order: (file, label).
    pub pages: Vec<(String, String)>,
    pub files: Vec<WebsiteFile>,
    pub notices: Vec<String>,
}
impl Website {
    pub fn bytes(&self) -> usize {
        self.files.iter().map(|f| f.html.len()).sum()
    }
}

/// Text made safe for HTML element content and quoted attributes.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}
fn paragraphs(text: &str) -> String {
    text.split('\n').filter(|l| !l.trim().is_empty()).map(|l| format!("<p>{}</p>\n", escape(l))).collect()
}
const STYLE: &str = "body{font-family:Segoe UI,Arial,sans-serif;margin:0;color:#1d2733;background:#fff}\
header{background:#1f3b5c;color:#fff;padding:12px 20px}header h1{margin:0;font-size:20px}\
nav{background:#e8edf3;padding:8px 20px}nav a{margin-inline-end:16px;color:#1f3b5c;text-decoration:none}nav a.here{font-weight:bold;text-decoration:underline}\
main{padding:16px 20px}table{border-collapse:collapse;font-size:13px}th,td{border:1px solid #c5ced8;padding:3px 8px;text-align:start}\
th{background:#dde5ee}tr.group th,tr.group td{background:#eef2f7;font-weight:bold}.note{color:#6b4e00}.meta{color:#52606d}\n";

fn page(title: &str, site: &str, here: &str, pages: &[(String, String)], body: &str) -> String {
    let mut nav = String::new();
    for (file, label) in pages {
        let class = if file == here { " class=\"here\"" } else { "" };
        nav.push_str(&format!("<a href=\"{}\"{class}>{}</a>", escape(file), escape(label)));
    }
    format!(
        "<!DOCTYPE html>\n<html {lang}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{t} - {s}</title>\n<link rel=\"stylesheet\" href=\"style.css\">\n</head>\n<body>\n<header><h1>{s}</h1></header>\n<nav>{nav}</nav>\n<main>\n<h2>{t}</h2>\n{body}</main>\n</body>\n</html>\n",
        lang = sam_lang::html_language(),
        t = escape(title),
        s = escape(site),
)
}

/// The start of a table with SAM's headings.
fn head(headings: &[&str]) -> String {
    let cells: String = headings.iter().map(|h| format!("<th>{}</th>", escape(tr(h)))).collect();
    format!("<table>\n<thead><tr>{cells}</tr></thead>\n<tbody>\n")
}

/// A Tracking layout's table (UI-07): its period and data date, whether the stored summary is current, its notes,
/// then the rows indented by depth.
fn tracking_html(report: &crate::tracking::TrackingReport) -> String {
    let mut out = String::new();
    let mut meta = vec![trs(format!("Period: {}", tr(&report.period)))];
    if let Some(d) = &report.data_date {
        meta.push(trs(format!("Data Date: {d}")));
    }
    out.push_str(&format!("<p class=\"meta\">{}</p>\n", escape(&meta.join(" | "))));
    if !report.current {
        out.push_str(&format!("<p class=\"note\">{}</p>\n", escape(tr("The stored summary is not current; Summarize the project to refresh it."))));
    }
    for n in report.stale_reasons.iter().chain(&report.notes) {
        out.push_str(&format!("<p class=\"note\">{}</p>\n", escape(&told(n))));
    }
    out.push_str(&format!("<table>\n<thead><tr><th>{}</th><th>{}</th>", escape(tr("ID")), escape(tr("Name"))));
    for h in &report.columns {
        out.push_str(&format!("<th>{}</th>", escape(tr(h))));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in &report.rows {
        out.push_str(&format!("<tr><td>{}</td><td>{}{}</td>", escape(&row.id), "&nbsp;&nbsp;".repeat(usize::from(row.depth)), escape(&row.name)));
        for c in &row.cells {
            out.push_str(&format!("<td>{}</td>", escape(&sam_lang::stored(c))));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

/// The sheet as an HTML table with its title block, group headings and notices.
pub fn sheet_html(sheet: &ReportSheet) -> String {
    let mut out = String::new();
    out.push_str(&paragraphs(&sheet.description));
    let mut meta = vec![trs(format!("Project: {}", sheet.project_name))];
    if let Some(d) = &sheet.data_date {
        meta.push(trs(format!("Data Date: {d}")));
    }
    meta.push(trs(format!("{} of {} activities", sheet.activity_count, sheet.total_activity_count)));
    out.push_str(&format!("<p class=\"meta\">{}</p>\n", escape(&meta.join(" | "))));
    for n in &sheet.notices {
        out.push_str(&format!("<p class=\"note\">{}</p>\n", escape(&told(n))));
    }
    out.push_str("<table>\n<thead><tr>");
    for h in &sheet.headings {
        out.push_str(&format!("<th>{}</th>", escape(tr(h))));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in &sheet.rows {
        match row {
            SheetRow::Activity { cells, .. } => {
                out.push_str("<tr>");
                for c in cells {
                    out.push_str(&format!("<td>{}</td>", escape(&sam_lang::stored(c))));
                }
                out.push_str("</tr>\n");
            }
            SheetRow::Group { level, label, count, cells } => {
                out.push_str("<tr class=\"group\">");
                for (i, c) in cells.iter().enumerate() {
                    if i == 0 {
                        out.push_str(&format!(
                            "<th style=\"padding-inline-start:{}px\">{} ({count})</th>",
                            8 + 16 * level,
                            escape(label)
));
                    } else {
                        out.push_str(&format!("<td>{}</td>", escape(&sam_lang::stored(c))));
                    }
                }
                if cells.is_empty() {
                    out.push_str(&format!("<th>{} ({count})</th>", escape(label)));
                }
                out.push_str("</tr>\n");
            }
        }
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

fn issues_html(issues: &[ProjectIssue]) -> String {
    if issues.is_empty() {
        return format!("<p>{}</p>\n", escape(tr("The project has no issues.")));
    }
    let mut out = head(&["ID", "Title", "Status", "Priority", "Owner", "Activities", "Description"]);
    for i in issues {
        let status = format!("{:?}", i.status);
        let priority = format!("{:?}", i.priority);
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            escape(&i.id),
            escape(&i.title),
            escape(tr(&status)),
            escape(tr(&priority)),
            escape(i.owner_resource_id.as_deref().unwrap_or("")),
            escape(&i.activity_ids.join(", ")),
            escape(&i.description)
));
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

fn wbs_html(doc: &sam_domain::workspace::ProjectDocument) -> String {
    let mut out = head(&["WBS", "Name", "Parent", "Activities"]);
    for w in &doc.input.wbs {
        let count = doc.input.activities.iter().filter(|a| a.wbs == w.id).count();
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{count}</td></tr>\n",
            escape(&w.id),
            escape(doc.wbs_names.get(&w.id).map(String::as_str).unwrap_or("")),
            escape(w.parent.as_deref().unwrap_or(""))
));
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

/// Work products and documents with their details and assignments. Locations are left out: SAM keeps one
/// location field and cannot tell a public location from a private one (X8).
fn documents_html(rows: &[sam_domain::activity_details::Record]) -> String {
    use sam_domain::activity_details::Record;
    let mut links = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for row in rows {
        if let Record::Link { activity_id, document_id, .. } = row
            && !activity_id.is_empty()
        {
            links.entry(document_id.as_str()).or_default().push(activity_id.as_str());
        }
    }
    let mut out = head(&["Title", "Reference", "Version", "Author", "Revision date", "Category", "Status", "Work product", "Activities", "WBS", "Description"]);
    let mut any = false;
    for row in rows {
        let Record::Document { id, name, description, author, reference_number, details, .. } = row else { continue };
        any = true;
        let activities = links.get(id.as_str()).map(|l| l.join(", ")).unwrap_or_default();
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            escape(name), escape(reference_number.as_deref().unwrap_or_default()), escape(&details.version), escape(author.as_deref().unwrap_or_default()),
            escape(&details.revision_date), escape(&details.category), escape(&details.status),
            escape(tr(if details.work_product { "Yes" } else { "No" })), escape(&activities), escape(&details.wbs_ids.join(", ")), escape(description)
));
    }
    if !any {
        return format!("<p>{}</p>\n", escape(tr("The project has no work products or documents.")));
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

impl Session {
    /// The options a first visit to the dialog shows: the project's name as title, everything on.
    pub fn website_default_options(&self) -> WebsiteOptions {
        WebsiteOptions::new(self.document().name.clone())
    }
    /// Build every file of the website in memory. Read-only: no revision, no Undo.
    pub fn build_website(&self, options: &WebsiteOptions) -> Result<Website> {
        options.validate()?;
        let names: Vec<String> = match &options.reports {
            None => self.report_definitions().keys().cloned().collect(),
            Some(list) => {
                let mut seen = std::collections::BTreeSet::new();
                for n in list {
                    if !self.report_definitions().contains_key(n) {
                        return Err(format!("Unknown saved report {n:?}."));
                    }
                    if !seen.insert(n.clone()) {
                        return Err(format!("Saved report {n:?} is named twice."));
                    }
                }
                list.clone()
            }
        };
        let mut notices = Vec::new();
        let mut pages: Vec<(String, String)> = vec![("index.html".into(), tr("Home").into())];
        // (file, label, body)
        let mut bodies: Vec<(String, String, String)> = Vec::new();
        let mut data_date = String::new();
        let mut project_name = self.document().name.clone();
        if options.activities {
            let definition = ReportDefinition::new("Activities", ActivityLayout::default());
            let report = self.activity_report_for_view(None, "")?;
            let sheet = sheet_from("Activities", &definition, &report);
            data_date = report.data_date.clone();
            project_name = report.project_name.clone();
            pages.push(("activities.html".into(), tr("Activities").into()));
            bodies.push(("activities.html".into(), tr("Activities").into(), sheet_html(&sheet)));
        }
        // UI-07 Graphics tab: each chosen saved activity layout and Tracking layout is its own page.
        let mut chosen = std::collections::BTreeSet::new();
        for name in options.layouts.iter().chain(&options.tracking_layouts) {
            if !chosen.insert(name) {
                return Err(format!("Layout {name:?} is chosen twice."));
            }
        }
        for (i, name) in options.layouts.iter().enumerate() {
            let layout = self.state.activity_layouts.saved.get(name)
.filter(|layout| !layout.tracking.is_tracking())
.ok_or_else(|| format!("Unknown saved activity layout {name:?}."))?;
            let report = self.activity_report_for_view(Some(layout), "")?;
            let sheet = sheet_from(name, &ReportDefinition::new(name.clone(), layout.clone()), &report);
            if data_date.is_empty() {
                data_date = report.data_date.clone();
            }
            let file = format!("layout-{}.html", i + 1);
            pages.push((file.clone(), name.clone()));
            bodies.push((file, name.clone(), sheet_html(&sheet)));
        }
        for (i, name) in options.tracking_layouts.iter().enumerate() {
            if !self.tracking_layout_names().contains(name) {
                return Err(format!("Unknown saved Tracking layout {name:?}."));
            }
            let report = self.tracking_report(name)?;
            let file = format!("tracking-{}.html", i + 1);
            pages.push((file.clone(), name.clone()));
            bodies.push((file, name.clone(), tracking_html(&report)));
        }
        for (i, name) in names.iter().enumerate() {
            let sheet = self.run_report(name)?;
            if data_date.is_empty() {
                data_date = sheet.data_date.clone().unwrap_or_default();
            }
            let file = format!("report-{}.html", i + 1);
            pages.push((file.clone(), sheet.title.clone()));
            bodies.push((file, sheet.title.clone(), sheet_html(&sheet)));
        }
        if options.issues {
            match project_issues::edit_document(self.document()) {
                Ok(rows) => {
                    pages.push(("issues.html".into(), tr("Issues").into()));
                    bodies.push(("issues.html".into(), tr("Issues").into(), issues_html(&rows)));
                }
                Err(e) => notices.push(format!("The issues page was left out: {e}")),
            }
        }
        if options.wbs {
            pages.push(("wbs.html".into(), tr("WBS").into()));
            bodies.push(("wbs.html".into(), tr("WBS").into(), wbs_html(self.document())));
        }
        if options.documents {
            match sam_domain::activity_details::editable(self.document()) {
                Ok(rows) => {
                    pages.push(("documents.html".into(), tr("Work Products & Documents").into()));
                    bodies.push(("documents.html".into(), tr("Work Products & Documents").into(), documents_html(&rows)));
                }
                Err(e) => notices.push(format!("The documents page was left out: {e}")),
            }
        }
        if pages.len() == 1 {
            return Err("Choose at least one section for the website: Activities, a saved report, Issues, WBS or Documents.".into());
        }
        let mut home = paragraphs(&options.description);
        home.push_str(&format!("<p class=\"meta\">{}", escape(&trs(format!("Project: {project_name}")))));
        if !data_date.is_empty() {
            home.push_str(&format!(" | {}", escape(&trs(format!("Data Date: {data_date}")))));
        }
        home.push_str("</p>\n<ul>\n");
        for (file, label) in pages.iter().skip(1) {
            home.push_str(&format!("<li><a href=\"{}\">{}</a></li>\n", escape(file), escape(label)));
        }
        home.push_str("</ul>\n");
        for n in &notices {
            home.push_str(&format!("<p class=\"note\">{}</p>\n", escape(&told(n))));
        }
        let mut files = vec![
            WebsiteFile { path: "index.html".into(), html: page(tr("Home"), &options.title, "index.html", &pages, &home) },
            WebsiteFile { path: "style.css".into(), html: options.display.style() },
        ];
        for (file, label, body) in bodies {
            files.push(WebsiteFile { html: page(&label, &options.title, &file, &pages, &body), path: file });
        }
        let site = Website {
            schema: SCHEMA,
            title: options.title.clone(),
            project_name,
            data_date,
            pages,
            files,
            notices,
        };
        if site.bytes() > MAX_WEBSITE_BYTES {
            return Err("The website is over 64 MiB. Publish fewer sections or a narrower report.".into());
        }
        Ok(site)
    }
    /// Write the website into `dir`, which must not exist or must be an empty folder. Returns the
    /// files written, in order. A failed write leaves the files already written in place.
    pub fn publish_website(&self, options: &WebsiteOptions, dir: &Path) -> Result<Vec<String>> {
        let site = self.build_website(options)?;
        if dir.exists() {
            let empty = dir.is_dir() && std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.next().is_none();
            if !empty {
                return Err(format!("{} already exists and is not an empty folder. Choose a new folder.", dir.display()));
            }
        } else {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let mut written = Vec::with_capacity(site.files.len());
        for f in &site.files {
            write_new(&dir.join(&f.path), f.html.as_bytes())?;
            written.push(f.path.clone());
        }
        Ok(written)
    }
}
