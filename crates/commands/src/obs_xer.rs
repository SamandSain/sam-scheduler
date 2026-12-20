//! OBS elements from an XER or XML file: the file's OBS
//! rows as an OBS change that adds the elements the enterprise OBS does not hold yet. An element is matched by
//! its name path (Enterprise.Engineering…): one already in the OBS is kept, one missing is added under its parent
//! with the ID `XER-<file's ID>` when that ID is available. Nothing is removed or renamed.
use crate::Result;
use sam_domain::obs::{Change, Directory};
use sam_exchange::XerDocument;
pub use sam_exchange::xml_obs::ObsRow;

/// The OBS rows of an XER's OBS table.
pub fn rows_from_xer(xer: &XerDocument) -> Result<Vec<ObsRow>> {
    let table = xer.table("OBS").map_err(|_| "The XER holds no OBS table".to_string())?;
    let field = |name: &str| table.field(name).map_err(|e| e.to_string());
    let (id, parent, name) = (field("obs_id")?, field("parent_obs_id")?, field("obs_name")?);
    let descr = table.field("obs_descr").ok();
    let seq = table.field("seq_num").ok();
    table
.rows
.iter()
.map(|r| {
            let seq = seq.map(|i| r[i].trim()).filter(|v| !v.is_empty())
.map(|v| v.parse::<i32>().map_err(|_| format!("OBS element {} has an invalid seq_num", r[id])))
.transpose()?;
            Ok(ObsRow {
                id: r[id].clone(),
                parent: Some(r[parent].clone()).filter(|p| !p.is_empty()),
                name: r[name].trim().to_string(),
                description: descr.map(|i| r[i].clone()),
                seq,
            })
        })
.collect()
}

pub fn change_from_xer(current: &Directory, xer: &XerDocument) -> Result<(Change, Vec<String>)> {
    change_from_rows(current, &rows_from_xer(xer)?)
}

/// The OBS elements of an XML file.
pub fn change_from_xml(current: &Directory, bytes: Vec<u8>) -> Result<(Change, Vec<String>)> {
    change_from_rows(current, &sam_exchange::xml_obs::rows(bytes)?)
}

pub fn change_from_rows(current: &Directory, list: &[ObsRow]) -> Result<(Change, Vec<String>)> {
    crate::obs_import::directory_additions(current, list)
}

/// Additive directory-only import Preview used for local and shared workspaces.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ImportPreview {
    pub after: Directory,
    pub preview_sha256: String,
}

pub fn preview_import(current: &Directory, change: &Change) -> Result<ImportPreview> {
    if !change.remove.is_empty() || !change.eps_managers.is_empty()
        || change.upsert.keys().any(|id| current.nodes.contains_key(id))
    {
        return Err("An OBS import can only add new elements.".into());
    }
    let after = current.apply(change, &Default::default())?;
    let payload = serde_json::to_vec(&(current, change, &after)).map_err(|e| e.to_string())?;
    Ok(ImportPreview { after, preview_sha256: sam_domain::sha256(&payload) })
}

#[cfg(feature = "local-store")]
pub fn commit_import(store: &mut sam_storage::Workspace, change: &Change, approved: &str) -> Result<Directory> {
    let before = store.obs()?;
    let preview = preview_import(&before, change)?;
    if preview.preview_sha256 != approved {
        return Err("The OBS import changed since Preview. Nothing was saved.".into());
    }
    store.save_obs_import(std::iter::empty(), &before, Some(change))?;
    Ok(preview.after)
}
