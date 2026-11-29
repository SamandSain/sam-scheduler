//! risks in and out of an XER: the PRORISK table and the RISKTYPE category tree.
//!
//! Source: The standard XER Import/Export Data Map Guide (Project), PRORISK and RISKTYPE; the 22 PRORISK columns and the 4
//! `response_type` and the probability columns are spelled; whether `pre_rsp_*` are the values SAM scores with;
//! whether the standard behaviour accepts the IDs SAM allocates. The guide's `Notes` label differs between releases (`notes`, `Note`,
//! `note`) while the database column stays `notes`; only `notes` is read until a native file shows another spelling.
//!
//! Mapping (SAM field <- PRORISK column): id <- `risk_code` (else `R<risk_id>`), name <- `risk_name`, description <-
//! `risk_desc`, cause <- `risk_cause`, effect <- `risk_effect`, response plan <- `response_text`, status <-
//! `status_code` (the text after the last `_`, compared without case), category <- the RISKTYPE named by
//! `risk_type_id`, owner <- the RSRC short name of `rsrc_id`, date identified <- the date of `add_date`, probability /
//! cost impact / schedule impact <- `pre_rsp_prblty` / `pre_rsp_cost_prblty` / `pre_rsp_schd_prblty` (a level label, or
//! a level value); gapsF2b: type <- `risk_to_type` (Threat / Opportunity, the text after the last `_`), response type
//! <- `response_type`, post-response probability / cost / schedule <- `post_rsp_prblty` / `post_rsp_cost_prblty` /
//! `post_rsp_schd_prblty`, notes <- `notes`. Everything else, and every cell as written, stays in the risk's `CompatRisk`
//! extension and goes back unchanged unless the SAM field it was mapped into was edited. A risk imported before a
//! column was mapped (its `mapped` has no entry for it) keeps the file's cell while the SAM field stays empty.
use crate::{project_export::Record, XerDocument};
use sam_domain::risk::{CompatRisk, ProjectRisk, RiskMatrix, RiskStatus};
use std::collections::{BTreeMap, BTreeSet};

/// and the 25.12 export a reference case compat-export.xer, both from the 25.12 release, and the public 17.12 Harbour Pointe file), with the 23 columns
/// below in the standard order (`risk_descr` is a second description column the standard behaviour writes empty). The standard data map guide names the table
/// `PRORISK`, which SAM wrote before; a file that holds it is still read, and an export writes `PROJRISK`.
pub const TABLE: &str = "PROJRISK";
pub const LEGACY_TABLE: &str = "PRORISK";
pub const PRORISK_FIELDS: [&str; 23] = [
    "risk_id", "risk_code", "proj_id", "add_date", "status_code", "risk_name", "risk_type_id", "rsrc_id", "risk_desc", "risk_to_type",
    "identified_by_id", "response_type", "response_text", "pre_rsp_prblty", "pre_rsp_schd_prblty", "pre_rsp_cost_prblty",
    "post_rsp_prblty", "post_rsp_schd_prblty", "post_rsp_cost_prblty", "risk_cause", "risk_effect", "notes", "risk_descr",
];

/// The name the risk table of `xer` has: The standard `PROJRISK`, else the legacy `PRORISK`, else `PROJRISK` (a file with neither).
pub fn table_of(xer: &XerDocument) -> &'static str {
    if xer.table(TABLE).is_ok() { TABLE } else if xer.table(LEGACY_TABLE).is_ok() { LEGACY_TABLE } else { TABLE }
}

/// came out as Managed. SAM's own Accepted and Closed therefore write RS_Manage, the cell the standard upgrade script turned the old Closed into
/// (ORPPM_case2.sql UPDATE_RISK).
pub fn status_cell(status: RiskStatus) -> String {
    format!("RS_{}", match status {
        RiskStatus::Proposed => "Propose",
        RiskStatus::Open => "Open",
        RiskStatus::Active => "Active",
        RiskStatus::Rejected => "Reject",
        RiskStatus::Impacted => "Impact",
        RiskStatus::Managed => "Manage",
        RiskStatus::Accepted | RiskStatus::Closed => "Manage",
    })
}

/// The standard cell for a risk Type (RT_Threat and RT_Opport are in the standard exports).
pub fn type_cell(kind: sam_domain::risk::RiskType) -> &'static str {
    match kind {
        sam_domain::risk::RiskType::Threat => "RT_Threat",
        sam_domain::risk::RiskType::Opportunity => "RT_Opport",
    }
}

/// The standard cell for a Response Type: RP_Avoid, RP_Trans, RP_Reduce, RP_Accept, RP_Exploit, RP_Facil, RP_Enhance, RP_Reject (the 22.12 release's database views, migrate
/// sspm_px_rpt_src.sql RISKRESPONSEPLAN; a 25.12 probe confirmed RP_Trans, RP_Avoid, RP_Accept and RP_Reduce, and showed the longer RP_Transfer
/// and RP_Facilitate are not recognised). Any other text as it is.
pub fn response_cell(label: &str) -> String {
    match label {
        "Transfer" => "RP_Trans".to_owned(),
        "Facilitate" => "RP_Facil".to_owned(),
        _ if sam_domain::risk::RESPONSE_TYPES.contains(&label) => format!("RP_{label}"),
        _ => label.to_owned(),
    }
}

/// The standard code for a probability or impact level of the standard six (VH, H, M, L, VL, N; the 25.12 probe's N came out as Negligible in the XML export), else None.
pub fn level_cell(label: &str) -> Option<&'static str> {
    Some(match label.trim().to_ascii_lowercase().as_str() {
        "very high" => "VH",
        "high" => "H",
        "medium" => "M",
        "low" => "L",
        "very low" => "VL",
        "negligible" => "N",
        _ => return None,
    })
}

fn level_name(code: &str) -> Option<&'static str> {
    Some(match code.trim().to_ascii_uppercase().as_str() {
        "VH" => "Very High",
        "H" => "High",
        "M" => "Medium",
        "L" => "Low",
        "VL" => "Very Low",
        "N" => "Negligible",
        _ => return None,
    })
}

/// A Response Type cell without the standard prefix (RP_Reduce, or the RR_ SAM's older inputs used): the text SAM keeps.
fn response_of(cell: &str) -> String {
    let t = cell.trim();
    let t = t.strip_prefix("RP_").or_else(|| t.strip_prefix("RR_")).unwrap_or(t);
    match t {
        "Trans" => "Transfer",
        "Facil" => "Facilitate",
        _ => t,
    }
.to_owned()
}
const FIRST_RISK_ID: usize = 4001;
const FIRST_TYPE_ID: usize = 8001;

fn plain_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// The status a standard behaviour `status_code` stands for: the text after the last `_`, compared without case.
pub fn status_of_text(code: &str) -> Option<RiskStatus> {
    status_of(code)
}

fn status_of(code: &str) -> Option<RiskStatus> {
    match code.rsplit('_').next().unwrap_or(code).trim().to_ascii_lowercase().as_str() {
        "proposed" | "propose" => Some(RiskStatus::Proposed),
        "open" => Some(RiskStatus::Open),
        "accepted" | "accept" => Some(RiskStatus::Accepted),
        "rejected" | "reject" => Some(RiskStatus::Rejected),
        "impacted" | "impact" => Some(RiskStatus::Impacted),
        "closed" | "close" => Some(RiskStatus::Closed),
        "active" => Some(RiskStatus::Active),
        "managed" | "manage" => Some(RiskStatus::Managed),
        _ => None,
    }
}

/// The matrix level a raw probability or impact cell names: the label (without case), else the level whose value the
/// cell's whole number equals.
fn level_label(levels: &[sam_domain::risk::Level], raw: &str) -> Option<String> {
    let raw = raw.trim();
    levels
.iter()
.find(|l| l.label.eq_ignore_ascii_case(raw))
        // The standard codes (VH, H, M, L, VL, N) name the level of that label.
.or_else(|| level_name(raw).and_then(|name| levels.iter().find(|l| l.label.eq_ignore_ascii_case(name))))
.or_else(|| raw.parse::<u32>().ok().and_then(|n| levels.iter().find(|l| l.value == n)))
.map(|l| l.label.clone())
}

/// The cell of a level: The standard code when the level is one of the standard six names (what the standard behaviour writes), else the level's number.
fn level_text(levels: &[sam_domain::risk::Level], label: &str, what: &str) -> Result<String, String> {
    let level = levels.iter().find(|l| l.label == label).ok_or_else(|| format!("{what} {label:?} is not a level of the scoring matrix"))?;
    Ok(level_cell(&level.label).map_or_else(|| level.value.to_string(), str::to_owned))
}

fn date_of(add_date: &str) -> Option<String> {
    let day = add_date.get(..10)?;
    let parsed = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    (parsed.format("%Y-%m-%d").to_string() == day && day >= "1900-01-01").then(|| day.to_owned())
}

fn selected_project(xer: &XerDocument) -> Option<String> {
    let table = xer.table("PROJECT").ok()?;
    let id = table.field("proj_id").ok()?;
    let flag = table.field("project_flag").ok();
    let marked = table.rows.iter().filter(|r| flag.is_some_and(|f| r.get(f).map(String::as_str) == Some("Y")));
    marked.map(|r| r[id].clone()).next().or_else(|| (table.rows.len() == 1).then(|| table.rows[0][id].clone()))
}

/// What the PRORISK table of `xer` holds, as SAM risks with their extension, plus notes in plain words.
pub struct Read {
    pub risks: Vec<ProjectRisk>,
    pub notes: Vec<String>,
}

/// Read PRORISK (with RISKTYPE and RSRC when present). Rows of another project than the file's own are left out and
/// counted in the notes. A row SAM cannot hold (an unusable name or text) refuses the whole read, naming it.
pub fn read(xer: &XerDocument, matrix: &RiskMatrix) -> Result<Read, String> {
    let table = xer.table(table_of(xer)).map_err(|_| "The XER file holds no PROJRISK (or PRORISK) table.".to_string())?;
    let at = |name: &str| table.fields.iter().position(|f| f == name);
    let project = selected_project(xer);
    let project_col = at("proj_id");
    let mut types: BTreeMap<String, [String; 4]> = BTreeMap::new();
    if let Ok(t) = xer.table("RISKTYPE") {
        let (id, name) = (t.field("risk_type_id")?, t.field("risk_type")?);
        let (parent, seq) = (t.field("parent_risk_type_id").ok(), t.field("seq_num").ok());
        for row in &t.rows {
            let cell = |i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
            types.insert(row[id].clone(), [row[id].clone(), row[name].clone(), cell(parent), cell(seq)]);
        }
    }
    let mut resources: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(t) = xer.table("RSRC") {
        if let (Ok(id), Ok(short)) = (t.field("rsrc_id"), t.field("rsrc_short_name")) {
            resources = t.rows.iter().map(|r| (r[id].clone(), r[short].clone())).collect();
        }
    }
    // TASKRISK (task_id, risk_id): the activities a risk names, by the activity ID of the TASK row.
    let mut linked: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let (Ok(links), Ok(tasks)) = (xer.table("TASKRISK"), xer.table("TASK")) {
        if let (Ok(task), Ok(risk), Ok(id), Ok(code)) = (links.field("task_id"), links.field("risk_id"), tasks.field("task_id"), tasks.field("task_code")) {
            let codes: BTreeMap<&str, &str> = tasks.rows.iter().map(|r| (r[id].as_str(), r[code].as_str())).collect();
            for row in &links.rows {
                if let Some(activity) = codes.get(row[task].as_str()).filter(|c| !c.is_empty()) {
                    let entry = linked.entry(row[risk].clone()).or_default();
                    if !entry.iter().any(|a| a == activity) {
                        entry.push((*activity).to_owned());
                    }
                }
            }
        }
    }
    let mut notes = Vec::new();
    let mut other_project = 0usize;
    let mut risks: Vec<ProjectRisk> = Vec::new();
    let mut taken = BTreeSet::new();
    for row in &table.rows {
        let cell = |name: &str| at(name).and_then(|i| row.get(i)).map_or("", String::as_str);
        if let (Some(c), Some(p)) = (project_col, &project) {
            if row[c] != *p {
                other_project += 1;
                continue;
            }
        }
        let code = cell("risk_code").trim();
        let id = if plain_id(code) && !taken.contains(&code.to_ascii_lowercase()) { code.to_owned() } else { format!("R{}", cell("risk_id").trim()) };
        if !plain_id(&id) || !taken.insert(id.to_ascii_lowercase()) {
            return Err(format!("PRORISK row with risk_id {:?}: no usable SAM risk ID (risk_code {code:?}) and R<risk_id> is empty, invalid or repeated.", cell("risk_id")));
        }
        let name = if cell("risk_name").trim().is_empty() { id.clone() } else { cell("risk_name").trim().to_owned() };
        let status = status_of(cell("status_code"));
        if status.is_none() {
            notes.push(format!("Risk {id}: status_code {:?} is not a status SAM knows; it reads as Open and the file's value goes back unchanged unless the status is edited.", cell("status_code")));
        }
        // The RISKTYPE chain from the risk's own type up to its root.
        let mut chain: Vec<[String; 4]> = Vec::new();
        let mut at_type = cell("risk_type_id").trim().to_owned();
        while let Some(entry) = types.get(&at_type) {
            if chain.len() >= 32 || chain.iter().any(|c| c[0] == entry[0]) {
                break;
            }
            chain.push(entry.clone());
            at_type = entry[2].clone();
        }
        chain.reverse();
        if !cell("risk_type_id").trim().is_empty() && chain.is_empty() {
            notes.push(format!("Risk {id}: risk_type_id {:?} has no RISKTYPE row; the category stays empty and the file's value goes back unchanged.", cell("risk_type_id")));
        }
        let category = chain.last().map(|c| c[1].clone()).filter(|n| !n.is_empty() && n.trim() == n && n.len() <= 64 && !n.chars().any(char::is_control));
        let owner = resources.get(cell("rsrc_id").trim()).cloned().filter(|s| plain_id(s));
        if !cell("rsrc_id").trim().is_empty() && owner.is_none() {
            notes.push(format!("Risk {id}: rsrc_id {:?} names no resource SAM can use; the owner stays empty and the file's value goes back unchanged.", cell("rsrc_id")));
        }
        let mut level = |levels: &[sam_domain::risk::Level], column: &str| {
            let raw = cell(column).trim();
            let label = level_label(levels, raw);
            if label.is_none() && !raw.is_empty() {
                notes.push(format!("Risk {id}: {column} {raw:?} is not a level of the scoring matrix; it stays in the file's values only."));
            }
            label
        };
        let (probability, cost_impact, schedule_impact) = (
            level(&matrix.probability, "pre_rsp_prblty"),
            level(&matrix.impact, "pre_rsp_cost_prblty"),
            level(&matrix.impact, "pre_rsp_schd_prblty"),
);
        let (post_probability, post_cost_impact, post_schedule_impact) = (
            level(&matrix.probability, "post_rsp_prblty"),
            level(&matrix.impact, "post_rsp_cost_prblty"),
            level(&matrix.impact, "post_rsp_schd_prblty"),
);
        let risk_type = sam_domain::risk::RiskType::parse(cell("risk_to_type"));
        if risk_type.is_none() && !cell("risk_to_type").trim().is_empty() {
            notes.push(format!("Risk {id}: risk_to_type {:?} is neither Threat nor Opportunity; the type stays empty and the file's value goes back unchanged.", cell("risk_to_type")));
        }
        let response = response_of(cell("response_type"));
        let response = response.as_str();
        let response_type = (!response.is_empty() && response.len() <= 64 && !response.chars().any(char::is_control)).then(|| response.to_owned());
        let date_identified = date_of(cell("add_date"));
        let mut risk = ProjectRisk {
            id,
            name,
            description: cell("risk_desc").to_owned(),
            status: status.unwrap_or(RiskStatus::Open),
            category,
            owner_resource_id: owner,
            identified_by: None,
            date_identified,
            cause: cell("risk_cause").to_owned(),
            effect: cell("risk_effect").to_owned(),
            probability,
            cost_impact,
            schedule_impact,
            response_plan: cell("response_text").to_owned(),
            cost_exposure: None,
            activity_ids: linked.get(cell("risk_id").trim()).cloned().unwrap_or_default(),
            compat: None,
            risk_type,
            response_type,
            post_probability,
            post_schedule_impact,
            post_cost_impact,
            notes: cell("notes").to_owned(),
        };
        let sam = sam_texts(&risk);
        let raw: BTreeMap<String, String> = table.fields.iter().enumerate().map(|(i, f)| (f.clone(), row.get(i).cloned().unwrap_or_default())).collect();
        risk.compat = Some(CompatRisk { raw, mapped: sam.into_iter().map(|(c, t)| (c.to_owned(), t)).collect(), category_chain: chain });
        risk.validate().map_err(|e| format!("PRORISK risk {}: {e}", risk.id))?;
        risks.push(risk);
    }
    if other_project > 0 {
        notes.push(format!("{other_project} PRORISK row(s) of another project in the file were left out."));
    }
    Ok(Read { risks, notes })
}

/// The SAM-side text of every mapped column, the value `mapped` records at import and export compares against.
fn sam_texts(r: &ProjectRisk) -> Vec<(&'static str, String)> {
    let opt = |o: &Option<String>| o.clone().unwrap_or_default();
    vec![
        ("risk_name", r.name.clone()),
        ("risk_desc", r.description.clone()),
        ("risk_cause", r.cause.clone()),
        ("risk_effect", r.effect.clone()),
        ("response_text", r.response_plan.clone()),
        ("status_code", r.status.label().to_owned()),
        ("risk_type_id", opt(&r.category)),
        ("rsrc_id", opt(&r.owner_resource_id)),
        ("add_date", opt(&r.date_identified)),
        ("pre_rsp_prblty", opt(&r.probability)),
        ("pre_rsp_cost_prblty", opt(&r.cost_impact)),
        ("pre_rsp_schd_prblty", opt(&r.schedule_impact)),
        ("risk_to_type", r.risk_type.map(|t| t.label().to_owned()).unwrap_or_default()),
        ("response_type", opt(&r.response_type)),
        ("post_rsp_prblty", opt(&r.post_probability)),
        ("post_rsp_cost_prblty", opt(&r.post_cost_impact)),
        ("post_rsp_schd_prblty", opt(&r.post_schedule_impact)),
        ("notes", r.notes.clone()),
    ]
}

/// The PRORISK and RISKTYPE rows of a register.
pub struct Written {
    pub risks: Vec<Record>,
    pub types: Vec<Record>,
    /// Plain-words notes on what the rows cannot say (values the standard behaviour holds that SAM does not write, unfamiliar columns).
    pub notes: Vec<String>,
}

struct TypeEntry {
    id: String,
    name: String,
    parent: String,
    seq: String,
}

/// Write the register as rows. `owner_number` turns a SAM resource ID into the exported RSRC `rsrc_id`.
/// A risk that came from and was not edited goes back cell for cell; an edited field is written afresh and
/// refuses (nothing is written) when it names a level, owner or category that cannot be written.
pub fn write(risks: &[ProjectRisk], matrix: &RiskMatrix, owner_number: &dyn Fn(&str) -> Option<String>) -> Result<Written, String> {
    let mut sorted: Vec<&ProjectRisk> = risks.iter().collect();
    sorted.sort_by_key(|r| r.id.to_ascii_lowercase());
    let mut notes = Vec::new();

    // RISKTYPE: the chains the risks brought (with their own IDs), then a flat entry for any other category name.
    let mut entries: Vec<TypeEntry> = Vec::new();
    for r in &sorted {
        let (Some(ext), Some(cat)) = (&r.compat, &r.category) else { continue };
        if ext.category_chain.last().is_some_and(|c| c[1] == *cat) {
            for c in &ext.category_chain {
                if !entries.iter().any(|e| e.id == c[0]) {
                    entries.push(TypeEntry { id: c[0].clone(), name: c[1].clone(), parent: c[2].clone(), seq: c[3].clone() });
                }
            }
        }
    }
    let mut next_type = FIRST_TYPE_ID;
    let used: BTreeSet<String> = entries.iter().map(|e| e.id.clone()).collect();
    let mut type_of: BTreeMap<String, String> = BTreeMap::new();
    for r in &sorted {
        let Some(cat) = &r.category else { continue };
        let own = r.compat.as_ref().and_then(|e| e.category_chain.last()).filter(|c| c[1] == *cat).map(|c| c[0].clone());
        let id = match own.or_else(|| entries.iter().find(|e| e.name.eq_ignore_ascii_case(cat)).map(|e| e.id.clone())) {
            Some(id) => id,
            None => {
                while used.contains(&next_type.to_string()) || entries.iter().any(|e| e.id == next_type.to_string()) {
                    next_type += 1;
                }
                let id = next_type.to_string();
                entries.push(TypeEntry { id: id.clone(), name: cat.clone(), parent: String::new(), seq: (entries.len() + 1).to_string() });
                id
            }
        };
        type_of.insert(r.id.clone(), id);
    }
    let types = entries
.iter()
.map(|e| vec![("risk_type_id", e.id.clone()), ("risk_type", e.name.clone()), ("parent_risk_type_id", e.parent.clone()), ("seq_num", e.seq.clone())])
.collect();

    // PRORISK.
    let mut next_risk = risks
.iter()
.filter_map(|r| r.compat.as_ref()?.raw.get("risk_id")?.trim().parse::<usize>().ok())
.max()
.map_or(FIRST_RISK_ID, |m| m.max(FIRST_RISK_ID - 1) + 1);
    let mut rows = Vec::with_capacity(sorted.len());
    let mut unfamiliar = BTreeSet::new();
    for r in sorted {
        let ext = r.compat.as_ref();
        let mut cells: BTreeMap<&str, String> = BTreeMap::new();
        if let Some(ext) = ext {
            for (k, v) in &ext.raw {
                match PRORISK_FIELDS.iter().copied().find(|f| *f == k.as_str()) {
                    Some(f) => {
                        cells.insert(f, v.clone());
                    }
                    None => {
                        unfamiliar.insert(k.clone());
                    }
                }
            }
        }
        // A column the risk's import did not map yet (an older import) counts as unchanged while the SAM field is empty.
        let unchanged = |column: &str, now: &str| ext.is_some_and(|e| e.mapped.get(column).map_or(now.is_empty(), |m| m == now));
        for (column, now) in sam_texts(r) {
            if unchanged(column, &now) {
                continue;
            }
            let value = match column {
                "risk_name" | "risk_desc" | "risk_cause" | "risk_effect" | "response_text" | "notes" => now.clone(),
                "status_code" => status_of(&now).map_or_else(|| now.clone(), status_cell),
                "risk_to_type" => sam_domain::risk::RiskType::parse(&now).map_or_else(|| now.clone(), |t| type_cell(t).to_owned()),
                "response_type" => if now.is_empty() { String::new() } else { response_cell(&now) },
                "add_date" => if now.is_empty() { String::new() } else { format!("{now} 00:00") },
                "rsrc_id" => match &r.owner_resource_id {
                    None => String::new(),
                    Some(owner) => owner_number(owner).ok_or_else(|| format!("Risk {}: its owner {owner} is not an exported resource.", r.id))?,
                },
                "risk_type_id" => type_of.get(&r.id).cloned().unwrap_or_default(),
                "pre_rsp_prblty" => r.probability.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.probability, l, &format!("Risk {} probability", r.id)))?,
                "pre_rsp_cost_prblty" => r.cost_impact.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.impact, l, &format!("Risk {} cost impact", r.id)))?,
                "post_rsp_prblty" => r.post_probability.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.probability, l, &format!("Risk {} post-response probability", r.id)))?,
                "post_rsp_cost_prblty" => r.post_cost_impact.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.impact, l, &format!("Risk {} post-response cost impact", r.id)))?,
                "post_rsp_schd_prblty" => r.post_schedule_impact.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.impact, l, &format!("Risk {} post-response schedule impact", r.id)))?,
                _ => r.schedule_impact.as_deref().map_or(Ok(String::new()), |l| level_text(&matrix.impact, l, &format!("Risk {} schedule impact", r.id)))?,
            };
            cells.insert(column_key(column), value);
        }
        if !cells.contains_key("risk_id") {
            cells.insert("risk_id", next_risk.to_string());
            next_risk += 1;
        }
        cells.insert("risk_code", r.id.clone());
        cells.entry("proj_id").or_insert_with(|| "1000".into());
        rows.push(PRORISK_FIELDS.iter().map(|f| (*f, cells.get(f).cloned().unwrap_or_default())).collect());
    }
    if !unfamiliar.is_empty() {
        notes.push(format!("PRORISK columns not in the data map stay in SAM only: {}.", unfamiliar.into_iter().collect::<Vec<_>>().join(", ")));
    }
    Ok(Written { risks: rows, types, notes })
}

fn column_key(column: &str) -> &'static str {
    PRORISK_FIELDS.iter().find(|f| **f == column).copied().unwrap_or("notes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextEncoding;

    fn xer_of(extra: &str) -> XerDocument {
        let text = format!("ERMHDR\t22.12\t2026-11-19\tProject\tx\tx\tdb\tx\tUSD\r\n{extra}%E\r\n");
        XerDocument::parse(text.into_bytes(), TextEncoding::Utf8).unwrap()
    }

    const FILE: &str = "%T\tRSRC\r\n%F\trsrc_id\trsrc_short_name\r\n%R\t7\tPAT\r\n\
        %T\tRISKTYPE\r\n%F\trisk_type_id\trisk_type\tparent_risk_type_id\tseq_num\r\n%R\t1\tTechnical\t\t1\r\n%R\t2\tDesign\t1\t1\r\n\
        %T\tPRORISK\r\n%F\trisk_id\tproj_id\trisk_code\trisk_name\trisk_desc\trisk_type_id\trsrc_id\tadd_date\tstatus_code\trisk_to_type\tresponse_type\tpre_rsp_prblty\tpre_rsp_cost_prblty\tpre_rsp_schd_prblty\tfuture_col\r\n\
        %R\t501\t1\tRK1\tLate permit\tText\t2\t7\t2026-03-02 00:00\tStatus_Open\tThreat\tMitigate\t4\tHigh\t5\tkeep\r\n";

    #[test]
    fn a_compat_risk_reads_into_sam_fields_and_keeps_every_cell() {
        let got = read(&xer_of(FILE), &RiskMatrix::default()).unwrap();
        let r = &got.risks[0];
        assert_eq!((r.id.as_str(), r.category.as_deref(), r.owner_resource_id.as_deref()), ("RK1", Some("Design"), Some("PAT")));
        assert_eq!((r.probability.as_deref(), r.cost_impact.as_deref(), r.schedule_impact.as_deref()), (Some("High"), Some("High"), Some("Very High")));
        assert_eq!(r.date_identified.as_deref(), Some("2026-03-02"));
        let ext = r.compat.as_ref().unwrap();
        assert_eq!(ext.raw["risk_to_type"], "Threat");
        assert_eq!(ext.raw["future_col"], "keep");
        assert_eq!(ext.category_chain.len(), 2);
    }

    #[test]
    fn an_unedited_compat_risk_goes_back_cell_for_cell_and_an_edit_changes_only_its_column() {
        let matrix = RiskMatrix::default();
        let mut risks = read(&xer_of(FILE), &matrix).unwrap().risks;
        let owner = |id: &str| (id == "PAT").then(|| "7".to_string());
        let same = write(&risks, &matrix, &owner).unwrap();
        let cell = |w: &Written, c: &str| w.risks[0].iter().find(|(k, _)| *k == c).unwrap().1.clone();
        assert_eq!((cell(&same, "risk_id"), cell(&same, "risk_to_type"), cell(&same, "pre_rsp_prblty"), cell(&same, "risk_type_id")), ("501".into(), "Threat".into(), "4".into(), "2".into()));
        assert_eq!(same.types.len(), 2);
        risks[0].probability = Some("Low".into());
        let edited = write(&risks, &matrix, &owner).unwrap();
        assert_eq!((cell(&edited, "pre_rsp_prblty"), cell(&edited, "response_type")), ("L".into(), "Mitigate".into()));
    }

    #[test]
    fn response_status_and_level_cells_use_compat_spellings() {
        for (label, cell) in [("Avoid", "RP_Avoid"), ("Transfer", "RP_Trans"), ("Reduce", "RP_Reduce"), ("Accept", "RP_Accept"), ("Exploit", "RP_Exploit"), ("Facilitate", "RP_Facil"), ("Enhance", "RP_Enhance"), ("Reject", "RP_Reject")] {
            assert_eq!(response_cell(label), cell);
            assert_eq!(response_of(cell), label);
        }
        assert_eq!(status_cell(RiskStatus::Accepted), "RS_Manage");
        assert_eq!(status_cell(RiskStatus::Closed), "RS_Manage");
        assert_eq!(status_cell(RiskStatus::Managed), "RS_Manage");
        assert_eq!(level_cell("Negligible"), Some("N"));
    }

    /// gapsF2b: Type, Response Type, the post-response values and Notes read into SAM fields and an edit writes only its
    /// own column; a risk imported before these were mapped keeps the file's cells.
    #[test]
    fn type_response_post_response_and_notes_round_trip() {
        let matrix = RiskMatrix::default();
        let file = FILE.replace("\tfuture_col\r\n", "\tpost_rsp_prblty\tpost_rsp_cost_prblty\tpost_rsp_schd_prblty\tnotes\tfuture_col\r\n")
.replace("\t5\tkeep\r\n", "\t5\t2\tLow\t1\tCall the city\tkeep\r\n");
        let mut risks = read(&xer_of(&file), &matrix).unwrap().risks;
        let r = &risks[0];
        assert_eq!((r.risk_type, r.response_type.as_deref(), r.notes.as_str()), (Some(sam_domain::risk::RiskType::Threat), Some("Mitigate"), "Call the city"));
        assert_eq!((r.post_probability.as_deref(), r.post_cost_impact.as_deref(), r.post_schedule_impact.as_deref()), (Some("Low"), Some("Low"), Some("Very Low")));
        let owner = |id: &str| (id == "PAT").then(|| "7".to_string());
        let cell = |w: &Written, c: &str| w.risks[0].iter().find(|(k, _)| *k == c).unwrap().1.clone();
        let same = write(&risks, &matrix, &owner).unwrap();
        assert_eq!((cell(&same, "risk_to_type"), cell(&same, "post_rsp_prblty"), cell(&same, "notes")), ("Threat".into(), "2".into(), "Call the city".into()));
        risks[0].post_probability = Some("Very High".into());
        risks[0].risk_type = Some(sam_domain::risk::RiskType::Opportunity);
        let edited = write(&risks, &matrix, &owner).unwrap();
        assert_eq!((cell(&edited, "post_rsp_prblty"), cell(&edited, "risk_to_type"), cell(&edited, "post_rsp_cost_prblty")), ("VH".into(), "RT_Opport".into(), "Low".into()));
        // An older import: no mapped entry for the new columns and empty SAM fields; the file's cells go back.
        let mut old = read(&xer_of(&file), &matrix).unwrap().risks.remove(0);
        let ext = old.compat.as_mut().unwrap();
        for c in ["risk_to_type", "response_type", "post_rsp_prblty", "post_rsp_cost_prblty", "post_rsp_schd_prblty", "notes"] {
            ext.mapped.remove(c);
        }
        (old.risk_type, old.response_type, old.post_probability, old.post_cost_impact, old.post_schedule_impact) = (None, None, None, None, None);
        old.notes.clear();
        let back = write(&[old], &matrix, &owner).unwrap();
        assert_eq!((cell(&back, "risk_to_type"), cell(&back, "response_type"), cell(&back, "notes")), ("Threat".into(), "Mitigate".into(), "Call the city".into()));
    }

    #[test]
    fn a_sam_risk_gets_new_compat_ids_and_a_flat_category() {
        let matrix = RiskMatrix::default();
        let mut r = read(&xer_of(FILE), &matrix).unwrap().risks.remove(0);
        r.compat = None;
        r.category = Some("Legal".into());
        let w = write(&[r], &matrix, &|_: &str| Some("7".to_string())).unwrap();
        assert_eq!(w.risks[0][0], ("risk_id", "4001".to_string()));
        assert_eq!(w.types[0][1], ("risk_type", "Legal".to_string()));
    }

    #[test]
    fn another_projects_rows_are_left_out_and_an_unknown_status_is_kept_raw() {
        let text = FILE.replace("%R\t501\t1\t", "%R\t502\t2\t").replace("Status_Open", "Status_Weird");
        let both = format!("%T\tPROJECT\r\n%F\tproj_id\tproject_flag\r\n%R\t1\tY\r\n%R\t2\tN\r\n{text}");
        let got = read(&xer_of(&both), &RiskMatrix::default()).unwrap();
        assert!(got.risks.is_empty() && got.notes.iter().any(|n| n.contains("another project")));
        let single = FILE.replace("Status_Open", "Status_Weird");
        let got = read(&xer_of(&single), &RiskMatrix::default()).unwrap();
        assert!(got.notes.iter().any(|n| n.contains("status_code")));
        let w = write(&got.risks, &RiskMatrix::default(), &|_: &str| Some("7".to_string())).unwrap();
        assert_eq!(w.risks[0].iter().find(|(k, _)| *k == "status_code").unwrap().1, "Status_Weird");
    }
}
