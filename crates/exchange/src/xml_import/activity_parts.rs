//! Activity steps, expenses, activity notebook notes and expense categories in XML (schemacov5).
//!
//! The Project's ActivityStep, ActivityExpense and ActivityNote elements and the root ExpenseCategory elements were kept
//! only in the original XML bytes, so an XML-origin project's XER form (and its typed project) lost its steps, expenses
//! and activity notes. They are now read into the XER-shaped source as an XER import holds them (TASKPROC, PROJCOST,
//! TASKMEMO, COSTTYPE). The element names are the ones `compat_xml.rs` / `compat_xml/resources.rs` write and refapibo 25.12 names.
//! Nothing here refuses the file: a record that names an activity, topic or project the file lacks is a note and stays
//! in the original bytes; a reference to an expense category or cost account the file lacks leaves the link empty.
use super::accounts::memo_cell;
use super::{Result, Scope, at};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const TASKPROC_FIELDS: &[&str] =
    &["proc_id", "task_id", "proj_id", "seq_num", "proc_name", "complete_flag", "proc_wt", "complete_pct", "proc_descr"];
pub(super) const PROJCOST_FIELDS: &[&str] = &[
    "cost_item_id", "task_id", "proj_id", "cost_name", "cost_descr", "cost_load_type", "cost_type_id", "acct_id", "po_number",
    "vendor_name", "target_qty", "target_cost", "act_cost", "remain_cost", "cost_per_qty", "qty_name", "auto_compute_act_flag",
];
pub(super) const TASKMEMO_FIELDS: &[&str] = &["memo_id", "task_id", "memo_type_id", "proj_id", "task_memo"];
pub(super) const COSTTYPE_FIELDS: &[&str] = &["cost_type_id", "seq_num", "cost_type"];

const STEP: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "CreateDate", "CreateUser", "Description", "IsBaseline", "IsCompleted",
    "IsTemplate", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "PercentComplete", "ProjectId", "ProjectObjectId",
    "SequenceNumber", "WBSObjectId", "Weight", "WeightPercent",
];
const EXPENSE: &[&str] = &[
    "AccrualType", "ActivityId", "ActivityName", "ActivityObjectId", "ActualCost", "ActualUnits", "AtCompletionCost",
    "AtCompletionUnits", "AutoComputeActuals", "CostAccountId", "CostAccountName", "CostAccountObjectId", "CreateDate", "CreateUser",
    "DocumentNumber", "ExpenseCategoryName", "ExpenseCategoryObjectId", "ExpenseDescription", "ExpenseItem", "ExpensePercentComplete",
    "IsBaseline", "IsTemplate", "LastUpdateDate", "LastUpdateUser", "ObjectId", "PlannedCost", "PlannedUnits", "PricePerUnit",
    "ProjectId", "ProjectObjectId", "RemainingCost", "RemainingUnits", "UnitOfMeasure", "Vendor", "WBSObjectId",
];
const ACTIVITY_NOTE: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "CreateDate", "CreateUser", "IsBaseline", "IsTemplate", "LastUpdateDate",
    "LastUpdateUser", "Note", "NotebookTopicName", "NotebookTopicObjectId", "ObjectId", "ProjectId", "ProjectObjectId",
    "RawTextNote", "WBSObjectId",
];
const CATEGORY: &[&str] = &["CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "SequenceNumber"];
const ACCRUAL: &[(&str, &str)] = &[("CL_Start", "Start of Activity"), ("CL_End", "End of Activity"), ("CL_Uniform", "Uniform Over Activity")];

fn account_of(s: &Scope, path: &str, kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>) {
    for r in s.retained() {
        *kept.entry(format!("{path}/{r}")).or_default() += 1;
    }
    used.extend(s.used.iter().map(|u| format!("{path}/{u}")));
}

fn whole(s: &mut Scope, name: &'static str, notes: &mut Vec<String>) -> Result<Option<String>> {
    match s.opt(name)? {
        Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => Ok(Some(v)),
        Some(v) => {
            notes.push(format!("{}: element {name} {v:?} is not a whole number; it stays in the original file only.", s.what));
            Ok(None)
        }
        None => Ok(None),
    }
}

/// A decimal number as an XER cell (digits and an optional fraction, no exponent), or empty.
fn decimal(s: &mut Scope, name: &'static str, notes: &mut Vec<String>) -> Result<String> {
    match s.opt(name)? {
        Some(v) if v.parse::<f64>().is_ok_and(f64::is_finite) => Ok(v),
        Some(v) => {
            notes.push(format!("{}: element {name} {v:?} is not a number; it is read as empty.", s.what));
            Ok(String::new())
        }
        None => Ok(String::new()),
    }
}

fn raw(s: &mut Scope, name: &'static str) -> Option<String> {
    let doc = s.doc;
    s.node(name).filter(|&i| doc.plain_leaf(i) && !doc.is_nil(i)).map(|i| doc.text_of(i).to_owned()).filter(|t| !t.is_empty())
}

fn flag_of(s: &mut Scope, name: &'static str) -> Result<String> {
    Ok(match s.opt(name)?.as_deref() {
        Some("1") | Some("true") => "Y",
        _ => "N",
    }
.into())
}

/// A fraction the standard XML holds (0 to 1) as the XER's percent.
fn percent(fraction: &str) -> String {
    match fraction.parse::<f64>() {
        Ok(f) if f.is_finite() => {
            let p = (f * 100.0 * 1e6).round() / 1e6;
            if p.fract() == 0.0 { format!("{}", p as i64) } else { format!("{p}") }
        }
        _ => "0".into(),
    }
}

/// The root ExpenseCategory elements as COSTTYPE rows.
pub(super) fn categories(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ExpenseCategory", CATEGORY, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ExpenseCategory {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let name = s.req("Name")?;
        let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        rows.push(vec![id, seq, name]);
        account_of(&s, "ExpenseCategory", kept, used);
    }
    Ok(rows)
}

/// What the project's records may name.
pub(super) struct Known<'a> {
    pub pid: &'a str,
    pub activities: BTreeSet<&'a str>,
    pub categories: BTreeSet<&'a str>,
    pub accounts: BTreeSet<&'a str>,
    pub topics: BTreeSet<&'a str>,
}

/// A UDF child to read once the file's field definitions are known: (node, XER table, owner ObjectId, label, path).
pub(super) type Udf = (usize, &'static str, String, String, &'static str);

/// The UDF children of a record that was read into a row (a record that stays in the original file only has no row to carry them).
fn udfs_of(doc: &CompatXmlDocument, n: usize, table: &'static str, id: &str, what: &str, path: &'static str, out: &mut Vec<Udf>) {
    for &k in doc.kids(n) {
        if doc.compat_name(k) == Some("UDF") {
            out.push((k, table, id.to_owned(), what.to_owned(), path));
        }
    }
}

pub(super) struct Rows {
    pub steps: Vec<Vec<String>>,
    pub expenses: Vec<Vec<String>>,
    pub memos: Vec<Vec<String>>,
    pub issues: Vec<Vec<String>>,
    pub risks: Vec<Vec<String>>,
    pub risk_types: Vec<Vec<String>>,
    pub risk_links: Vec<Vec<String>>,
    pub udfs: Vec<Udf>,
}

pub(super) fn read(
    doc: &CompatXmlDocument, steps: &[usize], expenses: &[usize], memos: &[usize], known: &Known, kept: &mut BTreeMap<String, usize>,
    used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<Rows> {
    let mut out = Rows { steps: vec![], expenses: vec![], memos: vec![], issues: vec![], risks: vec![], risk_types: vec![], risk_links: vec![], udfs: vec![] };
    for &n in steps {
        let mut s = Scope::new(doc, n, "ActivityStep", STEP, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ActivityStep {id}");
        let task = whole(&mut s, "ActivityObjectId", notes)?.unwrap_or_default();
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        let baseline = flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y";
        if baseline || owner != known.pid {
            notes.push(format!("{}: a baseline, template or other project's step; it stays in the original file only.", s.what));
        } else if !known.activities.contains(task.as_str()) {
            notes.push(format!("{}: ActivityObjectId {task:?} names no activity of the project; it stays in the original file only.", s.what));
        } else if out.steps.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let name = s.opt("Name")?.unwrap_or_default();
            let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_else(|| "0".into());
            let done = flag_of(&mut s, "IsCompleted")?;
            let weight = decimal(&mut s, "Weight", notes)?;
            let pct = s.opt("PercentComplete")?.map(|p| percent(&p)).unwrap_or_else(|| "0".into());
            let descr = raw(&mut s, "Description").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default();
            udfs_of(doc, n, "TASKPROC", &id, &s.what, "Project/ActivityStep/UDF", &mut out.udfs);
            out.steps.push(vec![id, task, known.pid.to_owned(), seq, name, done, if weight.is_empty() { "1".into() } else { weight }, pct, descr]);
        }
        account_of(&s, "Project/ActivityStep", kept, used);
    }
    for &n in expenses {
        let mut s = Scope::new(doc, n, "ActivityExpense", EXPENSE, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ActivityExpense {id}");
        let task = whole(&mut s, "ActivityObjectId", notes)?.unwrap_or_default();
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        let baseline = flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y";
        if baseline || owner != known.pid {
            notes.push(format!("{}: a baseline, template or other project's expense; it stays in the original file only.", s.what));
        } else if !known.activities.contains(task.as_str()) {
            notes.push(format!("{}: ActivityObjectId {task:?} names no activity of the project; it stays in the original file only.", s.what));
        } else if out.expenses.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let item = s.opt("ExpenseItem")?.unwrap_or_default();
            let descr = raw(&mut s, "ExpenseDescription").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default();
            let accrual = match s.opt("AccrualType")? {
                Some(l) => match ACCRUAL.iter().find(|(_, label)| *label == l) {
                    Some((code, _)) => (*code).to_owned(),
                    None => {
                        notes.push(format!("{}: AccrualType {l:?} is not one of the three valid values; it is read as empty.", s.what));
                        String::new()
                    }
                },
                None => String::new(),
            };
            let category = whole(&mut s, "ExpenseCategoryObjectId", notes)?.filter(|c| {
                let ok = known.categories.contains(c.as_str());
                if !ok {
                    notes.push(format!("{}: ExpenseCategoryObjectId {c} names no ExpenseCategory in the file; the category is read as empty.", s.what));
                }
                ok
            });
            let account = whole(&mut s, "CostAccountObjectId", notes)?.filter(|a| known.accounts.contains(a.as_str()));
            let po = s.opt("DocumentNumber")?.unwrap_or_default();
            let vendor = s.opt("Vendor")?.unwrap_or_default();
            let qty = decimal(&mut s, "PlannedUnits", notes)?;
            let target = decimal(&mut s, "PlannedCost", notes)?;
            let actual = decimal(&mut s, "ActualCost", notes)?;
            let remain = decimal(&mut s, "RemainingCost", notes)?;
            let price = decimal(&mut s, "PricePerUnit", notes)?;
            let unit = s.opt("UnitOfMeasure")?.unwrap_or_default();
            let auto = flag_of(&mut s, "AutoComputeActuals")?;
            udfs_of(doc, n, "PROJCOST", &id, &s.what, "Project/ActivityExpense/UDF", &mut out.udfs);
            out.expenses.push(vec![
                id, task, known.pid.to_owned(), item, descr, accrual, category.unwrap_or_default(), account.unwrap_or_default(), po,
                vendor, qty, target, actual, remain, price, unit, auto,
            ]);
        }
        account_of(&s, "Project/ActivityExpense", kept, used);
    }
    for &n in memos {
        let mut s = Scope::new(doc, n, "ActivityNote", ACTIVITY_NOTE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ActivityNote {id}");
        let task = whole(&mut s, "ActivityObjectId", notes)?.unwrap_or_default();
        let topic = whole(&mut s, "NotebookTopicObjectId", notes)?.unwrap_or_default();
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        let baseline = flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y";
        if baseline || owner != known.pid {
            notes.push(format!("{}: a baseline, template or other project's note; it stays in the original file only.", s.what));
        } else if !known.activities.contains(task.as_str()) {
            notes.push(format!("{}: ActivityObjectId {task:?} names no activity of the project; it stays in the original file only.", s.what));
        } else if !known.topics.contains(topic.as_str()) {
            notes.push(format!("{}: NotebookTopicObjectId {topic:?} names no NotebookTopic in the file; it stays in the original file only.", s.what));
        } else if out.memos.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let text = raw(&mut s, "Note").map(|t| memo_cell(&t).replace('"', "\"\"")).unwrap_or_default();
            out.memos.push(vec![id, task, topic, known.pid.to_owned(), text]);
        }
        account_of(&s, "Project/ActivityNote", kept, used);
    }
    Ok(out)
}

pub(super) const DOCUMENT_FIELDS: &[&str] = &[
    "doc_id", "proj_id", "doc_seq_num", "doc_name", "doc_short_name", "guid", "version_name", "doc_date", "deliv_flag", "doc_mgmt_type",
    "doc_catg_id", "doc_status_id", "parent_doc_id", "doc_content", "author_name", "private_loc", "public_loc",
];
pub(super) const TASKDOC_FIELDS: &[&str] = &["taskdoc_id", "task_id", "proj_id", "doc_id", "wbs_id", "wp_flag"];
pub(super) const WBSSTEP_FIELDS: &[&str] = &["wbs_step_id", "wbs_id", "proj_id", "seq_num", "step_name", "complete_flag", "step_wt"];
pub(super) const DOCCATG_FIELDS: &[&str] = &["doc_catg_id", "seq_num", "doc_catg_name"];
pub(super) const DOCSTAT_FIELDS: &[&str] = &["doc_status_id", "seq_num", "doc_status_code"];

const DOCUMENT: &[&str] = &[
    "ActivityObjectId", "Author", "ContentRepositoryDocumentInternalId", "CreateDate", "CreateUser", "Deliverable", "Description",
    "DocumentCategoryName", "DocumentCategoryObjectId", "DocumentStatusCodeName", "DocumentStatusCodeObjectId", "DocumentStatusName",
    "DocumentType", "GUID", "IsBaseline", "IsTemplate", "LastUpdateDate", "LastUpdateUser", "ObjectId", "ParentObjectId",
    "PrivateLocation", "ProjectId", "ProjectObjectId", "PublicLocation", "ReferenceNumber", "ResourceId", "ResourceName",
    "ResourceObjectId", "RevisionDate", "SequenceNumber", "Title", "Version",
];
const PROJECT_DOCUMENT: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "CreateDate", "CreateUser", "DocumentCategoryName", "DocumentObjectId",
    "DocumentStatusName", "DocumentTitle", "IsBaseline", "IsTemplate", "IsWorkProduct", "LastUpdateDate", "LastUpdateUser", "ObjectId",
    "ParentWBSObjectId", "ProjectId", "ProjectObjectId", "WBSCode", "WBSName", "WBSObjectId",
];
const MILESTONE: &[&str] = &[
    "CreateDate", "CreateUser", "IsBaseline", "IsCompleted", "IsTemplate", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId",
    "ProjectId", "ProjectObjectId", "SequenceNumber", "WBSCode", "WBSName", "WBSObjectId", "Weight",
];

/// The root DocumentCategory (DOCCATG) or DocumentStatusCode (DOCSTAT) elements: id, sequence number and name, in the column
/// order of `DOCCATG_FIELDS` / `DOCSTAT_FIELDS`.
pub(super) fn named(
    doc: &CompatXmlDocument, record: &str, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, record, CATEGORY, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("{record} {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let name = s.req("Name")?;
        let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        rows.push(vec![id, seq, name]);
        account_of(&s, record, kept, used);
    }
    Ok(rows)
}

pub(super) struct DocKnown<'a> {
    pub pid: &'a str,
    pub wbs_root: &'a str,
    pub wbs_ids: BTreeSet<&'a str>,
    pub activities: BTreeSet<&'a str>,
    pub categories: BTreeSet<&'a str>,
    pub statuses: BTreeSet<&'a str>,
}

pub(super) struct DocRows {
    pub documents: Vec<Vec<String>>,
    pub links: Vec<Vec<String>>,
    pub milestones: Vec<Vec<String>>,
    pub udfs: Vec<Udf>,
}

/// The Project's Document, ProjectDocument and WBSMilestone elements as DOCUMENT, TASKDOC and WBSSTEP rows. Element names and
/// sample values are the standard, from the XML export in a public library's samples in reference-samples.
/// DOCUMENT.doc_short_name is read from ReferenceNumber, DOCUMENT.doc_mgmt_type from DocumentType.
pub(super) fn read_documents(
    doc: &CompatXmlDocument, documents: &[usize], links: &[usize], milestones: &[usize], known: &DocKnown, kept: &mut BTreeMap<String, usize>,
    used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<DocRows> {
    let mut out = DocRows { documents: vec![], links: vec![], milestones: vec![], udfs: vec![] };
    for &n in documents {
        let mut s = Scope::new(doc, n, "Document", DOCUMENT, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("Document {id}");
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_default();
        if flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y" {
            notes.push(format!("{}: a baseline or template document; it stays in the original file only.", s.what));
        } else if owner != known.pid {
            notes.push(format!("{}: ProjectObjectId {owner:?} is not the project; it stays in the original file only.", s.what));
        } else if out.documents.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
            let title = s.opt("Title")?.unwrap_or_default();
            let reference = s.opt("ReferenceNumber")?.unwrap_or_default();
            let guid = s.opt("GUID")?.unwrap_or_default();
            let version = s.opt("Version")?.unwrap_or_default();
            let revised = s.opt_date("RevisionDate")?;
            let deliverable = flag_of(&mut s, "Deliverable")?;
            let kind = s.opt("DocumentType")?.unwrap_or_default();
            let category = whole(&mut s, "DocumentCategoryObjectId", notes)?.filter(|c| {
                let ok = known.categories.contains(c.as_str());
                if !ok {
                    notes.push(format!("{}: DocumentCategoryObjectId {c} names no DocumentCategory in the file; it is read as empty.", s.what));
                }
                ok
            });
            let status = whole(&mut s, "DocumentStatusCodeObjectId", notes)?.filter(|c| {
                let ok = known.statuses.contains(c.as_str());
                if !ok {
                    notes.push(format!("{}: DocumentStatusCodeObjectId {c} names no DocumentStatusCode in the file; it is read as empty.", s.what));
                }
                ok
            });
            let parent = whole(&mut s, "ParentObjectId", notes)?.unwrap_or_default();
            let content = raw(&mut s, "Description").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default();
            let author = s.opt("Author")?.unwrap_or_default();
            let private = s.opt("PrivateLocation")?.unwrap_or_default();
            let public = s.opt("PublicLocation")?.unwrap_or_default();
            udfs_of(doc, n, "DOCUMENT", &id, &s.what, "Project/Document/UDF", &mut out.udfs);
            out.documents.push(vec![
                id, known.pid.to_owned(), seq, title, reference, guid, version, revised, deliverable, kind, category.unwrap_or_default(),
                status.unwrap_or_default(), parent, content, author, private, public,
            ]);
        }
        account_of(&s, "Project/Document", kept, used);
    }
    let document_ids: BTreeSet<String> = out.documents.iter().map(|r| r[0].clone()).collect();
    for r in &mut out.documents {
        if !r[12].is_empty() && (!document_ids.contains(&r[12]) || r[12] == r[0]) {
            notes.push(format!("Document {}: ParentObjectId {} names no other Document of the project; it is read as top level.", r[0], r[12]));
            r[12].clear();
        }
    }
    for &n in links {
        let mut s = Scope::new(doc, n, "ProjectDocument", PROJECT_DOCUMENT, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ProjectDocument {id}");
        let document = whole(&mut s, "DocumentObjectId", notes)?.unwrap_or_default();
        let task = whole(&mut s, "ActivityObjectId", notes)?.unwrap_or_default();
        let wbs = whole(&mut s, "WBSObjectId", notes)?.unwrap_or_default();
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        let work_product = flag_of(&mut s, "IsWorkProduct")?;
        if flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y" || owner != known.pid {
            notes.push(format!("{}: a baseline, template or other project's link; it stays in the original file only.", s.what));
        } else if !document_ids.contains(&document) {
            notes.push(format!("{}: DocumentObjectId {document:?} names no Document of the project; it stays in the original file only.", s.what));
        } else if !task.is_empty() && !known.activities.contains(task.as_str()) {
            notes.push(format!("{}: ActivityObjectId {task:?} names no activity of the project; it stays in the original file only.", s.what));
        } else if !wbs.is_empty() && !known.wbs_ids.contains(wbs.as_str()) && wbs != known.wbs_root {
            notes.push(format!("{}: WBSObjectId {wbs:?} names no WBS of the project; it stays in the original file only.", s.what));
        } else if out.links.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            out.links.push(vec![id, task, known.pid.to_owned(), document, wbs, work_product]);
        }
        account_of(&s, "Project/ProjectDocument", kept, used);
    }
    for &n in milestones {
        let mut s = Scope::new(doc, n, "WBSMilestone", MILESTONE, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("WBSMilestone {id}");
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        let wbs = whole(&mut s, "WBSObjectId", notes)?.unwrap_or_else(|| known.wbs_root.to_owned());
        if flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y" || owner != known.pid {
            notes.push(format!("{}: a baseline, template or other project's milestone; it stays in the original file only.", s.what));
        } else if wbs != known.wbs_root && !known.wbs_ids.contains(wbs.as_str()) {
            notes.push(format!("{}: WBSObjectId {wbs:?} names no WBS of the project; it stays in the original file only.", s.what));
        } else if out.milestones.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_else(|| "0".into());
            let name = s.opt("Name")?.unwrap_or_default();
            let done = flag_of(&mut s, "IsCompleted")?;
            let weight = decimal(&mut s, "Weight", notes)?;
            out.milestones.push(vec![id, wbs, known.pid.to_owned(), seq, name, done, weight]);
        }
        account_of(&s, "Project/WBSMilestone", kept, used);
    }
    Ok(out)
}

pub(super) const THRSPARM_FIELDS: &[&str] =
    &["thresh_parm_id", "seq_num", "wbs_flag", "task_flag", "rsrc_flag", "thresh_parm_type", "thresh_parm_name", "thresh_field_name", "thresh_short_name"];
pub(super) const PROJTHRS_FIELDS: &[&str] = &[
    "thresh_id", "proj_id", "obs_id", "thresh_parm_id", "status_code", "priority_type", "thresh_type", "wbs_id", "track_view_id",
    "lo_parm_value", "hi_parm_value", "window_start", "window_end",
];
pub(super) const NONWORK_FIELDS: &[&str] = &["nonwork_type_id", "seq_num", "nonwork_code", "nonwork_type"];

const THRESHOLD_PARAMETER: &[&str] = &["CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "Type"];
const PROJECT_THRESHOLD: &[&str] = &[
    "CreateDate", "CreateUser", "DetailToMonitor", "FromDate", "FromDateExpression", "IsBaseline", "IsTemplate", "IssuePriority",
    "LastUpdateDate", "LastUpdateUser", "LowerThreshold", "OBSObjectId", "ObjectId", "ProjectId", "ProjectObjectId", "Status",
    "ThresholdParameterObjectId", "ToDate", "ToDateExpression", "UpperThreshold", "WBSCode", "WBSName", "WBSObjectId",
];
const OVERHEAD: &[&str] = &["CreateDate", "CreateUser", "Description", "LastUpdateDate", "LastUpdateUser", "Name", "ObjectId", "SequenceNumber"];
const STATUS: &[(&str, &str)] = &[("Enabled", "TS_Enable"), ("Disabled", "TS_Disable")];
const PRIORITY: &[(&str, &str)] = &[("Top", "PT_Top"), ("High", "PT_High"), ("Normal", "PT_Normal"), ("Low", "PT_Low"), ("Lowest", "PT_Lowest")];
const DETAIL: &[(&str, &str)] = &[("Activity", "TM_Task"), ("WBS", "TM_WBS")];

/// The root ThresholdParameter elements as THRSPARM rows. The XML schema names the parameter's kind in its unit
/// ("(Ratio)", "(In Days)", "(Cost)", "(Percent)"); the standard XER codes TH_Ratio and TH_Drtn are observed, TH_Cost and TH_Pct are
/// guessed. wbs_flag / task_flag / rsrc_flag are the standard Y / Y / N of every parameter observed.
pub(super) fn threshold_parameters(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ThresholdParameter", THRESHOLD_PARAMETER, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ThresholdParameter {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let kind = s.opt("Type")?.unwrap_or_default();
        let name = s.opt("Name")?.unwrap_or_else(|| kind.clone());
        let code = match kind.rsplit_once('(').map(|(_, unit)| unit.trim_end_matches(')')) {
            Some("Ratio") => "TH_Ratio",
            Some("In Days") => "TH_Drtn",
            Some("Cost") => "TH_Cost",
            Some("Percent") => "TH_Pct",
            _ => {
                if !kind.is_empty() {
                    notes.push(format!("{}: Type {kind:?} names no unit SAM knows; the parameter type is read as empty.", s.what));
                }
                ""
            }
        };
        let seq = (rows.len() + 1).to_string();
        rows.push(vec![id, seq, "Y".into(), "Y".into(), "N".into(), code.into(), name, String::new(), String::new()]);
        account_of(&s, "ThresholdParameter", kept, used);
    }
    Ok(rows)
}

/// The root OverheadCode elements as NONWORK rows (the standard Overhead Codes: Name is the code, Description the overhead type).
pub(super) fn overhead_codes(doc: &CompatXmlDocument, nodes: &[usize], kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "OverheadCode", OVERHEAD, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("OverheadCode {id}");
        if rows.iter().any(|r| r[0] == id) {
            return Err(at(doc, n, &format!("{}: the ObjectId appears twice", s.what)));
        }
        let code = s.req("Name")?;
        let seq = whole(&mut s, "SequenceNumber", notes)?.unwrap_or_default();
        let kind = s.opt("Description")?.unwrap_or_default();
        rows.push(vec![id, seq, code, kind]);
        account_of(&s, "OverheadCode", kept, used);
    }
    Ok(rows)
}

/// The Project's ProjectThreshold elements as PROJTHRS rows. A window bound is the expression when the element has one
/// (the standard XER keeps "DD - 10d" style text there), else the date.
pub(super) fn project_thresholds(
    doc: &CompatXmlDocument, nodes: &[usize], pid: &str, wbs_ids: &BTreeSet<&str>, parameters: &BTreeSet<&str>, obs_ids: &BTreeSet<&str>,
    kept: &mut BTreeMap<String, usize>, used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ProjectThreshold", PROJECT_THRESHOLD, &[])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ProjectThreshold {id}");
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| pid.to_owned());
        let parameter = whole(&mut s, "ThresholdParameterObjectId", notes)?.unwrap_or_default();
        let wbs = whole(&mut s, "WBSObjectId", notes)?.unwrap_or_default();
        if flag_of(&mut s, "IsBaseline")? == "Y" || flag_of(&mut s, "IsTemplate")? == "Y" || owner != pid {
            notes.push(format!("{}: a baseline, template or other project's threshold; it stays in the original file only.", s.what));
        } else if !parameters.contains(parameter.as_str()) {
            notes.push(format!("{}: ThresholdParameterObjectId {parameter:?} names no ThresholdParameter in the file; it stays in the original file only.", s.what));
        } else if !wbs.is_empty() && !wbs_ids.contains(wbs.as_str()) {
            notes.push(format!("{}: WBSObjectId {wbs:?} names no WBS of the project; it stays in the original file only.", s.what));
        } else if rows.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
        } else {
            let obs = whole(&mut s, "OBSObjectId", notes)?.filter(|o| obs_ids.contains(o.as_str())).unwrap_or_default();
            let status = s.pick_opt("Status", STATUS)?.unwrap_or_else(|| "TS_Enable".into());
            let priority = s.pick_opt("IssuePriority", PRIORITY)?.unwrap_or_else(|| "PT_Normal".into());
            let detail = s.pick_opt("DetailToMonitor", DETAIL)?.unwrap_or_else(|| "TM_Task".into());
            let lower = decimal(&mut s, "LowerThreshold", notes)?;
            let upper = decimal(&mut s, "UpperThreshold", notes)?;
            let from_expression = s.opt("FromDateExpression")?.unwrap_or_default();
            let from = s.opt_date("FromDate")?;
            let to_expression = s.opt("ToDateExpression")?.unwrap_or_default();
            let to = s.opt_date("ToDate")?;
            rows.push(vec![
                id, pid.to_owned(), obs, parameter, status, priority, detail, wbs, String::new(), lower, upper,
                if from_expression.is_empty() { from } else { from_expression }, if to_expression.is_empty() { to } else { to_expression },
            ]);
        }
        account_of(&s, "Project/ProjectThreshold", kept, used);
    }
    Ok(rows)
}

pub(super) const PROJISSU_FIELDS: &[&str] = &[
    "issue_id", "obs_id", "proj_id", "rsrc_id", "task_id", "thresh_id", "thresh_parm_id", "track_view_id", "wbs_id", "add_by_name",
    "issue_name", "resolv_date", "add_date", "priority_type", "status_code", "base_proj_id", "hi_parm_value", "issue_value",
    "lo_parm_value", "issue_notes",
];
const ISSUE: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "ActualValue", "CreateDate", "CreateUser", "DateIdentified", "IdentifiedBy",
    "LastUpdateDate", "LastUpdateUser", "LowerThreshold", "Name", "Notes", "OBSObjectId", "ObjectId", "Priority", "ProjectId",
    "ProjectObjectId", "ProjectThresholdObjectId", "ResolutionDate", "ResourceId", "ResourceName", "ResourceObjectId", "Status",
    "ThresholdParameterObjectId", "UpperThreshold", "WBSObjectId",
];
const ISSUE_PRIORITY: &[(&str, &str)] =
    &[("Top", "PT_Top"), ("High", "PT_High"), ("Normal", "PT_Normal"), ("Low", "PT_Low"), ("Lowest", "PT_Lowest")];

/// The Project's ProjectIssue elements as PROJISSU rows (the column order and values are those of 25.12 release's own export, evidence
/// An issue's UDF children travel with the row.
pub(super) fn read_issues(
    doc: &CompatXmlDocument, nodes: &[usize], known: &Known, wbs_ids: &BTreeSet<&str>, kept: &mut BTreeMap<String, usize>,
    used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<(Vec<Vec<String>>, Vec<Udf>)> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut udfs = Vec::new();
    for &n in nodes {
        let mut s = Scope::new(doc, n, "ProjectIssue", ISSUE, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("ProjectIssue {id}");
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        if owner != known.pid {
            notes.push(format!("{}: another project's issue; it stays in the original file only.", s.what));
            *kept.entry("Project/ProjectIssue".to_owned()).or_default() += 1;
            continue;
        }
        if rows.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: the ObjectId appears twice; the first is read.", s.what));
            continue;
        }
        let task = whole(&mut s, "ActivityObjectId", notes)?.filter(|t| {
            let ok = known.activities.contains(t.as_str());
            if !ok {
                notes.push(format!("{}: ActivityObjectId {t} names no activity of the project; it is read as empty.", s.what));
            }
            ok
        });
        let wbs = whole(&mut s, "WBSObjectId", notes)?.filter(|w| wbs_ids.contains(w.as_str()));
        let obs = whole(&mut s, "OBSObjectId", notes)?.unwrap_or_default();
        let resource = whole(&mut s, "ResourceObjectId", notes)?.unwrap_or_default();
        let threshold = whole(&mut s, "ProjectThresholdObjectId", notes)?.unwrap_or_default();
        let parameter = whole(&mut s, "ThresholdParameterObjectId", notes)?.unwrap_or_default();
        let by = s.opt("IdentifiedBy")?.unwrap_or_default();
        let name = s.opt("Name")?.unwrap_or_default();
        let resolved = s.opt_date("ResolutionDate")?;
        let added = s.opt_date("DateIdentified")?;
        let priority = match s.opt("Priority")? {
            Some(l) => match ISSUE_PRIORITY.iter().find(|(label, _)| *label == l) {
                Some((_, code)) => (*code).to_owned(),
                None => {
                    notes.push(format!("{}: Priority {l:?} is not one of the five valid values; it is read as empty.", s.what));
                    String::new()
                }
            },
            None => String::new(),
        };
        let status = s.opt("Status")?.unwrap_or_default();
        let value = |s: &mut Scope, name: &'static str, notes: &mut Vec<String>| -> Result<String> {
            let v = decimal(s, name, notes)?;
            Ok(if v.parse::<f64>().is_ok_and(|f| f == 0.0) { String::new() } else { v })
        };
        let high = value(&mut s, "UpperThreshold", notes)?;
        let actual = value(&mut s, "ActualValue", notes)?;
        let low = value(&mut s, "LowerThreshold", notes)?;
        let text = raw(&mut s, "Notes").map(|d| memo_cell(&d).replace('"', "\"\"")).unwrap_or_default();
        udfs_of(doc, n, "PROJISSU", &id, &s.what, "Project/ProjectIssue/UDF", &mut udfs);
        rows.push(vec![
            id, obs, known.pid.to_owned(), resource, task.unwrap_or_default(), threshold, parameter, String::new(),
            wbs.unwrap_or_default(), by, name, resolved, added, priority, status, String::new(), high, actual, low, text,
        ]);
        account_of(&s, "Project/ProjectIssue", kept, used);
    }
    Ok((rows, udfs))
}

pub(super) const PRORISK_FIELDS: &[&str] = &crate::risk_compat::PRORISK_FIELDS;
const RISK: &[&str] = &[
    "ActivityObjectId", "CategoryName", "Cause", "CreateDate", "CreateUser", "Description", "Effect", "Id", "IdentifiedDate",
    "LastUpdateDate", "LastUpdateUser", "Name", "Note", "ObjectId", "PostResponseCostImpact", "PostResponseProbability",
    "PostResponseScheduleImpact", "PreResponseCostImpact", "PreResponseProbability", "PreResponseScheduleImpact", "ProjectObjectId",
    "ResourceObjectId", "ResponseDescription", "ResponseType", "RiskCategoryObjectId", "Status", "Type",
];

pub(super) const RISKTYPE_FIELDS: &[&str] = &["risk_type_id", "seq_num", "risk_type", "parent_risk_type_id"];
pub(super) const TASKRISK_FIELDS: &[&str] = &["task_id", "risk_id", "proj_id"];
const ACTIVITY_RISK: &[&str] = &[
    "ActivityId", "ActivityName", "ActivityObjectId", "CreateDate", "CreateUser", "LastUpdateDate", "LastUpdateUser", "ProjectId",
    "ProjectName", "ProjectObjectId", "RiskId", "RiskName", "RiskObjectId",
];

pub(super) struct RiskRows {
    pub risks: Vec<Vec<String>>,
    pub types: Vec<Vec<String>>,
    pub links: Vec<Vec<String>>,
    pub udfs: Vec<Udf>,
}

/// Every Risk of the Project as a PRORISK row, its category as a RISKTYPE row and its ActivityRisk links as TASKRISK rows. The
/// fields are RiskType's of refapibo 22.12 (`risk_xml.rs`); the cells are the ones `risk_compat::read` reads: Status as the standard `RS_<status>`,
/// RR_Mitigate; the Type spelling is the one choice no file confirms), the six levels by their label (`risk_compat::level_label` reads
/// a label as it reads a number). A risk of another project, a repeated ObjectId or an ActivityRisk naming no risk or activity of the
/// project stays in the original file only. Its UDF children travel with the row.
pub(super) fn read_risks(
    doc: &CompatXmlDocument, nodes: &[usize], link_nodes: &[usize], known: &Known, kept: &mut BTreeMap<String, usize>,
    used: &mut Vec<String>, notes: &mut Vec<String>,
) -> Result<RiskRows> {
    let mut out = RiskRows { risks: vec![], types: vec![], links: vec![], udfs: vec![] };
    let mut categories: BTreeMap<String, String> = BTreeMap::new();
    let mut next_category = 9001u32;
    for &n in nodes {
        let mut s = Scope::new(doc, n, "Risk", RISK, &["UDF"])?;
        let id = s.number("ObjectId")?;
        s.what = format!("Risk {id}");
        let owner = whole(&mut s, "ProjectObjectId", notes)?.unwrap_or_else(|| known.pid.to_owned());
        if owner != known.pid || out.risks.iter().any(|r| r[0] == id) {
            notes.push(format!("{}: another project's risk, or its ObjectId appears twice; it stays in the original file only.", s.what));
            *kept.entry("Project/Risk".to_owned()).or_default() += 1;
            continue;
        }
        let text = |s: &mut Scope, name: &'static str| raw(s, name).unwrap_or_default();
        // The standard cells (risk_compat): RS_Propose / RT_Opport / RP_Reduce and the level codes VH, H, M, L, VL, N.
        let status_cell = |v: String| if v.is_empty() { v } else { crate::risk_compat::status_of_text(&v).map_or(v.clone(), crate::risk_compat::status_cell) };
        let type_cell = |v: String| sam_domain::risk::RiskType::parse(&v).map_or(v, |t| crate::risk_compat::type_cell(t).to_owned());
        let response_cell = |v: String| if v.is_empty() { v } else { crate::risk_compat::response_cell(&v) };
        let level_cell = |v: String| crate::risk_compat::level_cell(&v).map_or(v, str::to_owned);
        let one_line = |t: String| memo_cell(&t).replace('"', "\"\"");
        let code = text(&mut s, "Id");
        let name = text(&mut s, "Name");
        let description = one_line(text(&mut s, "Description"));
        let cause = one_line(text(&mut s, "Cause"));
        let effect = one_line(text(&mut s, "Effect"));
        let category_name = text(&mut s, "CategoryName");
        let category_id = whole(&mut s, "RiskCategoryObjectId", notes)?.unwrap_or_default();
        let category = if category_name.is_empty() {
            category_id
        } else {
            let key = format!("{category_id}\t{category_name}");
            match categories.get(&key) {
                Some(found) => found.clone(),
                None => {
                    let assigned = if category_id.is_empty() {
                        let number = next_category;
                        next_category += 1;
                        number.to_string()
                    } else {
                        category_id
                    };
                    categories.insert(key, assigned.clone());
                    out.types.push(vec![assigned.clone(), out.types.len().to_string(), category_name, String::new()]);
                    assigned
                }
            }
        };
        let resource = whole(&mut s, "ResourceObjectId", notes)?.unwrap_or_default();
        let added = s.opt_date("IdentifiedDate")?;
        let status = status_cell(text(&mut s, "Status"));
        let kind = type_cell(text(&mut s, "Type"));
        let response = response_cell(text(&mut s, "ResponseType"));
        let response_text = one_line(text(&mut s, "ResponseDescription"));
        let pre = [text(&mut s, "PreResponseProbability"), text(&mut s, "PreResponseCostImpact"), text(&mut s, "PreResponseScheduleImpact")].map(level_cell);
        let post = [text(&mut s, "PostResponseProbability"), text(&mut s, "PostResponseCostImpact"), text(&mut s, "PostResponseScheduleImpact")].map(level_cell);
        let note = one_line(text(&mut s, "Note"));
        udfs_of(doc, n, "PROJRISK", &id, &s.what, "Project/Risk/UDF", &mut out.udfs);
        let [pre_p, pre_c, pre_s] = pre;
        let [post_p, post_c, post_s] = post;
        // The standard column order: pre and post are probability, schedule, cost.
        out.risks.push(vec![
            id, code, known.pid.to_owned(), added, status, name, category, resource, description, kind, String::new(), response,
            response_text, pre_p, pre_s, pre_c, post_p, post_s, post_c, cause, effect, note, String::new(),
        ]);
        account_of(&s, "Project/Risk", kept, used);
    }
    for &n in link_nodes {
        let mut s = Scope::new(doc, n, "ActivityRisk", ACTIVITY_RISK, &[])?;
        let task = whole(&mut s, "ActivityObjectId", notes)?.unwrap_or_default();
        let risk = whole(&mut s, "RiskObjectId", notes)?.unwrap_or_default();
        if !known.activities.contains(task.as_str()) || !out.risks.iter().any(|r| r[0] == risk) {
            notes.push(format!("ActivityRisk (activity {task:?}, risk {risk:?}): it names an activity or a risk the project does not hold; it stays in the original file only."));
            *kept.entry("Project/ActivityRisk".to_owned()).or_default() += 1;
        } else if !out.links.iter().any(|l| l[0] == task && l[1] == risk) {
            out.links.push(vec![task, risk, known.pid.to_owned()]);
        }
        account_of(&s, "Project/ActivityRisk", kept, used);
    }
    Ok(out)
}
