//! IPMDAR Contract Performance Dataset, version 1.0 (EXCHANGE-008 part 2): a SAM project's cost
//! performance (budget, planned value, earned value, actual cost and the estimate at completion
//! per activity) as the ZIP of JSON tables the IPMDAR File Format Specification defines, and the
//! checker `ipmdar::validate` dispatches to for such a file. SAM's own build to that specification;
//! no behaviour is claimed. See the project documentation.
use crate::ipmdar::{
    Cal, F, Metadata, Rec, T, Tab, day_text, dt, f, fe, field_str, key_text, load_tables, metadata_record, norm, put, put_some,
    read_archive, sid, software_record, write_zip_as,
};
use crate::ipmdar::{CONTRACTOR_ID, CUSTOM, EVT};
use sam_domain::{
    dated_costs::ExactMoney,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

/// The exact text of FileType.txt.
pub const FILE_TYPE: &str = "IPMDAR_CONTRACT_PERFORMANCE_DATASET/1.0";
/// The one OBS element SAM writes: SAM holds no organization breakdown (STRUCTURE-004 is not built).
pub const OBS_ID: &str = "SAM-UNASSIGNED";
const OBS_NAME: &str = "Not assigned (SAM holds no OBS)";
const SCALE: i128 = 10_000;

/// One activity's cost figures, as the earned value, planned value and forecast reports give them.
/// A figure that is unknown stays None; the activity is then left out of the dataset and reported.
#[derive(Clone, Debug, Default)]
pub struct CpdActivity {
    pub activity_id: String,
    /// BAC: the baseline budget.
    pub budget: Option<ExactMoney>,
    /// BCWS to the Data Date.
    pub planned: Option<ExactMoney>,
    /// BCWP.
    pub earned: Option<ExactMoney>,
    /// ACWP.
    pub actual: Option<ExactMoney>,
    /// EAC, optional: written to the summary only when every written activity has one.
    pub at_completion: Option<ExactMoney>,
    pub baseline_start: Option<String>,
    pub baseline_finish: Option<String>,
}
pub struct CpdRequest<'a> {
    pub document: &'a ProjectDocument,
    /// Current calculation, used only for the forecast dates of work packages when it is current.
    pub calculation: Option<&'a CalculatedSchedule>,
    pub activities: &'a [CpdActivity],
    pub metadata: &'a Metadata,
    /// The enterprise OBS (STRUCTURE-004): control accounts point to their WBS element's responsible manager.
    pub obs: Option<&'a sam_domain::obs::Directory>,
}
#[derive(Debug, Serialize)]
pub struct CpdReport {
    pub file_type: &'static str,
    pub currency: String,
    pub work_packages: usize,
    pub control_accounts: usize,
    /// Activities left out, each with what was unknown.
    pub excluded: Vec<String>,
    pub rows: BTreeMap<String, usize>,
    pub notices: Vec<String>,
    pub bytes: usize,
    pub sha256: String,
}
pub struct CpdExport {
    pub bytes: Vec<u8>,
    pub report: CpdReport,
}

// ---------------------------------------------------------------------------------------------
// Money
// ---------------------------------------------------------------------------------------------

/// A reduced integer or `n/d` text (optionally negative), rounded half away from zero to 1/10,000.
fn scaled(text: &str) -> Result<i128> {
    let bad = || format!("Unreadable money amount {text:?}");
    let (n, d) = match text.split_once('/') {
        Some((n, d)) => (n.parse::<i128>().map_err(|_| bad())?, d.parse::<i128>().map_err(|_| bad())?),
        None => (text.parse::<i128>().map_err(|_| bad())?, 1),
    };
    if d <= 0 {
        return Err(bad());
    }
    let numerator = n.checked_mul(SCALE).ok_or_else(bad)?;
    let (q, r) = (numerator / d, numerator % d);
    let q = if r.abs() * 2 >= d { q + numerator.signum() } else { q };
    if q.abs() > 1_000_000_000_000_000_000 {
        return Err(format!("Money amount {text:?} is too large for the dataset"));
    }
    Ok(q)
}
fn decimal(scaled: i128) -> Value {
    if scaled % SCALE == 0 {
        return Value::from((scaled / SCALE) as i64);
    }
    serde_json::Number::from_f64(scaled as f64 / SCALE as f64).map_or(Value::Null, Value::Number)
}

struct Figures {
    budget: i128,
    planned: i128,
    earned: i128,
    actual: i128,
    at_completion: Option<i128>,
}

// ---------------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------------

struct Wp<'a> {
    id: String,
    name: String,
    wbs: &'a str,
    figures: Figures,
    baseline: Option<(String, String)>,
    forecast: Option<(String, String)>,
}

fn date_part(text: &str) -> Option<String> {
    dt(text).ok().map(day_text)
}

pub fn export(req: &CpdRequest) -> Result<CpdExport> {
    let doc = req.document;
    let project = &doc.input.project;
    let data_date = dt(&project.data_date)?;
    let mut notices: Vec<String> = Vec::new();
    let by_id: HashMap<&str, &CpdActivity> = req.activities.iter().map(|a| (a.activity_id.as_str(), a)).collect();
    let results: HashMap<&str, &BTreeMap<String, String>> = req
.calculation
.map(|c| c.activities.iter().filter(|r| r.key.project == project.id).map(|r| (r.key.activity.as_str(), &r.values)).collect())
.unwrap_or_default();

    // Which activities carry a complete set of figures.
    let wbs_ids: HashSet<&str> = doc.input.wbs.iter().map(|w| w.id.as_str()).collect();
    let mut currency: Option<String> = None;
    let mut wps: Vec<Wp> = Vec::new();
    let mut excluded: Vec<String> = Vec::new();
    for a in &doc.input.activities {
        if !wbs_ids.contains(a.wbs.as_str()) {
            return Err(format!("Activity {} is under WBS {}, which the project does not hold", a.id, a.wbs));
        }
        let Some(c) = by_id.get(a.id.as_str()) else {
            excluded.push(format!("{}: no cost figures supplied", a.id));
            continue;
        };
        let mut missing = Vec::new();
        for (label, v) in [("budget", &c.budget), ("planned value", &c.planned), ("earned value", &c.earned), ("actual cost", &c.actual)] {
            if v.is_none() {
                missing.push(label);
            }
        }
        if !missing.is_empty() {
            excluded.push(format!("{}: unknown {}", a.id, missing.join(", ")));
            continue;
        }
        let mut read = |m: &Option<ExactMoney>| -> Result<i128> {
            let m = m.as_ref().ok_or("missing figure")?;
            match &currency {
                Some(cur) if cur != &m.currency => {
                    return Err(format!("Activity {} is in currency {}, others in {cur}; the dataset has one currency and SAM does not convert", a.id, m.currency));
                }
                None => currency = Some(m.currency.clone()),
                _ => {}
            }
            scaled(&m.amount)
        };
        let figures = Figures {
            budget: read(&c.budget)?,
            planned: read(&c.planned)?,
            earned: read(&c.earned)?,
            actual: read(&c.actual)?,
            at_completion: match &c.at_completion {
                Some(_) => Some(read(&c.at_completion)?),
                None => None,
            },
        };
        let forecast = results.get(a.id.as_str()).and_then(|v| {
            let s = v.get("early_start_date").and_then(|t| date_part(t))?;
            let f = v.get("early_end_date").and_then(|t| date_part(t))?;
            Some((s, f))
        });
        let baseline = match (&c.baseline_start, &c.baseline_finish) {
            (Some(s), Some(f)) => date_part(s).zip(date_part(f)),
            _ => None,
        };
        wps.push(Wp {
            id: sid(&a.id)?,
            name: {
                let n = doc.activity_names.get(&a.id).map(|n| norm(n)).unwrap_or_default();
                if n.is_empty() { norm(&a.id) } else { n }
            },
            wbs: a.wbs.as_str(),
            figures,
            baseline,
            forecast,
        });
    }
    let currency = currency.ok_or("No activity has a complete set of budget, planned value, earned value and actual cost; the Contract Performance Dataset has nothing to report. Enter performance inputs and baseline resource prices first.")?;
    if !excluded.is_empty() {
        notices.push(format!("{} of {} activities were left out because a figure is unknown (listed under excluded); the totals cover the written work packages only.", excluded.len(), doc.input.activities.len()));
    }
    notices.push(format!("Amounts are in {currency} (the dataset has no currency field, and SAM does not convert); each is rounded to 1/10,000 and totals add the rounded amounts."));

    // WBS: the project's WBS pruned to the nodes that hold work packages (and their ancestors).
    let mut kids: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut roots: Vec<&str> = Vec::new();
    let parents: HashMap<&str, Option<&str>> = doc.input.wbs.iter().map(|w| (w.id.as_str(), w.parent.as_deref())).collect();
    for w in &doc.input.wbs {
        match w.parent.as_deref() {
            Some(p) if wbs_ids.contains(p) => kids.entry(p).or_default().push(w.id.as_str()),
            Some(p) => return Err(format!("WBS {} has parent {p}, which the project does not hold", w.id)),
            None => roots.push(w.id.as_str()),
        }
    }
    let mut keep: HashSet<&str> = HashSet::new();
    for wp in &wps {
        let mut at = Some(wp.wbs);
        let mut guard = 0;
        while let Some(n) = at {
            keep.insert(n);
            at = parents.get(n).copied().flatten();
            guard += 1;
            if guard > doc.input.wbs.len() + 1 {
                return Err("The WBS has a cycle; fix the WBS before the IPMDAR export".into());
            }
        }
    }
    let mut holds: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, wp) in wps.iter().enumerate() {
        holds.entry(wp.wbs).or_default().push(i);
    }
    let lowered: HashSet<String> = doc.input.wbs.iter().map(|w| w.id.to_lowercase()).collect();
    let mut wbs_rows: Vec<Rec> = Vec::new();
    // control account id by work-package index, and each account's WBS leaf.
    let mut account_of: HashMap<usize, String> = HashMap::new();
    let mut accounts: Vec<(String, String, String, Vec<usize>)> = Vec::new(); // id, name, WBS leaf id, work packages
    struct Ctx<'a> {
        kids: &'a HashMap<&'a str, Vec<&'a str>>,
        keep: &'a HashSet<&'a str>,
        holds: &'a HashMap<&'a str, Vec<usize>>,
        lowered: &'a HashSet<String>,
        doc: &'a ProjectDocument,
    }
    type Account = (String, String, String, Vec<usize>);
    fn walk(node: &str, level: i64, parent: Option<String>, ctx: &Ctx, rows: &mut Vec<Rec>, accounts: &mut Vec<Account>) -> Result<()> {
        let id = sid(node)?;
        let name = {
            let n = ctx.doc.wbs_names.get(node).map(|n| norm(n)).unwrap_or_default();
            if n.is_empty() { norm(node) } else { n }
        };
        let mut rec = Rec::new();
        put(&mut rec, "Level", level);
        put(&mut rec, "ID", id.clone());
        put(&mut rec, "Name", name.clone());
        put_some(&mut rec, "ParentID", parent.clone().map(Value::String));
        rows.push(rec);
        let children: Vec<&str> = ctx.kids.get(node).into_iter().flatten().copied().filter(|k| ctx.keep.contains(k)).collect();
        let own = ctx.holds.get(node).cloned().unwrap_or_default();
        if children.is_empty() {
            if !own.is_empty() {
                accounts.push((format!("CA:{id}"), name, id, own));
            }
            return Ok(());
        }
        if !own.is_empty() {
            // A node with work packages and child nodes is not a leaf: its own work packages get a leaf of their own.
            let leaf = format!("{id} (direct)");
            if ctx.lowered.contains(&leaf.to_lowercase()) {
                return Err(format!("WBS ID {leaf} collides with the leaf SAM adds under WBS {node}"));
            }
            let leaf_name = norm(&format!("{name} (activities held directly)"));
            let mut rec = Rec::new();
            put(&mut rec, "Level", level + 1);
            put(&mut rec, "ID", leaf.clone());
            put(&mut rec, "Name", leaf_name.clone());
            put(&mut rec, "ParentID", id.clone());
            rows.push(rec);
            accounts.push((format!("CA:{leaf}"), leaf_name, leaf, own));
        }
        for k in children {
            walk(k, level + 1, Some(id.clone()), ctx, rows, accounts)?;
        }
        Ok(())
    }
    let kept_roots: Vec<&str> = roots.iter().copied().filter(|r| keep.contains(r)).collect();
    let ctx = Ctx { kids: &kids, keep: &keep, holds: &holds, lowered: &lowered, doc };
    if kept_roots.len() == 1 {
        walk(kept_roots[0], 1, None, &ctx, &mut wbs_rows, &mut accounts)?;
    } else {
        // Several roots: the dataset allows one, so SAM adds a root named for the project.
        let root = "SAM-PROJECT".to_owned();
        if lowered.contains(&root.to_lowercase()) {
            return Err("WBS ID SAM-PROJECT collides with the root SAM adds above several top-level WBS nodes".into());
        }
        let mut rec = Rec::new();
        put(&mut rec, "Level", 1);
        put(&mut rec, "ID", root.clone());
        put(&mut rec, "Name", norm(&project.id));
        wbs_rows.push(rec);
        for r in kept_roots {
            walk(r, 2, Some(root.clone()), &ctx, &mut wbs_rows, &mut accounts)?;
        }
        notices.push("The project has several top-level WBS nodes; SAM added the single root WBS element SAM-PROJECT above them.".into());
    }
    for (id, ..) in &accounts {
        sid(id)?;
    }
    for (id, _, _, list) in &accounts {
        for &i in list {
            account_of.insert(i, id.clone());
        }
    }
    // OBS (STRUCTURE-004): a control account points to its WBS element's responsible manager (else the project's);
    // without a manager or without the OBS, to the placeholder element. Elements are written flat (each a leaf),
    // named by their OBS path, as every control account must point to a leaf.
    let managers = req.document.project_record.as_ref().map(|r| r.responsible_managers.clone()).unwrap_or_default();
    let account_obs: Vec<String> = accounts
.iter()
.map(|(_, _, _, list)| {
            let wbs = list.first().map(|&i| wps[i].wbs).unwrap_or_default();
            req.obs
.and_then(|o| {
                    managers.get(&format!("wbs:{wbs}")).or_else(|| managers.get("project")).filter(|m| o.nodes.contains_key(*m)).map(|m| format!("OBS:{m}"))
                })
.unwrap_or_else(|| OBS_ID.to_string())
        })
.collect();
    if account_obs.iter().all(|o| o == OBS_ID) {
        notices.push(format!("No control account has a responsible manager in the OBS: every control account points to the placeholder OBS element {OBS_ID}. One control account is written for each WBS element that holds work packages; each reported activity is one work package."));
    } else {
        notices.push("Control accounts point to their WBS element's responsible manager (else the project's) as OBS elements named by their OBS path, written flat; accounts without a manager point to the placeholder element.".into());
    }

    // Dates of accounts: the span of their work packages.
    let span = |list: &[usize], pick: &dyn Fn(&Wp) -> Option<(String, String)>| -> Option<(String, String)> {
        let items: Vec<(String, String)> = list.iter().filter_map(|&i| pick(&wps[i])).collect();
        Some((items.iter().map(|x| x.0.clone()).min()?, items.iter().map(|x| x.1.clone()).max()?))
    };
    let mut control_accounts: Vec<Rec> = Vec::new();
    for (n, (id, name, leaf, list)) in accounts.iter().enumerate() {
        let mut rec = Rec::new();
        put(&mut rec, "ID", id.clone());
        put(&mut rec, "Name", name.clone());
        if let Some((s, e)) = span(list, &|w: &Wp| w.baseline.clone()) {
            put(&mut rec, "BaselineStartDate", s);
            put(&mut rec, "BaselineEndDate", e);
        }
        if let Some((s, e)) = span(list, &|w: &Wp| w.forecast.clone()) {
            put(&mut rec, "ForecastStartDate", s);
            put(&mut rec, "ForecastEndDate", e);
        }
        put(&mut rec, "WBSElementID", leaf.clone());
        put(&mut rec, "OBSElementID", account_obs[n].clone());
        control_accounts.push(rec);
    }
    let mut work_packages: Vec<Rec> = Vec::new();
    let (mut bcws, mut bcwp, mut acwp) = (Vec::new(), Vec::new(), Vec::new());
    for (i, wp) in wps.iter().enumerate() {
        let mut rec = Rec::new();
        put(&mut rec, "ID", wp.id.clone());
        put(&mut rec, "Name", wp.name.clone());
        if let Some((s, e)) = &wp.baseline {
            put(&mut rec, "BaselineStartDate", s.clone());
            put(&mut rec, "BaselineEndDate", e.clone());
        }
        if let Some((s, e)) = &wp.forecast {
            put(&mut rec, "ForecastStartDate", s.clone());
            put(&mut rec, "ForecastEndDate", e.clone());
        }
        put(&mut rec, "EarnedValueTechniqueID", "PERCENT_COMPLETE");
        put(&mut rec, "ControlAccountID", account_of[&i].clone());
        work_packages.push(rec);
        for (list, v) in [(&mut bcws, wp.figures.planned), (&mut bcwp, wp.figures.earned), (&mut acwp, wp.figures.actual)] {
            let mut r = Rec::new();
            put(&mut r, "WorkPackageID", wp.id.clone());
            put(&mut r, "Value_Dollars", decimal(v));
            list.push(r);
        }
    }
    notices.push("Every work package reports the Percent Complete earned value technique: SAM earns value from the manual performance percent of the saved inputs (budget x percent).".into());
    notices.push("Not written: subcontractors, SOW or IMP references, custom fields, indirect (OH, COM, GA) and element-of-cost values, hours, time-phased (per reporting period) values, the to-complete tables (BCWS and EST), reprogramming adjustments, contract data other than the total allocated budget.".into());

    // Totals.
    let sum = |pick: &dyn Fn(&Figures) -> i128| wps.iter().map(|w| pick(&w.figures)).sum::<i128>();
    let all_eac = wps.iter().all(|w| w.figures.at_completion.is_some());
    let bac = sum(&|f| f.budget);
    let mut summary = Rec::new();
    put(&mut summary, "SummaryElementID", "PMB");
    put(&mut summary, "BCWS_CumulativeToDate_Dollars", decimal(sum(&|f| f.planned)));
    put(&mut summary, "BCWP_CumulativeToDate_Dollars", decimal(sum(&|f| f.earned)));
    put(&mut summary, "ACWP_CumulativeToDate_Dollars", decimal(sum(&|f| f.actual)));
    put(&mut summary, "BAC_Dollars", decimal(bac));
    if all_eac {
        put(&mut summary, "EAC_Dollars", decimal(wps.iter().map(|w| w.figures.at_completion.unwrap_or(0)).sum()));
    } else {
        notices.push("EAC is not written: not every work package has an estimate at completion.".into());
    }
    let mut contract = Rec::new();
    put(&mut contract, "TotalAllocatedBudget", decimal(bac));

    // Reporting calendar: one period, from the earliest date reported to the Data Date.
    let earliest = wps
.iter()
.flat_map(|w| [w.baseline.as_ref().map(|b| b.0.clone()), w.forecast.as_ref().map(|f| f.0.clone())])
.flatten()
.min();
    let end = data_date.date();
    let start = earliest.and_then(|s| chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()).map_or(end, |s| s.min(end));
    let cal = Cal::new(&doc.input.calendar)?;
    let from = start.and_hms_opt(0, 0, 0).ok_or("Invalid reporting period start")?;
    let to = end.succ_opt().ok_or("Reporting period end overflow")?.and_hms_opt(0, 0, 0).ok_or("Invalid reporting period end")?;
    let hours = (cal.work(from, to)? as f64 / 60.0).round() as i64;
    let mut period = Rec::new();
    put(&mut period, "ID", 1);
    put(&mut period, "StartDate", start.format("%Y-%m-%d").to_string());
    put(&mut period, "EndDate", end.format("%Y-%m-%d").to_string());
    put(&mut period, "WorkingHours", hours);
    notices.push("The reporting calendar is one period, from the earliest baseline or forecast date reported to the project's Data Date; SAM keeps no reporting periods.".into());

    let mut config = Rec::new();
    for (k, v) in [
        ("NonAdd_OH", false),
        ("NonAdd_COM", false),
        ("NonAdd_GA", false),
        ("ToDate_TimePhased", false),
        ("Detail_HasDirectValues", false),
        ("Detail_HasIndirectValues", false),
        ("BCWS_ToDate_ByWorkPackage", true),
        ("BCWS_ToDate_HasElementOfCostValues", false),
        ("BCWP_ToDate_ByWorkPackage", true),
        ("BCWP_ToDate_HasElementOfCostValues", false),
        ("ACWP_ToDate_ByWorkPackage", true),
        ("ACWP_ToDate_HasElementOfCostValues", false),
        ("BCWS_ToComplete_ByWorkPackage", true),
        ("BCWS_ToComplete_HasElementOfCostValues", false),
        ("EST_ToComplete_ByWorkPackage", true),
        ("EST_ToComplete_HasElementOfCostValues", false),
    ] {
        put(&mut config, k, v);
    }
    let mut meta = metadata_record(req.metadata, &mut notices);
    put(&mut meta, "ReportingPeriodID", 1);
    let mut obs_rows: Vec<Rec> = Vec::new();
    let mut written = std::collections::BTreeSet::new();
    for o in &account_obs {
        if !written.insert(o.clone()) {
            continue;
        }
        let mut obs = Rec::new();
        put(&mut obs, "Level", 1);
        put(&mut obs, "ID", o.clone());
        let name = match (o.strip_prefix("OBS:"), req.obs) {
            (Some(id), Some(dir)) => dir.path(id),
            _ => OBS_NAME.to_string(),
        };
        put(&mut obs, "Name", name);
        obs_rows.push(obs);
    }

    let arr = |list: Vec<Rec>| Value::Array(list.into_iter().map(Value::Object).collect());
    let files: Vec<(String, Value)> = vec![
        ("DatasetConfiguration".into(), Value::Object(config)),
        ("DatasetMetadata".into(), Value::Object(meta)),
        ("SourceSoftwareMetadata".into(), Value::Object(software_record())),
        ("ContractData".into(), Value::Object(contract)),
        ("SummaryPerformance".into(), arr(vec![summary])),
        ("WBS".into(), arr(wbs_rows)),
        ("OBS".into(), arr(obs_rows)),
        ("ControlAccounts".into(), arr(control_accounts.clone())),
        ("WorkPackages".into(), arr(work_packages)),
        ("ReportingCalendar".into(), arr(vec![period])),
        ("BCWS_ToDate".into(), arr(bcws)),
        ("BCWP_ToDate".into(), arr(bcwp)),
        ("ACWP_ToDate".into(), arr(acwp)),
    ];
    let bytes = write_zip_as(&files, FILE_TYPE)?;
    let summary = validate(&bytes).map_err(|e| format!("SAM built a dataset that does not meet the specification, so nothing was written: {e}"))?;
    let report = CpdReport {
        file_type: FILE_TYPE,
        currency,
        work_packages: wps.len(),
        control_accounts: control_accounts.len(),
        excluded,
        rows: summary.rows,
        notices,
        bytes: bytes.len(),
        sha256: sam_domain::sha256(&bytes),
    };
    Ok(CpdExport { bytes, report })
}

/// Check a Contract Performance Dataset file against the File Format Specification.
pub fn validate(bytes: &[u8]) -> Result<crate::ipmdar::Summary> {
    let texts = read_archive(bytes)?;
    match texts.get("FileType.txt") {
        None => Err("FileType.txt is missing".into()),
        Some(b) if b.as_slice() == FILE_TYPE.as_bytes() => validate_texts(&texts),
        Some(_) => Err(format!("FileType.txt must read exactly {FILE_TYPE}")),
    }
}

// ---------------------------------------------------------------------------------------------
// The specification's tables, for the checker
// ---------------------------------------------------------------------------------------------

const SUMMARY_ELEMENT: &[&str] = &["OH", "COM", "GA", "UB", "PMB", "MR"];
const INDIRECT_ELEMENT: &[&str] = &["OH", "COM", "GA"];

const SUMMARY_FIELDS: &[F] = &[
    f("BCWS_CumulativeToDate_Dollars", T::Dec, false),
    f("BCWP_CumulativeToDate_Dollars", T::Dec, false),
    f("ACWP_CumulativeToDate_Dollars", T::Dec, false),
    f("ReprogSVA_Dollars", T::Dec, false),
    f("ReprogCVA_Dollars", T::Dec, false),
    f("ReprogBA_Dollars", T::Dec, false),
    f("BAC_Dollars", T::Dec, false),
    f("EAC_Dollars", T::Dec, false),
    f("BCWS_CumulativeToDate_Hours", T::Dec, false),
    f("BCWP_CumulativeToDate_Hours", T::Dec, false),
    f("ACWP_CumulativeToDate_Hours", T::Dec, false),
    f("ReprogSVA_Hours", T::Dec, false),
    f("ReprogCVA_Hours", T::Dec, false),
    f("ReprogBA_Hours", T::Dec, false),
    f("BAC_Hours", T::Dec, false),
    f("EAC_Hours", T::Dec, false),
];
const HOURS_FIELDS: &[&str] = &[
    "BCWS_CumulativeToDate_Hours",
    "BCWP_CumulativeToDate_Hours",
    "ACWP_CumulativeToDate_Hours",
    "ReprogSVA_Hours",
    "ReprogCVA_Hours",
    "ReprogBA_Hours",
    "BAC_Hours",
    "EAC_Hours",
];
/// BCWS_ToDate, BCWP_ToDate, ACWP_ToDate, BCWS_ToComplete and EST_ToComplete share their fields.
const VALUE_FIELDS: &[F] = &[
    f("ControlAccountID", T::Id, false),
    f("WorkPackageID", T::Id, false),
    f("ReportingPeriodID", T::Int, false),
    f("Value_Dollars", T::Dec, false),
    f("Value_Dollars_Direct", T::Dec, false),
    f("Value_Dollars_LAB", T::Dec, false),
    f("Value_Dollars_LAB_Direct", T::Dec, false),
    f("Value_Dollars_MAT", T::Dec, false),
    f("Value_Dollars_MAT_Direct", T::Dec, false),
    f("Value_Dollars_ODC", T::Dec, false),
    f("Value_Dollars_ODC_Direct", T::Dec, false),
    f("Value_Dollars_SUB", T::Dec, false),
    f("Value_Dollars_SUB_Direct", T::Dec, false),
    f("Value_Dollars_OH", T::Dec, false),
    f("Value_Dollars_COM", T::Dec, false),
    f("Value_Dollars_GA", T::Dec, false),
    f("Value_Hours", T::Dec, false),
];
const VALUE_PK: &[&str] = &["ControlAccountID", "WorkPackageID", "ReportingPeriodID"];
const VALUE_TABLES: [&str; 5] = ["BCWS_ToDate", "BCWP_ToDate", "ACWP_ToDate", "BCWS_ToComplete", "EST_ToComplete"];
const REPROG_FIELDS: &[F] = &[
    f("ControlAccountID", T::Id, true),
    f("ReprogSVA_Dollars", T::Dec, false),
    f("ReprogCVA_Dollars", T::Dec, false),
    f("ReprogBA_Dollars", T::Dec, false),
    f("ReprogSVA_Hours", T::Dec, false),
    f("ReprogCVA_Hours", T::Dec, false),
    f("ReprogBA_Hours", T::Dec, false),
];

const TABLES: &[Tab] = &[
    Tab {
        name: "DatasetConfiguration",
        single: true,
        pk: &[],
        fields: &[
            f("NonAdd_OH", T::Bool, true),
            f("NonAdd_COM", T::Bool, true),
            f("NonAdd_GA", T::Bool, true),
            f("ToDate_TimePhased", T::Bool, true),
            f("Detail_HasDirectValues", T::Bool, true),
            f("Detail_HasIndirectValues", T::Bool, true),
            f("BCWS_ToDate_ByWorkPackage", T::Bool, true),
            f("BCWS_ToDate_HasElementOfCostValues", T::Bool, true),
            f("BCWP_ToDate_ByWorkPackage", T::Bool, true),
            f("BCWP_ToDate_HasElementOfCostValues", T::Bool, true),
            f("ACWP_ToDate_ByWorkPackage", T::Bool, true),
            f("ACWP_ToDate_HasElementOfCostValues", T::Bool, true),
            f("BCWS_ToComplete_ByWorkPackage", T::Bool, true),
            f("BCWS_ToComplete_HasElementOfCostValues", T::Bool, true),
            f("EST_ToComplete_ByWorkPackage", T::Bool, true),
            f("EST_ToComplete_HasElementOfCostValues", T::Bool, true),
        ],
    },
    Tab {
        name: "DatasetMetadata",
        single: true,
        pk: &[],
        fields: &[
            f("SecurityMarking", T::Str, false),
            f("DistributionStatement", T::Text, true),
            f("ReportingPeriodID", T::Int, false),
            f("ContractorName", T::Str, false),
            fe("ContractorIDCodeTypeID", T::Id, false, CONTRACTOR_ID),
            f("ContractorIDCode", T::Str, false),
            f("ContractorAddress_Street", T::Text, false),
            f("ContractorAddress_City", T::Str, false),
            f("ContractorAddress_State", T::Str, false),
            f("ContractorAddress_Country", T::Str, false),
            f("ContractorAddress_ZipCode", T::Str, false),
            f("PointOfContactName", T::Str, false),
            f("PointOfContactTitle", T::Str, false),
            f("PointOfContactTelephone", T::Str, false),
            f("PointOfContactEmail", T::Str, false),
            f("ContractName", T::Str, false),
            f("ContractNumber", T::Str, false),
            f("ContractType", T::Str, false),
            f("ContractTaskOrEffortName", T::Str, false),
            f("ProgramName", T::Str, false),
            f("ProgramPhase", T::Str, false),
            f("EVMSAccepted", T::Bool, false),
            f("EVMSAcceptanceDate", T::Date, false),
        ],
    },
    Tab {
        name: "SourceSoftwareMetadata",
        single: true,
        pk: &[],
        fields: &[
            f("Data_SoftwareName", T::Str, false),
            f("Data_SoftwareVersion", T::Str, false),
            f("Data_SoftwareCompanyName", T::Str, false),
            f("Data_SoftwareComments", T::Text, false),
            f("Export_SoftwareName", T::Str, false),
            f("Export_SoftwareVersion", T::Str, false),
            f("Export_SoftwareCompanyName", T::Str, false),
            f("Export_SoftwareComments", T::Text, false),
        ],
    },
    Tab {
        name: "ContractData",
        single: true,
        pk: &[],
        fields: &[
            f("Quantity_Development", T::Dec, false),
            f("Quantity_LRIP", T::Dec, false),
            f("Quantity_Production", T::Dec, false),
            f("Quantity_Sustainment", T::Dec, false),
            f("NegotiatedContractCost", T::Dec, false),
            f("AuthorizedUnpricedWork", T::Dec, false),
            f("TargetFee", T::Dec, false),
            f("TargetPrice", T::Dec, false),
            f("EstimatedPrice", T::Dec, false),
            f("ContractCeiling", T::Dec, false),
            f("EstimatedContractCeiling", T::Dec, false),
            f("OriginalNegotiatedContractCost", T::Dec, false),
            f("ManagementEAC_BestCase", T::Dec, false),
            f("ManagementEAC_WorstCase", T::Dec, false),
            f("ManagementEAC_MostLikely", T::Dec, false),
            f("ContractBudgetBase", T::Dec, false),
            f("TotalAllocatedBudget", T::Dec, false),
            f("ContractStartDate", T::Date, false),
            f("ContractDefinitizationDate", T::Date, false),
            f("BaselineCompletionDate", T::Date, false),
            f("ContractCompletionDate", T::Date, false),
            f("ForecastCompletionDate", T::Date, false),
            f("LastOTBDate", T::Date, false),
        ],
    },
    Tab {
        name: "SummaryPerformance",
        single: false,
        pk: &["SummaryElementID"],
        fields: &[
            fe("SummaryElementID", T::Id, true, SUMMARY_ELEMENT),
            SUMMARY_FIELDS[0],
            SUMMARY_FIELDS[1],
            SUMMARY_FIELDS[2],
            SUMMARY_FIELDS[3],
            SUMMARY_FIELDS[4],
            SUMMARY_FIELDS[5],
            SUMMARY_FIELDS[6],
            SUMMARY_FIELDS[7],
            SUMMARY_FIELDS[8],
            SUMMARY_FIELDS[9],
            SUMMARY_FIELDS[10],
            SUMMARY_FIELDS[11],
            SUMMARY_FIELDS[12],
            SUMMARY_FIELDS[13],
            SUMMARY_FIELDS[14],
            SUMMARY_FIELDS[15],
        ],
    },
    Tab {
        name: "CustomSummaryPerformance",
        single: false,
        pk: &["ID"],
        fields: &[
            f("ID", T::Id, true),
            f("Name", T::Str, true),
            SUMMARY_FIELDS[0],
            SUMMARY_FIELDS[1],
            SUMMARY_FIELDS[2],
            SUMMARY_FIELDS[3],
            SUMMARY_FIELDS[4],
            SUMMARY_FIELDS[5],
            SUMMARY_FIELDS[6],
            SUMMARY_FIELDS[7],
            SUMMARY_FIELDS[8],
            SUMMARY_FIELDS[9],
            SUMMARY_FIELDS[10],
            SUMMARY_FIELDS[11],
            SUMMARY_FIELDS[12],
            SUMMARY_FIELDS[13],
            SUMMARY_FIELDS[14],
            SUMMARY_FIELDS[15],
        ],
    },
    Tab {
        name: "SummaryIndirectPerformance_ToDate",
        single: false,
        pk: &["SummaryIndirectElementID", "ReportingPeriodID"],
        fields: &[
            fe("SummaryIndirectElementID", T::Id, true, INDIRECT_ELEMENT),
            f("ReportingPeriodID", T::Int, false),
            f("BCWS_Dollars", T::Dec, false),
            f("BCWP_Dollars", T::Dec, false),
            f("ACWP_Dollars", T::Dec, false),
        ],
    },
    Tab {
        name: "SummaryIndirectPerformance_ToComplete",
        single: false,
        pk: &["SummaryIndirectElementID", "ReportingPeriodID"],
        fields: &[
            fe("SummaryIndirectElementID", T::Id, true, INDIRECT_ELEMENT),
            f("ReportingPeriodID", T::Int, true),
            f("BCWS_Dollars", T::Dec, false),
            f("EST_Dollars", T::Dec, false),
        ],
    },
    Tab { name: "Subcontractors", single: false, pk: &["ID"], fields: &[f("ID", T::Id, true), f("Name", T::Str, true)] },
    Tab {
        name: "WBS",
        single: false,
        pk: &["ID"],
        fields: &[f("Level", T::Int, true), f("ID", T::Id, true), f("Name", T::Str, true), f("ParentID", T::Id, false)],
    },
    Tab {
        name: "OBS",
        single: false,
        pk: &["ID"],
        fields: &[f("Level", T::Int, true), f("ID", T::Id, true), f("Name", T::Str, true), f("SubcontractorID", T::Id, false), f("ParentID", T::Id, false)],
    },
    Tab {
        name: "ControlAccounts",
        single: false,
        pk: &["ID"],
        fields: &[
            f("IsSummaryLevelPlanningPackage", T::Bool, false),
            f("ID", T::Id, true),
            f("Name", T::Str, true),
            f("BaselineStartDate", T::Date, false),
            f("BaselineEndDate", T::Date, false),
            f("ForecastStartDate", T::Date, false),
            f("ForecastEndDate", T::Date, false),
            f("ActualStartDate", T::Date, false),
            f("ActualEndDate", T::Date, false),
            f("ManagerName", T::Str, false),
            f("WBSElementID", T::Id, true),
            f("OBSElementID", T::Id, true),
        ],
    },
    Tab {
        name: "ControlAccountCustomFieldDefinitions",
        single: false,
        pk: &["CustomFieldID"],
        fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Name", T::Str, true), f("Comments", T::Text, false)],
    },
    Tab {
        name: "ControlAccountCustomFieldValues",
        single: false,
        pk: &["ControlAccountID", "CustomFieldID"],
        fields: &[f("ControlAccountID", T::Id, true), f("CustomFieldID", T::Id, true), f("Value", T::Str, true)],
    },
    Tab {
        name: "WorkPackages",
        single: false,
        pk: &["ID"],
        fields: &[
            f("IsPlanningPackage", T::Bool, false),
            f("ID", T::Id, true),
            f("Name", T::Str, true),
            f("BaselineStartDate", T::Date, false),
            f("BaselineEndDate", T::Date, false),
            f("ForecastStartDate", T::Date, false),
            f("ForecastEndDate", T::Date, false),
            f("ActualStartDate", T::Date, false),
            f("ActualEndDate", T::Date, false),
            fe("EarnedValueTechniqueID", T::Id, false, EVT),
            f("OtherEarnedValueTechnique", T::Str, false),
            f("ControlAccountID", T::Id, true),
        ],
    },
    Tab {
        name: "WorkPackageCustomFieldDefinitions",
        single: false,
        pk: &["CustomFieldID"],
        fields: &[fe("CustomFieldID", T::Id, true, CUSTOM), f("Name", T::Str, true), f("Comments", T::Text, false)],
    },
    Tab {
        name: "WorkPackageCustomFieldValues",
        single: false,
        pk: &["WorkPackageID", "CustomFieldID"],
        fields: &[f("WorkPackageID", T::Id, true), f("CustomFieldID", T::Id, true), f("Value", T::Str, true)],
    },
    Tab {
        name: "ReportingCalendar",
        single: false,
        pk: &["ID"],
        fields: &[f("ID", T::Int, true), f("StartDate", T::Date, true), f("EndDate", T::Date, true), f("WorkingHours", T::Int, true)],
    },
    Tab { name: "BCWS_ToDate", single: false, pk: VALUE_PK, fields: VALUE_FIELDS },
    Tab { name: "BCWP_ToDate", single: false, pk: VALUE_PK, fields: VALUE_FIELDS },
    Tab { name: "ACWP_ToDate", single: false, pk: VALUE_PK, fields: VALUE_FIELDS },
    Tab { name: "BCWS_ToComplete", single: false, pk: VALUE_PK, fields: VALUE_FIELDS },
    Tab { name: "EST_ToComplete", single: false, pk: VALUE_PK, fields: VALUE_FIELDS },
    Tab { name: "ReprogrammingAdjustments", single: false, pk: &["ControlAccountID"], fields: REPROG_FIELDS },
];
/// Child table, child field, parent table, parent field.
const FKS: &[(&str, &str, &str, &str)] = &[
    ("DatasetMetadata", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("SummaryIndirectPerformance_ToDate", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("SummaryIndirectPerformance_ToComplete", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("OBS", "SubcontractorID", "Subcontractors", "ID"),
    ("WBS", "ParentID", "WBS", "ID"),
    ("OBS", "ParentID", "OBS", "ID"),
    ("ControlAccounts", "WBSElementID", "WBS", "ID"),
    ("ControlAccounts", "OBSElementID", "OBS", "ID"),
    ("ControlAccountCustomFieldValues", "ControlAccountID", "ControlAccounts", "ID"),
    ("ControlAccountCustomFieldValues", "CustomFieldID", "ControlAccountCustomFieldDefinitions", "CustomFieldID"),
    ("WorkPackages", "ControlAccountID", "ControlAccounts", "ID"),
    ("WorkPackageCustomFieldValues", "WorkPackageID", "WorkPackages", "ID"),
    ("WorkPackageCustomFieldValues", "CustomFieldID", "WorkPackageCustomFieldDefinitions", "CustomFieldID"),
    ("BCWS_ToDate", "ControlAccountID", "ControlAccounts", "ID"),
    ("BCWS_ToDate", "WorkPackageID", "WorkPackages", "ID"),
    ("BCWS_ToDate", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("BCWP_ToDate", "ControlAccountID", "ControlAccounts", "ID"),
    ("BCWP_ToDate", "WorkPackageID", "WorkPackages", "ID"),
    ("BCWP_ToDate", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("ACWP_ToDate", "ControlAccountID", "ControlAccounts", "ID"),
    ("ACWP_ToDate", "WorkPackageID", "WorkPackages", "ID"),
    ("ACWP_ToDate", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("BCWS_ToComplete", "ControlAccountID", "ControlAccounts", "ID"),
    ("BCWS_ToComplete", "WorkPackageID", "WorkPackages", "ID"),
    ("BCWS_ToComplete", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("EST_ToComplete", "ControlAccountID", "ControlAccounts", "ID"),
    ("EST_ToComplete", "WorkPackageID", "WorkPackages", "ID"),
    ("EST_ToComplete", "ReportingPeriodID", "ReportingCalendar", "ID"),
    ("ReprogrammingAdjustments", "ControlAccountID", "ControlAccounts", "ID"),
];

fn int_of(rec: &Rec, k: &str) -> Option<i64> {
    rec.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|x| x as i64)))
}
fn present(rec: &Rec, k: &str) -> bool {
    !rec.get(k).map_or(true, |v| v.is_null() || v.as_str() == Some(""))
}

/// The WBS and OBS rule: depth-first levels, a single root, and each ParentID the nearest preceding
/// element at a lower level.
fn hierarchy(name: &str, rows: &[Rec]) -> Result<()> {
    let mut stack: Vec<(i64, String)> = Vec::new();
    for (n, rec) in rows.iter().enumerate() {
        let at = |m: &str| format!("{name} record {}: {m}", n + 1);
        let level = int_of(rec, "Level").unwrap_or(0);
        let id = key_text(rec.get("ID"));
        if level < 1 {
            return Err(at("Level must be at least 1"));
        }
        match stack.last() {
            None if level != 1 => return Err(at("the first record must have Level 1")),
            Some(_) if level == 1 => return Err(at("only the first record may have Level 1")),
            Some((prev, _)) if level > prev + 1 => return Err(at("an element may be at most one level deeper than the element before it")),
            _ => {}
        }
        while stack.last().is_some_and(|(l, _)| *l >= level) {
            stack.pop();
        }
        let parent = stack.last().map(|(_, id)| id.clone());
        let declared = Some(key_text(rec.get("ParentID"))).filter(|s| !s.is_empty());
        if parent != declared {
            return Err(at("ParentID must be the nearest preceding element at a lower level (none for the first)"));
        }
        stack.push((level, id));
    }
    Ok(())
}
/// Ids of elements that have no child element.
fn leaves(rows: &[Rec]) -> HashSet<String> {
    let parents: HashSet<String> = rows.iter().filter(|r| present(r, "ParentID")).map(|r| key_text(r.get("ParentID"))).collect();
    rows.iter().map(|r| key_text(r.get("ID"))).filter(|id| !parents.contains(id)).collect()
}

pub(crate) fn validate_texts(texts: &BTreeMap<String, Vec<u8>>) -> Result<crate::ipmdar::Summary> {
    let data = load_tables(texts, TABLES, FKS)?;
    let rows = |t: &str| data.get(t).map_or(&[][..], Vec::as_slice);
    for rec in rows("DatasetMetadata") {
        if field_str(rec, "ContractorIDCode").is_some() && field_str(rec, "ContractorIDCodeTypeID").is_none() {
            return Err("DatasetMetadata: ContractorIDCode needs a ContractorIDCodeTypeID".into());
        }
        if field_str(rec, "EVMSAcceptanceDate").is_some() && rec.get("EVMSAccepted").and_then(Value::as_bool) != Some(true) {
            return Err("DatasetMetadata: EVMSAcceptanceDate needs EVMSAccepted to be true".into());
        }
    }
    let metadata_period = rows("DatasetMetadata").first().and_then(|r| int_of(r, "ReportingPeriodID"));
    let config = rows("DatasetConfiguration").first().ok_or("DatasetConfiguration is required but missing")?;
    let cfg = |k: &str| config.get(k).and_then(Value::as_bool).unwrap_or(false);

    hierarchy("WBS", rows("WBS"))?;
    hierarchy("OBS", rows("OBS"))?;
    let (wbs_leaf, obs_leaf) = (leaves(rows("WBS")), leaves(rows("OBS")));
    for rec in rows("ControlAccounts") {
        let id = key_text(rec.get("ID"));
        if !wbs_leaf.contains(&key_text(rec.get("WBSElementID"))) {
            return Err(format!("ControlAccounts: {id} must refer to a WBS element with no child elements"));
        }
        if !obs_leaf.contains(&key_text(rec.get("OBSElementID"))) {
            return Err(format!("ControlAccounts: {id} must refer to an OBS element with no child elements"));
        }
    }
    for rec in rows("WorkPackages") {
        if present(rec, "OtherEarnedValueTechnique") && !matches!(field_str(rec, "EarnedValueTechniqueID"), Some("OTHER_DISCRETE" | "FIXED_X_Y")) {
            return Err(format!("WorkPackages: {} has OtherEarnedValueTechnique without OTHER_DISCRETE or FIXED_X_Y", key_text(rec.get("ID"))));
        }
    }
    // The reporting calendar: IDs 1, 2, 3 in order, periods that follow one another.
    let mut previous: Option<chrono::NaiveDate> = None;
    for (n, rec) in rows("ReportingCalendar").iter().enumerate() {
        let at = |m: &str| format!("ReportingCalendar record {}: {m}", n + 1);
        if int_of(rec, "ID") != Some(n as i64 + 1) {
            return Err(at("IDs must run 1, 2, 3 in order"));
        }
        let day = |k: &str| field_str(rec, k).and_then(|t| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok());
        let (s, e) = (day("StartDate").ok_or_else(|| at("StartDate"))?, day("EndDate").ok_or_else(|| at("EndDate"))?);
        if s > e {
            return Err(at("StartDate must be on or before EndDate"));
        }
        if let Some(p) = previous {
            if s != p.succ_opt().unwrap_or(p) {
                return Err(at("StartDate must be the day after the previous EndDate"));
            }
        }
        if int_of(rec, "WorkingHours").unwrap_or(-1) < 0 {
            return Err(at("WorkingHours cannot be negative"));
        }
        previous = Some(e);
    }
    for rec in rows("SummaryPerformance") {
        if field_str(rec, "SummaryElementID") != Some("PMB") && HOURS_FIELDS.iter().any(|k| present(rec, k)) {
            return Err("SummaryPerformance: hours fields must be empty unless the element is PMB".into());
        }
    }
    // The value tables, by the dataset configuration.
    for table in VALUE_TABLES {
        let to_date = table.ends_with("_ToDate");
        let (by_wp, element) = (cfg(&format!("{table}_ByWorkPackage")), cfg(&format!("{table}_HasElementOfCostValues")));
        let (direct, indirect) = (cfg("Detail_HasDirectValues"), cfg("Detail_HasIndirectValues"));
        for (n, rec) in rows(table).iter().enumerate() {
            let at = |m: &str| format!("{table} record {}: {m}", n + 1);
            if to_date && present(rec, "ReportingPeriodID") != cfg("ToDate_TimePhased") {
                return Err(at("ReportingPeriodID must be present exactly when ToDate_TimePhased is true"));
            }
            if by_wp {
                if !present(rec, "WorkPackageID") || present(rec, "ControlAccountID") {
                    return Err(at("this table is by work package: WorkPackageID is required and ControlAccountID must be empty"));
                }
            } else if !present(rec, "ControlAccountID") || present(rec, "WorkPackageID") {
                return Err(at("this table is by control account: ControlAccountID is required and WorkPackageID must be empty"));
            }
            let want = |fields: &[&str], on: bool| -> Result<()> {
                for k in fields {
                    if present(rec, k) != on {
                        return Err(at(&format!("{k} must be {} under the dataset configuration", if on { "present" } else { "empty" })));
                    }
                }
                Ok(())
            };
            want(&["Value_Dollars_Direct"], direct)?;
            want(&["Value_Dollars_LAB", "Value_Dollars_MAT", "Value_Dollars_ODC", "Value_Dollars_SUB"], element)?;
            want(&["Value_Dollars_LAB_Direct", "Value_Dollars_MAT_Direct", "Value_Dollars_ODC_Direct", "Value_Dollars_SUB_Direct"], element && direct)?;
            want(&["Value_Dollars_OH", "Value_Dollars_COM", "Value_Dollars_GA"], indirect)?;
            if let (Some(p), Some(m)) = (int_of(rec, "ReportingPeriodID"), metadata_period) {
                if to_date && p > m {
                    return Err(at("ReportingPeriodID must not be after the dataset's reporting period"));
                }
                if !to_date && p <= m {
                    return Err(at("ReportingPeriodID must be after the dataset's reporting period"));
                }
            }
        }
    }
    for (n, rec) in rows("SummaryIndirectPerformance_ToDate").iter().enumerate() {
        let at = |m: &str| format!("SummaryIndirectPerformance_ToDate record {}: {m}", n + 1);
        if present(rec, "ReportingPeriodID") != cfg("ToDate_TimePhased") {
            return Err(at("ReportingPeriodID must be present exactly when ToDate_TimePhased is true"));
        }
        if let (Some(p), Some(m)) = (int_of(rec, "ReportingPeriodID"), metadata_period) {
            if p > m {
                return Err(at("ReportingPeriodID must not be after the dataset's reporting period"));
            }
        }
    }
    for (n, rec) in rows("SummaryIndirectPerformance_ToComplete").iter().enumerate() {
        if let (Some(p), Some(m)) = (int_of(rec, "ReportingPeriodID"), metadata_period) {
            if p <= m {
                return Err(format!("SummaryIndirectPerformance_ToComplete record {}: ReportingPeriodID must be after the dataset's reporting period", n + 1));
            }
        }
    }
    Ok(crate::ipmdar::Summary { rows: data.iter().map(|(k, v)| ((*k).to_owned(), v.len())).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Read;

    fn document() -> ProjectDocument {
        let calendar = json!({
            "id": "5d", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]],
            "exceptions": [], "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 172, "hours_per_year": 2000
        });
        let activity = |id: &str, wbs: &str, kind: &str, hours: u32| {
            json!({"id": id, "wbs": wbs, "type": kind, "calendar": "5d", "duration_hours": hours, "status": "not_started",
                "duration_type": "fixed_duration", "percent_complete_type": "duration", "actual_start": null, "actual_finish": null,
                "constraints": [], "resources": [], "expected_finish": null})
        };
        serde_json::from_value(json!({
            "schema_version": 1, "name": "Demo",
            "input": {
                "case_id": "c", "origin": "test",
                "project": {"id": "P1", "planned_start": "2026-11-16 08:00", "data_date": "2026-11-18 08:00", "must_finish_by": null},
                "calendar": calendar,
                "wbs": [{"id": "ROOT", "parent": null}, {"id": "W1", "parent": "ROOT"}],
                "activities": [activity("A1", "W1", "task_dependent", 8), activity("A2", "W1", "task_dependent", 16), activity("A3", "ROOT", "task_dependent", 8)],
                "relationships": []
            },
            "settings": {
                "origin": "test", "ignore_external_relationships": false, "make_open_ended_critical": false, "use_expected_finish": false,
                "automatic_scheduling": true, "level_during_scheduling": false, "recalculate_assignment_costs": false, "progress_mode": "retained_logic",
                "start_to_start_lag_from": "early_start", "critical_method": "total_float", "critical_threshold_hours": 0, "float_end_date": "",
                "total_float_method": "finish", "lag_calendar": "successor", "multiple_float_paths": false, "default_project": "P1",
                "admin_use_assigned_calendar_conversions": false, "forecast_start_during_scheduling": false
            },
            "activity_names": {"A1": "Design", "A2": "Build", "A3": "Handover"},
            "wbs_names": {"ROOT": "Project", "W1": "Works"},
            "resource_directory": []
        }))
.expect("fixture document")
    }
    fn usd(amount: &str) -> Option<ExactMoney> {
        Some(ExactMoney { currency: "USD".into(), amount: amount.into() })
    }
    fn figures(id: &str, budget: &str, planned: &str, earned: &str, actual: &str) -> CpdActivity {
        CpdActivity {
            activity_id: id.into(),
            budget: usd(budget),
            planned: usd(planned),
            earned: usd(earned),
            actual: usd(actual),
            at_completion: usd(budget),
            baseline_start: Some("2026-11-16 08:00".into()),
            baseline_finish: Some("2026-11-17 17:00".into()),
        }
    }
    fn demo_activities() -> Vec<CpdActivity> {
        vec![figures("A1", "1000", "1000", "1000", "900"), figures("A2", "7/3", "1", "1/3", "1/2"), figures("A3", "500", "0", "0", "0")]
    }
    fn export_with(activities: &[CpdActivity]) -> Result<CpdExport> {
        let doc = document();
        export(&CpdRequest { document: &doc, calculation: None, activities, metadata: &Metadata::default(), obs: None })
    }
    fn read_table(bytes: &[u8], name: &str) -> Value {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut text = String::new();
        zip.by_name(&format!("{name}.json")).expect("entry").read_to_string(&mut text).expect("read");
        serde_json::from_str(&text).expect("json")
    }
    /// The dataset with its tables changed by `change`.
    fn rebuild(bytes: &[u8], change: impl Fn(&str, Value) -> Value) -> Vec<u8> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut files = Vec::new();
        for i in 0..zip.len() {
            let mut e = zip.by_index(i).expect("entry");
            let name = e.name().expect("name").trim_end_matches(".json").to_owned();
            let mut text = String::new();
            e.read_to_string(&mut text).expect("read");
            if name != "FileType.txt" {
                files.push((name.clone(), change(&name, serde_json::from_str(&text).expect("json"))));
            }
        }
        write_zip_as(&files, FILE_TYPE).expect("zip")
    }

    #[test]
    fn money_rounds_to_ten_thousandths_half_away_from_zero() {
        assert_eq!(scaled("7/3").unwrap(), 23_333);
        assert_eq!(scaled("-7/3").unwrap(), -23_333);
        assert_eq!(scaled("1/20000").unwrap(), 1);
        assert_eq!(scaled("-1/20000").unwrap(), -1);
        assert_eq!(scaled("12").unwrap(), 120_000);
        assert!(scaled("1/0").is_err() && scaled("abc").is_err());
        assert_eq!(decimal(120_000), json!(12));
        assert_eq!(decimal(23_333), json!(2.3333));
    }
    #[test]
    fn export_meets_the_specification_and_reports_the_performance() {
        let out = export_with(&demo_activities()).expect("export");
        validate(&out.bytes).expect("valid");
        assert_eq!(out.report.file_type, FILE_TYPE);
        assert_eq!((out.report.work_packages, out.report.control_accounts), (3, 2));
        assert!(out.report.excluded.is_empty());
        // ROOT holds A3 and has the child W1, so A3 sits on a leaf SAM adds; W1 is a leaf.
        let wbs = read_table(&out.bytes, "WBS");
        let ids: Vec<&str> = wbs.as_array().unwrap().iter().map(|r| r["ID"].as_str().unwrap()).collect();
        assert_eq!(ids, ["ROOT", "ROOT (direct)", "W1"]);
        assert_eq!(wbs[0].get("ParentID"), None);
        assert_eq!(wbs[2]["ParentID"], "ROOT");
        let accounts = read_table(&out.bytes, "ControlAccounts");
        assert_eq!(accounts[0]["OBSElementID"], OBS_ID);
        let wp = read_table(&out.bytes, "WorkPackages");
        let a3 = wp.as_array().unwrap().iter().find(|r| r["ID"] == "A3").unwrap();
        assert_eq!(a3["ControlAccountID"], "CA:ROOT (direct)");
        assert_eq!(a3["EarnedValueTechniqueID"], "PERCENT_COMPLETE");
        // Work-package amounts and the PMB summary (the sum of the rounded amounts).
        let bcwp = read_table(&out.bytes, "BCWP_ToDate");
        let a2 = bcwp.as_array().unwrap().iter().find(|r| r["WorkPackageID"] == "A2").unwrap();
        assert_eq!(a2["Value_Dollars"], json!(0.3333));
        assert!(a2.get("ControlAccountID").is_none() && a2.get("ReportingPeriodID").is_none());
        let summary = read_table(&out.bytes, "SummaryPerformance");
        assert_eq!(summary[0]["SummaryElementID"], "PMB");
        assert_eq!(summary[0]["BAC_Dollars"], json!(1502.3333));
        assert_eq!(summary[0]["BCWS_CumulativeToDate_Dollars"], json!(1001));
        assert_eq!(summary[0]["ACWP_CumulativeToDate_Dollars"], json!(900.5));
        assert_eq!(read_table(&out.bytes, "ContractData")["TotalAllocatedBudget"], json!(1502.3333));
        // One reporting period ending on the Data Date.
        let period = read_table(&out.bytes, "ReportingCalendar");
        assert_eq!(period[0]["EndDate"], "2026-11-18");
        assert_eq!(period[0]["StartDate"], "2026-11-16");
        assert_eq!(period[0]["WorkingHours"], 24); // 16,, 8 hours each
        assert_eq!(read_table(&out.bytes, "DatasetMetadata")["ReportingPeriodID"], 1);
        // The same input gives the same bytes; the Schedule Performance checker entry point accepts the file too.
        assert_eq!(export_with(&demo_activities()).unwrap().bytes, out.bytes);
        crate::ipmdar::validate(&out.bytes).expect("ipmdar::validate dispatches on FileType.txt");
    }
    #[test]
    fn an_activity_with_an_unknown_figure_is_left_out_and_named() {
        let mut list = demo_activities();
        list[1].earned = None;
        list.pop();
        let out = export_with(&list).expect("export");
        assert_eq!(out.report.work_packages, 1);
        assert_eq!(out.report.excluded, ["A2: unknown earned value", "A3: no cost figures supplied"]);
        assert_eq!(read_table(&out.bytes, "SummaryPerformance")[0]["BAC_Dollars"], json!(1000));
        // EAC is written only when every work package has one.
        let mut partial = demo_activities();
        partial[0].at_completion = None;
        let out = export_with(&partial).expect("export");
        assert!(read_table(&out.bytes, "SummaryPerformance")[0].get("EAC_Dollars").is_none());
        assert!(out.report.notices.iter().any(|n| n.starts_with("EAC is not written")));
    }
    #[test]
    fn nothing_to_report_and_mixed_currencies_are_refused() {
        let mut none = demo_activities();
        for a in &mut none {
            a.actual = None;
        }
        assert!(export_with(&none).err().unwrap().contains("complete set"));
        let mut mixed = demo_activities();
        mixed[1].actual = Some(ExactMoney { currency: "EUR".into(), amount: "1".into() });
        assert!(export_with(&mixed).err().unwrap().contains("does not convert"));
    }
    #[test]
    fn the_checker_refuses_each_class_of_violation() {
        let good = export_with(&demo_activities()).expect("export").bytes;
        let edit = |table: &'static str, f: fn(&mut Value)| {
            rebuild(&good, move |name, mut v| {
                if name == table {
                    f(&mut v);
                }
                v
            })
        };
        let refused = |bytes: Vec<u8>| validate(&bytes).err().expect("must be refused");
        // A control account on a WBS element that has children.
        let e = refused(edit("ControlAccounts", |v| v[0]["WBSElementID"] = json!("ROOT")));
        assert!(e.contains("no child elements"), "{e}");
        // A table keyed by work package that gives a control account instead.
        let e = refused(edit("BCWS_ToDate", |v| {
            v[0]["ControlAccountID"] = json!("CA:W1");
            v[0].as_object_mut().unwrap().remove("WorkPackageID");
        }));
        assert!(e.contains("by work package"), "{e}");
        // A reporting period when the configuration is not time phased.
        let e = refused(edit("BCWP_ToDate", |v| v[0]["ReportingPeriodID"] = json!(1)));
        assert!(e.contains("ToDate_TimePhased"), "{e}");
        // Element-of-cost values the configuration does not announce.
        let e = refused(edit("ACWP_ToDate", |v| v[0]["Value_Dollars_LAB"] = json!(1)));
        assert!(e.contains("Value_Dollars_LAB"), "{e}");
        // Hours on a summary row that is not the PMB.
        let e = refused(edit("SummaryPerformance", |v| {
            v[0]["SummaryElementID"] = json!("UB");
            v[0]["BAC_Hours"] = json!(1);
        }));
        assert!(e.contains("PMB"), "{e}");
        // A reporting calendar that does not start at 1; an unknown foreign key; an unknown field.
        // Renumbering the first period also breaks the tables that refer to period 1; either check refuses it on the calendar.
        assert!(refused(edit("ReportingCalendar", |v| v[0]["ID"] = json!(2))).contains("ReportingCalendar"));
        assert!(refused(edit("WorkPackages", |v| v[0]["ControlAccountID"] = json!("nope"))).contains("no matching record"));
        assert!(refused(edit("WBS", |v| v[0]["Surprise"] = json!(1))).contains("not a field"));
        // A second root and a skipped level in the WBS.
        assert!(refused(edit("WBS", |v| v[1]["Level"] = json!(1))).contains("only the first record"));
        assert!(refused(edit("WBS", |v| v[1]["Level"] = json!(3))).contains("one level deeper"));
        // A Schedule Performance Dataset file is not a Contract Performance Dataset.
        let schedule_type = write_zip_as(&[("DatasetMetadata".into(), json!({"DistributionStatement": "x"}))], "IPMDAR_SCHEDULE_PERFORMANCE_DATASET/1.0").unwrap();
        assert!(refused(schedule_type).contains("must read exactly"));
    }
}
