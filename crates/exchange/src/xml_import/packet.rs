//! X9: XML packets that hold several projects.
//!
//! The standard refapibo.xsd root (APIBusinessObjects) is a sequence of element groups. The shared definitions
//! (calendars, roles and their rates, limits and resource links, resources, codes, currencies, OBS and the
//! rest) come first, then every `Project`, then every `BaselineProject`, whose `OriginalProjectObjectId`
//! names its owner. `split` indexes the packet once and gives each Project its own single-project packet:
//! the same root start tag, every shared definition, the Project and the BaselineProjects it owns, each as
//! its original bytes. That part goes through the ordinary reviewed import, which also stages the owned
//! baselines (N8, `xml_baseline_import`). A packet with one Project is returned unchanged.
//!
//! Relationships between two Projects of the packet become the documents' interproject links (the same
//! record a multi-project XER gives). The Relationship stays in the owning Project's XML, so the export
//! writes it back unchanged. `merge` is the reverse for the set export: it joins single-project files,
//! keeps one copy of each shared definition and refuses when two copies of one ObjectId differ.
//!
//! External-project stubs (gap audit item 12, X9 native layout): a standard-written multi-project XML (the public
//! a public multi-project XML sample, namespace V20.12) holds, besides its full Projects, a `Project` for each
//! other project that a relationship reaches, carrying only Id, ObjectId and the reached activities, each with
//! only Id, Name, ObjectId and Type. Such a stub is a reference, not a project to import (`is_stub`): its
//! activities give the far end of the interproject link, and each member's part keeps the stubs its own
//! relationships reach so an export carries them back. Unverified for the 25.12 release: that the stub shape is the
//! same, and where the standard behaviour places stubs among the Projects (the sample writes them first).
use super::{at, codes::object_id, Result, RELATIONSHIP_TYPES};
use crate::xml::CompatXmlDocument;
use sam_domain::{
    schedule::SignedHours,
    sha256,
    workspace::{InterprojectEndpoint, InterprojectRelationship},
};
use std::collections::{BTreeMap, BTreeSet};

/// One Project of a packet with its own single-project XML.
pub struct PacketMember {
    pub project_object_id: String,
    pub project_code: String,
    /// The BaselineProjects whose OriginalProjectObjectId is this Project, in file order.
    pub baseline_object_ids: Vec<String>,
    pub bytes: Vec<u8>,
}

pub struct XmlPacket {
    pub source_sha256: String,
    pub members: Vec<PacketMember>,
    /// Shared root definitions copied into every member, counted by element name.
    pub shared: BTreeMap<String, usize>,
    /// Relationships between two Projects of the packet, once each, including those whose far end is an
    /// external-project stub.
    pub links: Vec<InterprojectRelationship>,
    /// Project Ids of the external-project stubs in the file (projects referenced, not imported).
    pub external: Vec<String>,
}

const STUB_PROJECT_FIELDS: &[&str] = &["Id", "ObjectId", "Activity"];
const STUB_ACTIVITY_FIELDS: &[&str] = &["Id", "Name", "ObjectId", "Type"];

/// True for an external-project stub: a Project with only Id, ObjectId and at least one Activity, each Activity
/// with only Id, Name, ObjectId and Type. A project the standard behaviour exports in full always carries a Name and its WBS, so a
/// full Project is never taken for a stub.
pub fn is_stub(doc: &CompatXmlDocument, project: usize) -> bool {
    let kids = doc.kids(project);
    let fields_in = |node: usize, allowed: &[&str]| doc.kids(node).iter().all(|&k| doc.compat_name(k).is_some_and(|name| allowed.contains(&name)));
    doc.compat_name(project) == Some("Project")
        && kids.iter().any(|&k| doc.compat_name(k) == Some("Activity"))
        && fields_in(project, STUB_PROJECT_FIELDS)
        && kids.iter().filter(|&&k| doc.compat_name(k) == Some("Activity")).all(|&a| fields_in(a, STUB_ACTIVITY_FIELDS))
}

/// The Project a single project's XML is about: the first one that is not an external-project stub.
pub fn main_project(doc: &CompatXmlDocument) -> Option<usize> {
    doc.kids(0).iter().copied().find(|&k| doc.compat_name(k) == Some("Project") && !is_stub(doc, k))
}

fn child(doc: &CompatXmlDocument, node: usize, name: &str) -> Option<usize> {
    doc.kids(node).iter().copied().find(|&k| doc.compat_name(k) == Some(name))
}

fn text(doc: &CompatXmlDocument, node: usize, name: &str) -> String {
    child(doc, node, name).map(|k| doc.text_of(k).trim().to_owned()).unwrap_or_default()
}

fn whole_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

/// The root start tag and everything before the first child, then each kept child with the text in front of it,
/// then the root end tag. Every byte comes from the original file.
fn subset(doc: &CompatXmlDocument, keep: impl Fn(usize) -> bool) -> Vec<u8> {
    let raw = doc.original_bytes();
    let kids = doc.kids(0);
    let Some(&first) = kids.first() else { return raw.to_vec() };
    let mut out = raw[..doc.span_of(first).0].to_vec();
    let mut previous = doc.span_of(first).0;
    for &k in kids {
        let end = doc.span_of(k).1;
        if keep(k) {
            out.extend_from_slice(&raw[previous..end]);
        }
        previous = end;
    }
    out.extend_from_slice(&raw[previous..]);
    out
}

fn relationship_code(doc: &CompatXmlDocument, node: usize, label: &str) -> Result<String> {
    RELATIONSHIP_TYPES
.iter()
.find(|(name, _)| *name == label)
.map(|(_, code)| code.trim_start_matches("PR_").to_owned())
.ok_or_else(|| at(doc, node, &format!("Relationship Type {label:?} is not in the supported XML profile")))
}

fn lag(doc: &CompatXmlDocument, node: usize, value: &str, what: &str) -> Result<SignedHours> {
    if value.is_empty() {
        return Ok(SignedHours::ZERO);
    }
    let minutes = crate::precision::exact_minutes(value, what).map_err(|e| at(doc, node, &e))?;
    i32::try_from(minutes).map(SignedHours::from_minutes).map_err(|_| at(doc, node, &format!("{what} {value:?} is out of range")))
}

/// The Relationship children of `project` whose two ends are in different Projects.
fn cross_relationships(doc: &CompatXmlDocument, project: usize) -> Vec<usize> {
    doc.kids(project)
.iter()
.copied()
.filter(|&k| doc.compat_name(k) == Some("Relationship"))
.filter(|&k| text(doc, k, "PredecessorProjectObjectId") != text(doc, k, "SuccessorProjectObjectId"))
.collect()
}

fn activity_codes(doc: &CompatXmlDocument, project: usize) -> BTreeMap<String, String> {
    doc.kids(project)
.iter()
.copied()
.filter(|&k| doc.compat_name(k) == Some("Activity"))
.map(|k| (object_id(doc, k).trim().to_owned(), text(doc, k, "Id")))
.collect()
}

/// Index one packet and give each Project its single-project XML. Nothing is written.
pub fn split(bytes: Vec<u8>) -> Result<XmlPacket> {
    let source_sha256 = sha256(&bytes);
    let doc = CompatXmlDocument::parse(bytes)?;
    let kids = doc.kids(0).to_vec();
    let all_projects: Vec<usize> = kids.iter().copied().filter(|&k| doc.compat_name(k) == Some("Project")).collect();
    if all_projects.is_empty() {
        return Err(at(&doc, 0, "The file holds no Project"));
    }
    if let [project] = all_projects.as_slice() {
        // One Project: the single-project import's own rules apply to the unchanged file.
        let baselines = kids.iter().copied()
.filter(|&k| doc.compat_name(k) == Some("BaselineProject") && text(&doc, k, "OriginalProjectObjectId") == object_id(&doc, *project).trim())
.map(|k| object_id(&doc, k).trim().to_owned()).collect();
        return Ok(XmlPacket {
            source_sha256,
            members: vec![PacketMember {
                project_object_id: object_id(&doc, *project).trim().to_owned(),
                project_code: text(&doc, *project, "Id"),
                baseline_object_ids: baselines,
                bytes: doc.original_bytes().to_vec(),
            }],
            shared: BTreeMap::new(),
            links: vec![],
            external: vec![],
        });
    }
    // External-project stubs are references (module note), not projects to import.
    let (stubs, projects): (Vec<usize>, Vec<usize>) = all_projects.iter().copied().partition(|&p| is_stub(&doc, p));
    if projects.is_empty() {
        return Err(at(&doc, 0, "The file holds only references to other projects and no Project to import"));
    }
    let mut by_object_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut stub_by_object_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut codes: BTreeMap<String, String> = BTreeMap::new();
    for &p in projects.iter().chain(&stubs) {
        let id = object_id(&doc, p).trim().to_owned();
        let code = text(&doc, p, "Id");
        if !whole_number(&id) || code.is_empty() {
            return Err(at(&doc, p, "A Project of a multi-project XML needs a whole-number ObjectId and an Id"));
        }
        let index = if stubs.contains(&p) { &mut stub_by_object_id } else { &mut by_object_id };
        if index.insert(id.clone(), p).is_some() || (stubs.contains(&p) && by_object_id.contains_key(&id)) {
            return Err(at(&doc, p, &format!("Two Projects share ObjectId {id}")));
        }
        // SAM project IDs compare without ASCII case elsewhere (XER packets, baseline codes): refuse look-alikes.
        if let Some(other) = codes.insert(code.to_ascii_lowercase(), code.clone()) {
            return Err(at(&doc, p, &format!("Projects {other:?} and {code:?} have the same Id")));
        }
    }
    let mut owned: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut baseline_ids = BTreeSet::new();
    let mut shared_keys = BTreeSet::new();
    let mut shared = BTreeMap::new();
    for &k in &kids {
        match doc.compat_name(k) {
            Some("Project") => {}
            Some("BaselineProject") => {
                let id = object_id(&doc, k).trim().to_owned();
                if !whole_number(&id) || by_object_id.contains_key(&id) || stub_by_object_id.contains_key(&id) || !baseline_ids.insert(id.clone()) {
                    return Err(at(&doc, k, &format!("Invalid or conflicting BaselineProject ObjectId {id:?}")));
                }
                let owner = text(&doc, k, "OriginalProjectObjectId");
                if !by_object_id.contains_key(&owner) {
                    // A part of the packet cannot hold a baseline whose owner it does not have, and dropping it would lose it.
                    return Err(at(&doc, k, &format!(
                        "BaselineProject {id} names OriginalProjectObjectId {owner:?}, which is not a Project of this file; SAM does not separate a baseline from its project"
)));
                }
                owned.entry(owner).or_default().push(k);
            }
            Some(name) => {
                let id = object_id(&doc, k).trim().to_owned();
                if !id.is_empty() && !shared_keys.insert((name.to_owned(), id.clone())) {
                    return Err(at(&doc, k, &format!("Two {name} elements share ObjectId {id}")));
                }
                *shared.entry(name.to_owned()).or_default() += 1;
            }
            None => *shared.entry(doc.local_name(k).to_owned()).or_default() += 1,
        }
    }
    let links = packet_links(&doc, &projects, &by_object_id, &stub_by_object_id)?;
    let members = projects
.iter()
.map(|&p| {
            let id = object_id(&doc, p).trim().to_owned();
            let baselines = owned.get(&id).cloned().unwrap_or_default();
            // The stubs this Project's own relationships reach travel with its part, so its export carries them.
            let reached: BTreeSet<String> = cross_relationships(&doc, p)
.into_iter()
.flat_map(|r| [text(&doc, r, "PredecessorProjectObjectId"), text(&doc, r, "SuccessorProjectObjectId")])
.collect();
            let bytes = subset(&doc, |k| match doc.compat_name(k) {
                Some("Project") => k == p || (stubs.contains(&k) && reached.contains(object_id(&doc, k).trim())),
                Some("BaselineProject") => baselines.contains(&k),
                _ => true,
            });
            PacketMember {
                project_code: text(&doc, p, "Id"),
                baseline_object_ids: baselines.iter().map(|&b| object_id(&doc, b).trim().to_owned()).collect(),
                project_object_id: id,
                bytes,
            }
        })
.collect();
    let external = stubs.iter().map(|&s| text(&doc, s, "Id")).collect();
    Ok(XmlPacket { source_sha256, members, shared, links, external })
}

fn packet_links(
    doc: &CompatXmlDocument,
    projects: &[usize],
    by_object_id: &BTreeMap<String, usize>,
    stubs: &BTreeMap<String, usize>,
) -> Result<Vec<InterprojectRelationship>> {
    let activities: BTreeMap<&str, BTreeMap<String, String>> = by_object_id
.iter()
.chain(stubs)
.map(|(id, &p)| (id.as_str(), activity_codes(doc, p)))
.collect();
    let mut links: BTreeMap<String, InterprojectRelationship> = BTreeMap::new();
    for &p in projects {
        let own = object_id(doc, p).trim().to_owned();
        for r in cross_relationships(doc, p) {
            let id = object_id(doc, r).trim().to_owned();
            let endpoint = |project_field: &str, activity_field: &str| -> Result<InterprojectEndpoint> {
                let project = text(doc, r, project_field);
                let activity = text(doc, r, activity_field);
                let node = *by_object_id.get(&project).or_else(|| stubs.get(&project)).ok_or_else(|| at(doc, r, &format!(
                    "Relationship {id} links to Project ObjectId {project:?}, which is not in this file"
)))?;
                let code = activities[project.as_str()].get(&activity).cloned().ok_or_else(|| at(doc, r, &format!(
                    "Relationship {id}: activity ObjectId {activity:?} is not an activity of project {}", text(doc, node, "Id")
)))?;
                Ok(InterprojectEndpoint {
                    project: text(doc, node, "Id"),
                    activity: code,
                    source_project_id: project,
                    source_activity_id: activity,
                })
            };
            let link = InterprojectRelationship {
                predecessor: endpoint("PredecessorProjectObjectId", "PredecessorActivityObjectId")?,
                successor: endpoint("SuccessorProjectObjectId", "SuccessorActivityObjectId")?,
                relationship_type: relationship_code(doc, r, &text(doc, r, "Type"))?,
                lag_hours: lag(doc, r, &text(doc, r, "Lag"), &format!("Relationship {id} Lag"))?,
                source_id: id.clone(),
            };
            if !whole_number(&id) || (link.predecessor.source_project_id != own && link.successor.source_project_id != own) {
                return Err(at(doc, r, &format!("Relationship {id:?} must have a whole-number ObjectId and belong to one of the two projects it links")));
            }
            match links.get(&id) {
                Some(seen) if *seen != link => return Err(at(doc, r, &format!("Relationship ObjectId {id} appears twice with different contents"))),
                Some(_) => {}
                None => {
                    links.insert(id, link);
                }
            }
        }
    }
    Ok(links.into_values().collect())
}

/// The links a Project of the packet takes: those with one end in it.
pub fn links_of(packet: &XmlPacket, project_code: &str) -> Vec<InterprojectRelationship> {
    packet
.links
.iter()
.filter(|l| l.predecessor.project == project_code || l.successor.project == project_code)
.cloned()
.collect()
}

/// Export check for one project's retained XML. Every Relationship to another project held in this XML must still be
/// in the document unchanged, and nothing else may claim one of its ObjectIds. Links the XML does not hold are
/// returned: their Relationship is in the other project's XML, so this export does not write them.
pub fn check_links(xml: &[u8], links: &[InterprojectRelationship]) -> Result<Vec<String>> {
    let doc = CompatXmlDocument::parse(xml.to_vec())?;
    let project = main_project(&doc).ok_or("The retained XML holds no Project")?;
    let own = object_id(&doc, project).trim().to_owned();
    let own_activities = activity_codes(&doc, project);
    let mut held = BTreeSet::new();
    for r in cross_relationships(&doc, project) {
        let id = object_id(&doc, r).trim().to_owned();
        let Some(link) = links.iter().find(|l| l.source_id == id) else {
            return Err(format!("The relationship to another project with ObjectId {id} was removed in SAM, and XML export cannot remove it yet. Nothing was written."));
        };
        let same_end = |end: &InterprojectEndpoint, project_field: &str, activity_field: &str| {
            end.source_project_id == text(&doc, r, project_field)
                && end.source_activity_id == text(&doc, r, activity_field)
                && (end.source_project_id != own || own_activities.get(&end.source_activity_id) == Some(&end.activity))
        };
        let unchanged = same_end(&link.predecessor, "PredecessorProjectObjectId", "PredecessorActivityObjectId")
            && same_end(&link.successor, "SuccessorProjectObjectId", "SuccessorActivityObjectId")
            && relationship_code(&doc, r, &text(&doc, r, "Type")).is_ok_and(|code| code == link.relationship_type)
            && lag(&doc, r, &text(&doc, r, "Lag"), "Relationship Lag").is_ok_and(|hours| hours == link.lag_hours);
        if !unchanged {
            return Err(format!("The relationship to another project with ObjectId {id} changed in SAM, and XML export cannot write that change yet. Nothing was written."));
        }
        held.insert(id);
    }
    Ok(links
.iter()
.filter(|l| !held.contains(&l.source_id))
.map(|l| format!(
            "Relationship {} ({} {} to {} {}) is held by the other project's XML and is not written by this export",
            l.source_id, l.predecessor.project, l.predecessor.activity, l.successor.project, l.successor.activity
))
.collect())
}

/// The ordering of root element names across parts: each part's order kept, new names placed after the name that
/// preceded them in their part (refapibo.xsd fixes one sequence, which every standard-written part follows).
fn merged_order(parts: &[Vec<String>]) -> Vec<String> {
    let mut order: Vec<String> = vec![];
    for names in parts {
        let mut after: Option<usize> = None;
        for name in names {
            match order.iter().position(|n| n == name) {
                Some(at) => after = Some(at),
                None => {
                    let at = after.map_or(order.len(), |a| a + 1);
                    order.insert(at, name.clone());
                    after = Some(at);
                }
            }
        }
    }
    order
}

/// Join single-project XML files (each a SAM project's export) into one packet. The root start tag must be the same
/// in every part. A shared definition is written once; two copies of one ObjectId that differ are refused, as are
/// Project and BaselineProject ObjectIds or Project Ids used twice, and relationships to a project outside the set.
pub fn merge(parts: &[(String, Vec<u8>)]) -> Result<(Vec<u8>, Vec<String>)> {
    let [(_, first), ..] = parts else { return Err("Choose at least one project to export.".into()) };
    if parts.len() == 1 {
        return Ok((first.clone(), vec![]));
    }
    let docs = parts.iter().map(|(code, bytes)| CompatXmlDocument::parse(bytes.clone()).map_err(|e| format!("{code}: {e}"))).collect::<Result<Vec<_>>>()?;
    let head = |doc: &CompatXmlDocument| doc.kids(0).first().map(|&k| doc.original_bytes()[..doc.span_of(k).0].to_vec());
    let prefix = head(&docs[0]).ok_or("The XML holds no elements")?;
    let mut separator = b"\n".to_vec();
    if let [a, b, ..] = docs[0].kids(0) {
        separator = docs[0].original_bytes()[docs[0].span_of(*a).1..docs[0].span_of(*b).0].to_vec();
    }
    let last = *docs[0].kids(0).last().ok_or("The XML holds no elements")?;
    let suffix = docs[0].original_bytes()[docs[0].span_of(last).1..].to_vec();
    // name -> elements in order; key -> (part, bytes) for conflict detection
    let mut elements: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    let mut seen: BTreeMap<(String, String), (usize, Vec<u8>)> = BTreeMap::new();
    let mut names = vec![];
    // External-project stubs: one copy each, written before the full Projects (as the standard sample does); a stub of a
    // project that is itself in the set is dropped, since the full Project is written.
    let full: BTreeSet<String> = docs
.iter()
.flat_map(|d| d.kids(0).iter().copied().filter(|&k| d.compat_name(k) == Some("Project") && !is_stub(d, k))
.map(|k| object_id(d, k).trim().to_owned()).collect::<Vec<_>>())
.collect();
    let mut stub_seen: BTreeMap<String, (usize, Vec<u8>)> = BTreeMap::new();
    let mut stubs_out: Vec<Vec<u8>> = vec![];
    for (i, doc) in docs.iter().enumerate() {
        let code = &parts[i].0;
        if head(doc).as_deref() != Some(prefix.as_slice()) {
            return Err(format!("The XML of {code} starts with a different root element or declarations than {}; SAM cannot combine them. Nothing was written.", parts[0].0));
        }
        let mut part_names = vec![];
        for &k in doc.kids(0) {
            let name = doc.local_name(k).to_owned();
            if part_names.last() != Some(&name) {
                part_names.push(name.clone());
            }
            let (start, end) = doc.span_of(k);
            let bytes = doc.original_bytes()[start..end].to_vec();
            let id = object_id(doc, k).trim().to_owned();
            if is_stub(doc, k) {
                if full.contains(&id) {
                    continue;
                }
                match stub_seen.get(&id) {
                    Some((other, before)) if *before != bytes => {
                        return Err(format!(
                            "The other project with ObjectId {id} is referenced differently by the XML of {} and {code}; export these projects separately. Nothing was written.",
                            parts[*other].0
));
                    }
                    Some(_) => {}
                    None => {
                        stub_seen.insert(id, (i, bytes.clone()));
                        stubs_out.push(bytes);
                    }
                }
                continue;
            }
            let key = match doc.compat_name(k) {
                Some("Project") => ("Project/Id".to_owned(), text(doc, k, "Id").to_ascii_lowercase()),
                _ if id.is_empty() => (name.clone(), sha256(&bytes)),
                // Project and BaselineProject ObjectIds share one numbering in the packet (`split`).
                Some("BaselineProject") => ("Project".to_owned(), id.clone()),
                _ => (name.clone(), id.clone()),
            };
            if doc.compat_name(k) == Some("Project") && seen.insert(("Project".to_owned(), id.clone()), (i, bytes.clone())).is_some() {
                return Err(format!("Project ObjectId {id} occurs in the XML of more than one selected project. Nothing was written."));
            }
            match seen.get(&key) {
                Some((other, before)) if *before != bytes => {
                    let what = if key.0 == "Project/Id" { format!("Project Id {}", key.1) } else { format!("{} ObjectId {}", key.0, key.1) };
                    return Err(format!("{what} differs between the XML of {} and {code}; SAM does not choose between them. Nothing was written.", parts[*other].0));
                }
                Some(_) => {}
                None => {
                    seen.insert(key, (i, bytes.clone()));
                    elements.entry(name).or_default().push(bytes);
                }
            }
        }
        names.push(part_names);
    }
    // Each generated file has one list. Keep its entries under a single
    // wrapper. Identical retained lists were already deduplicated above.
    if let Some(lists) = elements.get_mut("ProjectList")
        && lists.len() > 1
    {
        let mut joined = b"<ProjectList>".to_vec();
        for list in lists.iter() {
            let entries = list.strip_prefix(b"<ProjectList>").and_then(|b| b.strip_suffix(b"</ProjectList>"))
.ok_or("These project lists use different XML markup. Export the projects separately.")?;
            joined.extend_from_slice(entries);
        }
        joined.extend_from_slice(b"</ProjectList>");
        *lists = vec![joined];
    }
    let mut out = prefix;
    let mut first_element = true;
    for name in merged_order(&names) {
        let stubs_first = if name == "Project" { std::mem::take(&mut stubs_out) } else { vec![] };
        for bytes in stubs_first.into_iter().chain(elements.remove(&name).unwrap_or_default()) {
            if !first_element {
                out.extend_from_slice(&separator);
            }
            first_element = false;
            out.extend_from_slice(&bytes);
        }
    }
    out.extend_from_slice(&suffix);
    // The joined file must partition back into the same projects with every link inside the set.
    let check = split(out.clone()).map_err(|e| format!("The joined XML does not read back as a packet of these projects: {e}. Nothing was written."))?;
    let total = full.len();
    if check.members.len() != total {
        return Err("The joined XML does not hold every selected project. Nothing was written.".into());
    }
    let mut notes = vec![format!("{} projects joined into one XML; each shared definition is written once.", check.members.len())];
    if !check.links.is_empty() {
        notes.push(format!("{} relationship(s) between the exported projects are written unchanged from their XML.", check.links.len()));
    }
    Ok((out, notes))
}
