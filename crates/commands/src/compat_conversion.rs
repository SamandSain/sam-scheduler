//! A project made in Sam moves to the rules only through a reviewed conversion.
//!
//! New native projects use the defaults. A conversion keeps the legacy choices
//! and compares the proposed calculation with the saved historical result.
use crate::schedule_options::value_words;
use crate::scheduling_options;
use crate::{Result, Session, json, lan::ProjectRevision, project_group::ExpectedProject};
use sam_domain::schedule::ScheduleSettings;
use sam_domain::workspace::{CalculatedSchedule, NativeCompat, CompatConversion, CompatConversionDate, CompatConversionOption, ProjectDocument, ProjectState};
use serde_json::Value;
use std::collections::BTreeSet;

/// The verified rows that qualify each option, for the docs and the acceptance request. The
/// admission table is the registry (`scheduling_options`): one entry per option.
pub fn table_rows() -> Vec<(&'static str, &'static [&'static str])> {
    scheduling_options::ENTRIES.iter().map(|e| (e.field, e.rows)).collect()
}

/// The source label a converted project's options carry. It marks the project as one made in
/// Sam and moved to the rules by the reviewed conversion, as opposed to one imported from a
/// file (which keeps its own label and what its rules admit today).
pub const CONVERTED_ORIGIN: &str = "Sam Scheduler project converted to the source rules";
pub const NEW_ORIGIN: &str = "Sam Scheduler native project on the source rules";

pub fn new_settings(project: &str) -> ScheduleSettings {
    ScheduleSettings {
        origin: NEW_ORIGIN.into(),
        calculation_rules: Some(sam_engine::compat::RULES.into()),
        start_to_start_lag_from: "early_start".into(),
        total_float_method: "finish_float".into(),
..crate::default_settings(project)
    }
}

/// The source label of an editable copy made by the reviewed XER resource copy
/// (`resource_copy`): the copy keeps the rules of the file it came from, so it enters a
/// workspace as that file's project does and is not governed by the conversion's option table.
pub const RESOURCE_COPY_ORIGIN: &str = "Sam Scheduler reviewed copy of a retained source XER with resources";

/// Read the typed record, with the original label accepted for pre-adoption revisions.
pub fn is_converted(doc: &ProjectDocument) -> bool {
    crate::uses_compat_rules(doc)
        && match doc.native_compat {
            Some(origin) => origin == NativeCompat::Converted,
            None => doc.settings.origin == CONVERTED_ORIGIN && source_free(doc),
        }
}

fn source_free(doc: &ProjectDocument) -> bool {
    doc.source_xer.is_none() && doc.original_source_xer.is_none()
}

/// A reviewed XER resource copy as `resource_copy::build` saves it: no typed native record (the
/// XER import has none) and the copy's own label. A native or converted project is never one.
fn is_resource_copy(doc: &ProjectDocument) -> bool {
    doc.native_compat.is_none() && doc.settings.origin == RESOURCE_COPY_ORIGIN
}

/// Kept separate from provenance for old native projects without a typed record.
pub fn is_legacy(doc: &ProjectDocument) -> bool {
    doc.settings.calculation_rules.is_none() && source_free(doc)
}

pub(crate) fn require_scheduling(doc: &ProjectDocument) -> Result<()> {
    if is_legacy(doc) {
        return Err("Review and commit Convert to Source Rules in Schedule Options before scheduling this legacy project.".into());
    }
    Ok(())
}

pub fn status(doc: &ProjectDocument) -> &'static str {
    if is_legacy(doc) { "conversion_required" }
    else if is_converted(doc) { "converted" }
    else if doc.native_compat == Some(NativeCompat::Created) { "native_rules" }
    else if crate::uses_compat_rules(doc) { "source_rules_source_or_copy" }
    else { "other_rules" }
}

fn values(settings: &ScheduleSettings) -> Result<serde_json::Map<String, Value>> {
    match serde_json::to_value(settings).map_err(crate::error)? {
        Value::Object(map) => Ok(map),
        _ => Err("Schedule Options are not readable".into()),
    }
}

/// Whether a converted project may hold `value` for the option (the Options dialog offers only
/// these). Since B33 every option, the lag calendar included, offers the values its entry admits.
/// Saving Schedule Options is checked by `schedule_options::admit` (the `compat_refuses` table), and
/// opening and converting by `require_conversion_record` and `eligible`.
pub fn admits_value(field: &str, value: &Value) -> bool {
    scheduling_options::entry(field).is_some_and(|entry| entry.admits.allows(value))
}

/// Admit the typed native provenance and the original source/copy records at ingress.
/// Historical settings remain byte-compatible and require no rewrite on read.
pub fn require_conversion_record(doc: &ProjectDocument, outcome: &str) -> Result<()> {
    let compat = crate::uses_compat_rules(doc);
    let admitted = match doc.native_compat {
        Some(_) => compat && source_free(doc) && doc.settings.default_project == doc.input.project.id,
        None if !compat || !source_free(doc) => true,
        None => doc.settings.default_project == doc.input.project.id
            && matches!(doc.settings.origin.as_str(), CONVERTED_ORIGIN | RESOURCE_COPY_ORIGIN),
    };
    if !admitted {
        return Err(format!("The project's scheduling rules and provenance do not agree. {outcome}"));
    }
    // An option value no rule covers is invalid data on a project made in Sam: a native or
    // converted project enters only with values its Schedule can calculate, and the conversion
    // (`eligible`) refuses the same values, so a converted revision always reopens. A reviewed XER
    // resource copy is exempt, as it was before E2: it keeps the Schedule Options of the file it
    // came from (both progress flags Y, for example, as in the retained gentrial1-02, 04 and 09), as
    // that file's own project does. E2 dropped the check with the converted project's narrower
    // table; E3 keeps checks for invalid data.
    if compat && source_free(doc) && !is_resource_copy(doc) {
        let refused = scheduling_options::compat_refused(&doc.settings);
        if !refused.is_empty() {
            return Err(format!("The project's Schedule Options hold values the source rules do not cover: {}. {outcome}", refused.join("; ")));
        }
    }
    Ok(())
}

/// Why this project cannot convert, in plain words. Nothing is changed.
pub fn eligible(state: &ProjectState) -> Result<()> {
    let doc = &state.document;
    let refuse = |why: String| Err(format!("This project cannot move to the source rules yet: {why}. Nothing was changed."));
    if !is_legacy(doc) {
        return refuse("it does not use SAM's legacy native rules".into());
    }
    // The conversion keeps the planner's options, so it refuses what the open routes refuse on a
    // converted project (`require_conversion_record`); otherwise its revision could not be restored
    // or recovered. Earlier builds saved free text in some options (fix-05 review M1).
    let refused = scheduling_options::compat_refused(&converted_settings(&doc.settings));
    if !refused.is_empty() {
        return refuse(format!(
            "its Schedule Options hold values the source rules do not cover ({}); choose a value the source rules cover for each in Schedule Options first",
            refused.join("; ")
));
    }
    Ok(())
}

/// Change calculation identity while keeping the planner's Schedule Options.
pub fn converted_settings(saved: &ScheduleSettings) -> ScheduleSettings {
    ScheduleSettings {
        calculation_rules: Some(sam_engine::compat::RULES.into()),
        origin: CONVERTED_ORIGIN.into(),
..saved.clone()
    }
}

/// The options that change, in the dialog's words and values.
pub fn option_changes(before: &ScheduleSettings, after: &ScheduleSettings) -> Result<Vec<CompatConversionOption>> {
    let (old, new) = (values(before)?, values(after)?);
    let mut out = vec![];
    if before.calculation_rules != after.calculation_rules {
        out.push(CompatConversionOption {
            option: "Scheduling rules".into(),
            before: "SAM's built-in rules".into(),
            after: "Source rules".into(),
        });
    }
    if before.origin != after.origin {
        out.push(CompatConversionOption {
            option: "Scheduling provenance".into(),
            before: before.origin.clone(),
            after: after.origin.clone(),
        });
    }
    if before.default_project != after.default_project {
        out.push(CompatConversionOption {
            option: "Default project".into(),
            before: before.default_project.clone(),
            after: after.default_project.clone(),
        });
    }
    for (field, label) in crate::schedule_options::LABELS {
        let (b, a) = (old.get(field).cloned().unwrap_or(Value::Null), new.get(field).cloned().unwrap_or(Value::Null));
        if a != b {
            out.push(CompatConversionOption { option: label.into(), before: value_words(field, &b), after: value_words(field, &a) });
        }
    }
    Ok(out)
}

/// The result values SAM saves under its own `sam_*` names that a planner reads as results, so the
/// conversion review lists their changes like any other value: the Longest Path flag, why it was
/// not calculated, and the driving predecessors behind the Gantt's driving lines (fix-05 review N7,
pub const REVIEWED_SAM_FIELDS: [&str; 3] = [
    "sam_longest_path_v1",
    "sam_longest_path_reason_v1",
    sam_engine::compat::driving_flag::DRIVING_PREDS_KEY,
];

/// Whether the conversion review lists a calculated value. Every other `sam_*` field is SAM's own
/// bookkeeping (resource and cost payloads, late windows, Check Schedule's driving endpoints, the
/// schedule compatibility note, the qualification probe) and stays out, as before the E2 rewrite.
pub fn reviewed_value(key: &str) -> bool {
    !key.starts_with("sam_") || REVIEWED_SAM_FIELDS.contains(&key)
}

/// Every calculated value the rules give differently from the saved result (`reviewed_value`):
/// the fields and SAM's Longest Path and driving results; SAM's own bookkeeping is left out
///.
pub fn date_changes(before: Option<&CalculatedSchedule>, after: Option<&CalculatedSchedule>) -> Vec<CompatConversionDate> {
    let rows = |calc: Option<&CalculatedSchedule>| -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> {
        calc.into_iter().flat_map(|calc| &calc.activities).map(|a| {
            (a.key.activity.clone(), a.values.iter().filter(|(k, _)| reviewed_value(k)).map(|(k, v)| (k.clone(), v.clone())).collect())
        }).collect()
    };
    let (old, new) = (rows(before), rows(after));
    let empty = Default::default();
    let mut out = vec![];
    for id in old.keys().chain(new.keys().filter(|id| !old.contains_key(*id))) {
        let (b, a) = (old.get(id).unwrap_or(&empty), new.get(id).unwrap_or(&empty));
        for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
            if a.get(key) != b.get(key) {
                out.push(CompatConversionDate {
                    activity: id.clone(),
                    field: key.clone(),
                    before: b.get(key).cloned().unwrap_or_else(|| "(none)".into()),
                    after: a.get(key).cloned().unwrap_or_else(|| "(none)".into()),
                });
            }
        }
    }
    out
}

pub fn report(before: &ProjectState, after: &ProjectState, revision: i64, mut disposition: Vec<String>) -> Result<CompatConversion> {
    let old = before.displayed_calculation();
    if old.is_some() {
        disposition.push("The previous Schedule result remains in the pre-conversion revision.".into());
    }
    if before.accepted_leveling.is_some() {
        disposition.push("The accepted leveling scenario becomes historical. Prepare and review a new scenario to apply leveling on the converted project.".into());
    }
    if !before.summaries.is_empty() {
        disposition.push("Published summaries remain available with their original provenance. Their currentness is checked against the new Schedule result.".into());
    }
    Ok(CompatConversion {
        source_revision: Some(revision),
        options: option_changes(&before.document.settings, &after.document.settings)?,
        dates: date_changes(old, after.calculation.as_ref()),
        disposition,
    })
}

/// All selected heads are pinned. A retained joint leveling scenario adds an
/// atomic dependency even if this build has set the old scenario aside.
pub(crate) fn require_group(state: &ProjectState, selected: &BTreeSet<&str>) -> Result<()> {
    if let Some(group) = accepted_group(state) {
        let missing: Vec<_> = group.request.projects.iter()
.map(|member| member.project_id.as_str()).filter(|id| !selected.contains(id)).collect();
        if !missing.is_empty() {
            return Err(format!("Review this conversion with all members of the accepted leveling scenario. Missing: {}.", missing.join(", ")));
        }
    }
    Ok(())
}

fn accepted_group(state: &ProjectState) -> Option<&sam_domain::leveling::GroupLevelingProposal> {
    state.accepted_leveling.as_ref()?.proposal.open_group.as_deref()
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub projects: Vec<ExpectedProject>,
}

impl Request {
    pub fn ordered(&self) -> Result<Vec<ExpectedProject>> {
        let mut members = self.projects.clone();
        members.sort_by(|a, b| a.id.cmp(&b.id));
        if members.is_empty()
            || members.iter().any(|member| member.revision < 1 || member.id.is_empty())
            || members.windows(2).any(|pair| pair[0].id == pair[1].id)
        {
            return Err("Supply distinct project IDs and their saved revisions to review conversion.".into());
        }
        Ok(members)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ProjectReview {
    pub id: String,
    pub revision: i64,
    pub report: CompatConversion,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Preview {
    pub preview_sha256: String,
    pub projects: Vec<ProjectReview>,
}

pub type ReviewedMembers = Vec<(ExpectedProject, ProjectState, bool)>;

/// Build the exact group result. A retry uses the already committed result only
/// if every head is still the immediate conversion of the requested revision.
/// The caller must match the original approval and recheck authority at save.
pub fn stage_group(request: &Request, heads: Vec<ProjectRevision>, allow_retry: bool) -> Result<(Preview, ReviewedMembers)> {
    let members = request.ordered()?;
    if heads.len() != members.len() {
        return Err("Conversion requires a saved head for every reviewed project.".into());
    }
    let selected = members.iter().map(|member| member.id.as_str()).collect::<BTreeSet<_>>();
    let repeated = allow_retry && heads.iter().zip(&members).all(|(head, expected)| {
        crate::uses_compat_rules(&head.state.document)
            && expected.revision.checked_add(1) == Some(head.revision)
            && head.state.compat_conversion_v2.as_ref().and_then(|report| report.source_revision) == Some(expected.revision)
    });
    let companions: BTreeSet<String> = heads.iter().filter(|head| is_legacy(&head.state.document))
.filter_map(|head| accepted_group(&head.state))
.flat_map(|group| group.request.projects.iter().map(|member| member.project_id.clone()))
.collect();
    let mut reviewed = Vec::with_capacity(members.len());
    let mut projects = Vec::with_capacity(members.len());
    for (head, expected) in heads.into_iter().zip(&members) {
        if head.state.document.input.project.id != expected.id || (!repeated && head.revision != expected.revision) {
            return Err(format!("{} changed since the conversion request. Review its current revision again.", expected.id));
        }
        let revision = head.revision;
        let state = if repeated {
            head.state
        } else if is_legacy(&head.state.document) {
            let mut session = Session::from_persisted_state(head.state, revision)?;
            session.convert_to_compat_rules_with_group(&selected)?;
            session.state().clone()
        } else if companions.contains(&expected.id) && crate::uses_compat_rules(&head.state.document) {
            // A member of a legacy member's accepted scenario is reviewed
            // with the group; the shared scenario can no longer be current.
            require_group(&head.state, &selected)?;
            let session = Session::from_persisted_state(head.state.clone(), revision)?;
            let mut next = session.state().clone();
            next.accepted_leveling = None;
            next.compat_conversion_v2 = Some(report(&head.state, &next, revision, vec![
                "This member already uses the source rules. Review its leveling scenario with the converted group.".into(),
            ])?);
            next
        } else {
            return Err(format!("{} does not require a legacy conversion.", expected.id));
        };
        let report = state.compat_conversion_v2.clone().ok_or("Conversion produced no review record.")?;
        projects.push(ProjectReview { id: expected.id.clone(), revision: expected.revision, report });
        reviewed.push((ExpectedProject { id: expected.id.clone(), revision }, state, !repeated));
    }
    let identity = crate::lan::preview_identity(members.iter().zip(&reviewed)
.map(|(expected, (_, state, _))| (expected.revision, state)))?;
    let preview_sha256 = sam_domain::sha256(&json(&("rules_adoption_v2", &members, identity))?);
    Ok((Preview { preview_sha256, projects }, reviewed))
}

#[cfg(feature = "local-store")]
fn workspace_stage(store: &sam_storage::Workspace, request: &Request, retry: bool) -> Result<(Preview, ReviewedMembers)> {
    let members = request.ordered()?;
    let ids: Vec<_> = members.iter().map(|member| member.id.as_str()).collect();
    let heads = store.load_project_group(&ids)?.into_iter().map(|record| ProjectRevision {
        revision: record.revision,
        state: record.state,
    }).collect();
    let (mut preview, reviewed) = stage_group(request, heads, retry)?;
    let destination = store.path().canonicalize().map_err(crate::error)?;
    preview.preview_sha256 = sam_domain::sha256(&json(&("sqlite", destination, &preview.preview_sha256))?);
    Ok((preview, reviewed))
}

#[cfg(feature = "local-store")]
pub fn preview_workspace(store: &sam_storage::Workspace, request: &Request) -> Result<Preview> {
    workspace_stage(store, request, false).map(|(preview, _)| preview)
}

#[cfg(feature = "local-store")]
pub fn commit_workspace(store: &mut sam_storage::Workspace, request: &Request, approved: &str) -> Result<Vec<crate::project_group::SavedProject>> {
    let (preview, reviewed) = workspace_stage(store, request, true)?;
    if preview.preview_sha256 != approved {
        return Err("Conversion Preview mismatch. Preview the conversion again.".into());
    }
    let revisions = store.save_project_group(reviewed.iter().map(|(member, state, changed)| (member.revision, state, *changed)))?;
    Ok(reviewed.into_iter().zip(revisions).map(|((member, state, _), revision)| {
        crate::project_group::SavedProject {
            id: member.id,
            revision,
            data_date: state.document.input.project.data_date,
        }
    }).collect())
}
