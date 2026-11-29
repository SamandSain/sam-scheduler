//! OBS elements of an XML file: the root's OBS elements (ObjectId, Name,
//! ParentObjectId, SequenceNumber, Description) as plain rows, for the workspace OBS to take in by name path.
use crate::xml::CompatXmlDocument;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObsRow {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub seq: Option<i32>,
}

pub fn rows(bytes: Vec<u8>) -> Result<Vec<ObsRow>, String> {
    let d = CompatXmlDocument::parse(bytes)?;
    let out = directory_rows(&d)?;
    if out.is_empty() {
        return Err("The XML holds no OBS elements".into());
    }
    Ok(out)
}

fn text(d: &CompatXmlDocument, parent: usize, name: &str) -> Option<String> {
    d.kids(parent).iter().copied()
.find(|&k| d.compat_name(k) == Some(name))
.filter(|&k| d.plain_leaf(k) && !d.is_nil(k))
.map(|k| d.text_of(k).to_owned())
}

fn directory_rows(d: &CompatXmlDocument) -> Result<Vec<ObsRow>, String> {
    let mut out = vec![];
    for &k in d.kids(0) {
        if d.compat_name(k) != Some("OBS") {
            continue;
        }
        let id = text(d, k, "ObjectId").ok_or("An OBS element has no ObjectId")?;
        out.push(ObsRow {
            name: text(d, k, "Name").ok_or_else(|| format!("OBS element {id} has no Name"))?,
            parent: text(d, k, "ParentObjectId").filter(|p| !p.is_empty()),
            description: text(d, k, "Description"),
            seq: text(d, k, "SequenceNumber").and_then(|s| s.parse().ok()),
            id,
        });
    }
    Ok(out)
}

/// Read managers only from the imported Project and WBS elements scoped to it.
/// The object ID on a WBS row is mapped to SAM's ID by the import report.
pub fn project_managers(bytes: Vec<u8>, project_code: &str) -> Result<(Result<Vec<ObsRow>, String>, Vec<(Option<String>, String)>), String> {
    let d = CompatXmlDocument::parse(bytes)?;
    // X9: The standard references to other projects (stubs) are not the imported Project.
    let projects: Vec<_> = d.kids(0).iter().copied()
.filter(|&k| d.compat_name(k) == Some("Project") && !crate::xml_import::packet::is_stub(&d, k)).collect();
    let [project] = projects.as_slice() else { return Err("OBS mapping requires exactly one XML Project".into()) };
    if text(&d, *project, "Id").as_deref() != Some(project_code) {
        return Err("The OBS references belong to a different XML project".into());
    }
    let pid = text(&d, *project, "ObjectId").ok_or("The XML Project has no ObjectId")?;
    let manager = |node| text(&d, node, "OBSObjectId").filter(|id| !id.trim().is_empty());
    let mut links = Vec::new();
    if let Some(obs) = manager(*project) {
        links.push((None, obs));
    }
    for &k in d.kids(*project) {
        if d.compat_name(k) != Some("WBS") || text(&d, k, "ProjectObjectId").as_deref() != Some(&pid) {
            continue;
        }
        if let (Some(wbs), Some(obs)) = (text(&d, k, "ObjectId"), manager(k)) {
            links.push((Some(wbs), obs));
        }
    }
    Ok((directory_rows(&d), links))
}
