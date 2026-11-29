//! Native account links, separate from hour/material quantity semantics.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub kind: Kind,
    pub activity_id: String,
    pub resource_id: String,
    pub account_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "sam_resource_cost_account_v1")]
    Local,
}
pub fn read(doc: &ProjectDocument) -> Result<Vec<Link>, String> {
    doc.resource_cost_accounts.iter().map(|v|serde_json::from_value(v.clone()).map_err(|_|"Unknown or malformed resource cost-account link retained; editing/report unavailable".into())).collect()
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    if doc.resource_cost_accounts.is_empty() {
        return Ok(());
    }
    let accounts = crate::cost_accounts::recognized_rows(doc)?;
    let mut keys = std::collections::BTreeSet::new();
    for value in &doc.resource_cost_accounts {
        if value["kind"] != "sam_resource_cost_account_v1" {
            continue;
        }
        let link: Link = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        for id in [&link.activity_id, &link.resource_id, &link.account_id] {
            crate::expenses::identity(id)?;
        }
        if !keys.insert((link.activity_id.clone(), link.resource_id.clone())) {
            return Err("Duplicate resource cost-account assignment".into());
        }
        if !accounts.iter().any(|a| a.id == link.account_id) {
            return Err("Resource assignment references unknown Cost Account ID".into());
        }
        let task = doc
.input
.activities
.iter()
.find(|a| a.id == link.activity_id)
.ok_or("Cost-account link references unknown activity")?;
        if !doc
.resource_directory
.iter()
.any(|r| r.id == link.resource_id)
        {
            return Err("Cost-account link references unknown resource".into());
        }
        let hours = task.resources.iter().any(|r| {
            crate::assignments::ResourceAssignment::read(r)
.is_ok_and(|r| r.resource_id == link.resource_id)
        });
        let material=crate::resource_details::read(doc)?.iter().any(|r|matches!(r,crate::resource_details::Record::MaterialAssignment{activity_id,resource_id,..} if activity_id==&link.activity_id&&resource_id==&link.resource_id));
        if !hours && !material {
            return Err(
                "Assign resource hours or material quantity before assigning its cost account"
.into(),
);
        }
    }
    Ok(())
}
