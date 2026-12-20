//! Reviewed group Schedule for Level resources during scheduling (LEV-3A-2, SAM's own rule).
//!
//! The resource review gate refuses a Schedule that would recalculate resource-owned values without
//! a Preview. Group leveling during Schedule writes only each member's separate accepted leveling
//! scenario, so the gate is opened for that case through the same two steps the single-project
//! resource route uses: stage the whole group on copies and show the exact values (the ordinary
//! calculated dates that change and each member's accepted scenario), then apply or commit only
//! that approved result. A Preview made against an older state, or whose recomputation differs,
//! refuses and nothing changes. Any other refusal of the gate, and every refusal of group Schedule
//! and group leveling, still applies on this route.
use crate::project_group::{Request, SavedProject, schedule_reviewed};
#[cfg(feature = "local-store")]
use crate::project_group::commit;
use crate::{Result, Session, desktop_review::hash_state, lan::preview_identity};
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
use serde::{Deserialize, Serialize};

/// One exact value a member's staged Schedule changes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct GroupReviewLine {
    pub project: String,
    pub subject: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug)]
struct Pin {
    project: String,
    revision: i64,
    base_hash: String,
    after_hash: String,
}

/// A validated group Schedule tied to the exact state of every member it was made against.
#[derive(Clone, Debug)]
pub struct GroupSchedulePreview {
    source: String,
    data_date: Option<String>,
    pins: Vec<Pin>,
    lines: Vec<GroupReviewLine>,
    identity: String,
}

impl GroupSchedulePreview {
    pub fn lines(&self) -> &[GroupReviewLine] {
        &self.lines
    }
    pub fn projects(&self) -> Vec<&str> {
        self.pins.iter().map(|p| p.project.as_str()).collect()
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    /// The identity a saved-group Commit must present (hash of every staged member state).
    pub fn preview_sha256(&self) -> &str {
        &self.identity
    }
}

/// The desktop's group Schedule: does the group need a Preview first?
#[derive(Debug)]
pub enum GroupRoute {
    /// The ordinary group Schedule accepts this group; nothing to review.
    Direct,
    Review(Box<GroupSchedulePreview>),
}

fn stage_copies(members: &[&Session]) -> Vec<Session> {
    members.iter().map(|s| s.staging_copy()).collect()
}

/// Whether Schedule's group route must be reviewed: the plain route refuses for want of review.
/// Any other refusal is returned unchanged.
pub fn route(members: &[&Session], source: &str, data_date: Option<&str>) -> Result<GroupRoute> {
    let mut copies = stage_copies(members);
    let mut refs: Vec<&mut Session> = copies.iter_mut().collect();
    match crate::project_group::schedule(&mut refs, source, data_date) {
        Ok(()) => Ok(GroupRoute::Direct),
        Err(error) if error == crate::project_group::GROUP_LEVELING_REVIEW_REQUIRED => {
            Ok(GroupRoute::Review(Box::new(preview(members, source, data_date)?)))
        }
        Err(error) => Err(error),
    }
}

/// Stage the whole group on copies and list the exact values. Nothing in `members` changes.
pub fn preview(members: &[&Session], source: &str, data_date: Option<&str>) -> Result<GroupSchedulePreview> {
    let mut copies = stage_copies(members);
    {
        let mut refs: Vec<&mut Session> = copies.iter_mut().collect();
        schedule_reviewed(&mut refs, source, data_date)?;
    }
    let mut pins = Vec::with_capacity(copies.len());
    let mut lines = Vec::new();
    for (before, after) in members.iter().zip(&copies) {
        let project = before.document().input.project.id.clone();
        pins.push(Pin {
            project: project.clone(),
            revision: before.revision(),
            base_hash: hash_state(before)?,
            after_hash: hash_state(after)?,
        });
        let (rows, _) = before.review_lines(after)?;
        lines.extend(rows.into_iter().map(|l| GroupReviewLine {
            project: project.clone(),
            subject: l.subject,
            field: l.field,
            before: l.before,
            after: l.after,
        }));
        lines.extend(scenario_lines(&project, before, after));
    }
    let identity = preview_identity(copies.iter().map(|s| (s.revision(), s.state())))?;
    Ok(GroupSchedulePreview { source: source.into(), data_date: data_date.map(str::to_owned), pins, lines, identity })
}

/// The accepted leveling scenario each member would hold: a summary row, then every activity the
/// group places later than its Schedule dates.
fn scenario_lines(project: &str, before: &Session, after: &Session) -> Vec<GroupReviewLine> {
    let mut out = Vec::new();
    let Some(scenario) = after.state().accepted_leveling.as_ref() else {
        if before.state().accepted_leveling.is_some() {
            out.push(line(project, "Leveling scenario", "Accepted scenario", "Held", "Removed"));
        }
        return out;
    };
    let report = &scenario.proposal.report;
    let members = scenario.proposal.open_group.as_ref().map_or(1, |g| g.request.projects.len());
    let delayed: Vec<_> = report.activities.iter().filter(|row| row.delay_elapsed_hours > 0).collect();
    let mut summary = format!(
        "Group scenario of {members} projects: {} of {} activities start later than their Schedule dates",
        delayed.len(),
        report.activities.len()
);
    if !report.unable_to_level.is_empty() {
        summary.push_str(&format!("; {} could not be leveled ({})", report.unable_to_level.len(), report.unable_to_level.join(", ")));
    }
    let held = if before.state().accepted_leveling.is_some() { "Held scenario (replaced)" } else { "(none)" };
    out.push(line(project, "Leveling scenario", "Accepted scenario", held, &summary));
    for row in delayed {
        out.push(line(project, &format!("Leveled {}", row.activity_id), "Start", &row.baseline_start, &row.proposed_start));
        out.push(line(project, &format!("Leveled {}", row.activity_id), "Finish", &row.baseline_finish, &row.proposed_finish));
    }
    out
}

fn line(project: &str, subject: &str, field: &str, before: &str, after: &str) -> GroupReviewLine {
    GroupReviewLine { project: project.into(), subject: subject.into(), field: field.into(), before: before.into(), after: after.into() }
}

impl GroupSchedulePreview {
    /// Apply exactly this Preview to the open working copies. Refuses, changing nothing, when any
    /// member is no longer the state it was previewed on or the recomputed result differs.
    pub fn apply(&self, members: &mut [&mut Session]) -> Result<()> {
        if members.len() != self.pins.len() {
            return Err("The open projects changed since the Preview; preview the Schedule again. Nothing was changed.".into());
        }
        for (member, pin) in members.iter().zip(&self.pins) {
            if member.document().input.project.id != pin.project
                || member.revision() != pin.revision
                || hash_state(member)? != pin.base_hash
            {
                return Err("A project changed since the Preview; preview the Schedule again. Nothing was changed.".into());
            }
        }
        let mut copies: Vec<Session> = members.iter().map(|s| s.staging_copy()).collect();
        {
            let mut refs: Vec<&mut Session> = copies.iter_mut().collect();
            schedule_reviewed(&mut refs, &self.source, self.data_date.as_deref())?;
        }
        for (copy, pin) in copies.iter().zip(&self.pins) {
            if hash_state(copy)? != pin.after_hash {
                return Err("The result differs from the Preview; nothing was changed.".into());
            }
        }
        schedule_reviewed(members, &self.source, self.data_date.as_deref())
    }
}

// ---- saved (SQLite) workspace: Preview, then Commit only the approved result ----

/// Read-only: stage the saved group and report the exact values and the Commit identity.
#[cfg(feature = "local-store")]
pub fn preview_saved(store: &Workspace, request: Request) -> Result<GroupSchedulePreview> {
    let sessions = crate::project_group::open_expected_projects(store, request.projects.clone())?;
    let refs: Vec<&Session> = sessions.iter().collect();
    preview(&refs, &request.options_from, request.data_date.as_deref())
}

/// Commit the saved group only when its recomputed result is the previewed one.
#[cfg(feature = "local-store")]
pub fn commit_saved(store: &mut Workspace, request: Request, preview_sha256: &str) -> Result<Vec<SavedProject>> {
    let mut sessions = crate::project_group::open_expected_projects(store, request.projects.clone())?;
    {
        let mut members: Vec<&mut Session> = sessions.iter_mut().collect();
        schedule_reviewed(&mut members, &request.options_from, request.data_date.as_deref())?;
    }
    let identity = preview_identity(sessions.iter().map(|s| (s.revision(), s.state())))?;
    if identity != preview_sha256 {
        return Err("The group's result differs from the Preview, or a project changed since it. Preview the Schedule again; nothing was saved.".into());
    }
    let mut members: Vec<&mut Session> = sessions.iter_mut().collect();
    commit(store, &mut members)
}
