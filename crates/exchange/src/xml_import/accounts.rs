//! Cost accounts, resource curves, notebook topics and project / WBS notes in XML (xchgacct).
//!
//! Element and field names are the 25.12 release's
//! and refapibo 22.12's (`CostAccountType`, `ResourceCurveType` with `ResourceCurveValuesType`, `NotebookTopicType`,
//! `ProjectNoteType`). They are read into the XER-shaped source as an XER import holds them (ACCOUNT, RSRCCURVDATA,
//! MEMOTYPE, WBSMEMO), so an XML-origin project's cost accounts, curves and notebooks are where an XER-origin project's
//! are. Nothing here refuses the file: a reference to a record the file lacks is a note and the link stays empty (as
//! The standard import leaves it), and a value SAM cannot read stays in the original bytes, named in a note.
use super::{Result, Scope, at};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const ACCOUNT_FIELDS: &[&str] = &["acct_id", "parent_acct_id", "acct_seq_num", "acct_name", "acct_short_name", "acct_descr"];
pub(super) const OBS_FIELDS: &[&str] = &["obs_id", "parent_obs_id", "guid", "seq_num", "obs_name", "obs_descr"];
const OBS: &[&str] = &["CreateDate", "CreateUser", "Description", "GUID", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "ParentObjectId", "SequenceNumber"];
pub(super) const MEMOTYPE_FIELDS: &[&str] = &["memo_type_id", "seq_num", "eps_flag", "proj_flag", "wbs_flag", "task_flag", "memo_type"];
pub(super) const WBSMEMO_FIELDS: &[&str] = &["wbs_memo_id", "proj_id", "memo_type_id", "wbs_id", "wbs_memo"];

/// RSRCCURVDATA's columns: the curve, its name, the default flag and the 21 points.
pub(super) fn curve_fields() -> Vec<String> {
    let mut f: Vec<String> = ["curv_id", "curv_name", "default_flag"].iter().map(|s| (*s).to_owned()).collect();
    f.extend((0..=20).map(|i| format!("pct_usage_{i}")));
    f
}

const ACCOUNT: &[&str] = &["CreateDate", "CreateUser", "Description", "Id", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "ParentObjectId", "SequenceNumber"];
const CURVE: &[&str] = &["CreateDate", "CreateUser", "IsDefault", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId"];
const TOPIC: &[&str] = &[
    "AvailableForActivity", "AvailableForEPS", "AvailableForProject", "AvailableForWBS", "CreateDate", "CreateUser", "LastUpdateDate",
    "LastUpdateUser", "Name", "ObjectId", "SequenceNumber",
];
const NOTE: &[&str] = &[
    "AvailableForActivity", "AvailableForEPS", "AvailableForProject", "AvailableForWBS", "CreateDate", "CreateUser", "IsBaseline",
    "IsTemplate", "LastUpdateDate", "LastUpdateUser", "Note", "NotebookTopicName", "NotebookTopicObjectId", "ObjectId", "ProjectId",
    "ProjectObjectId", "RawTextNote", "WBSCode", "WBSName", "WBSObjectId",
];

fn account_of(s: &Scope, path: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}

/// A whole number, or None (the value stays in the original bytes) with a note.
fn opt_number(s: &mut Scope, name: &'static str, notes: &mut Vec<String>) -> Result<Option<String>> {
    match s.opt(name)? {
        Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => Ok(Some(v)),
        Some(v) => {
            notes.push(format!("{}: element {name} {v:?} is not a whole number; it stays in the original file only.", s.what));
            Ok(None)
        }
        None => Ok(None),
    }
}

/// A memo element's text as written (a memo may hold line breaks, which `Scope::opt` refuses for a cell), or None when
/// absent, nil or nested.
fn raw(s: &mut Scope, name: &'static str) -> Option<String> {
    let doc = s.doc;
    s.node(name).filter(|&i| doc.plain_leaf(i) && !doc.is_nil(i)).map(|i| doc.text_of(i).to_owned()).filter(|t| !t.is_empty())
}

fn flag(s: &mut Scope, name: &'static str) -> Result<String> {
    Ok(match s.opt(name)?.as_deref() {
        Some("1") | Some("true") => "Y",
        _ => "N",
    }
.into())
}

/// The standard XML memo text as an XER memo cell (which holds no tab or line break): the leading U+FEFF the standard behaviour writes removed; in
/// HTML, line breaks and tabs become spaces, in plain text a line break becomes `<br>`.
pub(super) fn memo_cell(text: &str) -> String {
    let t = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    if t.contains('<') && t.contains('>') {
        t.replace(['\n', '\t'], " ")
    } else {
        t.replace('\n', "<br>").replace('\t', " ")
    }
}

/// The root CostAccount elements as ACCOUNT rows; a parent the file lacks makes a top-level account (a note).
pub(super) fn cost_accounts(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "CostAccount", ACCOUNT, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("CostAccount {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let short = s.req("Id")?;
        let name = s.opt("Name")?.unwrap_or_else(|| short.clone());
        let parent = opt_number(&mut s, "ParentObjectId", notes)?.unwrap_or_default();
        let seq = opt_number(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        let description = raw(&mut s, "Description").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default(); // The standard XER doubles quotes in a memo cell; the XER readers halve them (xer_memo::halve_doubled_quotes)
        rows.push(vec![id, parent, seq, name, short, description]);
        account_of(&s, "CostAccount", kept, used);
    }
    let ids: BTreeSet<String> = rows.iter().map(|r| r[0].clone()).collect();
    for r in &mut rows {
        if !r[1].is_empty() && (!ids.contains(&r[1]) || r[1] == r[0]) {
            notes.push(format!("CostAccount {}: ParentObjectId {} names no other CostAccount in the file; it is read as a top-level account.", r[0], r[1]));
            r[1].clear();
        }
    }
    Ok(rows)
}

/// The root OBS elements as OBS rows (schemacov4; the 25.12 release writes Description, GUID, Name, ObjectId, ParentObjectId and
/// SequenceNumber, one XER column each). The GUID stays in the original bytes. A parent the file lacks makes a top-level
/// OBS element (a note).
pub(super) fn obs(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "OBS", OBS, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("OBS {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let name = s.req("Name")?;
        let parent = opt_number(&mut s, "ParentObjectId", notes)?.unwrap_or_default();
        let seq = opt_number(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        let description = raw(&mut s, "Description").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default();
        rows.push(vec![id, parent, String::new(), seq, name, description]);
        account_of(&s, "OBS", kept, used);
    }
    let ids: BTreeSet<String> = rows.iter().map(|r| r[0].clone()).collect();
    for r in &mut rows {
        if !r[1].is_empty() && (!ids.contains(&r[1]) || r[1] == r[0]) {
            notes.push(format!("OBS {}: ParentObjectId {} names no other OBS element in the file; it is read as a top-level OBS element.", r[0], r[1]));
            r[1].clear();
        }
    }
    Ok(rows)
}

/// The root ResourceCurve elements as RSRCCURVDATA rows (Values: Value0, Value5,... Value100 as pct_usage_0..20).
pub(super) fn curves(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ResourceCurve", CURVE, &["Values"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ResourceCurve {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let name = s.req("Name")?;
        let default = flag(&mut s, "IsDefault")?;
        let mut points = vec![String::new(); 21];
        for &k in doc.kids(n) {
            if doc.compat_name(k) != Some("Values") {
                continue;
            }
            for &v in doc.kids(k) {
                let Some(label) = doc.compat_name(v) else { continue };
                let slot = label.strip_prefix("Value").and_then(|x| x.parse::<usize>().ok()).filter(|x| x % 5 == 0 && *x <= 100).map(|x| x / 5);
                let value = doc.text_of(v).trim().to_owned();
                match slot {
                    Some(i) if value.parse::<f64>().is_ok_and(|x| x.is_finite() && x >= 0.0) => points[i] = value,
                    _ => notes.push(format!("{}: Values/{label} {value:?} is not read; it stays in the original file only.", s.what)),
                }
            }
        }
        if points.iter().any(String::is_empty) {
            notes.push(format!("{}: some of its 21 points are missing; they are read as 0.", s.what));
            for p in &mut points {
                if p.is_empty() {
                    *p = "0".into();
                }
            }
        }
        let mut row = vec![id, name, default];
        row.extend(points);
        rows.push(row);
        account_of(&s, "ResourceCurve", kept, used);
        used.push("ResourceCurve/Values".into());
    }
    Ok(rows)
}

/// The root NotebookTopic elements as MEMOTYPE rows.
pub(super) fn topics(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "NotebookTopic", TOPIC, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("NotebookTopic {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let seq = opt_number(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        let row = vec![
            id, seq, flag(&mut s, "AvailableForEPS")?, flag(&mut s, "AvailableForProject")?, flag(&mut s, "AvailableForWBS")?,
            flag(&mut s, "AvailableForActivity")?, s.req("Name")?,
        ];
        rows.push(row);
        account_of(&s, "NotebookTopic", kept, used);
    }
    Ok(rows)
}

/// The Project's ProjectNote elements as WBSMEMO rows: WBSObjectId nil is the project's own notebook (the project's
/// root WBS element), otherwise a WBS element of the file. A note on a topic or WBS element the file lacks stays in the
/// original bytes, named in a note.
#[allow(clippy::too_many_arguments)]
pub(super) fn notes_of_project(
    doc: &CompatXmlDocument, nodes: &[usize], pid: &str, wbs_root: &str, wbs_ids: &BTreeSet<&str>, topic_ids: &BTreeSet<&str>,
    kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ProjectNote", NOTE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ProjectNote {id}");
        let topic = opt_number(&mut s, "NotebookTopicObjectId", notes)?.unwrap_or_default();
        let wbs = opt_number(&mut s, "WBSObjectId", notes)?.unwrap_or_else(|| wbs_root.to_owned());
        let owner = s.opt("ProjectObjectId")?.unwrap_or_else(|| pid.to_owned());
        if owner != pid {
            notes.push(format!("{}: it belongs to another project; it stays in the original file only.", s.what));
        } else if !topic_ids.contains(topic.as_str()) {
            notes.push(format!("{}: NotebookTopicObjectId {topic} names no NotebookTopic in the file; it stays in the original file only.", s.what));
        } else if wbs != wbs_root && !wbs_ids.contains(wbs.as_str()) {
            notes.push(format!("{}: WBSObjectId {wbs} names no WBS of the project; it stays in the original file only.", s.what));
        } else if rows.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let text = raw(&mut s, "Note").map(|t| memo_cell(&t)).unwrap_or_default();
            rows.push(vec![id, pid.to_owned(), topic, wbs, text]);
        }
        account_of(&s, "Project/ProjectNote", kept, used);
    }
    Ok(rows)
}
