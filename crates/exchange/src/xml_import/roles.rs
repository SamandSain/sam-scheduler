//! XML roles (B30 follow-up (h)).
//!
//! Source of the element names and value labels: The 22.12 release XML schema (`refapibo.xsd`;
//! `ResourceRoleType` at the top of the file. They are written into the XER-shaped source as the ROLES, ROLERATE
//! and RSRCROLE tables with the standard column names (the 22.12 release ppmSchema.xml), which the reviewed role admission
//! reads as it reads an XER's. The XML role rate has prices and no date, and the dated maximum units are separate
//! RoleLimit records; the standard database keeps both in ROLERATE rows (start_date, max_qty_per_hr, cost_per_qty..5). So
//! each role gets one ROLERATE row at the project's planned start (or its earliest limit, if earlier) and one at each
//! RoleLimit's EffectiveDate, every row carrying the role's prices and the limit in effect from that date.
use super::{Result, Scope, at};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const ROLES_FIELDS: &[&str] =
    &["role_id", "role_short_name", "role_name", "seq_num", "parent_role_id", "def_cost_qty_link_flag", "cost_qty_type", "pobs_id"];
pub(super) const ROLERATE_FIELDS: &[&str] = &[
    "role_rate_id", "role_id", "start_date", "max_qty_per_hr", "cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4",
    "cost_per_qty5",
];
pub(super) const RSRCROLE_FIELDS: &[&str] = &["rsrc_id", "role_id", "skill_level"];

const ROLE: &[&str] = &[
    "CalculateCostFromUnits", "CreateDate", "CreateUser", "Id", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "ParentObjectId",
    "Responsibilities", "SequenceNumber", "ProjectRoleSpread",
];
// xchgacct: The 25.12 release writes a RoleRate per effective date,
// 22.12's mapping one undated RoleRate per role with RoleLimit carrying the dates. Both are read.
const RATE: &[&str] = &[
    "CreateDate", "CreateUser", "EffectiveDate", "LastUpdateDate", "LastUpdateUser", "MaxUnitsPerTime", "ObjectId", "PricePerUnit",
    "PricePerUnit2", "PricePerUnit3", "PricePerUnit4", "PricePerUnit5", "RoleId", "RoleName", "RoleObjectId",
];
const PRICES: [&str; 5] = ["PricePerUnit", "PricePerUnit2", "PricePerUnit3", "PricePerUnit4", "PricePerUnit5"];
const LIMIT: &[&str] = &["CreateDate", "CreateUser", "EffectiveDate", "LastUpdateDate", "LastUpdateUser", "MaxUnitsPerTime", "ObjectId", "RoleObjectId"];
const LINK: &[&str] = &[
    "CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "Proficiency", "ResourceId", "ResourceName", "ResourceObjectId", "RoleId",
    "RoleName", "RoleObjectId",
];
const PROFICIENCY: &[(&str, &str)] =
    &[("1 - Master", "1"), ("2 - Expert", "2"), ("3 - Skilled", "3"), ("4 - Proficient", "4"), ("5 - Inexperienced", "5")];

#[derive(Default)]
pub(super) struct Tables {
    pub roles: Vec<Vec<String>>,
    pub rates: Vec<Vec<String>>,
    pub links: Vec<Vec<String>>,
    /// Each role's first price, for a role assignment that names none.
    pub price: BTreeMap<String, String>,
    /// The base currency's Id, for the projection's header (role admission reads it there).
    pub currency: Option<String>,
}

pub(super) struct Nodes {
    pub roles: Vec<usize>,
    pub rates: Vec<usize>,
    pub limits: Vec<usize>,
    pub links: Vec<usize>,
}
impl Nodes {
    pub fn new() -> Self {
        Self { roles: vec![], rates: vec![], limits: vec![], links: vec![] }
    }
}

fn account(s: &Scope, path: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}

/// The text of an element's first child of that name.
fn child(doc: &CompatXmlDocument, n: usize, name: &str) -> Option<String> {
    doc.kids(n).iter().find(|&&k| doc.compat_name(k) == Some(name)).map(|&k| doc.text_of(k).trim().to_owned())
}

/// Roles, their rates and limits, and resource-role links. `resources` are the RSRC rows (ObjectId first) and
/// `start` is the project's planned start in the XER date form.
pub(super) fn read(
    doc: &CompatXmlDocument, nodes: &Nodes, currency_nodes: &[usize], resources: &[Vec<String>], start: &str,
    kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>,
) -> Result<Tables> {
    let mut t = Tables::default();
    let mut parents: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for &n in &nodes.roles {
        let mut s = Scope::new(doc, n, "Role", ROLE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("Role {id}");
        if parents.contains_key(&id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let parent = if s.opt("ParentObjectId")?.is_some() { s.number("ParentObjectId")? } else { String::new() };
        let seq = if s.opt("SequenceNumber")?.is_some() { s.number("SequenceNumber")? } else { String::new() };
        let link = match s.opt("CalculateCostFromUnits")?.as_deref() {
            None | Some("0") | Some("false") => "N",
            Some("1") | Some("true") => "Y",
            Some(v) => return Err(at(doc, s.map["CalculateCostFromUnits"], &format!("{}: element CalculateCostFromUnits {v:?} is not 0 or 1", s.what))),
        };
        t.roles.push(vec![id.clone(), s.req("Id")?, s.req("Name")?, seq, parent.clone(), link.into(), "QT_Hour".into(), String::new()]);
        parents.insert(id, (parent, n));
        account(&s, "Role", kept, used);
    }
    for (id, (parent, n)) in &parents {
        if parent.is_empty() {
            continue;
        }
        if !parents.contains_key(parent) {
            return Err(at(doc, *n, &format!("Role {id}: ParentObjectId {parent} names no Role in the file")));
        }
        let (mut at_role, mut steps) = (parent.as_str(), 0);
        while !at_role.is_empty() {
            if at_role == id || steps > parents.len() {
                return Err(at(doc, *n, &format!("Role {id}: the role hierarchy has a cycle")));
            }
            at_role = parents[at_role].0.as_str();
            steps += 1;
        }
    }
    let mut prices: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // The 25.12 release's dated role rates: role -> date -> (max units per hour, five prices).
    let mut dated: BTreeMap<String, BTreeMap<String, (String, Vec<String>)>> = BTreeMap::new();
    for &n in &nodes.rates {
        let mut s = Scope::new(doc, n, "RoleRate", RATE, &[])?;
        let role = s.number("RoleObjectId")?;
        s.what = format!("RoleRate of Role {role}");
        if !parents.contains_key(&role) {
            return Err(at(doc, n, &format!("{}: RoleObjectId {role} names no Role in the file", s.what)));
        }
        let mut row = vec![];
        for name in PRICES {
            row.push(s.nonnegative(name)?.unwrap_or_default());
        }
        if row[0].is_empty() {
            row[0] = "0".into();
        }
        let effective = s.opt_date("EffectiveDate")?;
        if !effective.is_empty() {
            let max = s.nonnegative("MaxUnitsPerTime")?.unwrap_or_default();
            if dated.entry(role.clone()).or_default().insert(effective.clone(), (max, row)).is_some() {
                return Err(at(doc, n, &format!("{}: two rates on {effective}", s.what)));
            }
            account(&s, "RoleRate", kept, used);
            continue;
        }
        if prices.insert(role.clone(), row).is_some() {
            return Err(at(doc, n, &format!("{}: a role has one undated rate in XML; this one has two", s.what)));
        }
        account(&s, "RoleRate", kept, used);
    }
    let mut limits: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for &n in &nodes.limits {
        let mut s = Scope::new(doc, n, "RoleLimit", LIMIT, &[])?;
        let role = s.number("RoleObjectId")?;
        s.what = format!("RoleLimit of Role {role}");
        if !parents.contains_key(&role) {
            return Err(at(doc, n, &format!("{}: RoleObjectId {role} names no Role in the file", s.what)));
        }
        // SAM's own export writes a blank EffectiveDate for a limit with no date (read as no date, as for a ResourceRate); the standard behaviour
        // 25.12's carries seconds, read to the minute.
        let date = match s.opt("EffectiveDate")? {
            None => String::new(),
            Some(v) => {
                let v = if v.len() == 19 && v.as_bytes()[16] == b':' { format!("{}:00", &v[..16]) } else { v };
                super::date_cell(&v).map_err(|e| at(doc, s.map["EffectiveDate"], &format!("{}: element EffectiveDate {e}", s.what)))?
            }
        };
        // SAM's own export writes a limit with no maximum as a nil MaxUnitsPerTime (its XER row holds none); it reads back as the same blank.
        let max = s.nonnegative("MaxUnitsPerTime")?.unwrap_or_default();
        if limits.entry(role).or_default().insert(date.clone(), max).is_some() {
            return Err(at(doc, n, &format!("{}: two limits on {date}", s.what)));
        }
        account(&s, "RoleLimit", kept, used);
    }
    let mut next = 0u64;
    for role in parents.keys() {
        if let Some(rates) = dated.get(role) {
            // The 25.12 release: the rates themselves carry the dates; its RoleLimit repeats them.
            for (i, (date, (max, price))) in rates.iter().enumerate() {
                if i == 0 {
                    t.price.insert(role.clone(), price[0].clone());
                }
                next += 1;
                let mut row = vec![next.to_string(), role.clone(), date.clone(), max.clone()];
                row.extend(price.iter().cloned());
                t.rates.push(row);
            }
            continue;
        }
        let own = limits.get(role).cloned().unwrap_or_default();
        let price = prices.get(role).cloned();
        if price.is_none() && own.is_empty() {
            continue;
        }
        let price = price.unwrap_or_else(|| vec!["0".into(), String::new(), String::new(), String::new(), String::new()]);
        t.price.insert(role.clone(), price[0].clone());
        let mut dates: Vec<(String, String)> = own.into_iter().collect();
        let first = dates.first().map(|d| d.0.clone());
        let base = first.as_deref().map_or(start, |d| d.min(start)).to_owned();
        if first.as_deref() != Some(base.as_str()) && prices.contains_key(role) {
            dates.insert(0, (base, String::new()));
        }
        for (date, max) in dates {
            next += 1;
            let mut row = vec![next.to_string(), role.clone(), date, max];
            row.extend(price.iter().cloned());
            t.rates.push(row);
        }
    }
    let ids: BTreeSet<&str> = resources.iter().map(|r| r[0].as_str()).collect();
    let mut linked = BTreeSet::new();
    for &n in &nodes.links {
        let mut s = Scope::new(doc, n, "ResourceRole", LINK, &[])?;
        let (resource, role) = (s.number("ResourceObjectId")?, s.number("RoleObjectId")?);
        s.what = format!("ResourceRole ({resource}, {role})");
        if !ids.contains(resource.as_str()) {
            return Err(at(doc, n, &format!("{}: ResourceObjectId {resource} names no Resource in the file", s.what)));
        }
        if !parents.contains_key(&role) {
            return Err(at(doc, n, &format!("{}: RoleObjectId {role} names no Role in the file", s.what)));
        }
        if !linked.insert((resource.clone(), role.clone())) {
            return Err(at(doc, n, &format!("{}: it appears twice", s.what)));
        }
        let level = s.pick("Proficiency", PROFICIENCY)?;
        t.links.push(vec![resource, role, level]);
        account(&s, "ResourceRole", kept, used);
    }
    if !t.rates.is_empty() {
        let mut base: Vec<String> = currency_nodes
.iter()
.filter(|&&n| matches!(child(doc, n, "IsBaseCurrency").as_deref(), Some("1") | Some("true")))
.filter_map(|&n| child(doc, n, "Id"))
.collect();
        // xchgacct: The 25.12 release writes no IsBaseCurrency (its Currency has ExchangeRate 1 for the base); one currency, or the
        // one at exchange rate 1, is the base.
        if base.is_empty() {
            let at_one: Vec<String> = currency_nodes.iter()
.filter(|&&n| child(doc, n, "ExchangeRate").and_then(|r| r.parse::<f64>().ok()) == Some(1.0) || currency_nodes.len() == 1)
.filter_map(|&n| child(doc, n, "Id"))
.collect();
            if at_one.len() == 1 {
                base = at_one;
            }
        }
        match base.as_slice() {
            [id] if id.len() == 3 && id.bytes().all(|b| b.is_ascii_uppercase()) => t.currency = Some(id.clone()),
            _ => return Err(at(doc, 0, "Role rates need exactly one base Currency (IsBaseCurrency 1) with a three-letter Id in the file")),
        }
    }
    Ok(t)
}
