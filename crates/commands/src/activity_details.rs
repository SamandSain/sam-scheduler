use crate::Result;
use sam_domain::{
    activity_details::{self, Edit, FeedbackKind, Record},
    global_dictionaries::GlobalTemplate,
    workspace::ProjectDocument,
};

pub fn apply(doc: &mut ProjectDocument, edit: Edit) -> Result<()> {
    apply_with(doc, edit, &[])
}

/// which a session opened from a workspace carries), before any the project still holds itself.
pub fn apply_with(doc: &mut ProjectDocument, edit: Edit, workspace: &[GlobalTemplate]) -> Result<()> {
    let mut rows = activity_details::editable(doc)?;
    match edit {
        // N19: who changed a constraint description and when are recorded by the constraint edit itself, so a
        // description is never written as a plain detail record (that would let a request name its own author).
        Edit::Save { record: Record::ConstraintDescription { .. }, .. } => {
            return Err("Set a constraint description with its constraint (Activity Details > Status > Edit constraint), which records who changed it and when".into());
        }
        Edit::Save { record, replace } => {
            let index = rows.iter().position(|r| r.key() == record.key());
            if index.is_some() != replace {
                return Err(
                    "Choose a new detail identity or explicitly replace an existing record".into(),
);
            }
            if let Some(i) = index {
                rows[i] = record;
            } else {
                rows.push(record);
            }
        }
        Edit::ApplyTemplate {
            template_id,
            activity_id,
        } => {
            // The workspace's template first, as the project lists it (`Session::step_templates`): a project's same-ID
            // template is its retained copy.
            let template = workspace
.iter()
.find(|t| t.id.eq_ignore_ascii_case(&template_id))
.map(|t| t.steps.clone())
.or_else(|| {
                    rows.iter().find_map(|r| match r {
                        Record::Template { id, steps, .. } if id == &template_id => Some(steps.clone()),
                        _ => None,
                    })
                })
.ok_or("Unknown step template")?;
            // copies each template step's description to the activity's step, in the form SAM keeps it.
            for s in template {
                rows.push(Record::Step {
                    activity_id: activity_id.clone(),
                    id: s.id,
                    name: s.name,
                    weight: s.weight,
                    completed: false,
                    percent_complete: None,
                    description: sam_domain::activity_steps::description(&s.description)?,
                });
            }
        }
        Edit::CaptureTemplate { activity_id, id, name } => {
            let steps = crate::step_templates::activity_steps(doc, &activity_id)?;
            if steps.is_empty() {
                return Err("Choose an activity with steps to save as a template".into());
            }
            rows.push(Record::Template { id, name, steps });
        }
        Edit::ApplyTemplateToActivities { template_id, activity_ids } => {
            if activity_ids.is_empty() {
                return Err("Select at least one activity".into());
            }
            let mut seen = std::collections::BTreeSet::new();
            for activity_id in activity_ids {
                if !doc.input.activities.iter().any(|a| a.id == activity_id) {
                    return Err(format!("Unknown activity {activity_id}"));
                }
                if !seen.insert(activity_id.clone()) {
                    return Err(format!("Activity {activity_id} is listed twice"));
                }
                // Each step goes through the single-activity edit; validation refuses a step ID the
                // activity already uses, and the caller's working copy is untouched on any refusal.
                apply_with(doc, Edit::ApplyTemplate { template_id: template_id.clone(), activity_id }, workspace)?;
            }
            return Ok(());
        }
        Edit::SetTemplates { templates } => {
            let mut seen = std::collections::BTreeSet::new();
            for t in &templates {
                if !seen.insert(t.id.to_ascii_lowercase()) {
                    return Err(format!("Two step templates share the ID {}", t.id));
                }
            }
            // The list takes the place of the first template the project held (the end when it held none).
            let at = rows.iter().position(|r| matches!(r, Record::Template { .. }));
            rows.retain(|r| !matches!(r, Record::Template { .. }));
            let at = at.unwrap_or(rows.len()).min(rows.len());
            rows.splice(at..at, templates.into_iter().map(|t| Record::Template { id: t.id, name: t.name, steps: t.steps }));
        }
        Edit::MarkFeedbackRead { activity_id, id } => {
            let key = Record::Feedback {
                activity_id,
                id,
                direction: FeedbackKind::ResourceFeedback,
                resource_id: String::new(),
                text: String::new(),
                unread: false,
            }
.key();
            match rows.iter_mut().find(|r| r.key() == key) {
                Some(Record::Feedback { unread, .. }) => *unread = false,
                _ => return Err("Unknown feedback entry".into()),
            }
        }
        edit => {
            if let Edit::RemoveDocument { id } = &edit {
                if rows
.iter()
.any(|r| matches!(r,Record::Link{document_id,..} if document_id==id))
                {
                    return Err("Unlink work product/document before deleting its metadata".into());
                }
            }
            let key = match edit {
                Edit::RemoveTemplate { id } => Record::Template {
                    id,
                    name: String::new(),
                    steps: vec![],
                }
.key(),
                Edit::RemoveStep { activity_id, id } => Record::Step {
                    activity_id,
                    id,
                    name: String::new(),
                    weight: 1,
                    completed: false,
                    percent_complete: None,
                    description: String::new(),
                }
.key(),
                Edit::RemoveDocument { id } => Record::Document {
                    id,
                    name: String::new(),
                    description: String::new(),
                    location: String::new(),
                    media_type: String::new(),
                    author: None,
                    reference_number: None,
                    public_location: None,
                    private_location: None,
                    parent_document_id: None,
                    details: Default::default(),
                }
.key(),
                Edit::RemoveFeedback { activity_id, id } => Record::Feedback {
                    activity_id,
                    id,
                    direction: FeedbackKind::ResourceFeedback,
                    resource_id: String::new(),
                    text: String::new(),
                    unread: false,
                }
.key(),
                Edit::UnlinkDocument {
                    activity_id,
                    document_id,
                } => Record::Link {
                    activity_id,
                    document_id,
                    wbs_id: None,
                    work_product: None,
                    source_id: None,
                }
.key(),
                _ => unreachable!(),
            };
            let i = rows
.iter()
.position(|r| r.key() == key)
.ok_or("Unknown activity detail")?;
            rows.remove(i);
        }
    }
    doc.activity_details = rows
.iter()
.map(serde_json::to_value)
.collect::<std::result::Result<_, _>>()
.map_err(|e| e.to_string())?;
    activity_details::validate(doc)
}

pub fn remap(
    doc: &mut ProjectDocument,
    map: &std::collections::BTreeMap<String, String>,
) -> Result<()> {
    let mut rows = sam_domain::activity_details::read(doc)?;
    for r in &mut rows {
        r.remap(map);
    }
    doc.activity_details = rows
.iter()
.map(serde_json::to_value)
.collect::<std::result::Result<_, _>>()
.map_err(|e| e.to_string())?;
    Ok(())
}
pub fn copy(
    doc: &mut ProjectDocument,
    original: &ProjectDocument,
    map: &std::collections::BTreeMap<String, String>,
    cut: bool,
    options: &crate::CopyOptions,
) -> Result<()> {
    let source = activity_details::read(original)?;
    let mut next = source
.iter()
.filter(|r| !cut || !r.owner().is_some_and(|id| map.contains_key(id)))
.cloned()
.collect::<Vec<_>>();
    for mut row in source {
        let selected = row.owner().is_some_and(|id| map.contains_key(id));
        let included = match &row {
            Record::Step { .. } => cut || options.steps,
            Record::Link { .. } => cut || options.documents,
            // Feedback stays with the activity it was entered on; a copy starts clean.
            Record::Feedback { .. } => cut,
            // N19: a constraint description travels with the constraint it describes, which a copy keeps too; it
            // keeps who changed it and when (unverified: The 26.10 release may restamp a copy).
            Record::ConstraintDescription { .. } => true,
            _ => false,
        };
        if selected && included {
            if !cut && let Record::Link { source_id, .. } = &mut row {
                *source_id = None;
            }
            row.remap(map);
            next.push(row);
        }
    }
    doc.activity_details = next
.iter()
.map(serde_json::to_value)
.collect::<std::result::Result<_, _>>()
.map_err(|e| e.to_string())?;
    Ok(())
}

/// Shared revisions and the network preview expose a full project document.
pub fn require_shared_document(doc: &ProjectDocument) -> Result<()> {
    sam_exchange::document_xer::require_shareable(doc)
}

pub fn require_shared_state(state: &sam_domain::workspace::ProjectState) -> Result<()> {
    require_shared_document(&state.document)?;
    let owner = &state.document.input.project.id;
    for (id, baseline) in &state.baselines {
        if baseline.snapshot_json.contains("source_xer") || baseline.snapshot_json.contains("private_location") {
            require_shared_document(&baseline.read(id, owner)?.document)?;
        }
    }
    for record in &state.reflections {
        let raw = record.to_string();
        if raw.contains("source_xer") || raw.contains("private_location") {
            let reflection = sam_domain::reflections::Reflection::read(record)?;
            require_shared_document(&reflection.document)?;
            if let Some(merge) = reflection.merge {
                require_shared_document(&merge.before_document)?;
            }
        }
    }
    Ok(())
}
