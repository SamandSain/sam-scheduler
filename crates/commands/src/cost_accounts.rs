use crate::{Result, expenses};
use sam_domain::{
    cost_accounts::{AccountAssignment, CostAccount, recognized_rows},
    workspace::ProjectDocument,
};

pub fn save(doc: &mut ProjectDocument, account: CostAccount, replace: bool) -> Result<()> {
    expenses::require_edit(doc)?;
    account.validate()?;
    let rows = recognized_rows(doc)?;
    let index = rows.iter().position(|r| r.id == account.id);
    if index.is_some() != replace {
        return Err(if replace {
            "Unknown Cost Account ID to replace"
        } else {
            "Cost Account ID already exists; explicitly choose replace"
        }
.into());
    }
    let value = serde_json::to_value(account).map_err(|e| e.to_string())?;
    if let Some(index) = index {
        doc.cost_accounts[index] = value;
    } else {
        doc.cost_accounts.push(value);
    }
    Ok(())
}
pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    expenses::require_edit(doc)?;
    let rows = recognized_rows(doc)?;
    let index = rows
.iter()
.position(|r| r.id == id)
.ok_or("Unknown Cost Account ID")?;
    if rows.iter().any(|r| r.parent_id.as_deref() == Some(id)) {
        return Err("Cost account has children. Explicitly reparent or remove them first; nothing was discarded".into());
    }
    if sam_domain::expenses::recognized_rows(doc)?.iter().any(|r| matches!(&r.cost_account, Some(AccountAssignment::Account { id: assigned }) if assigned == id)) {
        return Err("Cost account is assigned. Explicitly clear or reassign every expense before removing it; nothing was discarded".into());
    }
    if sam_domain::resource_cost_accounts::read(doc)?.iter().any(|r|r.account_id==id){return Err("Cost account is assigned to a resource; explicitly clear or reassign its links first".into());}
    doc.cost_accounts.remove(index);
    Ok(())
}

/// Build one reviewed replacement. Each assignment is an explicit command so shared resource
/// root checks see the IDs involved. Removal at the end refuses any remaining references.
pub fn replacement_changes(doc: &ProjectDocument, from: &str, to: &str) -> Result<Vec<crate::Command>> {
    use crate::Command;
    expenses::require_edit(doc)?;
    let accounts = recognized_rows(doc)?;
    if from == to || !accounts.iter().any(|a| a.id == from) || !accounts.iter().any(|a| a.id == to) {
        return Err("Choose a different, existing replacement cost account".into());
    }
    let mut changes = Vec::new();
    for mut child in accounts.into_iter().filter(|a| a.parent_id.as_deref() == Some(from)) {
        child.parent_id = Some(to.into());
        changes.push(Command::SaveCostAccount { account: child, replace: true });
    }
    for mut expense in sam_domain::expenses::recognized_rows(doc)? {
        if matches!(&expense.cost_account, Some(AccountAssignment::Account { id }) if id == from) {
            expense.cost_account = Some(AccountAssignment::Account { id: to.into() });
            changes.push(Command::SaveExpense { expense, replace: true });
        }
    }
    for link in sam_domain::resource_cost_accounts::read(doc)?.into_iter().filter(|link| link.account_id == from) {
        changes.push(Command::SetResourceCostAccount {
            activity_id: link.activity_id, resource_id: link.resource_id, account_id: Some(to.into()),
        });
    }
    changes.push(Command::RemoveCostAccount { id: from.into() });
    Ok(changes)
}

/// The cost accounts a project must take as its own copies before `id` (an account of the workspace's enterprise list)
/// can be assigned or used as a parent: `id` and every workspace ancestor the project does not hold, ancestors first.
/// Empty when the project already holds `id`. Each is saved with `Command::SaveCostAccount { replace: false }`, so the
/// project keeps its own copy (XER / XML import and export read the project) and the workspace row is not touched.
pub fn copies_from_workspace(doc: &ProjectDocument, workspace: &[CostAccount], id: &str) -> Result<Vec<CostAccount>> {
    let own = recognized_rows(doc)?;
    let mut chain: Vec<CostAccount> = vec![];
    let mut next = Some(id.to_owned());
    while let Some(current) = next {
        if own.iter().any(|a| a.id == current) {
            break;
        }
        let Some(row) = workspace.iter().find(|a| a.id == current) else {
            return Err(format!("Unknown cost account: {current}"));
        };
        if chain.iter().any(|a| a.id == row.id) {
            return Err(format!("Cost account {current} is its own ancestor."));
        }
        next = row.parent_id.clone();
        chain.push(row.clone());
    }
    chain.reverse();
    Ok(chain)
}

#[cfg(test)]
mod workspace_copy_tests {
    use super::*;
    use sam_domain::cost_accounts::AccountKind;

    fn account(id: &str, parent: Option<&str>) -> CostAccount {
        CostAccount { kind: AccountKind::Local, id: id.into(), name: id.into(), description: String::new(), parent_id: parent.map(str::to_owned) }
    }

    #[test]
    fn workspace_chain_is_copied_ancestors_first_and_skips_what_the_project_holds() {
        let mut doc = crate::new_document("D", "D", "2145-04-01 08:00").unwrap();
        let workspace = vec![account("A", None), account("B", Some("A")), account("C", Some("B"))];
        let ids = |rows: Vec<CostAccount>| rows.into_iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids(copies_from_workspace(&doc, &workspace, "C").unwrap()), ["A", "B", "C"]);
        save(&mut doc, account("A", None), false).unwrap();
        assert_eq!(ids(copies_from_workspace(&doc, &workspace, "C").unwrap()), ["B", "C"]);
        assert!(copies_from_workspace(&doc, &workspace, "A").unwrap().is_empty());
        assert!(copies_from_workspace(&doc, &workspace, "NOPE").is_err());
    }
}
