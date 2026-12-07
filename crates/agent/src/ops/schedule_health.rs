//! Schedule Health (area Scheduling): the 14 standard schedule checks with their items, fixes and review items. The reads
//! return the same JSON as `sam-scheduler health`. Marking an item deliberate (and taking the mark back) writes only the
//! marks file beside the local workspace, never the project, so it goes through the reviewed Preview then Commit as a
//! file effect: the Preview lists the exact mark, the Commit writes it.
use super::util::parse;
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Ask, Line, Reviewed, Staged};
use crate::schema::{integer, object, open_object, string};
use crate::target::{Opened, Project, Targets};
use sam_commands::schedule_health::{self, report::MarkSubject};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunRequest {
    #[serde(default)]
    settings: Option<sam_domain::check_schedule::Settings>,
}

fn report(project: &Project, settings: Option<sam_domain::check_schedule::Settings>) -> Result<schedule_health::report::Report, AgentError> {
    schedule_health::run_plain(project.session.state(), project.opened.store(), &schedule_health::Request { settings }).map_err(AgentError::from_command)
}

fn to_value<T: serde::Serialize>(value: &T) -> Result<Value, AgentError> {
    serde_json::to_value(value).map_err(|e| AgentError::new(Code::Internal, e.to_string()))
}

fn run(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let request: RunRequest = parse(request)?;
    to_value(&report(project, request.settings)?)
}

fn marks(project: &Project, request: &Value) -> Result<Value, AgentError> {
    let _: Empty = parse(request)?;
    let report = report(project, None)?;
    Ok(json!({"project": project.id, "marks": to_value(&report.deliberate)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkRequest {
    check: u32,
    #[serde(default)]
    activity: Option<String>,
    #[serde(default)]
    predecessor: Option<String>,
    #[serde(default)]
    successor: Option<String>,
    #[serde(default, rename = "type")]
    relationship_type: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

fn subject(r: &MarkRequest) -> Result<MarkSubject, AgentError> {
    match (&r.activity, &r.predecessor, &r.successor, &r.relationship_type) {
        (Some(activity), None, None, None) => Ok(MarkSubject::Activity { activity: activity.clone() }),
        (None, Some(p), Some(s), Some(t)) => {
            Ok(MarkSubject::Relationship { predecessor: p.clone(), successor: s.clone(), relationship_type: t.to_ascii_uppercase() })
        }
        _ => Err(AgentError::invalid("Name the item: activity (an Activity ID), or predecessor, successor and type for a relationship.")),
    }
}

fn subject_text(s: &MarkSubject) -> String {
    match s {
        MarkSubject::Activity { activity } => activity.clone(),
        MarkSubject::Relationship { predecessor, successor, relationship_type } => format!("{predecessor} to {successor} ({relationship_type})"),
    }
}

fn workspace_file(ask: &Ask<'_>) -> Result<std::path::PathBuf, AgentError> {
    match &ask.project.opened {
        Opened::Local { path, .. } => Ok(path.clone()),
        Opened::Shared { .. } => Err(AgentError::new(Code::NotSupported, "Deliberate marks are kept beside a local workspace file; name a workspace.")),
    }
}

fn stage(ask: &Ask<'_>, mark: bool) -> Result<Staged, AgentError> {
    let r: MarkRequest = parse(ask.request)?;
    let subject = subject(&r)?;
    let workspace = workspace_file(ask)?;
    let health = report(ask.project, None)?;
    let existing = health.deliberate.iter().find(|d| d.mark.check == r.check && d.mark.subject == subject);
    let (before, after) = if mark {
        let reason = r
.reason
.as_deref()
.map(str::trim)
.filter(|s| !s.is_empty())
.ok_or_else(|| AgentError::invalid("Give the reason it is deliberate (reason)."))?;
        schedule_health::require_failing(&health, r.check, &subject).map_err(AgentError::from_command)?;
        (existing.map_or("Not marked".to_owned(), |d| d.mark.reason.clone()), reason.to_owned())
    } else {
        let d = existing.ok_or_else(|| AgentError::invalid("That item has no deliberate mark to remove."))?;
        (d.mark.reason.clone(), "Not marked".to_owned())
    };
    let name = if mark { "mark" } else { "unmark" };
    let identity = sam_domain::sha256(
        format!("schedule_health.{name}\n{}\n{}\n{}\n{}\n{}", ask.project.id, ask.expected_revision, r.check, subject_text(&subject), after).as_bytes(),
);
    let check_name = health.checks.get((r.check as usize).saturating_sub(1)).map_or("", |c| c.name.as_str());
    let lines = vec![Line {
        subject: format!("Check {} {check_name}: {}", r.check, subject_text(&subject)),
        field: "Deliberate mark".into(),
        before,
        after,
    }];
    let run: crate::review::RunFn = if mark { write_mark } else { write_unmark };
    let details = json!({"marks_file": schedule_health::marks::path_for(&workspace, &ask.project.id).display().to_string()});
    Ok(Staged::file(identity, lines, vec![], details, run))
}

fn write_mark(ask: &Ask<'_>, _identity: &str) -> Result<Value, AgentError> {
    let r: MarkRequest = parse(ask.request)?;
    let subject = subject(&r)?;
    let reason = r.reason.clone().unwrap_or_default();
    let mark = schedule_health::mark_item_in(ask.project.session.state(), &workspace_file(ask)?, r.check, subject, &reason).map_err(AgentError::from_command)?;
    to_value(&mark)
}

fn write_unmark(ask: &Ask<'_>, _identity: &str) -> Result<Value, AgentError> {
    let r: MarkRequest = parse(ask.request)?;
    let subject = subject(&r)?;
    let removed = schedule_health::marks::remove(&workspace_file(ask)?, &ask.project.id, r.check, &subject).map_err(AgentError::from_command)?;
    Ok(json!({"removed": removed}))
}

fn item_schema() -> Value {
    object(
        json!({
            "check": integer("The check number, 1 to 11 or 14."),
            "activity": string("The Activity ID, for a check that lists activities."),
            "predecessor": string("The predecessor's Activity ID, for checks 2, 3 and 4 (relationships)."),
            "successor": string("The successor's Activity ID."),
            "type": string("The relationship type: FS, SS, FF or SF."),
            "reason": string("Why it is deliberate (required to mark; the reviewer reads it)."),
        }),
        &["check"],
)
}

pub(crate) static MARK: Reviewed = Reviewed {
    name: "schedule_health.mark",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Mark an item that Schedule Health lists as failing as deliberate, with the reason, reviewed. Writes only the marks file beside the workspace, never the project; the item is still counted and every output shows it as deliberate.",
    schema: item_schema,
    example: || json!({"check": 5, "activity": "A0005", "reason": "The contract fixes the commencement date."}),
    stage: |ask| stage(ask, true),
};

pub(crate) static UNMARK: Reviewed = Reviewed {
    name: "schedule_health.unmark",
    area: Area::Scheduling,
    targets: Targets::Local,
    effect: Effect::File,
    summary: "Take a deliberate mark back (Schedule Health's Remove Mark), reviewed. Writes only the marks file beside the workspace.",
    schema: item_schema,
    example: || json!({"check": 5, "activity": "A0005"}),
    stage: |ask| stage(ask, false),
};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "schedule_health.run",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "Schedule Health: the 14 standard schedule checks with pass or fail against their targets, the activities or relationships behind each failure, how to fix it, the critical path test, the critical path length index, review items and the planner's deliberate marks. Reads only; the same JSON as `sam-scheduler health`.",
        schema: || object(json!({"settings": open_object(json!({}), &[], "Check Schedule settings to use; left out, the project's saved ones.")}), &[]),
        example: || json!({}),
        run: ReadRun::Project(run),
    });
    builder.read(Read {
        name: "schedule_health.marks",
        area: Area::Scheduling,
        targets: Targets::Both,
        summary: "The project's deliberate marks with whether each marked item still fails (reads only; a shared server has none).",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Project(marks),
    });
    builder.reviewed(&MARK);
    builder.reviewed(&UNMARK);
}
