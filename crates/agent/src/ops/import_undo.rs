//! Area Exchange: Undo Last Import (r23-import, B7). `imports.last` reads the most recent import into the workspace
//! (the file, the time, each project added or replaced and the automatic backup written before it);
//! `imports.undo_last.preview` and `imports.undo_last.commit` take it back as the app's File > Undo Last Import does:
//! a project the import added is removed, a replaced project's earlier revision comes back as a new revision, and it is
//! refused, in plain words, once anything has changed a project since. Local workspaces only.
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect, Read, ReadRun};
use crate::review::{Line, ReviewedTarget, Staged, TargetAsk};
use crate::schema::object;
use crate::target::{Opened, Targets};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(builder: &mut Builder) {
    builder.read(Read {
        name: "imports.last",
        area: Area::Exchange,
        targets: Targets::Local,
        summary: "The most recent import into the workspace that Undo Last Import can still take back: its file, time, each project added or replaced and the automatic backup written before it. Empty when there is none.",
        schema: || object(json!({}), &[]),
        example: || json!({}),
        run: ReadRun::Target(last_import),
    });
    builder.reviewed_target(&UNDO_LAST_IMPORT);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoFields {}

fn last_import(opened: &Opened, request: &Value) -> Result<Value, AgentError> {
    let _: NoFields = parse(request)?;
    let Opened::Local { store, .. } = opened else {
        return Err(AgentError::new(Code::NotSupported, "Undo Last Import works on a local workspace."));
    };
    let last = sam_commands::import_safety::last_import(store).map_err(AgentError::from_command)?;
    Ok(json!({"last_import": util::to_json(&last)?}))
}

pub(crate) static UNDO_LAST_IMPORT: ReviewedTarget = ReviewedTarget {
    name: "imports.undo_last",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Take back the most recent import into the workspace: projects it added are removed and projects it replaced go back to their revision from before it, as a new revision. Refused when anything changed a project since the import.",
    schema: || object(json!({}), &[]),
    example: || json!({}),
    stage: stage,
};

fn stage(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let _: NoFields = parse(ask.request)?;
    let store = ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, "Undo Last Import works on a local workspace."))?;
    let preview = sam_commands::import_safety::preview_undo(store).map_err(|e| AgentError::new(Code::NotFound, e))?;
    if let Some(reason) = &preview.refusal {
        return Err(AgentError::new(Code::InvalidEdit, reason.clone()));
    }
    let lines = preview
.rows
.iter()
.map(|row| Line { subject: format!("{} ({})", row.name, row.project_id), field: row.action.to_owned(), before: String::new(), after: row.note.clone() })
.collect();
    Ok(Staged::target(
        preview.preview_sha256.clone(),
        lines,
        vec!["Responsible-manager elements the import added stay. The workspace is backed up again just before the undo.".into()],
        json!({"source": preview.source, "imported_at": preview.time_text, "backup_before_the_import": preview.backup}),
        commit,
))
}

fn commit(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let mut store = ask.opened.writable_store()?;
    let receipt = sam_commands::import_safety::commit_undo(&mut store, identity).map_err(AgentError::from_command)?;
    Ok(util::to_json(&receipt)?)
}
