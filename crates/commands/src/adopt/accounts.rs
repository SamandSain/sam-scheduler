//! Cost accounts (ACCOUNT) of an imported project.
//! Typed with the reviewed copy's reading of the file's ACCOUNT table (`resource_copy::accounts::review`: Cost Account
//! ID as the SAM ID when SAM can keep it, parents first). The XER export finds each account's row by its Cost Account
//! ID (acct_short_name) and writes only the cells an edit changed (`sam_exchange::source_family_rows`).
use super::{Family, Patch};
use sam_domain::workspace::ProjectDocument;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "cost accounts", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.cost_accounts.is_empty()
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let source = doc.source_xer.as_ref()?;
    let xer = sam_exchange::source_families::packet(source, doc.source_project_code()).ok()?;
    let review = crate::resource_copy::accounts::review(&xer, &[]).ok()?;
    let accounts: Vec<serde_json::Value> = review.project_accounts().iter().filter_map(|a| serde_json::to_value(a).ok()).collect();
    if accounts.is_empty() {
        return None;
    }
    Some(Arc::new(move |doc: &mut ProjectDocument| doc.cost_accounts = accounts.clone()))
}

/// The SAM account ID of each file `acct_id` (for the expenses that name an account).
pub(super) fn by_source(doc: &ProjectDocument) -> std::collections::BTreeMap<String, String> {
    let Some(source) = doc.source_xer.as_ref() else { return Default::default() };
    let Ok(xer) = sam_exchange::source_families::packet(source, doc.source_project_code()) else { return Default::default() };
    crate::resource_copy::accounts::review(&xer, &[]).map(|r| r.by_source).unwrap_or_default()
}
