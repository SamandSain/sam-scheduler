//! Preview, then Commit: the one protocol every agent write goes through.
//!
//! A reviewed operation only stages: given the opened project and its request, it returns what would change
//! (`Staged`), built on the reviewed command layer (`Session::review_agent_commands`, `preview_schedule`, a family's
//! own `stage`, or the shared server's Preview). The core turns that into the Preview: the exact change lines and a
//! fingerprint. A Commit carries the fingerprint and the exact lines back; the core opens the project again, stages
//! the same request again, and refuses unless the revision, the fingerprint and every line still match. Only then
//! does it save, through the same revision-checked, lock-checked workspace save as every other route (or send the
//! server's own Commit, which checks everything again). An operation never saves by itself.
use crate::context::Context;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Effect};
use crate::target::{self, Opened, Project, Targets};
use sam_commands::{Command, ReviewPreview, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A Preview shows at most this many lines. A longer Preview gives `lines_sha256`, and its Commit may send that
/// digest instead of every line.
pub const MAX_SHOWN_LINES: usize = 1000;

const FINGERPRINT_VERSION: &str = "sam.agent.preview.v1";

/// One exact changed value, as the Preview lists it and the Commit sends it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub subject: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

impl From<&sam_commands::ReviewLine> for Line {
    fn from(line: &sam_commands::ReviewLine) -> Self {
        Self { subject: line.subject.clone(), field: line.field.clone(), before: line.before.clone(), after: line.after.clone() }
    }
}

/// What one reviewed operation is asked: the opened project, the operation's own request fields, and the revision
/// the agent read the project at (already checked against the project).
pub struct Ask<'a> {
    pub context: &'a Context,
    pub project: &'a Project,
    pub request: &'a Value,
    pub expected_revision: i64,
}

/// An operation's own commit step, run only after the core's checks pass: writes the reviewed file, or sends the
/// shared server's Commit with the server's Preview identity. It gets the identity the fresh stage produced.
pub type RunFn = fn(&Ask<'_>, &str) -> Result<Value, AgentError>;

/// What a project-less reviewed operation is asked: the opened target (a workspace, read-only at
/// Preview and writable at Commit, or the shared server) and the operation's own request fields. No project exists
/// yet, so there is no expected revision: the operation's identity binds what its change depends on (the file's
/// bytes, the projects an import would replace).
pub struct TargetAsk<'a> {
    pub context: &'a Context,
    pub opened: &'a Opened,
    pub request: &'a Value,
}

/// A project-less operation's own commit step (for example saving the imported projects with the approval check the
/// command line's import uses), run only after the core's checks pass, with the identity the fresh stage produced.
pub type TargetRunFn = fn(&TargetAsk<'_>, &str) -> Result<Value, AgentError>;

/// How the core commits what was staged.
pub enum Commit {
    /// Apply exactly this Review to the open project (one Undo step), then save it with the revision check.
    Apply(ReviewPreview),
    /// Save this staged copy of the project, as staged, with the revision check.
    Save(Session),
    /// The operation's own step (a reviewed file, or the shared server's Commit).
    Run(RunFn),
    /// A project-less operation's own step (a `ReviewedTarget`).
    RunTarget(TargetRunFn),
}

/// What a reviewed operation's stage produced.
pub struct Staged {
    /// The underlying identity of the proposal (the Review's, the family's, the server's Preview or the export's).
    pub identity: String,
    pub lines: Vec<Line>,
    pub warnings: Vec<String>,
    pub clears_calculation: bool,
    /// True when a Preview that changes nothing is still a Preview (a Schedule that reproduces the saved results,
    /// as the desktop allows); otherwise an empty Preview of a project change is refused as no_change.
    pub always_reviewable: bool,
    /// What else the Preview shows (counts, the export report); not part of the fingerprint.
    pub details: Value,
    pub commit: Commit,
}

impl Staged {
    /// A Review from the reviewed command layer (`review_agent_commands`, `preview_schedule`, `route_for_review`).
    pub fn review(preview: ReviewPreview, details: Value) -> Result<Self, AgentError> {
        Ok(Self {
            identity: preview.preview_sha256().map_err(AgentError::from_command)?,
            lines: preview.lines().iter().map(Line::from).collect(),
            warnings: preview.progress_warnings().to_vec(),
            clears_calculation: preview.clears_calculation(),
            always_reviewable: false,
            details,
            commit: Commit::Apply(preview),
        })
    }

    /// r19: results kept beside the project document (a captured baseline, a summarization) change the saved state without changing a
    /// document field, so the document comparison lists nothing; a staged state that differs from the base is then one line, not "no change".
    fn lines_or_saved_results(base: &Session, staged: &Session, lines: Vec<Line>) -> Vec<Line> {
        if !lines.is_empty() {
            return lines;
        }
        let (before, after) = (serde_json::to_vec(base.state()), serde_json::to_vec(staged.state()));
        match (before, after) {
            (Ok(before), Ok(after)) if before != after => {
                vec![Line { subject: "Project".into(), field: "Saved results".into(), before: "As saved".into(), after: "Updated by this change".into() }]
            }
            _ => lines,
        }
    }

    /// A staged copy of the project from a family's own `stage` (as the CLI's preview-X / commit-X routes use):
    /// the lines are the exact before and after values of the copy against the project as stored.
    pub fn copy(base: &Session, staged: Session, commands: Vec<Command>, details: Value) -> Result<Self, AgentError> {
        let review = base.review_server_preview_with_progress_warning(&staged, commands, true).map_err(AgentError::from_command)?;
        let identity = sam_commands::lan::preview_identity([(staged.revision(), staged.state())]).map_err(AgentError::from_command)?;
        let lines = Self::lines_or_saved_results(base, &staged, review.lines().iter().map(Line::from).collect());
        Ok(Self {
            identity,
            lines,
            warnings: review.progress_warnings().to_vec(),
            clears_calculation: review.clears_calculation(),
            always_reviewable: false,
            details,
            commit: Commit::Save(staged),
        })
    }

    /// The shared server's Preview: `staged` is the state it returned and `server_identity` its preview_sha256;
    /// the lines are worded exactly as the shared desktop words them. `run` sends the server's Commit.
    pub fn server(base: &Session, staged: &Session, commands: Vec<Command>, server_identity: String, run: RunFn, details: Value) -> Result<Self, AgentError> {
        let review = base.review_server_preview_with_progress_warning(staged, commands, true).map_err(AgentError::from_command)?;
        let lines = Self::lines_or_saved_results(base, staged, review.lines().iter().map(Line::from).collect());
        Ok(Self {
            identity: server_identity,
            lines,
            warnings: review.progress_warnings().to_vec(),
            clears_calculation: review.clears_calculation(),
            always_reviewable: false,
            details,
            commit: Commit::Run(run),
        })
    }

    /// A reviewed file (an export): `identity` is the export's own approval and `run` writes exactly that file.
    pub fn file(identity: String, lines: Vec<Line>, warnings: Vec<String>, details: Value, run: RunFn) -> Self {
        Self { identity, lines, warnings, clears_calculation: false, always_reviewable: true, details, commit: Commit::Run(run) }
    }

    /// A project-less change (a `ReviewedTarget`, for example an import that creates projects): `identity` binds
    /// everything the change depends on, `lines` list what it creates or replaces, and `run` makes the change.
    pub fn target(identity: String, lines: Vec<Line>, warnings: Vec<String>, details: Value, run: TargetRunFn) -> Self {
        Self { identity, lines, warnings, clears_calculation: false, always_reviewable: false, details, commit: Commit::RunTarget(run) }
    }
}

pub type StageFn = fn(&Ask<'_>) -> Result<Staged, AgentError>;
pub type TargetStageFn = fn(&TargetAsk<'_>) -> Result<Staged, AgentError>;

/// One project-less reviewed operation: it acts on the target itself, not on an existing project, for
/// example an import that creates projects. The registry exposes it as `NAME.preview` and `NAME.commit`; its request
/// carries `workspace` or `server` but no `project` or `expected_revision` (do not use those names, or `workspace`
/// and `server`, for the operation's own fields: the core takes them out).
pub struct ReviewedTarget {
    pub name: &'static str,
    pub area: Area,
    pub targets: Targets,
    pub effect: Effect,
    pub summary: &'static str,
    /// The request's own fields (an object schema); the core adds workspace and server.
    pub schema: fn() -> Value,
    pub example: fn() -> Value,
    pub stage: TargetStageFn,
}

/// One reviewed operation. The registry exposes it as `NAME.preview` and `NAME.commit`.
pub struct Reviewed {
    /// The base name, for example `schedule`; the registry adds `.preview` and `.commit`.
    pub name: &'static str,
    pub area: Area,
    pub targets: Targets,
    pub effect: Effect,
    pub summary: &'static str,
    /// The request's own fields (an object schema); the core adds workspace, server, project and expected_revision.
    pub schema: fn() -> Value,
    /// An example of the request's own fields.
    pub example: fn() -> Value,
    pub stage: StageFn,
}

fn lines_digest(lines: &[Line]) -> Result<String, AgentError> {
    let bytes = serde_json::to_vec(lines).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
    Ok(sam_domain::sha256(&bytes))
}

fn bind(op: &str, target_key: &str, project: &str, revision: i64, identity: &str, lines_sha256: &str) -> Result<String, AgentError> {
    let bound = json!([FINGERPRINT_VERSION, op, target_key, project, revision, identity, lines_sha256]);
    let bytes = serde_json::to_vec(&bound).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?;
    Ok(sam_domain::sha256(&bytes))
}

fn fingerprint(op: &str, project: &Project, staged: &Staged, lines_sha256: &str) -> Result<String, AgentError> {
    bind(op, &project.opened.key(), &project.id, project.revision(), &staged.identity, lines_sha256)
}

/// A project-less change is bound to its target and its own identity (no project, revision 0).
fn target_fingerprint(op: &str, opened: &Opened, staged: &Staged, lines_sha256: &str) -> Result<String, AgentError> {
    bind(op, &opened.key(), "", 0, &staged.identity, lines_sha256)
}

/// The Commit's lines against a fresh stage: the exact list, or for a Preview longer than it showed, its digest.
fn check_lines(given: Option<&Vec<Line>>, digest: Option<&String>, fresh: &[Line], fresh_sha256: &str) -> Result<(), AgentError> {
    match (given, digest) {
        (Some(given), _) => {
            if given.as_slice() != fresh {
                let at = given.iter().zip(fresh).position(|(a, b)| a != b).unwrap_or(given.len().min(fresh.len()));
                return Err(AgentError::new(Code::PreviewMismatch, format!(
                    "The change lines differ from a fresh Preview of the same request (from line {}; {} sent, {} now). Nothing was written; Preview again.",
                    at + 1, given.len(), fresh.len(),
)));
            }
            Ok(())
        }
        (None, Some(digest)) => {
            if fresh.len() <= MAX_SHOWN_LINES {
                return Err(AgentError::invalid("This Preview showed every line: send them (lines), exactly and in order."));
            }
            if digest != fresh_sha256 {
                return Err(AgentError::new(Code::PreviewMismatch, "The change lines differ from a fresh Preview (lines_sha256). Nothing was written; Preview again."));
            }
            Ok(())
        }
        (None, None) => Err(AgentError::invalid("Send the Preview's lines (or, for a long Preview, its lines_sha256).")),
    }
}

/// The Preview's request a Commit names: sent with it, or remembered by this context under the fingerprint.
fn commit_request(op: &str, context: &Context, sent: Option<Value>, fingerprint: &str, preview_schema: &Value) -> Result<Value, AgentError> {
    let request = match sent {
        Some(request) => request,
        None => match context.recall_preview(fingerprint) {
            Some((remembered, request)) if remembered == op => request,
            _ => return Err(AgentError::invalid("Send the Preview's request with the Commit (request), with its fingerprint and lines.")),
        },
    };
    crate::schema::validate(preview_schema, &request).map_err(AgentError::invalid)?;
    if let Some(name) = crate::schema::find_secret(&request) {
        return Err(AgentError::invalid(format!("{name}: passwords and tokens never go in a request.")));
    }
    Ok(request)
}

/// The JSON of a Preview, the same shape for project and project-less changes.
fn shown(op: &str, target: Value, project: Option<(&str, i64)>, fingerprint: &str, lines_sha256: &str, staged: &Staged, effect: Effect, warnings: Vec<String>) -> Value {
    let shown = &staged.lines[..staged.lines.len().min(MAX_SHOWN_LINES)];
    let mut preview = json!({
        "op": op,
        "commit_op": format!("{op}.commit"),
        "target": target,
        "fingerprint": fingerprint,
        // The one name the guides use for the code; `fingerprint` stays for scripts.
        "approval_code": fingerprint,
        "line_count": staged.lines.len(),
        "lines_sha256": lines_sha256,
        "lines_complete": staged.lines.len() <= MAX_SHOWN_LINES,
        "lines": shown,
        "warnings": warnings,
        "clears_calculation": staged.clears_calculation,
        "effect": effect,
        "details": staged.details,
    });
    if let Some((id, revision)) = project {
        preview["project"] = id.into();
        preview["revision"] = revision.into();
    }
    preview
}

fn stage(spec: &Reviewed, context: &Context, project: &Project, rest: &Value, expected_revision: i64) -> Result<Staged, AgentError> {
    let ask = Ask { context, project, request: rest, expected_revision };
    let staged = (spec.stage)(&ask)?;
    if staged.lines.is_empty() && !staged.clears_calculation && !staged.always_reviewable {
        return Err(AgentError::new(Code::NoChange, "The change makes no difference to the project."));
    }
    Ok(staged)
}

/// `NAME.preview`: stage the change and show it. Writes nothing.
pub(crate) fn preview(spec: &Reviewed, context: &Context, request: &Value) -> Result<Value, AgentError> {
    let (common, rest) = target::split(request)?;
    let project = target::open_project(context, &common, spec.targets, false)?;
    let expected = target::check_revision(&project, common.expected_revision)?;
    let staged = stage(spec, context, &project, &rest, expected)?;
    let lines_sha256 = lines_digest(&staged.lines)?;
    let fingerprint = fingerprint(spec.name, &project, &staged, &lines_sha256)?;
    context.remember_preview(&fingerprint, spec.name, request);
    let mut warnings = staged.warnings.clone();
    warnings.extend(project.session.notices().iter().cloned());
    if spec.effect == Effect::Project
        && project.opened.store().is_some_and(|store| store.require_local_project_writable(&project.id).is_err())
    {
        warnings.push("Someone else holds this project (exclusive access or a check-out); its Commit will be refused until it is released.".into());
    }
    Ok(shown(spec.name, project.opened.describe(), Some((project.id.as_str(), project.revision())), &fingerprint, &lines_sha256, &staged, spec.effect, warnings))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitBody {
    #[serde(default)]
    request: Option<Value>,
    fingerprint: String,
    #[serde(default)]
    lines: Option<Vec<Line>>,
    #[serde(default)]
    lines_sha256: Option<String>,
}

/// The schema of `NAME.commit`: the Preview's fingerprint, its exact lines (or for a long Preview their digest),
/// and the Preview's request (which a long-running context may remember instead).
pub(crate) fn commit_schema(preview_schema: &Value) -> Value {
    use crate::schema::*;
    object(json!({
        "fingerprint": string("The Preview's fingerprint."),
        "lines": array(object(json!({
            "subject": {"type": "string"}, "field": {"type": "string"},
            "before": {"type": "string"}, "after": {"type": "string"},
        }), &["subject", "field", "before", "after"]), "The Preview's lines, exactly and in order."),
        "lines_sha256": string("Only for a Preview with more lines than it showed (lines_complete false): its lines_sha256."),
        "request": preview_schema.clone(),
    }), &["fingerprint"])
}

fn commit_body(context: &Context, body: Value) -> Result<CommitBody, AgentError> {
    let body: CommitBody = serde_json::from_value(body).map_err(|e| AgentError::invalid(format!("Commit request: {e}")))?;
    if context.read_only() {
        return Err(AgentError::new(Code::ReadOnly, "This agent was given read-only access: it may Preview, but not Commit."));
    }
    Ok(body)
}

/// `NAME.commit`: stage the same request again on the project as stored now, and save only if the revision, the
/// fingerprint and the lines all still match the Preview.
pub(crate) fn commit(spec: &Reviewed, preview_schema: &Value, context: &Context, body: Value) -> Result<Value, AgentError> {
    let body = commit_body(context, body)?;
    let request = commit_request(spec.name, context, body.request.clone(), &body.fingerprint, preview_schema)?;
    let (common, rest) = target::split(&request)?;
    let mut project = target::open_project(context, &common, spec.targets, true)?;
    let expected = target::check_revision(&project, common.expected_revision)?;
    if spec.effect == Effect::Project {
        if let Some(store) = project.opened.store() {
            store.require_local_project_writable(&project.id)
.map_err(|e| AgentError::new(Code::ProjectLocked, e).with_project(project.id.clone()))?;
        }
    }
    let staged = stage(spec, context, &project, &rest, expected)?;
    let lines_sha256 = lines_digest(&staged.lines)?;
    check_lines(body.lines.as_ref(), body.lines_sha256.as_ref(), &staged.lines, &lines_sha256)?;
    let fresh = fingerprint(spec.name, &project, &staged, &lines_sha256)?;
    if fresh != body.fingerprint {
        return Err(AgentError::new(Code::PreviewMismatch, "The project or the change differs from the Preview (fingerprint). Nothing was written; Preview again."));
    }
    let Staged { identity, lines, commit, .. } = staged;
    let result = match commit {
        Commit::Apply(preview) => {
            let Project { opened, session, id } = &mut project;
            let Opened::Local { store, .. } = opened else {
                return Err(AgentError::new(Code::Internal, "A local Review cannot commit to the shared server."));
            };
            session.apply_review_preview(preview).map_err(AgentError::from_command)?;
            let revision = session.save(store).map_err(|e| AgentError::from_storage(e).with_project(id.clone()))?;
            json!({"saved_revision": revision})
        }
        Commit::Save(staged) => {
            let Project { opened, id, .. } = &mut project;
            let Opened::Local { store, .. } = opened else {
                return Err(AgentError::new(Code::Internal, "A staged copy cannot commit to the shared server."));
            };
            let saved = store.save_project_group([(staged.revision(), staged.state(), staged.dirty())])
.map_err(|e| AgentError::from_storage(e).with_project(id.clone()))?;
            json!({"saved_revision": saved.first().copied().unwrap_or(staged.revision())})
        }
        Commit::Run(run) => {
            let ask = Ask { context, project: &project, request: &rest, expected_revision: expected };
            run(&ask, &identity)?
        }
        Commit::RunTarget(_) => {
            return Err(AgentError::new(Code::Internal, "A project-less step cannot commit a project change; register it with reviewed_target."));
        }
    };
    context.forget_preview(&body.fingerprint);
    Ok(json!({
        "op": spec.name,
        "target": project.opened.describe(),
        "project": project.id,
        "base_revision": expected,
        "line_count": lines.len(),
        "effect": spec.effect,
        "result": result,
    }))
}

fn stage_target(spec: &ReviewedTarget, context: &Context, opened: &Opened, rest: &Value) -> Result<Staged, AgentError> {
    let ask = TargetAsk { context, opened, request: rest };
    let staged = (spec.stage)(&ask)?;
    if !matches!(staged.commit, Commit::RunTarget(_)) {
        return Err(AgentError::new(Code::Internal, format!("{}: a project-less change stages with Staged::target.", spec.name)));
    }
    if staged.lines.is_empty() && !staged.always_reviewable {
        return Err(AgentError::new(Code::NoChange, "The change makes no difference."));
    }
    Ok(staged)
}

/// `NAME.preview` of a project-less change: open the target read-only, stage the change, show it.
/// Writes nothing.
pub(crate) fn preview_target(spec: &ReviewedTarget, context: &Context, request: &Value) -> Result<Value, AgentError> {
    let (common, rest) = target::split(request)?;
    let opened = target::open_target(context, &common, spec.targets, false)?;
    let staged = stage_target(spec, context, &opened, &rest)?;
    let lines_sha256 = lines_digest(&staged.lines)?;
    let fingerprint = target_fingerprint(spec.name, &opened, &staged, &lines_sha256)?;
    context.remember_preview(&fingerprint, spec.name, request);
    Ok(shown(spec.name, opened.describe(), None, &fingerprint, &lines_sha256, &staged, spec.effect, staged.warnings.clone()))
}

/// `NAME.commit` of a project-less change: open the target writable, stage the same request again, and run the
/// operation's own step only if the lines and the fingerprint still match the Preview. The step saves with its
/// own approval check (as the command line's import does), so a changed file or workspace is refused there too.
pub(crate) fn commit_target(spec: &ReviewedTarget, preview_schema: &Value, context: &Context, body: Value) -> Result<Value, AgentError> {
    let body = commit_body(context, body)?;
    let request = commit_request(spec.name, context, body.request.clone(), &body.fingerprint, preview_schema)?;
    let (common, rest) = target::split(&request)?;
    let opened = target::open_target(context, &common, spec.targets, true)?;
    let staged = stage_target(spec, context, &opened, &rest)?;
    let lines_sha256 = lines_digest(&staged.lines)?;
    check_lines(body.lines.as_ref(), body.lines_sha256.as_ref(), &staged.lines, &lines_sha256)?;
    let fresh = target_fingerprint(spec.name, &opened, &staged, &lines_sha256)?;
    if fresh != body.fingerprint {
        return Err(AgentError::new(Code::PreviewMismatch, "The target or the change differs from the Preview (fingerprint). Nothing was written; Preview again."));
    }
    let Staged { identity, lines, commit, .. } = staged;
    let Commit::RunTarget(run) = commit else {
        return Err(AgentError::new(Code::Internal, "A project-less change stages with Staged::target."));
    };
    let result = run(&TargetAsk { context, opened: &opened, request: &rest }, &identity)?;
    context.forget_preview(&body.fingerprint);
    Ok(json!({
        "op": spec.name,
        "target": opened.describe(),
        "line_count": lines.len(),
        "effect": spec.effect,
        "result": result,
    }))
}

/// The generic `commit`: the Commit of any Preview, named by its operation or remembered by its fingerprint.
pub(crate) fn commit_any(registry: &crate::registry::Registry, context: &Context, body: Value) -> Result<Value, AgentError> {
    let Value::Object(mut fields) = body else {
        return Err(AgentError::invalid("The request is a JSON object."));
    };
    let named = match fields.remove("op") {
        Some(Value::String(op)) => Some(op),
        None | Some(Value::Null) => None,
        Some(_) => return Err(AgentError::invalid("op is a string.")),
    };
    let op = match named {
        Some(op) => op.trim_end_matches(".preview").trim_end_matches(".commit").to_owned(),
        None => {
            let fingerprint = fields.get("fingerprint").and_then(Value::as_str).unwrap_or_default();
            context.recall_preview(fingerprint).map(|(op, _)| op).ok_or_else(|| AgentError::invalid(
                "Name the Preview's operation (op), or Commit in the same session that made the Preview.",
))?
        }
    };
    let commit_op = format!("{op}.commit");
    if registry.get(&commit_op).is_none() {
        return Err(AgentError::new(Code::UnknownOperation, format!("No reviewed operation {op}.")));
    }
    registry.dispatch(context, &commit_op, Value::Object(fields))
}
