//! Stage XML baselines and their evidenced assignment in the project import transaction.
use crate::{Session, baselines::validate_saved};
use sam_domain::{
    baselines::{Baseline, BaselineContent, BaselineKind, BaselineSlot, XmlSource},
    workspace::{ProjectDocument, ProjectState},
};
use sam_exchange::xml_import::{self, ProjectBaselineReference};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub project_reference: String,
    pub project_before: Option<String>,
    pub project_after: Option<String>,
    pub capsules: Vec<Capsule>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Capsule {
    pub source: XmlSource,
    pub name: String,
    pub previous: Option<String>,
    pub id: String,
}

fn snapshot(
    mut document: ProjectDocument,
    owner: &str,
    name: &str,
    revision: i64,
) -> Result<Baseline, String> {
    let old = document.input.project.id.clone();
    if old != owner {
        let project_name = document.name.clone();
        sam_exchange::source_names::restore_project_source(&mut document, owner, &project_name)?;
        // The owner retains the actual XML. This capsule's working projection is a single
        // baseline, so the archive of its synthetic XER must not look like a shared peer.
        document.original_source_xer = None;
        document.input.project.id = owner.into();
        document.settings.default_project = owner.into();
        for link in &mut document.interproject_relationships {
            link.rekey_project(&old, owner);
        }
    }
    if let Some(source) = &document.source_xer {
        document.input.case_id = format!("XML-BL-{}", &source.sha256[..16]);
    }
    crate::validate(&document)?;
    Baseline::capture(&BaselineContent {
        kind: BaselineKind::Snapshot,
        name: name.into(),
        source_revision: revision,
        document,
        calculation: None,
        leveled: None,
    })
}

pub(super) fn stage(
    session: &mut Session,
    before: Option<&ProjectState>,
    revision: i64,
    bytes: Vec<u8>,
) -> Result<Report, String> {
    let (next, report) = plan(session.state(), before, revision, bytes)?;
    session.replace(next);
    Ok(report)
}

/// X9 export check: the baselines and Project assignment SAM holds must be exactly what the retained XML's
/// BaselineProjects and CurrentBaselineProjectObjectId give, so the retained bytes write them. Returns what the
/// file does not carry (personal baseline selections); refuses capsules the XML does not hold.
pub(crate) fn exportable(state: &ProjectState, xml: Vec<u8>) -> Result<Vec<String>, String> {
    let owner = &state.document.input.project.id;
    if state.baselines.is_empty() {
        // Projects imported before N8 never staged their XML baselines; the retained BaselineProjects are written as
        // imported, which the report says because SAM holds no baseline for them (it cannot tell them from deleted ones).
        let held: usize = xml_import::packet::split(xml)?.members.iter().map(|m| m.baseline_object_ids.len()).sum();
        return Ok((held > 0).then(|| format!(
            "The file still holds the {held} BaselineProject(s) imported with it; SAM holds no baseline for them, so they are written as imported"
)).into_iter().chain(state.baseline_assignments.keys().map(|slot| {
            format!("Baseline selection {slot:?} is a personal setting SAM keeps; the XML project does not carry it")
        })).collect());
    }
    // An unchanged capsule keeps its saved revision, so the revision given here is never used for one that matches.
    let (planned, report) = plan(state, None, 0, xml)?;
    // The standard Baseline Type, Date Added and Last Update Date changed in SAM are not written into the retained
    // BaselineProjects: the file keeps the standard, which the report says.
    let mut notes = vec![];
    for (id, baseline) in &state.baselines {
        if let Some(file) = planned.baselines.get(id)
            && file.meta() != baseline.meta()
        {
            let name = baseline.raw_name().unwrap_or_else(|| id.clone());
            notes.push(format!("Baseline {name:?}: its Baseline Type or dates were changed in SAM; the XML keeps the ones it was imported with"));
        }
    }
    let held: BTreeSet<&String> = report.capsules.iter().map(|c| &c.id).collect();
    for (id, baseline) in &state.baselines {
        let from_xml = baseline.inherited_from.is_none()
            && baseline.xml_source.as_ref().is_some_and(|s| &s.project_code == owner);
        if !from_xml || !held.contains(id) {
            let name = baseline.raw_name().map(|n| n.to_string()).unwrap_or_else(|| id.clone());
            return Err(format!("Baseline {name:?} is not one of the baselines in this project's XML (it was added or changed in SAM), and XML export cannot write a SAM baseline yet. Nothing was written."));
        }
    }
    if planned.baselines.keys().ne(state.baselines.keys()) {
        return Err("The project's baselines differ from the BaselineProjects in its XML. Nothing was written.".into());
    }
    if planned.baseline_assignments.get(&BaselineSlot::Project) != state.baseline_assignments.get(&BaselineSlot::Project) {
        return Err("The Project baseline was changed in SAM, and XML export cannot write that change yet. Nothing was written.".into());
    }
    Ok(notes.into_iter().chain(state
.baseline_assignments
.keys()
.filter(|slot| **slot != BaselineSlot::Project)
.map(|slot| format!("Baseline selection {slot:?} is a personal setting SAM keeps; the XML project does not carry it")))
.collect())
}

fn plan(
    current: &ProjectState,
    before: Option<&ProjectState>,
    revision: i64,
    bytes: Vec<u8>,
) -> Result<(ProjectState, Report), String> {
    let owner = current.document.input.project.id.clone();
    let context =
        sam_exchange::project_import::ImportContext::from_settings(&current.document.settings);
    let packet = xml_import::baseline_packet(bytes, context)?;
    let mut next = current.clone();
    if let Some(before) = before {
        next.baselines.clone_from(&before.baselines);
        next.baseline_assignments
.clone_from(&before.baseline_assignments);
    }
    let project_before = next
.baseline_assignments
.get(&BaselineSlot::Project)
.cloned();
    let mut remap = BTreeMap::new();
    let mut codes = BTreeSet::new();
    let mut capsules = Vec::new();
    for incoming in packet.baselines {
        let name = incoming.name.trim();
        crate::name(name)?;
        // The standard Baseline Type, Date Added and Last Update Date as the file carries them.
        let meta = incoming.meta.clone();
        let source = XmlSource {
            project_code: owner.clone(),
            baseline_code: incoming.document.input.project.id.clone(),
            project_object_id: packet.project_object_id.clone(),
            baseline_object_id: incoming.object_id,
        };
        if !codes.insert(source.baseline_code.to_ascii_lowercase()) {
            return Err(format!(
                "Duplicate XML baseline code {:?}",
                source.baseline_code
));
        }
        let mut candidates = next.baselines.iter().filter(|(_, b)| {
            b.inherited_from.is_none()
                && b.xml_source.as_ref().is_some_and(|old| {
                    old.project_code == source.project_code
                        && old
.baseline_code
.eq_ignore_ascii_case(&source.baseline_code)
                })
        });
        let matching = candidates.next();
        if candidates.next().is_some() {
            return Err(format!(
                "More than one capsule matches XML baseline {:?}",
                source.baseline_code
));
        }
        let previous = matching.map(|(id, _)| id.clone());
        if next.baselines.iter().any(|(id, b)| {
            Some(id) != previous.as_ref()
                && b.raw_name()
.is_some_and(|old| old.trim().eq_ignore_ascii_case(name))
        }) {
            return Err(format!(
                "XML baseline {name:?} collides with an existing baseline name"
));
        }
        let mut capsule = if let Some((id, saved)) = matching {
            let old = saved.read(id, &owner)?;
            let unchanged = snapshot(incoming.document.clone(), &owner, name, old.source_revision)?;
            if unchanged.id() == *id {
                unchanged
            } else {
                snapshot(incoming.document, &owner, name, revision)?
            }
        } else {
            snapshot(incoming.document, &owner, name, revision)?
        };
        capsule.xml_source = Some(source.clone());
        capsule = capsule.with_meta(meta);
        let id = capsule.id();
        capsule.read(&id, &owner)?;
        if let Some(old) = &previous {
            next.baselines.remove(old);
            for slot in next
.baseline_assignments
.values_mut()
.filter(|slot| *slot == old)
            {
                slot.clone_from(&id);
            }
        }
        if next.baselines.insert(id.clone(), capsule).is_some() {
            return Err("Two XML baselines resolve to the same immutable snapshot".into());
        }
        remap.insert(source.baseline_object_id.clone(), id.clone());
        capsules.push(Capsule {
            source,
            name: name.into(),
            previous,
            id,
        });
    }
    let project_reference = match packet.project_baseline {
        ProjectBaselineReference::Omitted => "Omitted (keeps the assignment)".into(),
        ProjectBaselineReference::Nil => {
            "Nil (keeps the assignment until native behavior is verified)".into()
        }
        ProjectBaselineReference::Current => {
            next.baseline_assignments.remove(&BaselineSlot::Project);
            "Current project (explicit reference to the imported Project)".into()
        }
        ProjectBaselineReference::ObjectId(source) => match remap.get(&source) {
            Some(id) => {
                next.baseline_assignments
.insert(BaselineSlot::Project, id.clone());
                format!("BaselineProject ObjectId {source}")
            }
            None => format!(
                "Missing or omitted BaselineProject ObjectId {source} (keeps the assignment)"
),
        },
    };
    let project_after = next
.baseline_assignments
.get(&BaselineSlot::Project)
.cloned();
    validate_saved(&next)?;
    Ok((
        next,
        Report {
            project_reference,
            project_before,
            project_after,
            capsules,
        },
))
}
