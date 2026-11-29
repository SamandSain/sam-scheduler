//! Cost accounts in the reviewed XER resource copy (xchgacct).
//!
//! The standard behaviour keeps cost accounts in one enterprise list; an XER carries the accounts its project uses (ACCOUNT: acct_id,
//! parent_acct_id, acct_seq_num, acct_name, acct_short_name, acct_descr; the same columns in every release from 6.0 to
//! 26.1, `xer_compat_format.tsv`) and names them by acct_id from PROJECT (the project's default cost account), TASKRSRC (an
//! assignment's cost account) and PROJCOST (an expense's). The standard import adds the file's accounts to its database (the 22.12 release
//! new acct_id numbers), and with the import's default action, Keep Existing, an account the database already holds keeps
//! the database's record and the project's links name it (the rule `project_import::global_data` documents for global
//! data).
//!
//! SAM keeps the copy's own accounts in the project (`ProjectDocument.cost_accounts`) and the enterprise list in the
//! workspace (`GlobalDictionaries.cost_accounts`), and reads both the same way for every release: columns by name, a
//! missing table or column read as empty. Here:
//! - every ACCOUNT row becomes a SAM cost account, parents first, the Cost Account ID as SAM's ID when it is a valid
//!   SAM ID that no other account of the file shares (ignoring case); otherwise the parent's ID, a dot and the ID
//!   (the standard code separator), made a valid SAM ID; each such ID is named in the review;
//! - an account whose ID the workspace list holds (ignoring case) is Keep Existing: the copy takes the workspace record
//!   (and its workspace ancestors), the workspace is not changed; every other account is added to the workspace list
//!   when the copy is applied, in the same transaction;
//! - a row the standard behaviour could not hold (no Cost Account ID), a parent the file lacks or a loop is never a refusal: the row is left
//!   out or made a root, and the review says so. A link to an account the file does not carry is left empty with a
//!   note, as the standard import leaves it (a missing account is a warning, not a refusal);
//! - names and descriptions are kept as the file holds them, cut only to SAM's limits (256 and 4096 bytes) with a note;
//!   a description's line breaks (the standard 0x7F 0x7F) become line breaks.
use super::Result;
use sam_domain::cost_accounts::{AccountKind, CostAccount};
use sam_exchange::XerDocument;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// One ACCOUNT row of the file and the SAM cost account the copy keeps for it.
#[derive(Serialize)]
pub(crate) struct ReviewedAccount {
    pub source_account_id: String,
    pub source_short_name: String,
    /// `keep_existing` (the workspace's account of that ID) or `insert_new` (added to the workspace list).
    pub action: &'static str,
    pub target: CostAccount,
}

#[derive(Default)]
pub(crate) struct AccountReview {
    pub accounts: Vec<ReviewedAccount>,
    /// Workspace accounts the copy also holds because a kept account sits under them (ancestors first).
    pub workspace_ancestors: Vec<CostAccount>,
    pub notes: Vec<String>,
    /// acct_id -> SAM Cost Account ID.
    pub by_source: BTreeMap<String, String>,
    /// The accounts the workspace list gains when the copy is applied.
    pub workspace_added: Vec<CostAccount>,
}

impl AccountReview {
    /// The copy's own accounts, parents first.
    pub fn project_accounts(&self) -> Vec<CostAccount> {
        let mut out: Vec<CostAccount> = self.workspace_ancestors.clone();
        for a in &self.accounts {
            if !out.iter().any(|o| o.id == a.target.id) {
                out.push(a.target.clone());
            }
        }
        out
    }
}

struct SourceRow {
    id: String,
    parent: String,
    seq: i64,
    short: String,
    name: String,
    description: String,
}

fn cell(table: &sam_exchange::Table, row: &[String], name: &str) -> String {
    table.field(name).ok().and_then(|i| row.get(i)).cloned().unwrap_or_default()
}

/// A SAM ID (1-40 ASCII letters, digits, dots, underscores or hyphens) from text: other characters become hyphens.
fn sam_id(text: &str) -> String {
    let mut out: String = text.trim().chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    out.truncate(40);
    if out.is_empty() { "ACCOUNT".into() } else { out }
}

fn valid_sam_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Cut `text` to at most `max` bytes on a character boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The standard memo text as a SAM description: 0x7F 0x7F (the standard line break in an XER memo) a line break, other control
/// characters but tab and line break removed.
pub(crate) fn description_from_xer(text: &str) -> String {
    sam_exchange::xer_memo::halve_doubled_quotes(text).replace("\u{7f}\u{7f}", "\n").replace('\u{7f}', "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// Review the file's ACCOUNT table against the workspace's enterprise list (`workspace`; empty for Schedule's own use).
pub(crate) fn review(xer: &XerDocument, workspace: &[CostAccount]) -> Result<AccountReview> {
    let mut review = AccountReview::default();
    let Ok(table) = xer.table("ACCOUNT") else { return Ok(review) };
    let mut rows: BTreeMap<String, SourceRow> = BTreeMap::new();
    for row in &table.rows {
        let id = cell(table, row, "acct_id").trim().to_owned();
        let short = cell(table, row, "acct_short_name").trim().to_owned();
        if id.is_empty() || short.is_empty() {
            review.notes.push(format!(
                "ACCOUNT row {}: it has no {}, which a source cost account needs; it is left out of the copy and links to it are left empty.",
                if id.is_empty() { "(no acct_id)".to_owned() } else { id.clone() },
                if id.is_empty() { "acct_id" } else { "Cost Account ID (acct_short_name)" },
));
            continue;
        }
        if rows.contains_key(&id) {
            review.notes.push(format!("ACCOUNT row {id}: the acct_id appears twice; the first row is kept."));
            continue;
        }
        let seq = cell(table, row, "acct_seq_num").trim().parse::<i64>().unwrap_or(0);
        rows.insert(id.clone(), SourceRow {
            id,
            parent: cell(table, row, "parent_acct_id").trim().to_owned(),
            seq,
            short,
            name: cell(table, row, "acct_name"),
            description: cell(table, row, "acct_descr"),
        });
    }
    // Parents: a parent the file lacks, or a loop, makes the row a root (named in the review).
    let mut parent_of: BTreeMap<String, Option<String>> = BTreeMap::new();
    for r in rows.values() {
        let parent = if r.parent.is_empty() {
            None
        } else if r.parent == r.id || !rows.contains_key(&r.parent) {
            review.notes.push(format!(
                "Cost account {} (acct_id {}): its parent acct_id {} is not in the file's ACCOUNT table; it is kept as a top-level account.",
                r.short, r.id, r.parent
));
            None
        } else {
            Some(r.parent.clone())
        };
        parent_of.insert(r.id.clone(), parent);
    }
    for id in rows.keys() {
        let mut seen = BTreeSet::new();
        let mut cursor = Some(id.clone());
        while let Some(current) = cursor {
            if !seen.insert(current.clone()) {
                review.notes.push(format!("Cost account acct_id {current}: its parents form a loop; it is kept as a top-level account."));
                parent_of.insert(current, None);
                break;
            }
            cursor = parent_of.get(&current).cloned().flatten();
        }
    }
    // Parents first; siblings by the standard sequence number, then ID.
    let mut children: BTreeMap<Option<String>, Vec<&SourceRow>> = BTreeMap::new();
    for r in rows.values() {
        children.entry(parent_of[&r.id].clone()).or_default().push(r);
    }
    for list in children.values_mut() {
        list.sort_by(|a, b| (a.seq, a.short.as_str(), a.id.as_str()).cmp(&(b.seq, b.short.as_str(), b.id.as_str())));
    }
    let mut ordered: Vec<&SourceRow> = Vec::with_capacity(rows.len());
    let mut stack: Vec<&SourceRow> = children.get(&None).map(|l| l.iter().rev().copied().collect()).unwrap_or_default();
    while let Some(r) = stack.pop() {
        ordered.push(r);
        if let Some(kids) = children.get(&Some(r.id.clone())) {
            stack.extend(kids.iter().rev().copied());
        }
    }
    let mut folded_shorts: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.values() {
        *folded_shorts.entry(r.short.to_ascii_lowercase()).or_default() += 1;
    }
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let workspace_id = |id: &str| workspace.iter().find(|w| w.id.eq_ignore_ascii_case(id));
    for r in ordered {
        let parent_target = parent_of[&r.id].as_ref().and_then(|p| review.by_source.get(p)).cloned();
        let unique = folded_shorts.get(&r.short.to_ascii_lowercase()).copied() == Some(1);
        let mut candidate = if unique && valid_sam_id(&r.short) {
            r.short.clone()
        } else {
            let base = match &parent_target {
                Some(parent) => format!("{parent}.{}", r.short),
                None => r.short.clone(),
            };
            sam_id(&base)
        };
        if taken.contains(&candidate.to_ascii_lowercase()) {
            let stem = cut(&candidate, 36);
            let mut n = 2;
            while taken.contains(&format!("{stem}-{n}").to_ascii_lowercase()) {
                n += 1;
            }
            candidate = format!("{stem}-{n}");
        }
        if candidate != r.short {
            review.notes.push(format!(
                "Cost account {:?} (acct_id {}): The Cost Account ID is not one SAM can keep as it is (another account of the file has it, or it holds characters SAM IDs do not take); the copy names it {candidate}.",
                r.short, r.id
));
        }
        taken.insert(candidate.to_ascii_lowercase());
        let name = {
            let clean: String = r.name.chars().filter(|c| !c.is_control()).collect();
            let clean = cut(clean.trim(), 256).trim().to_owned();
            if clean.is_empty() { cut(&r.short, 256).trim().to_owned() } else { clean }
        };
        if name != r.name {
            review.notes.push(format!("Cost account {candidate}: its name {:?} is kept as {name:?} (SAM's name rules: 1 to 256 bytes, no outer spaces or control characters).", r.name));
        }
        let description = description_from_xer(&r.description);
        let description = if description.len() > 4096 {
            review.notes.push(format!("Cost account {candidate}: its description is longer than SAM keeps (4096 bytes) and is cut there; the whole text stays in the original project's XER."));
            cut(&description, 4096)
        } else {
            description
        };
        let (action, target) = match workspace_id(&candidate) {
            Some(existing) => {
                if existing.name != name || existing.description != description {
                    review.notes.push(format!(
                        "Cost account {}: the workspace already holds it; as the import keeps an existing record (Keep Existing), the copy uses the workspace's name and description, not the file's {name:?}.",
                        existing.id
));
                }
                ("keep_existing", existing.clone())
            }
            None => ("insert_new", CostAccount { kind: AccountKind::Local, id: candidate, name, description, parent_id: parent_target }),
        };
        review.by_source.insert(r.id.clone(), target.id.clone());
        review.accounts.push(ReviewedAccount { source_account_id: r.id.clone(), source_short_name: r.short.clone(), action, target });
    }
    // A kept workspace account brings its workspace ancestors into the copy (the project holds every account it uses
    // and its parents); an inserted account under a kept one names the workspace's ID.
    let own: BTreeSet<String> = review.accounts.iter().map(|a| a.target.id.to_ascii_lowercase()).collect();
    let mut ancestors: Vec<CostAccount> = Vec::new();
    for a in review.accounts.iter().filter(|a| a.action == "keep_existing") {
        let mut chain = Vec::new();
        let mut next = a.target.parent_id.clone();
        while let Some(id) = next {
            if own.contains(&id.to_ascii_lowercase()) || ancestors.iter().chain(&chain).any(|c: &CostAccount| c.id == id) {
                break;
            }
            let Some(row) = workspace.iter().find(|w| w.id == id) else { break };
            next = row.parent_id.clone();
            chain.push(row.clone());
        }
        chain.reverse();
        ancestors.extend(chain);
    }
    review.workspace_ancestors = ancestors;
    // A kept account's parent can be another account of the file only through the workspace record; an inserted
    // account's parent is the reviewed parent above. The workspace gains the inserted ones.
    review.workspace_added = review.accounts.iter().filter(|a| a.action == "insert_new").map(|a| a.target.clone()).collect();
    if workspace.len() + review.workspace_added.len() > sam_domain::global_dictionaries::MAX_ENTRIES {
        review.notes.push(format!(
            "The workspace's Cost Accounts list would pass {} entries, so the file's new accounts are kept in the copy only.",
            sam_domain::global_dictionaries::MAX_ENTRIES
));
        review.workspace_added.clear();
    }
    Ok(review)
}

/// The SAM account a link cell names, or None with a note when it names no account of the file (the standard behaviour leaves the link
/// empty; never a refusal).
pub(crate) fn link(review: &AccountReview, acct_id: &str, what: &str, notes: &mut Vec<String>) -> Option<String> {
    let acct_id = acct_id.trim();
    if acct_id.is_empty() {
        return None;
    }
    match review.by_source.get(acct_id) {
        Some(id) => Some(id.clone()),
        None => {
            notes.push(format!("{what}: cost account acct_id {acct_id} is not in the file's ACCOUNT table, so it is left without a cost account."));
            None
        }
    }
}
