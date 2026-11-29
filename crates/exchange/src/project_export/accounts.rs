//! Cost account table (ACCOUNT): the project's cost account hierarchy.
//! Edited by: X-A2 and any later cost bundle (expenses, PROJCOST, COSTTYPE).
//!
//! (reference cases is still needed). Sam's Account ID is written as
//! `acct_short_name` and its name as `acct_name`; renumbers `acct_id` on
//! import (an ID that is its parent's ID, a dot and more is written as the part after the dot: `short_name`; a
//! description's line breaks as the standard 0x7F 0x7F: `xer_memo`; xchgacct). The new-project writer also carries the assignments' cost-account links as TASKRSRC acct_id
//!; baselines are not written.
use super::{field, Ctx, Record};
use sam_domain::cost_accounts::CostAccount;
use std::collections::BTreeMap;

/// Accounts, parents before children, siblings in Account ID order.
fn ordered(ctx: &Ctx) -> Result<Vec<CostAccount>, String> {
    ordered_doc(ctx.doc)
}

/// `ordered` for a document (the order the ACCOUNT table is written in).
fn ordered_doc(doc: &sam_domain::workspace::ProjectDocument) -> Result<Vec<CostAccount>, String> {
    sam_domain::cost_accounts::validate(doc)?;
    let mut all = Vec::new();
    for value in &doc.cost_accounts {
        if !CostAccount::recognized(value) {
            return Err("XER export cannot carry a cost account row SAM does not recognize; use SAM project (.sam.json)".into());
        }
        let a = CostAccount::read(value)?;
        field(&a.id, 40, "XER Cost Account ID")?;
        field(&a.name, 100, "XER Cost Account name")?;
        all.push(a);
    }
    all.sort_by(|a, b| a.id.cmp(&b.id));
    fn expand(all: &[CostAccount], parent: Option<&str>, out: &mut Vec<CostAccount>) {
        for a in all.iter().filter(|a| a.parent_id.as_deref() == parent) {
            out.push(a.clone());
            expand(all, Some(a.id.as_str()), out);
        }
    }
    let mut out = Vec::with_capacity(all.len());
    expand(&all, None, &mut out);
    Ok(out)
}

pub(super) fn account(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let accounts = ordered(ctx)?;
    let ids: BTreeMap<&str, usize> =
        accounts.iter().enumerate().map(|(i, a)| (a.id.as_str(), 4001 + i)).collect();
    let mut position: BTreeMap<Option<&str>, usize> = BTreeMap::new();
    Ok(accounts
.iter()
.map(|a| {
            let parent = a.parent_id.as_deref();
            let seq = *position.entry(parent).and_modify(|n| *n += 1).or_insert(0);
            row![
                "acct_id"=>ids[a.id.as_str()],
                "parent_acct_id"=>parent.map_or(String::new(), |p| ids[p].to_string()),
                "acct_seq_num"=>seq,"acct_name"=>a.name,"acct_short_name"=>short_name(a),"acct_descr"=>xer_memo(&a.description)
            ]
        })
.collect())
}

/// The standard Cost Account ID (acct_short_name) of a SAM account: its ID, or, for an ID that is its parent's ID, a dot and
/// more (the form the reviewed XER copy gives an account whose ID the file repeats under another parent, the standard code
/// separator; xchgacct), the part after that dot, so the standard behaviour shows the same full Cost Account ID.
pub(crate) fn short_name(a: &CostAccount) -> String {
    match &a.parent_id {
        Some(parent) => a.id.strip_prefix(parent.as_str()).and_then(|rest| rest.strip_prefix('.')).filter(|rest| !rest.is_empty()).unwrap_or(&a.id).to_owned(),
        None => a.id.clone(),
    }
}

/// A description as the standard behaviour writes a memo cell (xchgacct): a line break is 0x7F 0x7F (the 25.12 release's XER export of
/// pub-xer-checker-expressway-project writes its notes that way), a tab a space, other control characters left out.
pub(crate) fn xer_memo(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().fold(String::with_capacity(text.len()), |mut out, c| {
        match c {
            '\n' => out.push_str("\u{7f}\u{7f}"),
            '\t' => out.push(' '),
            // doubles quotes in a memo cell; the XML export halves them back (compat_xml/resources.rs `memo`).
            '"' => out.push_str("\"\""),
            c if c.is_control() => {}
            c => out.push(c),
        }
        out
    })
}

/// Every Sam cost account's `acct_id` in the ACCOUNT table (TASKRSRC acct_id of the assignments' cost-account links,
pub(crate) fn exported_ids(doc: &sam_domain::workspace::ProjectDocument) -> Result<BTreeMap<String, usize>, String> {
    Ok(ordered_doc(doc)?.into_iter().enumerate().map(|(i, a)| (a.id, 4001 + i)).collect())
}

/// The `acct_id` the ACCOUNT table gives a Sam cost account (the project's default cost account on PROJECT).
pub(super) fn exported_id(ctx: &Ctx, account: &str) -> Result<usize, String> {
    ordered(ctx)?
.iter()
.position(|a| a.id == account)
.map(|i| 4001 + i)
.ok_or_else(|| format!("Project default cost account {account:?} is not exported"))
}

#[cfg(test)]
mod tests {
    use super::xer_memo;
    use crate::xer_memo::halve_doubled_quotes;

    /// F16-4: the XER read is the exact inverse of the XER write, so a description with quotes does not grow on each
    /// export and re-read.
    #[test]
    fn a_memo_with_quotes_reads_back_exactly_after_any_number_of_round_trips() {
        for text in ["5\" pipe", "\"", "\"\"", "say \"hi\" and \"\"bye\"\"", "no quotes", "a\"\"\"b", ""] {
            let once = halve_doubled_quotes(&xer_memo(text));
            assert_eq!(once, text);
            let twice = halve_doubled_quotes(&xer_memo(&once));
            assert_eq!(twice, text, "second round trip");
        }
        // A cell with an odd run was not doubled by a writer, so it is kept.
        assert_eq!(halve_doubled_quotes("5\" pipe"), "5\" pipe");
    }
}
