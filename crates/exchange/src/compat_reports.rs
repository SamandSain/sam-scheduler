//! The 25.12 release's built-in reports.
//!
//! Every built-in report is one data definition in `data/compat_builtin_reports.json`, and this module is the one writer
//! they all share. A definition names the standard subject table (RSRC,
//! TASKRSRC, PROJISSU, DOCUMENT, TASKDOC), its grouping, sort and filter, and the rows of each band (report header,
//! group headers and footers, detail, report footer) with each cell's place, width, alignment and font as the standard report
//! form gives them. Field paths follow the standard tables: `task_id>TASK.wbs_id>PROJWBS.@code` reads the assignment's task,
//! then that task's WBS element, then its full code. The data is the project's standard-form XER, the same tables the standard report
//! writer reads, so a report follows the schedule as SAM's XER export writes it.
//!
//! Two outputs, as the standard Run Report writes them:
//! - HTML File: a UTF-8 page (byte-order mark, CRLF), one borderless TABLE per report row, a cell after a gap set in a
//!   nested table with a spacer cell, the standard fonts (Arial, SIZE 1-4) and its own quirks kept (`100%%` on some lines, the
//!   lone CR before a memo's end marker);
//! - Delimited Text File (the 25.12 release's name; older release says ASCII Text File): one comma-separated line per row that has any text, a value holding a comma in single quotes, the
//!   lines, blank rows and spacers left out.
//!
//! lays every row out from the definition alone; nothing here depends on one report.
//!
//! The reports whose output was never seen have a layout of SAM's own (`tools/builtin_reports.py` writes them; 29 Dec 2026,
//! float, the baseline, earned value, loading by day, week and month) from tables the caller works out: `RunContext::tables`. Besides
//! field paths they use totals of other tables, `sum:TASKRSRC[rsrc_type=RT_Labor].task_id.target_cost` (all the rows of TASKRSRC with
//! this row's task_id; also `count:`, `first:` and `last:`, and with `all` before it for a whole branch of a tree,
//! `allcount:TASK.wbs_id`), the definition's own figures (`=bac`), and lists of another table's rows (`each`).
use crate::{TextEncoding, XerDocument};
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

type Result<T> = std::result::Result<T, String>;

const CATALOG: &str = include_str!("../data/compat_builtin_reports.json");

/// One report of the standard Reports window: its name and group, and its definition when the standard has been captured.
#[derive(Clone, Debug)]
pub struct BuiltinReport {
    pub id: String,
    /// The name as the standard Reports window shows it ("RS-01  Resource Details").
    pub name: String,
    /// The report group path ("Project Office", "Resources"); empty while the standard group of the report is not captured.
    pub group: Vec<String>,
    /// The standard Report Scope ("Global" or "Project").
    pub scope: String,
    /// Whether SAM can run it: The standard definition of it is held.
    pub runnable: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    #[allow(dead_code)]
    schema: String,
    #[allow(dead_code)]
    source: String,
    /// Every group of the standard Reports window in the standard order (some hold no listed report: their reports are not read yet).
    #[serde(default)]
    groups: Vec<Vec<String>>,
    reports: Vec<CatalogEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogEntry {
    id: String,
    name: String,
    group: Vec<String>,
    scope: String,
    /// The title the standard output prints when it differs from the Reports window's name.
    #[serde(default)]
    title: Option<String>,
    /// SAM's own layout (tools/builtin_reports.py), where no output was captured.
    #[serde(default)]
    #[allow(dead_code)]
    own: bool,
    #[serde(default)]
    definition: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    /// The page width in the standard pixels (the title, line and blank rows span it).
    width: u32,
    /// The standard subject table: one detail record per row of it.
    subject: String,
    #[serde(default)]
    filter: Option<Filter>,
    /// Further conditions, all of which a record meets.
    #[serde(default)]
    filters: Vec<Filter>,
    /// Numbers worked out from fields, by name; a cell, a total or a filter reads one as `=name`.
    #[serde(default)]
    figures: BTreeMap<String, Figure>,
    /// The loading this report lists: day, week or month (`loading`).
    #[serde(default)]
    loading: Option<String>,
    /// A last line for what belongs to no row of the subject: expenses without a category, costs without an account.
    #[serde(default)]
    rest: Option<Rest>,
    /// Detail order: field paths, compared as text (`@order` is zero-padded); `n:` before a path compares numbers.
    #[serde(default)]
    sort: Vec<String>,
    /// A field path giving each record's tree depth, for cells marked `i` (the standard ShowIndent).
    #[serde(default)]
    indent: Option<String>,
    /// Display formats by field name (the last name of a path).
    #[serde(default)]
    formats: BTreeMap<String, Format>,
    header: Vec<Row>,
    #[serde(default)]
    groups: Vec<Group>,
    detail: Vec<Row>,
    #[serde(default)]
    footer: Vec<Row>,
}

/// The line of a report by category (or account, or resource) for the rows of other tables that have none.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rest {
    /// The tables whose rows are added up.
    of: Vec<String>,
    /// The field they share with the subject.
    key: String,
    /// The subject's field that says what the line is, and the words in it.
    name: String,
    words: String,
}

/// The key of that line: no XER holds it.
const NONE: &str = "\u{1}none";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    field: String,
    /// The week holding the run date (0) or a later one (1 = next week); weeks start on Sunday.
    #[serde(default)]
    week: Option<i64>,
    /// One of these values, none of these, at least this number, at most this number.
    #[serde(default)]
    is: Vec<String>,
    #[serde(default)]
    not: Vec<String>,
    #[serde(default)]
    least: Option<f64>,
    #[serde(default)]
    most: Option<f64>,
}

/// A number from several fields: `add` less `less`, or, when `per` names something, `of` divided by `per`. A total of a quotient is the
/// quotient of the totals.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Figure {
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    less: Vec<String>,
    #[serde(default)]
    of: Vec<String>,
    #[serde(default)]
    per: Vec<String>,
}

/// The rows of another table that belong to a record, one after the other.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Each {
    table: String,
    /// The field both tables share, or `mine=theirs`; empty: every row of the table.
    #[serde(default)]
    key: String,
    #[serde(default)]
    sort: Vec<String>,
    #[serde(default)]
    filters: Vec<Filter>,
    /// Written once before the first row, for every row, and once after the last; `none` where there is no row.
    #[serde(default)]
    head: Vec<Row>,
    rows: Vec<Row>,
    #[serde(default)]
    foot: Vec<Row>,
    #[serde(default)]
    none: Vec<Row>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Format {
    Named(String),
    Map { map: BTreeMap<String, String> },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    /// The field path whose value makes a group.
    by: String,
    /// Group order by these paths of each group's first record; empty: the order the groups first appear in the detail
    /// order.
    #[serde(default)]
    sort: Vec<String>,
    #[serde(default)]
    header: Vec<Row>,
    #[serde(default)]
    footer: Vec<Row>,
}

/// A report row: a blank row of a height, a line, or cells.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    #[serde(default)]
    blank: Option<u32>,
    #[serde(default)]
    line: Option<u32>,
    /// A line's left gap and width (default: no gap, the page width).
    #[serde(default)]
    g: u32,
    #[serde(default)]
    w: Option<u32>,
    /// The standard behaviour writes this line as `100%%`.
    #[serde(default)]
    pct2: bool,
    #[serde(default)]
    h: u32,
    #[serde(default)]
    cells: Vec<Cell>,
    #[serde(default)]
    each: Option<Box<Each>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cell {
    /// The gap before the cell (the standard spacer cell).
    #[serde(default)]
    g: u32,
    w: u32,
    /// Alignment: L (default), R, C.
    #[serde(default)]
    a: Option<String>,
    /// Font size (HTML SIZE 1-4).
    s: u8,
    #[serde(default)]
    b: bool,
    /// Text, a report variable (title, notes), a field path, or a total over the band's records.
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    v: Option<String>,
    #[serde(default)]
    f: Option<String>,
    #[serde(default)]
    sum: Option<String>,
    /// The standard ShowIndent: a tree record's depth adds a 20-pixel spacer (3 spaces in text) per level.
    #[serde(default)]
    i: bool,
    /// A fixed number of indent levels (each a 20-pixel spacer, 3 spaces in text when `i`) after the gap.
    #[serde(default)]
    lvl: u32,
    /// A notebook (memo) field, written between the standard content markers.
    #[serde(default)]
    memo: bool,
}

/// The catalogue, read once: the Reports window asks for it with every picture it draws.
fn file() -> Result<&'static CatalogFile> {
    static READ: std::sync::OnceLock<Result<CatalogFile>> = std::sync::OnceLock::new();
    READ.get_or_init(|| serde_json::from_str(CATALOG).map_err(|e| format!("Built-in report catalog: {e}"))).as_ref().map_err(Clone::clone)
}

fn entries() -> Result<&'static [CatalogEntry]> {
    Ok(&file()?.reports)
}

/// The standard built-in reports in the Reports window's order.
pub fn catalog() -> Result<Vec<BuiltinReport>> {
    Ok(entries()?
.iter()
.map(|e| BuiltinReport { runnable: e.definition.is_some(), id: e.id.clone(), name: e.name.clone(), group: e.group.clone(), scope: e.scope.clone() })
.collect())
}

/// The report groups of the standard Reports window in the standard order, including those that list no report yet.
pub fn catalog_groups() -> Result<Vec<Vec<String>>> {
    Ok(file()?.groups.clone())
}

/// A definition, with `like` (another report's definition) and its `set` changes (JSON pointer -> value) applied.
fn definition(entries: &[CatalogEntry], id: &str) -> Result<(String, Definition)> {
    let entry = entries.iter().find(|e| e.id == id).ok_or_else(|| format!("There is no built-in report {id}"))?;
    let mut value = entry.definition.clone().ok_or_else(|| format!("{}: This report's definition is not available yet", entry.name))?;
    if let Some(base) = value.get("like").and_then(Value::as_str).map(str::to_owned) {
        let set = value.get("set").cloned().unwrap_or(Value::Null);
        let mut merged = entries.iter().find(|e| e.id == base).and_then(|e| e.definition.clone()).ok_or_else(|| format!("{id}: no definition {base}"))?;
        if let Value::Object(set) = set {
            for (pointer, v) in set {
                if let Some(slot) = merged.pointer_mut(&pointer) {
                    *slot = v;
                    continue;
                }
                // A new member of an object that is there ("/filter").
                let (parent, key) = pointer.rsplit_once('/').ok_or_else(|| format!("{id}: {pointer} is not a JSON pointer"))?;
                match merged.pointer_mut(parent) {
                    Some(Value::Object(m)) => {
                        m.insert(key.to_owned(), v);
                    }
                    _ => return Err(format!("{id}: {pointer} is not in {base}")),
                }
            }
        }
        value = merged;
    }
    let def: Definition = serde_json::from_value(value).map_err(|e| format!("{id}: {e}"))?;
    Ok((entry.title.clone().unwrap_or_else(|| entry.name.clone()), def))
}

/// What a run needs beyond the project: the run date (for This Week / Next Week), the standard hours per day and the User's
/// Notes text.
#[derive(Clone, Debug)]
pub struct RunContext {
    pub run_date: NaiveDate,
    pub hours_per_day: f64,
    pub notes: String,
    /// Tables beside the XER's, worked out by the caller for `needs` of the report.
    pub tables: Vec<Derived>,
}

/// A table the project's XER does not hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Derived {
    pub name: String,
    pub fields: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// What a report reads beside the project's own tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// The names of the tables SAM works out ("SAMACT").
    pub tables: std::collections::BTreeSet<String>,
    /// day, week or month for "SAMLOAD".
    pub loading: Option<String>,
}

/// The tables a definition names that no XER has: those whose name begins with SAM.
pub fn needs(id: &str) -> Result<Needs> {
    let entries = entries()?;
    let (_, def) = definition(entries, id)?;
    let text = entries.iter().find(|e| e.id == id).and_then(|e| e.definition.as_ref()).map(Value::to_string).unwrap_or_default();
    let mut tables = std::collections::BTreeSet::new();
    for (at, _) in text.match_indices("SAM") {
        let name: String = text[at..].chars().take_while(char::is_ascii_uppercase).collect();
        if name.len() > 3 && !text[..at].ends_with(|c: char| c.is_ascii_alphanumeric()) { tables.insert(name); }
    }
    Ok(Needs { tables, loading: def.loading })
}

/// A report as the standard Run Report writes it: the HTML File and the Delimited Text File (comma-delimited).
#[derive(Clone, Debug)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub html: Vec<u8>,
    pub text: Vec<u8>,
    pub records: usize,
}

/// Run built-in report `id` on a standard-form XER.
pub fn run(id: &str, xer: &[u8], context: &RunContext) -> Result<Output> {
    let entries = entries()?;
    let (name, def) = definition(entries, id)?;
    let doc = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => d,
        Err(_) => XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?,
    };
    let mut tables = context.tables.clone();
    if let Some(rest) = &def.rest { tables.extend(Db::new(&doc, &context.tables).with_rest(&def.subject, rest)); }
    let db = Db::new(&doc, &tables);
    let mut w = Writer { db: &db, def: &def, name: &name, context, tables: Vec::new(), lines: Vec::new() };
    let mut records: Vec<usize> = (0..db.rows(&def.subject)).collect();
    records.retain(|&r| def.filter.iter().chain(&def.filters).all(|f| w.passes(&def.subject, r, f)));
    let records = w.sorted(&def.subject, records, &def.sort);
    let subject = def.subject.as_str();
    w.rows(subject, &def.header, &[]);
    w.level(0, &records);
    w.rows(subject, &def.footer, &records);
    let mut html = String::from("\u{feff}<HTML>\r\n");
    html.push_str(&format!("<TITLE>{}</TITLE>\r\n", name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")));
    html.push_str("<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" >\r\n<BODY BGCOLOR=#FFFFFF>\r\n");
    let count = w.tables.len();
    for (i, t) in w.tables.iter().enumerate() {
        html.push_str(t);
        html.push_str(if i + 1 == count { " </TABLE>\r\n" } else { "</TABLE>\r\n" });
    }
    html.push_str("</BODY>\r\n</HTML>\r\n");
    let mut text = String::from("\u{feff}");
    for line in &w.lines {
        text.push_str(line);
        text.push_str("\r\n");
    }
    Ok(Output { id: id.to_owned(), name, html: html.into_bytes(), text: text.into_bytes(), records: records.len() })
}

fn day(stamp: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(stamp.get(..10)?, "%Y-%m-%d").ok()
}

/// The standard hierarchical tables: id, parent, sibling order and the name a WBS code is made of.
const TREES: &[(&str, &str, &str, &str, &str)] = &[
    ("RSRC", "rsrc_id", "parent_rsrc_id", "rsrc_seq_num", "rsrc_short_name"),
    ("OBS", "obs_id", "parent_obs_id", "seq_num", "obs_name"),
    ("PROJWBS", "wbs_id", "parent_wbs_id", "seq_num", "wbs_short_name"),
    ("ROLES", "role_id", "parent_role_id", "seq_num", "role_short_name"),
    ("FUNDSRC", "fund_id", "parent_fund_id", "seq_num", "fund_name"),
    ("PCATVAL", "proj_catg_id", "parent_proj_catg_id", "seq_num", "proj_catg_short_name"),
    ("RCATVAL", "rsrc_catg_id", "parent_rsrc_catg_id", "seq_num", "rsrc_catg_short_name"),
    // Flat tables kept in sequence order: no parent field, so every row is a root and @order is the sequence.
    ("PCATTYPE", "proj_catg_type_id", "", "seq_num", "proj_catg_type"),
    ("RCATTYPE", "rsrc_catg_type_id", "", "seq_num", "rsrc_catg_type"),
    ("ACTVTYPE", "actv_code_type_id", "", "seq_num", "actv_code_type"),
    ("ACTVCODE", "actv_code_id", "parent_actv_code_id", "seq_num", "short_name"),
    ("ACCOUNT", "acct_id", "parent_acct_id", "acct_seq_num", "acct_short_name"),
    ("MEMOTYPE", "memo_type_id", "", "seq_num", "memo_type"),
    ("PHASE", "phase_id", "", "seq_num", "phase_name"),
    ("COSTTYPE", "cost_type_id", "", "seq_num", "cost_type"),
];

/// Rows of one table by the value of a field.
type ByKey = std::rc::Rc<HashMap<String, Vec<usize>>>;

/// The XER's tables with lookups by key and each hierarchical table's tree order.
struct Db<'a> {
    doc: &'a XerDocument,
    /// Tables the XER does not hold.
    derived: &'a [Derived],
    by_key: RefCell<HashMap<String, ByKey>>,
    index: RefCell<HashMap<(String, String), HashMap<String, usize>>>,
    trees: RefCell<HashMap<String, Vec<(usize, usize, String)>>>,
}

impl<'a> Db<'a> {
    fn new(doc: &'a XerDocument, derived: &'a [Derived]) -> Self {
        Db { doc, derived, by_key: RefCell::new(HashMap::new()), index: RefCell::new(HashMap::new()), trees: RefCell::new(HashMap::new()) }
    }

    /// A table's fields and rows, of the XER or worked out.
    fn table(&self, name: &str) -> Option<(&'a [String], &'a [Vec<String>])> {
        if let Some(t) = self.derived.iter().find(|t| t.name == name) { return Some((&t.fields, &t.rows)); }
        self.doc.table(name).ok().map(|t| (t.fields.as_slice(), t.rows.as_slice()))
    }

    /// The subject's table with one more line, last in its order, when rows of the other tables belong to none of its lines.
    fn with_rest(&self, subject: &str, rest: &Rest) -> Option<Derived> {
        let without = |t: &String| (0..self.rows(t)).any(|r| self.find(subject, &rest.key, &self.cell(t, r, &rest.key)).is_none());
        if !rest.of.iter().any(without) { return None; }
        let order = TREES.iter().find(|t| t.0 == subject).map_or("", |t| t.3);
        let (mut fields, mut rows) = self.table(subject).map(|(f, r)| (f.to_vec(), r.to_vec())).unwrap_or_default();
        for field in [rest.key.as_str(), rest.name.as_str(), order] {
            if !field.is_empty() && !fields.iter().any(|f| f == field) { fields.push(field.to_owned()); }
        }
        rows.push(fields.iter().map(|f| match f.as_str() {
            f if f == rest.key => NONE.to_owned(),
            f if f == rest.name => rest.words.clone(),
            f if f == order => "1e18".to_owned(),
            _ => String::new(),
        }).collect());
        Some(Derived { name: subject.to_owned(), fields, rows })
    }

    fn rows(&self, table: &str) -> usize {
        self.table(table).map_or(0, |t| t.1.len())
    }

    fn cell(&self, table: &str, row: usize, field: &str) -> String {
        let Some((fields, rows)) = self.table(table) else { return String::new() };
        fields.iter().position(|f| f == field).and_then(|i| rows.get(row).and_then(|r| r.get(i))).cloned().unwrap_or_default()
    }

    /// The rows of `table` that belong to `row` of `mine`: those whose field has this row's value, or with `branch` the value of any row
    /// of the tree at or under it. `key` is the field both share, or `mine=theirs`; an empty key means every row.
    fn belonging(&self, mine: &str, row: usize, table: &str, key: &str, branch: bool) -> Vec<usize> {
        if key.is_empty() { return (0..self.rows(table)).collect(); }
        let (own, theirs) = key.split_once('=').unwrap_or((key, key));
        let id = format!("{table}.{theirs}");
        if !self.by_key.borrow().contains_key(&id) {
            let mut map: HashMap<String, Vec<usize>> = HashMap::new();
            for r in 0..self.rows(table) { map.entry(self.cell(table, r, theirs)).or_default().push(r); }
            self.by_key.borrow_mut().insert(id.clone(), std::rc::Rc::new(map));
        }
        let map = self.by_key.borrow()[&id].clone();
        let mut out = Vec::new();
        let mut take = |r: usize| {
            let value = self.cell(mine, r, own);
            if value == NONE {
                // Theirs is empty, or names a row this project does not hold.
                out.extend(map.iter().filter(|(k, _)| self.find(mine, own, k).is_none()).flat_map(|(_, r)| r.iter().copied()));
                out.sort_unstable();
            } else if !value.is_empty() { out.extend(map.get(&value).into_iter().flatten().copied()); }
        };
        match self.tree(mine, row).filter(|_| branch) {
            None => take(row),
            Some((at, depth, _)) => {
                // The rows right after this one in the tree's order, as long as they are deeper.
                let mut order: Vec<(usize, usize, usize)> = (0..self.rows(mine)).filter_map(|r| self.tree(mine, r).map(|t| (t.0, t.1, r))).filter(|t| t.0 >= at).collect();
                order.sort_unstable();
                for (_, _, r) in order.into_iter().enumerate().take_while(|(i, t)| *i == 0 || t.1 > depth).map(|(_, t)| t) { take(r); }
            }
        }
        out
    }

    /// `sum:TABLE[field=value].key.path` and its kin; None when `path` is not one of them.
    fn total(&self, table: &str, row: usize, path: &str) -> Option<String> {
        let (kind, rest) = path.split_once(':')?;
        let (branch, kind) = kind.strip_prefix("all").map_or((false, kind), |k| (true, k));
        if !matches!(kind, "sum" | "count" | "first" | "last") { return None; }
        let at = rest.find(['.', '['])?;
        let (from, rest) = rest.split_at(at);
        let (only, rest) = match rest.strip_prefix('[') {
            Some(r) => r.split_once(']').map(|(c, r)| (Some(c), r))?,
            None => (None, rest),
        };
        let (key, field) = rest.strip_prefix('.')?.split_once('.').unwrap_or((rest.strip_prefix('.')?, ""));
        let mut rows = self.belonging(table, row, from, key, branch);
        if let Some((field, wanted)) = only.and_then(|c| c.split_once('=')) {
            // `field!=value` takes all the others.
            let (field, same) = field.strip_suffix('!').map_or((field, true), |f| (f, false));
            rows.retain(|&r| (self.value(from, r, field) == wanted) == same);
        }
        Some(match kind {
            "count" => rows.len().to_string(),
            "sum" => {
                let known: Vec<f64> = rows.iter().filter_map(|&r| self.value(from, r, field).parse().ok()).collect();
                // Rows of which none has a number add up to nothing known, not to 0.
                if known.is_empty() && !rows.is_empty() { String::new() } else { known.iter().sum::<f64>().to_string() }
            }
            _ => {
                let mut found: Vec<String> = rows.iter().map(|&r| self.value(from, r, field)).filter(|v| !v.is_empty()).collect();
                found.sort_unstable();
                (if kind == "first" { found.first() } else { found.last() }).cloned().unwrap_or_default()
            }
        })
    }

    /// The row of `table` whose `key` field holds `value`.
    fn find(&self, table: &str, key: &str, value: &str) -> Option<usize> {
        if value.is_empty() {
            return None;
        }
        let id = (table.to_owned(), key.to_owned());
        if !self.index.borrow().contains_key(&id) {
            let mut map = HashMap::new();
            if let Some((fields, rows)) = self.table(table)
                && let Some(i) = fields.iter().position(|f| f == key)
            {
                for (n, r) in rows.iter().enumerate() {
                    if let Some(v) = r.get(i) {
                        map.entry(v.clone()).or_insert(n);
                    }
                }
            }
            self.index.borrow_mut().insert(id.clone(), map);
        }
        self.index.borrow().get(&id).and_then(|m| m.get(value).copied())
    }

    /// For each row of a hierarchical table: (pre-order position, depth, full code), siblings in sequence order.
    fn tree(&self, table: &str, row: usize) -> Option<(usize, usize, String)> {
        if !self.trees.borrow().contains_key(table) {
            let (_, id, parent, seq, short) = TREES.iter().find(|t| t.0 == table)?;
            let n = self.rows(table);
            let ids: Vec<String> = (0..n).map(|r| self.cell(table, r, id)).collect();
            let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
            for r in 0..n {
                let p = self.cell(table, r, parent);
                let up = ids.iter().position(|x| *x == p && !p.is_empty());
                children.entry(up).or_default().push(r);
            }
            for list in children.values_mut() {
                list.sort_by(|&a, &b| {
                    let num = |r: usize| self.cell(table, r, seq).parse::<f64>().unwrap_or(0.0);
                    num(a).partial_cmp(&num(b)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b))
                });
            }
            let mut out = vec![(0, 0, String::new()); n];
            let mut next = 0;
            let mut stack: Vec<(usize, usize, String)> =
                children.get(&None).map(|v| v.iter().rev().map(|&r| (r, 0, String::new())).collect()).unwrap_or_default();
            while let Some((r, depth, prefix)) = stack.pop() {
                let name = self.cell(table, r, short);
                let code = if prefix.is_empty() { name } else { format!("{prefix}.{name}") };
                out[r] = (next, depth, code.clone());
                next += 1;
                if let Some(kids) = children.get(&Some(r)) {
                    for &k in kids.iter().rev() {
                        stack.push((k, depth + 1, code.clone()));
                    }
                }
            }
            self.trees.borrow_mut().insert(table.to_owned(), out);
        }
        self.trees.borrow().get(table).and_then(|t| t.get(row).cloned())
    }

    /// A field path's raw value for a row of `table`: `field`, `@order` / `@depth` / `@code`, or `key>TABLE.rest`.
    fn value(&self, table: &str, row: usize, path: &str) -> String {
        if let Some(total) = self.total(table, row, path) { return total; }
        let (head, rest) = match path.split_once('>') {
            Some((h, r)) => (h, Some(r)),
            None => (path, None),
        };
        let here = match head {
            "@order" => self.tree(table, row).map(|t| format!("{:09}", t.0)).unwrap_or_default(),
            "@depth" => self.tree(table, row).map(|t| t.1.to_string()).unwrap_or_default(),
            "@code" => self.tree(table, row).map(|t| t.2).unwrap_or_default(),
            // `mine=theirs`: the other table knows it by another name (`pred_task_id=task_id>TASK.task_code`).
            field => self.cell(table, row, field.split_once('=').map_or(field, |(own, _)| own)),
        };
        let Some(rest) = rest else { return here };
        let Some((next, tail)) = rest.split_once('.') else { return String::new() };
        match self.find(next, head.split_once('=').map_or(head, |(_, theirs)| theirs), &here) {
            Some(r) => self.value(next, r, tail),
            None => String::new(),
        }
    }
}

/// The last field name of a path (the one its format is keyed by).
fn leaf(path: &str) -> &str {
    let last = path.rsplit('>').next().unwrap_or(path);
    last.rsplit('.').next().unwrap_or(last)
}

/// A number as the standard report writes units and durations: up to two decimals, no trailing zeros.
fn number(value: f64) -> String {
    let mut s = format!("{value:.2}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" { "0".into() } else { s }
}

/// An amount as a report writes it: "12,345.60", a negative one in the same way with its sign.
fn money(value: f64) -> String {
    let text = format!("{:.2}", value.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 { out.push(','); }
        out.push(c);
    }
    format!("{}{out}.{cents}", if value < 0. && text != "0.00" { "-" } else { "" })
}

struct Writer<'a> {
    db: &'a Db<'a>,
    def: &'a Definition,
    name: &'a str,
    context: &'a RunContext,
    tables: Vec<String>,
    lines: Vec<String>,
}

impl Writer<'_> {
    fn format(&self, path: &str, raw: &str) -> String {
        match self.def.formats.get(leaf(path)) {
            None => raw.to_owned(),
            Some(Format::Map { map }) => map.get(raw).cloned().unwrap_or_default(),
            Some(Format::Named(kind)) => match kind.as_str() {
                "date" => day(raw).map(|d| d.format("%d-%b-%y").to_string()).unwrap_or_default(),
                "number" => raw.parse::<f64>().map(number).unwrap_or_else(|_| raw.to_owned()),
                "days" => raw.parse::<f64>().map(|h| number(h / self.context.hours_per_day)).unwrap_or_default(),
                "money" => raw.parse::<f64>().map(money).unwrap_or_default(),
                "percent" => raw.parse::<f64>().map(|p| format!("{}%", number(p))).unwrap_or_default(),
                "share" => raw.parse::<f64>().map(|p| format!("{}%", number(p * 100.))).unwrap_or_default(),
                "ratio" => raw.parse::<f64>().map(|p| format!("{p:.2}")).unwrap_or_default(),
                "yes" => match raw { "Y" => "Yes".to_owned(), "N" => "No".to_owned(), other => other.to_owned() },
                "per_day" => raw.parse::<f64>().map(|u| format!("{}/d", number(u * self.context.hours_per_day))).unwrap_or_default(),
                _ => raw.to_owned(),
            },
        }
    }

    /// The groups at `level` (or the detail rows past the last level) of `records`, in order.
    fn level(&mut self, level: usize, records: &[usize]) {
        let (def, db) = (self.def, self.db);
        let subject = def.subject.as_str();
        let Some(group) = def.groups.get(level) else {
            for &r in records {
                self.rows(subject, &def.detail, &[r]);
            }
            return;
        };
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut place: HashMap<String, usize> = HashMap::new();
        for &r in records {
            let key = db.value(subject, r, &group.by);
            match place.get(&key) {
                Some(&at) => groups[at].1.push(r),
                None => {
                    place.insert(key.clone(), groups.len());
                    groups.push((key, vec![r]));
                }
            }
        }
        if !group.sort.is_empty() {
            groups.sort_by_cached_key(|g| group.sort.iter().map(|p| db.value(subject, g.1[0], p)).collect::<Vec<_>>());
        }
        for (_, members) in groups {
            self.rows(subject, &group.header, &members);
            self.level(level + 1, &members);
            self.rows(subject, &group.footer, &members);
        }
    }

    /// Write rows whose fields read the first of `records` and whose totals add all of them.
    fn rows(&mut self, subject: &str, rows: &[Row], records: &[usize]) {
        for row in rows {
            match &row.each {
                Some(each) => self.each(subject, each, records),
                None => self.row(subject, row, records),
            }
        }
    }

    /// The rows of another table that belong to the first of `records`.
    fn each(&mut self, subject: &str, each: &Each, records: &[usize]) {
        let Some(&first) = records.first() else { return };
        let mut found = self.db.belonging(subject, first, &each.table, &each.key, false);
        found.retain(|&r| each.filters.iter().all(|f| self.passes(&each.table, r, f)));
        let found = self.sorted(&each.table, found, &each.sort);
        if found.is_empty() { return self.rows(subject, &each.none, records); }
        self.rows(&each.table, &each.head, &found);
        for &r in &found { self.rows(&each.table, &each.rows, &[r]); }
        self.rows(&each.table, &each.foot, &found);
    }

    fn passes(&self, subject: &str, row: usize, filter: &Filter) -> bool {
        let value = self.value(subject, row, &filter.field);
        let number = || value.parse::<f64>().ok();
        if let Some(week) = filter.week {
            let sunday = self.context.run_date - chrono::Duration::days(i64::from(self.context.run_date.weekday().num_days_from_sunday()));
            let from = sunday + chrono::Duration::days(7 * week);
            if !day(&value).is_some_and(|d| d >= from && d < from + chrono::Duration::days(7)) { return false; }
        }
        (filter.is.is_empty() || filter.is.contains(&value))
            && !filter.not.contains(&value)
            && filter.least.is_none_or(|n| number().is_some_and(|v| v >= n))
            && filter.most.is_none_or(|n| number().is_some_and(|v| v <= n))
    }

    fn sorted(&self, subject: &str, rows: Vec<usize>, by: &[String]) -> Vec<usize> {
        let key = |r: usize| by.iter().map(|path| match path.strip_prefix("n:") {
            // Numbers first by their size, what is none last.
            Some(path) => (self.value(subject, r, path).parse::<f64>().unwrap_or(f64::INFINITY), String::new()),
            None => (0., self.value(subject, r, path)),
        }).collect::<Vec<_>>();
        let mut keyed: Vec<(Vec<(f64, String)>, usize)> = rows.into_iter().map(|r| (key(r), r)).collect();
        keyed.sort_by(|a, b| a.0.iter().zip(&b.0).map(|(x, y)| x.0.total_cmp(&y.0).then_with(|| x.1.cmp(&y.1))).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal));
        keyed.into_iter().map(|(_, r)| r).collect()
    }

    /// A field path's value, or a figure of the definition (`=bac`) for one row.
    fn value(&self, subject: &str, row: usize, path: &str) -> String {
        match path.strip_prefix('=') {
            Some(_) => self.figure(subject, &[row], path).map(|v| v.to_string()).unwrap_or_default(),
            None => self.db.value(subject, row, path),
        }
    }

    /// What a path comes to over `rows`: the sum of its numbers, or a figure worked out from such sums. None where nothing has a number.
    fn figure(&self, subject: &str, rows: &[usize], path: &str) -> Option<f64> {
        let Some(name) = path.strip_prefix('=') else {
            let mut numbers = rows.iter().filter_map(|&r| self.db.value(subject, r, path).parse::<f64>().ok()).peekable();
            numbers.peek()?;
            return Some(numbers.sum());
        };
        let figure = self.def.figures.get(name)?;
        let all = |paths: &[String]| {
            let found: Vec<f64> = paths.iter().filter_map(|p| self.figure(subject, rows, p)).collect();
            (!found.is_empty()).then(|| found.iter().sum::<f64>())
        };
        if figure.per.is_empty() {
            let (more, less) = (all(&figure.add), all(&figure.less));
            // What is taken away from something unknown, or is unknown itself, leaves no difference to print.
            return if figure.less.is_empty() { more } else { Some(more? - less?) };
        }
        let (of, per) = (all(&figure.of)?, all(&figure.per)?);
        (per != 0.).then(|| of / per)
    }

    fn row(&mut self, subject: &str, row: &Row, records: &[usize]) {
        let (def, db) = (self.def, self.db);
        let page = def.width;
        if let Some(h) = row.blank {
            self.tables.push(format!("{}    <TD WIDTH={page} HEIGHT={h}>&nbsp;</TD>\r\n   </TR>\r\n", open(0)));
            return;
        }
        if let Some(h) = row.line {
            let w = row.w.unwrap_or(page);
            let pct = if row.pct2 { "100%%" } else { "100%" };
            let body = if row.g == 0 {
                format!("    <TD WIDTH={w} HEIGHT={h} VALIGN=BOTTOM><HR WIDTH={pct}></TD>\r\n")
            } else {
                let total = row.g + w;
                format!(
                    "<TD WIDTH={total} vAlign=top ><TABLE WIDTH={total} vAlign=top cellspacing=\"0\" cellpadding=\"0\"><TR> \r\n    <TD WIDTH={} HEIGHT={h}>&nbsp;</TD>\r\n    <TD WIDTH={w} VALIGN=BOTTOM><HR WIDTH={pct}></TD>\r\n</TR></TABLE></TD>\r\n",
                    row.g
)
            };
            self.tables.push(format!("{}{body}   </TR>\r\n", open(row.g + w)));
            return;
        }
        let first = records.first().copied();
        let depth = match (&def.indent, first) {
            (Some(path), Some(r)) if subject == def.subject => db.value(subject, r, path).parse::<u32>().unwrap_or(0),
            _ => 0,
        };
        let mut body = String::new();
        let mut texts: Vec<String> = Vec::new();
        let mut width = 0;
        for (n, cell) in row.cells.iter().enumerate() {
            let value = if let Some(t) = &cell.t {
                t.clone()
            } else if let Some(v) = &cell.v {
                match v.as_str() {
                    "title" => self.name.to_owned(),
                    "notes" => self.context.notes.clone(),
                    _ => String::new(),
                }
            } else if let Some(path) = &cell.f {
                first.map(|r| self.format(path, &self.value(subject, r, path))).unwrap_or_default()
            } else if let Some(path) = &cell.sum {
                if matches!(def.formats.get(leaf(path)), Some(Format::Named(k)) if k == "per_day") {
                    "---".to_owned()
                } else {
                    match self.figure(subject, records, path) {
                        Some(total) => self.format(path, &total.to_string()),
                        None if path.starts_with('=') => String::new(),
                        None => self.format(path, "0"),
                    }
                }
            } else {
                String::new()
            };
            let mut gaps: Vec<u32> = Vec::new();
            if cell.g > 0 {
                gaps.push(cell.g);
            }
            let mut w = cell.w;
            for _ in 0..cell.lvl {
                gaps.push(20);
                w = w.saturating_sub(20);
            }
            if cell.i {
                for _ in 0..depth {
                    gaps.push(20);
                    w = w.saturating_sub(20);
                }
            }
            let total: u32 = gaps.iter().sum::<u32>() + w;
            width += total;
            let first_cell = n == 0;
            let empty = value.is_empty() && !cell.memo;
            // The standard behaviour puts the row height on the row's first cell: its spacers, or its content when it has some.
            let height = if first_cell && (!gaps.is_empty() || !empty) { format!(" HEIGHT={}", row.h) } else { String::new() };
            let content = if empty {
                format!("    <TD WIDTH={w}>&nbsp</TD>\r\n")
            } else {
                let align = match cell.a.as_deref() {
                    Some("R") => "ALIGN=RIGHT ",
                    Some("C") => "ALIGN=CENTER ",
                    _ => "",
                };
                let own_height = if gaps.is_empty() { height.as_str() } else { "" };
                let shown = if cell.memo {
                    format!("\r\n<!-- begin content -->\r\n{value}\r\n\r<!-- end content -->\r\n")
                } else if cell.b {
                    format!("<B>{}</B>", escape(&value))
                } else {
                    escape(&value)
                };
                format!("    <TD {align}VALIGN=TOP WIDTH={w}{own_height}><FONT SIZE='{}' FACE='Arial' COLOR='#000000'>{shown}</FONT></TD>\r\n", cell.s)
            };
            if gaps.is_empty() {
                body.push_str(&content);
            } else {
                body.push_str(&format!("<TD WIDTH={total} vAlign=top ><TABLE WIDTH={total} vAlign=top cellspacing=\"0\" cellpadding=\"0\"><TR> \r\n"));
                for g in &gaps {
                    let h = if first_cell { height.as_str() } else { "" };
                    body.push_str(&format!("    <TD WIDTH={g}{h}>&nbsp;</TD>\r\n"));
                }
                body.push_str(&content);
                body.push_str("</TR></TABLE></TD>\r\n");
            }
            let prefix = if cell.i { format!(" {}", "   ".repeat((depth + cell.lvl) as usize)) } else { String::new() };
            texts.push(if value.is_empty() { String::new() } else { format!("{prefix}{value}") });
        }
        self.tables.push(format!("{}{body}   </TR>\r\n", open(width)));
        if texts.iter().any(|t| !t.is_empty()) {
            self.lines.push(texts.iter().map(|t| delimited(t)).collect::<Vec<_>>().join(","));
        }
    }
}

fn open(width: u32) -> String {
    format!(" <TABLE BORDER=0 CELLPADDING=0 CELLSPACING=0 WIDTH={width}>\r\n   <TR>\r\n")
}

/// A value in the standard comma-delimited text: in single quotes when it holds a comma.
fn delimited(value: &str) -> String {
    if value.contains(',') { format!("'{value}'") } else { value.to_owned() }
}

/// Cell text in the standard HTML: markup characters escaped, a run of two or more spaces as non-breaking spaces.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            ' ' if (i > 0 && chars[i - 1] == ' ') || chars.get(i + 1) == Some(&' ') => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_definition_in_the_catalog_reads() {
        let entries = entries().unwrap();
        for e in entries.iter().filter(|e| e.definition.is_some()) {
            let (_, def) = definition(entries, &e.id).unwrap();
            // A figure a cell names is one the definition has.
            let text = e.definition.as_ref().unwrap().to_string();
            for (at, _) in text.match_indices("\"=") {
                let name: String = text[at + 2..].chars().take_while(|c| *c != '"').collect();
                assert!(def.figures.contains_key(&name), "{}: no figure {name}", e.id);
            }
        }
        let count = |own| entries.iter().filter(|e| e.definition.is_some() && e.own == own).count();
        assert_eq!((count(true), count(false)), (84, 13), "13 follow the standard outputs (RA-03 from RA-02's change), the rest are SAM's");
        assert_eq!(needs("RL-01").unwrap(), Needs { tables: ["SAMLOAD".to_owned()].into(), loading: Some("day".into()) });
        assert_eq!(needs("RS-01").unwrap(), Needs::default());
        assert!(catalog().unwrap().iter().any(|r| r.id == "RS-01" && r.group == ["Project Office", "Resources"] && r.runnable));
    }

    #[test]
    fn title_spaces_and_text_values_follow_compat() {
        assert_eq!(escape("RA-01  Resource Assignments, All"), "RA-01&nbsp;&nbsp;Resource Assignments, All");
        assert_eq!(delimited("RA-01  Resource Assignments, All Activities"), "'RA-01  Resource Assignments, All Activities'");
        assert_eq!(number(120.0), "120");
        assert_eq!(number(4.5), "4.5");
    }
}
