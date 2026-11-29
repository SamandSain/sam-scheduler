//!
//! The report is one HTML page: The standard style and script (project_checker_compat_head.html, verbatim), a dashboard that counts the
//! checks by type and severity, and three accordion panels (Business Rules, Foreign Keys, Unique Keys) in which each check
//! shows its name, its severity, its SQL and either OK or its violation table. The 271 checks and their SQL are the standard
//! catalog (project_checker_compat.tsv, project ids as `{IDS}`). SAM evaluates a check when it holds the facts the SQL reads
//! (an XER view of the project); a check SAM has no evaluation for is written as "Not checked by SAM yet", never as OK.
use crate::project_checker::Report;
use sam_exchange::xlsx_compat::Rows;
use sam_exchange::{TextEncoding, XerDocument};
use std::collections::BTreeMap;

const HEAD: &str = include_str!("project_checker_compat_head.html");
const CATALOG: &str = include_str!("project_checker_compat.tsv");

/// One of the standard checks.
pub struct Entry {
    pub code: &'static str,
    pub severity: &'static str,
    pub name: &'static str,
    pub sql: &'static str,
    /// Its place among the checks of its code (BRC0, BRC1,...).
    pub index: usize,
}
impl Entry {
    pub fn id(&self) -> String {
        format!("{}{}", self.code, self.index)
    }
}

/// The standard 271 checks in its order (Business Rules, Foreign Keys, Unique Keys).
pub fn catalog() -> Vec<Entry> {
    let mut next: BTreeMap<&str, usize> = BTreeMap::new();
    CATALOG
.lines()
.filter(|l| !l.is_empty())
.map(|l| {
            let mut f = l.splitn(4, '\t');
            let (code, severity, name, sql) = (f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""));
            let n = next.entry(code).or_default();
            let index = *n;
            *n += 1;
            Entry { code, severity, name, sql, index }
        })
.collect()
}

pub fn parse(xer: &[u8]) -> Result<XerDocument, String> {
    match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => Ok(d),
        Err(_) => XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252),
    }
}

pub fn project_numeric_id(doc: &XerDocument) -> String {
    Rows::of(doc, "PROJECT").each().first().map(|p| p.get("proj_id").to_owned()).unwrap_or_default()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `2027-04-12 08:00` in the form the standard tables show, `2027-04-12 8:00:00 AM`.
fn compat_time(stamp: &str) -> String {
    let Some((date, time)) = stamp.split_once(' ') else { return stamp.to_owned() };
    let mut parts = time.split(':');
    let hour: u32 = parts.next().and_then(|h| h.parse().ok()).unwrap_or(0);
    let minute = parts.next().unwrap_or("00");
    let second = parts.next().unwrap_or("00");
    let (h12, ampm) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!("{date} {h12}:{minute}:{second} {ampm}")
}

pub type Table = (Vec<String>, Vec<Vec<String>>);

/// A value as the standard violation tables show it: a time as `2027-04-12 8:00:00 AM`, a null as nothing.
fn show(v: Option<String>) -> String {
    match v {
        None => String::new(),
        Some(s) => {
            let b = s.as_bytes();
            let stamp = b.len() == 16 && b[4] == b'-' && b[7] == b'-' && b[10] == b' ' && b[13] == b':';
            if stamp { compat_time(&s) } else { s }
        }
    }
}

/// The violation table for a check: The standard SELECT for it, run over each project's XER view; None when the statement is
/// outside what SAM's evaluator supports (project_checker_sql).
pub fn evaluate(sql: &str, projects: &[(String, XerDocument)]) -> Option<Table> {
    let mut columns: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let per_project = sql.contains("{IDS}");
    for (_, d) in projects {
        let (c, r) = crate::project_checker_sql::run(&sql.replace("{IDS}", &project_numeric_id(d)), d)?;
        columns = c;
        for row in r {
            let row: Vec<String> = row.into_iter().map(show).collect();
            // a check that reads no project filter sees the same global rows in every project
            if per_project || !rows.contains(&row) {
                rows.push(row);
            }
        }
    }
    Some((columns, rows))
}

/// The page for a report: The standard style and script, the dashboard, and each included check in the standard accordion panels.
pub fn render(report: &Report) -> String {
    let catalog = catalog();
    let included: Vec<(&Entry, &crate::project_checker::Check)> = catalog.iter().filter_map(|e| report.checks.iter().find(|c| c.id == e.id()).map(|c| (e, c))).collect();
    let count = |code: &str, sev: &str| included.iter().filter(|(e, _)| e.code == code && e.severity == sev).count();
    let names: Vec<&str> = report.revisions.keys().map(String::as_str).collect();
    let mut out = String::from("\u{feff}");
    out.push_str(HEAD);
    out.push_str(&format!("<h2 style=\"text-align: center; word-wrap: break-word;\">Project Check Report generated for {}</h2><div class=\"center\">\r\n", esc(&names.join(", "))));
    out.push_str("<div class=\"Dashboard\">\r\n<table id=\"Dashboard\" class=\"center\">\r\n<tr>\r\n\t<th>Type</th>\r\n\t<th>Important</th>\r\n\t<th>Significant</th>\r\n\t<th>Moderate</th>\r\n\t<th>Low</th>\r\n</tr>\r\n");
    for (label, code) in [("Business Rule Checks", "BRC"), ("Foreign Key Checks", "FKC"), ("Unique Key Checks", "UKC")] {
        out.push_str(&format!("<tr><td>{label}</td>"));
        for sev in ["IMPORTANT", "SIGNIFICANT", "MODERATE", "LOW"] {
            out.push_str(&format!("<td>{}</td>", count(code, sev)));
        }
        out.push_str("</tr>");
    }
    out.push_str("\r\n<tr>\r\n\t<td>Total</td>\r\n");
    for sev in ["IMPORTANT", "SIGNIFICANT", "MODERATE", "LOW"] {
        let total: usize = ["BRC", "FKC", "UKC"].iter().map(|c| count(c, sev)).sum();
        out.push_str(&format!("\t<td><a style=\"color:blue;\" href = \"#\" id = \"{sev}Link\" onclick=\"filterBySeverity(event, '{sev}')\">{total}</a></td>\r\n"));
    }
    out.push_str("</tr>\r\n</table>\t\r\n</div>\r\n");
    out.push_str("<div class=\"center\" style=\"margin-top: 10px; margin-bottom: 10px;\"> <a style=\"\"color: blue;\"\" href=\"#\" id=\"DashboaerdNoteLink\" class=\"Clickherelink\" onclick=\"clickHere('DataChecks')\">Click here</a> to view all results \r\n <a href=\"#\" style=\"float:right; display:none;\" id=\"expandcollapse-show\" class=\"link\" onclick=\"toggleExpandCollapse('expandcollapse');return false;\" >Expand All</a> \r\n <a href=\"#\" style=\"float:right; display:none;\" id=\"expandcollapse-hide\" class=\"link\" onclick=\"toggleExpandCollapse('expandcollapse');return false;\">Collapse All</a></div>\r\n</div>\r\n<div id=\"DataChecks\" style=\"display:none;\">\r\n");
    for (code, title) in [("BRC", "Business Rules Check"), ("FKC", "Foreign Key Checks"), ("UKC", "Unique Key Checks")] {
        out.push_str(&format!("<button class=\"accordion\" id =\"accpanel{code}\" onclick=\"togglepanel('panel{code}');return false;\">{title}</button><div class=\"panel\" id=\"panel{code}\">"));
        for (entry, check) in included.iter().filter(|(e, _)| e.code == code) {
            let n = entry.index;
            let sql = entry.sql.replace("{IDS}", &report.sql_ids);
            out.push_str(&format!(
                " <li class=\"listitem {sev}\">{name} <a href=\"#\" id=\"checksql{code}{n}-show\" class=\"link\" onclick=\"toggle('checksql{code}{n}');return false;\" >Show Sql</a> <a href=\"#\" id=\"checksql{code}{n}-hide\" class=\"link\" onclick=\"toggle('checksql{code}{n}');return false;\" style=\"display:none;\">Hide Sql</a> ",
                sev = entry.severity,
                name = entry.name
));
            let violated = !check.findings.is_empty();
            if violated {
                out.push_str(&format!(
                    "<a href=\"#\" id=\"checktable{code}{n}-show\" class=\"link\" onclick=\"toggle('checktable{code}{n}');return false;\">Show Table</a>&nbsp;<a href=\"#\" id= \"checktable{code}{n}-hide\" class=\"link\" onclick=\"toggle('checktable{code}{n}');return false;\" style=\"display: none\">Hide Table</a> <i>({} occurrences)</i>",
                    check.findings.len()
));
            }
            out.push_str(&format!(" <div id=\"checksql{code}{n}\" class=\"sql\" style=\"display:none;;margin-left: 25px\">{sql}</div>"));
            if violated {
                out.push_str(&format!("<br><br><table class=\"checktable\" id=\"checktable{code}{n}\" style=\"margin-left: 25px; display: none;\"><tr>"));
                for h in &check.columns {
                    out.push_str(&format!("<th>{}</th>", esc(h)));
                }
                out.push_str("</tr>");
                for f in &check.findings {
                    out.push_str("<tr>");
                    for v in &f.cells {
                        out.push_str(&format!("<td>{}</td>", esc(v)));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
            } else if check.evaluated {
                out.push_str("<div class=\"success\"  style=\"margin-left: 25px;\">OK</div>");
            } else {
                // A check SAM has no evaluation for is never shown as OK.
                out.push_str("<div style=\"margin-left: 25px; color: #666;\">Not checked by SAM yet</div>");
            }
        }
        out.push_str("</div>");
    }
    out.push_str("</body></html>\r\n\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_is_reference_271_checks() {
        assert_eq!(catalog().len(), 271);
        assert_eq!(catalog()[85].id(), "FKC0");
        assert!(HEAD.contains("function htmlOnLoadEvent"));
    }

    #[test]
    fn times_show_as_compat_shows_them() {
        assert_eq!(compat_time("2027-04-12 08:00"), "2027-04-12 8:00:00 AM");
        assert_eq!(compat_time("2027-04-13 17:00"), "2027-04-13 5:00:00 PM");
    }
}
