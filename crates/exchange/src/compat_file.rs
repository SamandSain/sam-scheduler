//! Projects taken out of a scheduling database as one exchange file, so that they come in on the same way as a file its owner exported:
//! with the options, codes, notes, costs and dates the reader of such files knows. The database holds the whole company; the file holds the
//! chosen projects and only what they use of the rest.
use crate::{Table, TextEncoding, XerDocument};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The tables of the file, in the order they are written, each with the columns that tell one row from another.
const ORDER: &[(&str, &[&str])] = &[
    ("CURRTYPE", &["curr_id"]), ("FUNDSRC", &["fund_id"]), ("UMEASURE", &["unit_id"]), ("OBS", &["obs_id"]), ("PHASE", &["phase_id"]), ("UDFTYPE", &["udf_type_id"]), ("UDFCODE", &["udf_code_id"]),
    ("FINTMPL", &["fintmpl_id"]), ("FINDATES", &["fin_dates_id"]), ("PROJECT", &["proj_id"]), ("CALENDAR", &["clndr_id"]), ("DOCCATG", &["doc_catg_id"]), ("DOCSTAT", &["doc_status_id"]), ("DOCUMENT", &["doc_id"]), ("PROJFUND", &["proj_fund_id"]),
    ("SCHEDOPTIONS", &["schedoptions_id"]), ("PROJWBS", &["wbs_id"]),
    ("BUDGCHNG", &["budg_chng_id"]), ("WBSBUDG", &["wbs_budg_id"]), ("ACCOUNT", &["acct_id"]), ("COSTTYPE", &["cost_type_id"]), ("ACTVTYPE", &["actv_code_type_id"]), ("ACTVCODE", &["actv_code_id"]),
    ("PCATTYPE", &["proj_catg_type_id"]), ("PCATVAL", &["proj_catg_id"]), ("RCATTYPE", &["rsrc_catg_type_id"]), ("RCATVAL", &["rsrc_catg_id"]), ("ROLECATTYPE", &["role_catg_type_id"]), ("ROLECATVAL", &["role_catg_id"]),
    ("ASGNMNTCATTYPE", &["asgnmnt_catg_type_id"]), ("ASGNMNTCATVAL", &["asgnmnt_catg_id"]), ("MEMOTYPE", &["memo_type_id"]), ("SHIFT", &["shift_id"]), ("SHIFTPER", &["shift_period_id"]),
    ("ROLES", &["role_id"]), ("RSRC", &["rsrc_id"]), ("RSRCROLE", &["rsrc_id", "role_id"]), ("RSRCRATE", &["rsrc_rate_id"]), ("ROLERATE", &["role_rate_id"]), ("RSRCCURVDATA", &["curv_id"]), ("PROJEST", &["proj_est_id"]),
    ("TASK", &["task_id"]), ("TASKFIN", &["fin_dates_id", "task_id"]), ("TASKPRED", &["task_pred_id"]), ("TASKRSRC", &["taskrsrc_id"]), ("PROJCOST", &["cost_item_id"]), ("TASKACTV", &["task_id", "actv_code_type_id"]),
    ("TASKPROC", &["proc_id"]), ("WBSMEMO", &["wbs_memo_id"]), ("TASKMEMO", &["memo_id"]), ("UDFVALUE", &["udf_type_id", "fk_id"]), ("PROJPCAT", &["proj_id", "proj_catg_type_id"]), ("RSRCRCAT", &["rsrc_id", "rsrc_catg_type_id"]),
    ("ROLERCAT", &["role_id", "role_catg_type_id"]), ("ASGNMNTACAT", &["taskrsrc_id", "asgnmnt_catg_type_id"]), ("TRSRCFIN", &["fin_dates_id", "taskrsrc_id"]), ("WBSRSRC", &["wbsrsrc_id"]), ("RISKTYPE", &["risk_type_id"]),
    ("PROJRISK", &["risk_id"]), ("TASKRISK", &["task_id", "risk_id"]), ("THRSPARM", &["thresh_parm_id"]), ("PROJTHRS", &["thresh_id"]), ("PROJISSU", &["issue_id"]), ("TASKDOC", &["taskdoc_id"]),
];

/// What the projects use of the company's tables: a row stays when one of these columns of a row that stays names it. (table, its number,
/// the number of the row above it, [(table, column)]). In an order in which one pass and a second for what stands above are enough.
type Use = (&'static str, &'static str, Option<&'static str>, &'static [(&'static str, &'static str)]);
const USED: &[Use] = &[
    ("RSRC", "rsrc_id", Some("parent_rsrc_id"), &[("TASKRSRC", "rsrc_id"), ("TASK", "rsrc_id"), ("PROJRISK", "rsrc_id"), ("PROJISSU", "rsrc_id"), ("WBSRSRC", "rsrc_id")]),
    ("ROLES", "role_id", Some("parent_role_id"), &[("TASKRSRC", "role_id"), ("RSRCROLE", "role_id"), ("WBSRSRC", "role_id")]),
    ("SHIFT", "shift_id", None, &[("RSRC", "shift_id")]),
    ("CALENDAR", "clndr_id", Some("base_clndr_id"), &[("PROJECT", "clndr_id"), ("TASK", "clndr_id"), ("RSRC", "clndr_id")]),
    ("ACTVCODE", "actv_code_id", Some("parent_actv_code_id"), &[("TASKACTV", "actv_code_id")]),
    ("PCATVAL", "proj_catg_id", Some("parent_proj_catg_id"), &[("PROJPCAT", "proj_catg_id")]),
    ("RCATVAL", "rsrc_catg_id", Some("parent_rsrc_catg_id"), &[("RSRCRCAT", "rsrc_catg_id")]),
    ("ROLECATVAL", "role_catg_id", Some("parent_role_catg_id"), &[("ROLERCAT", "role_catg_id")]),
    ("ASGNMNTCATVAL", "asgnmnt_catg_id", Some("parent_asgnmnt_catg_id"), &[("ASGNMNTACAT", "asgnmnt_catg_id")]),
    ("PCATTYPE", "proj_catg_type_id", None, &[("PCATVAL", "proj_catg_type_id")]),
    ("RCATTYPE", "rsrc_catg_type_id", None, &[("RCATVAL", "rsrc_catg_type_id")]),
    ("ROLECATTYPE", "role_catg_type_id", None, &[("ROLECATVAL", "role_catg_type_id")]),
    ("ASGNMNTCATTYPE", "asgnmnt_catg_type_id", None, &[("ASGNMNTCATVAL", "asgnmnt_catg_type_id")]),
    ("ACCOUNT", "acct_id", Some("parent_acct_id"), &[("PROJECT", "acct_id"), ("TASKRSRC", "acct_id"), ("PROJCOST", "acct_id")]),
    ("COSTTYPE", "cost_type_id", None, &[("PROJCOST", "cost_type_id")]),
    ("MEMOTYPE", "memo_type_id", None, &[("TASKMEMO", "memo_type_id"), ("WBSMEMO", "memo_type_id")]),
    ("RSRCCURVDATA", "curv_id", None, &[("TASKRSRC", "curv_id")]),
    ("OBS", "obs_id", Some("parent_obs_id"), &[("PROJWBS", "obs_id"), ("PROJTHRS", "obs_id"), ("PROJISSU", "obs_id")]),
    ("PHASE", "phase_id", None, &[("PROJWBS", "phase_id")]),
    ("UMEASURE", "unit_id", None, &[("RSRC", "unit_id")]),
    ("RISKTYPE", "risk_type_id", Some("parent_risk_type_id"), &[("PROJRISK", "risk_type_id")]),
    ("THRSPARM", "thresh_parm_id", None, &[("PROJTHRS", "thresh_parm_id"), ("PROJISSU", "thresh_parm_id")]),
    ("DOCCATG", "doc_catg_id", None, &[("DOCUMENT", "doc_catg_id")]),
    ("DOCSTAT", "doc_status_id", None, &[("DOCUMENT", "doc_status_id")]),
    ("FUNDSRC", "fund_id", Some("parent_fund_id"), &[("PROJFUND", "fund_id")]),
    ("FINDATES", "fin_dates_id", None, &[("TASKFIN", "fin_dates_id"), ("TRSRCFIN", "fin_dates_id")]),
];
/// The rows that follow a row of the company's: a resource's prices.
const FOLLOWS: &[(&str, &str, &str)] = &[("RSRCRATE", "rsrc_id", "RSRC"), ("RSRCRCAT", "rsrc_id", "RSRC"), ("RSRCROLE", "rsrc_id", "RSRC"), ("ROLERATE", "role_id", "ROLES"), ("ROLERCAT", "role_id", "ROLES"), ("SHIFTPER", "shift_id", "SHIFT")];
/// Columns about the row itself, which an exchange file does not have; an activity has them there too.
const AUDIT: &[&str] = &["create_date", "create_user", "update_date", "update_user", "delete_session_id", "delete_date"];

fn values(tables: &BTreeMap<&str, Table>, table: &str, column: &str) -> HashSet<String> {
    let Some(t) = tables.get(table) else { return HashSet::new() };
    let Ok(at) = t.field(column) else { return HashSet::new() };
    t.rows.iter().map(|r| r[at].clone()).filter(|v| !v.is_empty()).collect()
}

fn keep(tables: &mut BTreeMap<&str, Table>, table: &str, column: &str, wanted: &HashSet<String>) {
    if let Some(t) = tables.get_mut(table) && let Ok(at) = t.field(column) { t.rows.retain(|r| wanted.contains(&r[at])); }
}

/// The cell as such a file has it: a day with its minutes, hours as whole minutes give them, and no line ends.
fn cell(table: &str, field: &str, value: &str) -> String {
    let b = value.as_bytes();
    if b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && (b[10] == b' ' || b[10] == b'T') && b[13] == b':' && b[16] == b':' && b[..10].iter().all(|c| c.is_ascii_digit() || *c == b'-') {
        return format!("{} {}", &value[..10], &value[11..16]);
    }
    if field.ends_with("_hr_cnt") && let Ok(hours) = value.parse::<f64>() {
        let (minutes, whole) = (hours * 60., (hours * 60.).round());
        if whole.abs() <= f64::from(u32::MAX) && (whole - minutes).abs() <= minutes.abs() * f64::EPSILON * 4. { return sam_domain::work_time::format_minutes(whole as i64); }
    }
    let _ = table;
    if !value.contains(['\t', '\r', '\n']) { return value.to_owned(); }
    // The mark such a file has for the end of a line.
    value.replace("\r\n", "\u{7f}\u{7f}").replace(['\r', '\n'], "\u{7f}\u{7f}").replace('\t', " ")
}

/// `reads`: the tables of each chosen project, only the rows in use, as `compat_database` has them. `projects`: their numbers in the database.
pub fn write(reads: Vec<Vec<Table>>, projects: &[i64], release: Option<&str>) -> Result<Vec<u8>, String> {
    let chosen: HashSet<String> = projects.iter().map(i64::to_string).collect();
    let mut tables: BTreeMap<&str, Table> = BTreeMap::new();
    for read in reads {
        for table in read {
            let Some((name, key)) = ORDER.iter().find(|(name, _)| *name == table.name) else { continue };
            match tables.get_mut(name) {
                None => { tables.insert(name, table); }
                Some(have) => {
                    if have.fields != table.fields { return Err(format!("{name} has other columns for one of the projects.")); }
                    let at: Vec<usize> = key.iter().map(|k| table.field(k)).collect::<Result<_, _>>()?;
                    let seen: HashSet<Vec<&str>> = have.rows.iter().map(|r| at.iter().map(|i| r[*i].as_str()).collect()).collect();
                    let new: Vec<_> = table.rows.iter().filter(|r| !seen.contains(&at.iter().map(|i| r[*i].as_str()).collect::<Vec<_>>())).cloned().collect();
                    have.rows.extend(new);
                }
            }
        }
    }
    if tables.get("PROJECT").is_none_or(|t| t.rows.is_empty()) { return Err("The database gave no project.".into()); }
    // The projects' own rows.
    for (name, _) in ORDER {
        if ["ACTVTYPE", "CALENDAR", "UDFVALUE", "TASKPRED", "UDFTYPE", "UDFCODE"].contains(name) { continue; }
        keep(&mut tables, name, "proj_id", &chosen);
    }
    // A relationship with a project that stays behind stays too: the reader of the file says what it is tied to.
    if let Some(links) = tables.get_mut("TASKPRED") { let at = links.field("proj_id")?; links.rows.retain(|r| chosen.contains(&r[at])); }
    // What they use of the company's.
    for _ in 0..2 {
        for (table, number, above, users) in USED {
            let mut wanted: HashSet<String> = users.iter().flat_map(|(user, column)| values(&tables, user, column)).collect();
            let Some(t) = tables.get(table) else { continue };
            let (Ok(id), up) = (t.field(number), above.and_then(|above| t.field(above).ok())) else { continue };
            // The project's own calendars and code values stay whether something uses them or not.
            if let Ok(owner) = t.field("proj_id") { wanted.extend(t.rows.iter().filter(|r| chosen.contains(&r[owner])).map(|r| r[id].clone())); }
            if let Some(up) = up {
                let over: HashMap<&str, &str> = t.rows.iter().map(|r| (r[id].as_str(), r[up].as_str())).collect();
                let mut open: Vec<String> = wanted.iter().cloned().collect();
                while let Some(at) = open.pop() {
                    if let Some(one) = over.get(at.as_str()).filter(|one| !one.is_empty()) && wanted.insert((*one).to_owned()) { open.push((*one).to_owned()); }
                }
            }
            keep(&mut tables, table, number, &wanted);
        }
        for (table, column, of) in FOLLOWS {
            let Some(key) = USED.iter().find(|u| u.0 == *of).map(|u| u.1) else { continue };
            let wanted = values(&tables, of, key);
            keep(&mut tables, table, column, &wanted);
        }
    }
    // The kinds of activity codes: those whose values are used, and the projects' own.
    if let Some(types) = tables.get("ACTVTYPE") {
        let (id, owner) = (types.field("actv_code_type_id")?, types.field("proj_id")?);
        let mut wanted = values(&tables, "ACTVCODE", "actv_code_type_id");
        wanted.extend(types.rows.iter().filter(|r| chosen.contains(&r[owner])).map(|r| r[id].clone()));
        keep(&mut tables, "ACTVTYPE", "actv_code_type_id", &wanted);
    }
    // Own fields: the values on what is in the file, their kinds, and the choices of those.
    let on: BTreeMap<&str, HashSet<String>> = [("TASK", "task_id"), ("PROJWBS", "wbs_id"), ("RSRC", "rsrc_id"), ("TASKRSRC", "taskrsrc_id"), ("PROJECT", "proj_id"), ("PROJCOST", "cost_item_id"), ("PROJISSU", "issue_id"), ("PROJRISK", "risk_id"), ("TASKPROC", "proc_id")]
.into_iter().map(|(table, key)| (table, values(&tables, table, key))).collect();
    if let (Some(types), Some(rows)) = (tables.get("UDFTYPE"), tables.get("UDFVALUE")) {
        let (id, table) = (types.field("udf_type_id")?, types.field("table_name")?);
        let kinds: HashMap<String, String> = types.rows.iter().map(|r| (r[id].clone(), r[table].clone())).collect();
        let (kind, of) = (rows.field("udf_type_id")?, rows.field("fk_id")?);
        let kept: Vec<_> = rows.rows.iter().filter(|r| kinds.get(&r[kind]).and_then(|table| on.get(table.as_str())).is_some_and(|ids| ids.contains(&r[of]))).cloned().collect();
        if let Some(rows) = tables.get_mut("UDFVALUE") { rows.rows = kept; }
        let wanted = values(&tables, "UDFVALUE", "udf_type_id");
        keep(&mut tables, "UDFTYPE", "udf_type_id", &wanted);
        keep(&mut tables, "UDFCODE", "udf_type_id", &wanted);
    }
    for (name, table) in &mut tables {
        let kept: Vec<usize> = (0..table.fields.len()).filter(|i| *name == "TASK" && !table.fields[*i].starts_with("delete_") || !AUDIT.contains(&table.fields[*i].as_ref())).collect();
        table.rows = table.rows.iter().map(|r| kept.iter().map(|i| cell(name, &table.fields[*i], &r[*i])).collect()).collect();
        table.fields = kept.iter().map(|i| { let field = &table.fields[*i]; crate::xer_layout::spelled(name, field).map_or_else(|| field.clone(), Into::into) }).collect();
    }
    let currency = tables.get("CURRTYPE").and_then(|t| { let (rate, short) = (t.field("base_exch_rate").ok()?, t.field("curr_short_name").ok()?); t.rows.iter().find(|r| r[rate].parse::<f64>() == Ok(1.)).map(|r| r[short].clone()) }).unwrap_or_else(|| "USD".into());
    let release = release.filter(|r| r.chars().all(|c| c.is_ascii_digit() || c == '.') && !r.is_empty()).unwrap_or("22.12");
    let header: Vec<String> = ["ERMHDR", release, "", "Project", "", "", "", "Project Management", &currency].into_iter().map(str::to_owned).collect();
    let written = ORDER.iter().filter_map(|(name, _)| tables.get(name)).filter(|t| !t.rows.is_empty()).map(|t| (t, t.rows.iter().collect::<Vec<_>>()));
    XerDocument::encode_tables(&header, written, TextEncoding::Utf8)
}

/// The projects that go together because relationships tie them, among those of the database; each one alone otherwise. `links`: the numbers
/// of the two projects of every relationship.
pub fn tied(projects: &[i64], links: &[(i64, i64)]) -> Vec<Vec<i64>> {
    let mut group: BTreeMap<i64, i64> = projects.iter().map(|id| (*id, *id)).collect();
    for (a, b) in links {
        let (Some(x), Some(y)) = (group.get(a).copied(), group.get(b).copied()) else { continue };
        if x != y { let (low, high) = (x.min(y), x.max(y)); group.values_mut().filter(|g| **g == high).for_each(|g| *g = low); }
    }
    let mut out: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for (id, g) in group { out.entry(g).or_default().insert(id); }
    out.into_values().map(|ids| ids.into_iter().collect()).collect()
}
