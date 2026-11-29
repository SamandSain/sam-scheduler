//! One XER from several projects' own XER files: File > Export > XER with several projects selected, which
//! The standard behaviour writes as one file (groupcommit,: "The standard behaviour exports a project group / several projects to one XER
//! without refusing").
//!
//! Each part is the file SAM's export writes for one project alone. The joined file holds every selected
//! project's rows once, each shared dictionary row (currency, unit of measure, OBS, resource, role, global
//! calendar, code and user field types and values, shifts, curves...) once, and the relationships between the
//! selected projects. A part may also carry rows of a project outside the selection (the reference projects a
//! retained packet holds); those are written once, from the first part that carries them.
//!
//! IDs: an XER row ID is a reference inside the file only (the standard behaviour gives every row its own ID on import). The first
//! part keeps its IDs; a later part's rows get new IDs above every ID any part uses, so no two rows of one kind
//! share an ID. A shared dictionary row another part already wrote is not written again, and the references to it
//! point at the row written: by its key where the standard behaviour keeps one row per key (a Resource ID, a currency, a code type
//! name...), otherwise when every cell is the same. Which column names an ID of which kind follows the standard column
//! names (`task_id`, `pred_task_id`, `parent_wbs_id`, `base_clndr_id`, `fin_dates_id1`...); UDFVALUE.fk_id names a
//! row of the table its UDFTYPE names.
use crate::{Table, TextEncoding, XerDocument};
use sam_domain::workspace::InterprojectRelationship;
use std::collections::{BTreeSet, HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

/// One project's own XER file.
pub struct Part<'a> {
    /// The project the file was written for (its PROJECT proj_short_name).
    pub project: &'a str,
    pub bytes: &'a [u8],
    pub encoding: TextEncoding,
}

pub struct Joined {
    pub bytes: Vec<u8>,
    pub encoding: TextEncoding,
    pub projects: usize,
    pub activities: usize,
    pub relationships: usize,
    pub warnings: Vec<String>,
}

/// The ID column of each table that has one (the standard XER data map). `PROJRISK` is the name UDFTYPE gives the
/// risks a user field belongs to.
const KEYS: &[(&str, &str)] = &[
    ("ACCOUNT", "acct_id"), ("ACTVCODE", "actv_code_id"), ("ACTVTYPE", "actv_code_type_id"),
    ("ASGNMNTCATTYPE", "asgnmnt_catg_type_id"), ("ASGNMNTCATVAL", "asgnmnt_catg_id"), ("BUDGCHNG", "budg_chng_id"),
    ("CALENDAR", "clndr_id"), ("COSTTYPE", "cost_type_id"), ("CURRTYPE", "curr_id"), ("DOCCATG", "doc_catg_id"),
    ("DOCSTAT", "doc_status_id"), ("DOCUMENT", "doc_id"), ("FINDATES", "fin_dates_id"), ("FINTMPL", "fintmpl_id"),
    ("FUNDSRC", "fund_id"), ("LOCATION", "location_id"), ("MEMOTYPE", "memo_type_id"), ("OBS", "obs_id"),
    ("PCATTYPE", "proj_catg_type_id"), ("PCATVAL", "proj_catg_id"), ("PHASE", "phase_id"), ("PROJCOST", "cost_item_id"),
    ("PROJECT", "proj_id"), ("PROJEST", "proj_est_id"), ("PROJFUND", "proj_fund_id"), ("PROJISSU", "issue_id"),
    ("PROJTHRS", "thresh_id"), ("PROJWBS", "wbs_id"), ("PRORISK", "risk_id"), ("PROJRISK", "risk_id"),
    ("RCATTYPE", "rsrc_catg_type_id"), ("RCATVAL", "rsrc_catg_id"), ("RISKTYPE", "risk_type_id"),
    ("ROLECATTYPE", "role_catg_type_id"), ("ROLECATVAL", "role_catg_id"), ("ROLELIMIT", "rolelimit_id"),
    ("ROLERATE", "role_rate_id"), ("ROLES", "role_id"), ("RSRC", "rsrc_id"), ("RSRCCURV", "curv_id"),
    ("RSRCCURVDATA", "curv_id"), ("RSRCLEVELLIST", "rsrc_level_list_id"), ("RSRCRATE", "rsrc_rate_id"),
    ("SCHEDOPTIONS", "schedoptions_id"), ("SHIFT", "shift_id"), ("SHIFTPER", "shift_period_id"), ("TASK", "task_id"),
    ("TASKDOC", "taskdoc_id"), ("TASKMEMO", "memo_id"), ("TASKPRED", "task_pred_id"), ("TASKPROC", "proc_id"),
    ("TASKRSRC", "taskrsrc_id"), ("THRSPARM", "thresh_parm_id"), ("UDFCODE", "udf_code_id"), ("UDFTYPE", "udf_type_id"),
    ("UMEASURE", "unit_id"), ("WBSBUDG", "wbs_budg_id"), ("WBSMEMO", "wbs_memo_id"), ("WBSRSRC", "wbsrsrc_id"),
    ("WBSSTEP", "wbs_step_id"),
];

/// Tables whose rows have no ID of their own (each row is the pair or triple of IDs it joins).
const COMPOSITE: &[&str] = &[
    "TASKACTV", "RSRCROLE", "UDFVALUE", "PROJPCAT", "RSRCRCAT", "ROLERCAT", "ASGNMNTACAT", "TASKNOTE", "TASKFDBK",
    "TASKUSER", "APPLYACTOPTIONS", "WBSRSRC_QTY", "TASKFIN", "TRSRCFIN", "ISSUHIST",
];

/// The enterprise dictionaries: a row belongs to no project, whatever it refers to (a resource on a project
/// calendar is still the database's resource).
const DICTIONARIES: &[&str] = &[
    "CURRTYPE", "UMEASURE", "OBS", "PHASE", "UDFTYPE", "UDFCODE", "FINTMPL", "FINDATES", "ACCOUNT", "COSTTYPE",
    "PCATTYPE", "PCATVAL", "RCATTYPE", "RCATVAL", "ROLECATTYPE", "ROLECATVAL", "ASGNMNTCATTYPE", "ASGNMNTCATVAL",
    "MEMOTYPE", "SHIFT", "SHIFTPER", "ROLES", "RSRC", "RSRCROLE", "RSRCRATE", "ROLERATE", "ROLELIMIT",
    "RSRCCURVDATA", "RSRCRCAT", "ROLERCAT", "RISKTYPE", "THRSPARM", "DOCCATG", "DOCSTAT", "FUNDSRC", "LOCATION",
    "NONWORK",
];

/// The key of the dictionaries the standard behaviour keeps one row per key in. Every other shared row is the same row only when
/// all its cells are.
const NATURAL: &[(&str, &[&str])] = &[
    ("CURRTYPE", &["curr_short_name"]),
    ("UMEASURE", &["unit_abbrev"]),
    ("RSRC", &["rsrc_short_name"]),
    ("ROLES", &["role_short_name"]),
    ("UDFTYPE", &["table_name", "udf_type_label"]),
    ("MEMOTYPE", &["memo_type"]),
    ("PCATTYPE", &["proj_catg_type"]),
    ("RCATTYPE", &["rsrc_catg_type"]),
    ("ROLECATTYPE", &["role_catg_type"]),
    ("ASGNMNTCATTYPE", &["asgnmnt_catg_type"]),
    ("COSTTYPE", &["cost_type"]),
    ("RSRCCURVDATA", &["curv_name"]),
    ("SHIFT", &["shift_name"]),
    ("PHASE", &["phase_name"]),
    ("ACTVTYPE", &["actv_code_type", "actv_code_type_scope"]),
    ("ACTVCODE", &["actv_code_type_id", "parent_actv_code_id", "short_name"]),
    ("ACCOUNT", &["parent_acct_id", "acct_short_name"]),
    ("OBS", &["parent_obs_id", "obs_name"]),
];

/// The role a column name gives an ID before the kind it names (`pred_task_id` is a task's, `parent_wbs_id` a WBS
/// element's, `base_clndr_id` a calendar's, `last_fin_dates_id` a financial period's).
const PREFIXES: &[&str] = &["pred_", "parent_", "base_", "orig_", "source_", "sum_base_", "last_", "ts_approve_", "checkout_"];

fn id_base(column: &str) -> Option<&str> {
    let base = column.trim_end_matches(|c: char| c.is_ascii_digit());
    base.ends_with("_id").then_some(base)
}

/// A table of the standard (the standard XER data map, or one release writes beside it). SAM's own tables (SAMRISK, SAMRISKLVL) hold
/// SAM's IDs, which no row names; they are written as their part has them.
fn compat_table(name: &str) -> bool {
    KEYS.iter().any(|(table, _)| *table == name) || COMPOSITE.contains(&name) || DICTIONARIES.contains(&name)
        || crate::xer_structure::is_vendor_table(name)
}

fn primary_key(table: &Table) -> Option<usize> {
    if COMPOSITE.contains(&table.name.as_str()) || !compat_table(&table.name) {
        return None;
    }
    match KEYS.iter().find(|(name, _)| *name == table.name) {
        Some((_, key)) => table.field(key).ok(),
        None => table.fields.first().filter(|f| id_base(f) == Some(f.as_str())).map(|_| 0),
    }
}

/// The kind of ID a column holds: the ID column of the table that defines it.
fn kind_of(column: &str, defined: &BTreeSet<String>) -> Option<String> {
    let base = id_base(column)?;
    if column == "fk_id" {
        return None;
    }
    if defined.contains(base) {
        return Some(base.to_owned());
    }
    PREFIXES.iter().find_map(|prefix| base.strip_prefix(prefix).filter(|rest| defined.contains(*rest)).map(str::to_owned))
}

/// The order of table names across parts: each part's order kept, a new name placed after the name before it in its part.
fn merged_order(parts: &[Vec<String>]) -> Vec<String> {
    let mut order: Vec<String> = vec![];
    for names in parts {
        let mut after: Option<usize> = None;
        for name in names {
            match order.iter().position(|n| n == name) {
                Some(at) => after = Some(at),
                None => {
                    let at = after.map_or(order.len(), |a| a + 1);
                    order.insert(at, name.clone());
                    after = Some(at);
                }
            }
        }
    }
    order
}

/// A parsed part with the kind of every ID cell.
struct Doc {
    project: String,
    header: Vec<String>,
    tables: Vec<Table>,
    /// proj_id -> proj_short_name of the part's PROJECT rows.
    codes: HashMap<String, String>,
    /// Per table: the kind of each column.
    kinds: Vec<Vec<Option<String>>>,
    /// Per table: (fk_id column, udf_type_id column) of UDFVALUE.
    fk: Vec<Option<(usize, usize)>>,
    /// udf_type_id -> the kind of the rows its values belong to.
    udf_kinds: HashMap<String, String>,
}

impl Doc {
    fn kind(&self, t: usize, row: &[String], c: usize) -> Option<&str> {
        if let Some((fk, udf)) = self.fk[t]
            && fk == c
        {
            return self.udf_kinds.get(&row[udf]).map(String::as_str);
        }
        self.kinds[t][c].as_deref()
    }
}

type Key = (String, String);

#[derive(Default)]
struct State {
    keep: Vec<Vec<bool>>,
    map: HashMap<Key, String>,
    /// Rows of a project another part writes: their ID, with the identity the writing part gives it.
    pending: Vec<(Key, Option<(String, String, String)>)>,
    dropped: HashSet<Key>,
    owner_of: HashMap<Key, String>,
}

struct Ids {
    next: HashMap<String, i64>,
}

impl Ids {
    fn fresh(&mut self, kind: &str) -> String {
        let next = self.next.entry(kind.to_owned()).or_insert(1);
        let value = *next;
        *next += 1;
        value.to_string()
    }
}

/// A value as written: its new ID when the part's rows were renumbered, the first part's own otherwise.
fn mapped(state: &State, first: bool, kind: &str, value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    match state.map.get(&(kind.to_owned(), value.to_owned())) {
        Some(new) => new.clone(),
        None if first => value.to_owned(),
        // Not decided yet: unlike any written row.
        None => format!("\u{1}{value}"),
    }
}

/// The identity of a project's row that another part writes: a project by its code, an activity by its project and
/// Activity ID, a project calendar by its project and name.
fn identity(table: &Table, row: &[String], owner: &str) -> Option<(String, String, String)> {
    let column = match table.name.as_str() {
        "PROJECT" => return Some(("PROJECT".into(), owner.into(), String::new())),
        "TASK" => "task_code",
        "CALENDAR" => "clndr_name",
        _ => return None,
    };
    table.field(column).ok().map(|c| (table.name.clone(), owner.into(), row[c].clone()))
}

/// Rows in an order where a parent (the row a column of the table's own ID kind names) comes before its children.
fn parents_first(table: &Table, pk: Option<usize>, kinds: &[Option<String>]) -> Vec<usize> {
    let Some(pk) = pk else { return (0..table.rows.len()).collect() };
    let own = kinds[pk].clone();
    let parents: Vec<usize> = (0..table.fields.len()).filter(|&c| c != pk && kinds[c].is_some() && kinds[c] == own).collect();
    if parents.is_empty() {
        return (0..table.rows.len()).collect();
    }
    let index: HashMap<&str, usize> = table.rows.iter().enumerate().map(|(i, row)| (row[pk].as_str(), i)).collect();
    let mut depth = vec![0usize; table.rows.len()];
    for (i, depth) in depth.iter_mut().enumerate() {
        let mut at = i;
        let mut steps = 0;
        while steps < table.rows.len()
            && let Some(&parent) = parents.iter().find_map(|&c| index.get(table.rows[at][c].as_str()).filter(|&&p| p != at))
        {
            at = parent;
            steps += 1;
        }
        *depth = steps;
    }
    let mut order: Vec<usize> = (0..table.rows.len()).collect();
    order.sort_by_key(|&i| depth[i]);
    order
}

/// Join the parts into one XER. `links` are the selected projects' relationships to each other's activities; each
/// whose two activities are in the file and that no part already writes becomes a TASKPRED row of the successor's
/// project.
pub fn join(parts: &[Part<'_>], links: &[InterprojectRelationship]) -> Result<Joined> {
    if parts.is_empty() {
        return Err("Select at least one project to export.".into());
    }
    let selected: BTreeSet<&str> = parts.iter().map(|p| p.project).collect();
    let encoding = if parts.iter().all(|p| matches!(p.encoding, TextEncoding::Windows1252)) { TextEncoding::Windows1252 } else { TextEncoding::Utf8 };
    let mut parsed = Vec::with_capacity(parts.len());
    for part in parts {
        let (doc, _) = XerDocument::parse_as_compat_loads(part.bytes.to_vec(), part.encoding).map_err(|e| format!("The XER of {}: {e}", part.project))?;
        parsed.push((part.project.to_owned(), doc));
    }
    // The kinds of ID the files define: each table's ID column.
    let defined: BTreeSet<String> = parsed.iter()
.flat_map(|(_, doc)| doc.tables.iter().filter_map(|t| primary_key(t).map(|pk| t.fields[pk].clone())))
.collect();
    let mut docs = Vec::with_capacity(parsed.len());
    for (project, doc) in parsed {
        let mut codes = HashMap::new();
        if let Ok(projects) = doc.table("PROJECT") {
            let (id, code) = (projects.field("proj_id")?, projects.field("proj_short_name")?);
            codes.extend(projects.rows.iter().map(|row| (row[id].clone(), row[code].clone())));
        }
        if !codes.values().any(|code| *code == project) {
            return Err(format!("The XER written for project {project} holds no PROJECT row of it."));
        }
        let kinds: Vec<Vec<Option<String>>> = doc.tables.iter()
.map(|t| t.fields.iter().map(|f| if compat_table(&t.name) { kind_of(f, &defined) } else { None }).collect())
.collect();
        let fk = doc.tables.iter().map(|t| match (t.field("fk_id"), t.field("udf_type_id")) {
            (Ok(fk), Ok(udf)) if t.name == "UDFVALUE" => Some((fk, udf)),
            _ => None,
        }).collect();
        let mut udf_kinds = HashMap::new();
        if let Ok(types) = doc.table("UDFTYPE")
            && let (Ok(id), Ok(name)) = (types.field("udf_type_id"), types.field("table_name"))
        {
            for row in &types.rows {
                if let Some((_, key)) = KEYS.iter().find(|(table, _)| *table == row[name])
                    && defined.contains(*key)
                {
                    udf_kinds.insert(row[id].clone(), (*key).to_owned());
                }
            }
        }
        docs.push(Doc { project, header: doc.header.clone(), tables: doc.tables, codes, kinds, fk, udf_kinds });
    }
    // New IDs start above every ID of its kind any part holds.
    let mut ids = Ids { next: HashMap::new() };
    for doc in &docs {
        for (t, table) in doc.tables.iter().enumerate() {
            for row in &table.rows {
                for (c, value) in row.iter().enumerate() {
                    if let Some(kind) = doc.kind(t, row, c)
                        && let Ok(number) = value.parse::<i64>()
                    {
                        let next = ids.next.entry(kind.to_owned()).or_insert(1);
                        *next = (*next).max(number.saturating_add(1));
                    }
                }
            }
        }
    }

    // Which rows each part writes, and the new ID of each.
    let mut states: Vec<State> = (0..docs.len()).map(|_| State::default()).collect();
    let mut natural: HashMap<(String, String, String), String> = HashMap::new();
    let mut registry: HashMap<(String, String), (usize, Option<String>, Vec<String>)> = HashMap::new();
    let mut reference_provider: HashMap<String, usize> = HashMap::new();
    let mut warnings = BTreeSet::new();
    for (k, doc) in docs.iter().enumerate() {
        let state = &mut states[k];
        state.keep = doc.tables.iter().map(|t| vec![false; t.rows.len()]).collect();
        for (t, table) in doc.tables.iter().enumerate() {
            let pk = primary_key(table);
            let proj = table.field("proj_id").ok();
            let code = (table.name == "PROJECT").then(|| table.field("proj_short_name").ok()).flatten();
            let natural_key = NATURAL.iter().find(|(name, _)| *name == table.name)
.and_then(|(_, columns)| columns.iter().map(|c| table.field(c).ok()).collect::<Option<Vec<_>>>());
            let dictionary = DICTIONARIES.contains(&table.name.as_str());
            for r in parents_first(table, pk, &doc.kinds[t]) {
                let row = &table.rows[r];
                let pk_key = pk.and_then(|pk| doc.kinds[t][pk].clone().map(|kind| (kind, row[pk].clone())));
                let owner = if let Some(code) = code {
                    Some(row[code].clone())
                } else if let Some(proj) = proj.filter(|&p| !row[p].is_empty()) {
                    doc.codes.get(&row[proj]).cloned()
                } else if !dictionary {
                    (0..row.len()).find_map(|c| doc.kind(t, row, c).and_then(|kind| state.owner_of.get(&(kind.to_owned(), row[c].clone())).cloned()))
                } else {
                    None
                };
                if let (Some(owner), Some(key)) = (&owner, &pk_key) {
                    state.owner_of.insert(key.clone(), owner.clone());
                }
                let keep = match &owner {
                    Some(owner) if *owner == doc.project => true,
                    Some(owner) if selected.contains(owner.as_str()) => false,
                    Some(owner) => match reference_provider.get(owner) {
                        Some(&provider) if provider != k => false,
                        _ => {
                            reference_provider.insert(owner.clone(), k);
                            true
                        }
                    },
                    None => {
                        // A shared row of a project another part writes goes with it (a dictionary row is the
                        // database's, and is written once whatever it refers to).
                        let child_of_dropped = !dictionary && (0..row.len()).any(|c| doc.kind(t, row, c)
.is_some_and(|kind| state.dropped.contains(&(kind.to_owned(), row[c].clone()))));
                        if child_of_dropped {
                            if let Some(key) = &pk_key {
                                state.dropped.insert(key.clone());
                                state.pending.push((key.clone(), None));
                            }
                            continue;
                        }
                        let cells: Vec<String> = row.iter().enumerate()
.map(|(c, value)| match doc.kind(t, row, c) {
                                Some(kind) => mapped(&*state, k == 0, kind, value),
                                None => value.clone(),
                            })
.collect();
                        let rest: Vec<String> = cells.iter().enumerate().filter(|(c, _)| Some(*c) != pk).map(|(_, v)| v.clone()).collect();
                        let key = match &natural_key {
                            Some(columns) => columns.iter().map(|&c| cells[c].as_str()).collect::<Vec<_>>().join("\t"),
                            None => rest.join("\t"),
                        };
                        match registry.get(&(table.name.clone(), key.clone())) {
                            Some((provider, written, before)) if *provider != k => {
                                if let (Some(key), Some(written)) = (&pk_key, written) {
                                    state.map.insert(key.clone(), written.clone());
                                }
                                if *before != rest {
                                    let shown = natural_key.as_ref().and_then(|c| c.last()).map_or_else(String::new, |&c| format!(" {}", row[c]));
                                    warnings.insert(format!(
                                        "{}{shown}: the projects' files hold it differently; the XER carries it once, as the file of {} has it (a database holds one such row).",
                                        table.name, docs[*provider].project
));
                                }
                                continue;
                            }
                            Some(_) => true,
                            None => {
                                let written = pk_key.as_ref().map(|(kind, old)| if k == 0 { old.clone() } else { ids.fresh(kind) });
                                if let (Some(key), Some(new)) = (&pk_key, &written) {
                                    state.map.insert(key.clone(), new.clone());
                                }
                                registry.insert((table.name.clone(), key), (k, written, rest));
                                state.keep[t][r] = true;
                                continue;
                            }
                        }
                    }
                };
                if keep {
                    state.keep[t][r] = true;
                    if let Some(key) = &pk_key
                        && !state.map.contains_key(key)
                    {
                        let new = if k == 0 { key.1.clone() } else { ids.fresh(&key.0) };
                        if let Some(identity) = owner.as_deref().and_then(|owner| identity(table, row, owner)) {
                            natural.insert(identity, new.clone());
                        }
                        state.map.insert(key.clone(), new);
                    }
                } else if let Some(key) = &pk_key {
                    state.dropped.insert(key.clone());
                    state.pending.push((key.clone(), owner.as_deref().and_then(|owner| identity(table, row, owner))));
                }
            }
        }
    }
    // A row another part writes is referred to by that part's ID for it (a project by its code, an activity by its
    // project and Activity ID); anything else of it by an ID no written row has.
    for state in &mut states {
        for (key, identity) in std::mem::take(&mut state.pending) {
            let new = identity.and_then(|identity| natural.get(&identity).cloned()).unwrap_or_else(|| ids.fresh(&key.0));
            state.map.insert(key, new);
        }
    }

    // Write: each table's columns are every part's, in order; a part without a column leaves it blank.
    let order = merged_order(&docs.iter().map(|doc| doc.tables.iter().map(|t| t.name.clone()).collect()).collect::<Vec<_>>());
    let mut out: Vec<Table> = order.iter().map(|name| Table { name: name.clone(), fields: vec![], rows: vec![] }).collect();
    for (k, doc) in docs.iter().enumerate() {
        let state = &mut states[k];
        for (t, table) in doc.tables.iter().enumerate() {
            let at = order.iter().position(|n| *n == table.name).ok_or("table order")?;
            let target = &mut out[at];
            let positions: Vec<usize> = table.fields.iter().map(|field| match target.fields.iter().position(|f| f == field) {
                Some(p) => p,
                None => {
                    target.fields.push(field.clone());
                    for row in &mut target.rows {
                        row.push(String::new());
                    }
                    target.fields.len() - 1
                }
            }).collect();
            for (r, row) in table.rows.iter().enumerate() {
                if !state.keep[t][r] {
                    continue;
                }
                let mut written = vec![String::new(); target.fields.len()];
                for (c, value) in row.iter().enumerate() {
                    written[positions[c]] = match doc.kind(t, row, c) {
                        Some(kind) if !value.is_empty() => {
                            let key = (kind.to_owned(), value.clone());
                            match state.map.get(&key) {
                                Some(new) => new.clone(),
                                None if k == 0 => value.clone(),
                                None => {
                                    let new = ids.fresh(kind);
                                    state.map.insert(key, new.clone());
                                    new
                                }
                            }
                        }
                        _ => value.clone(),
                    };
                }
                target.rows.push(written);
            }
        }
    }
    // The relationships between the selected projects that no part writes (a project made in SAM keeps them beside
    // its own relationships) as expected: a TASKPRED row of the successor's project.
    if !links.is_empty() {
        let at = match out.iter().position(|t| t.name == "TASKPRED") {
            Some(at) => at,
            None => {
                let after = out.iter().position(|t| t.name == "TASK").map_or(out.len(), |p| p + 1);
                out.insert(after, Table { name: "TASKPRED".into(), fields: vec![], rows: vec![] });
                after
            }
        };
        let table = &mut out[at];
        for field in ["task_pred_id", "task_id", "pred_task_id", "proj_id", "pred_proj_id", "pred_type", "lag_hr_cnt"] {
            if !table.fields.iter().any(|f| f == field) {
                table.fields.push(field.into());
                for row in &mut table.rows {
                    row.push(String::new());
                }
            }
        }
        let col = |name: &str| table.fields.iter().position(|f| f == name).unwrap_or(0);
        let (id, task, pred, proj, pred_proj, kind, lag) =
            (col("task_pred_id"), col("task_id"), col("pred_task_id"), col("proj_id"), col("pred_proj_id"), col("pred_type"), col("lag_hr_cnt"));
        let mut present: HashSet<(String, String)> = table.rows.iter().map(|row| (row[task].clone(), row[pred].clone())).collect();
        let project = |code: &str| natural.get(&("PROJECT".to_owned(), code.to_owned(), String::new())).cloned();
        let activity = |code: &str, activity: &str| natural.get(&("TASK".to_owned(), code.to_owned(), activity.to_owned())).cloned();
        for link in links {
            let (Some(successor_project), Some(predecessor_project), Some(successor), Some(predecessor)) = (
                project(&link.successor.project),
                project(&link.predecessor.project),
                activity(&link.successor.project, &link.successor.activity),
                activity(&link.predecessor.project, &link.predecessor.activity),
) else {
                continue;
            };
            if !present.insert((successor.clone(), predecessor.clone())) {
                continue;
            }
            let mut row = vec![String::new(); table.fields.len()];
            row[id] = ids.fresh("task_pred_id");
            row[task] = successor;
            row[pred] = predecessor;
            row[proj] = successor_project;
            row[pred_proj] = predecessor_project;
            row[kind] = if link.relationship_type.starts_with("PR_") { link.relationship_type.clone() } else { format!("PR_{}", link.relationship_type) };
            row[lag] = link.lag_hours.to_string();
            table.rows.push(row);
        }
    }
    out.retain(|table| !table.rows.is_empty());
    let count = |name: &str| out.iter().find(|t| t.name == name).map_or(0, |t| t.rows.len());
    let (projects, activities, relationships) = (count("PROJECT"), count("TASK"), count("TASKPRED"));
    let header = docs.first().map(|doc| doc.header.clone()).unwrap_or_default();
    let bytes = XerDocument::encode_tables(&header, out.iter().map(|t| (t, t.rows.iter().collect())), encoding)?;
    if docs.len() > 1 {
        warnings.insert(format!(
            "One XER holds the {} projects, each as its own XER export writes it, with shared dictionary rows once and IDs renumbered so none repeat (every row gets its own ID on import).",
            docs.len()
));
    }
    Ok(Joined { bytes, encoding, projects, activities, relationships, warnings: warnings.into_iter().collect() })
}
