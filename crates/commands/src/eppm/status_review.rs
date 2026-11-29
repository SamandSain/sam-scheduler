//!
//! Team Member status updates wait in CHGHEAD (who submitted, when) and CHGTASK (the submitted
//! `new_*` values, a reviewer's `ovr_*` overrides, and the approval, hold, rejection and
//! resubmission stamps). `queue` reads them for the chosen projects with the activity as it is
//! now, the WBS's assigned reviewers and the activity's discussion. A reviewer approves (the
//! effective values are applied to the activity), rejects (optionally with a comment kept as a
//! rejected discussion entry), holds, removes a hold, or overrides submitted values. Every
//! decision is a reviewed Preview → Commit through the D2 writer with the P4 rules
//! (`sam_storage::eppm_pmdb::status`), only after the person confirms the company agreed to
//! direct EPPM database writes: EPPM's REST and SOAP services publish no status-review operation.
//! An Approve also writes the activity (TASK), one of the standard core tables, so it must pass the same
//! guard as every core-table write: the Admin
//! Preferences core-write switch on and this database marked as a test database by its fingerprint,
//! decided again at Commit. Reject, Hold, Remove Hold and Override write no core table.
//!
//! Scope: the EPPM 25.12 Team Member workflow as the standard Approvals > Status Updates
//! describes it. Release 26.10 status-review changes stay gated until a matching reference.
//! Unverified until an EPPM 25.12 capture:
//! the state rules below (from the stamp columns), percent complete applied to
//! `phys_complete_pct`, the activity status codes set on approval, assignment-level updates
//! (CHGTRSRC is read and shown, not applied), and email notification (SAM sends no email).

use super::views::{DirectWrites, EppmDirectAuthority};
use crate::compat_database::Provider;
use sam_storage::eppm_pmdb::{self, Reader};
use sam_domain::admin_preferences::CompatCoreWrites;
use sam_storage::compat_write::{self, Change, Evaluation, Operation, Plan, Row};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const RELEASE_SCOPE: &str = "Enterprise 25.12 Team Member status updates; release 26.10 status-review changes are gated until a matching reference";

/// (label, submitted column, override column, activity column).
pub const FIELDS: &[(&str, &str, &str, &str)] = &[
    ("Actual Start", "new_act_start_date", "ovr_act_start_date", "act_start_date"),
    ("Actual Finish", "new_act_end_date", "ovr_act_end_date", "act_end_date"),
    ("Remaining Duration", "new_remain_drtn", "ovr_remain_drtn", "remain_drtn_hr_cnt"),
    ("Percent Complete", "new_complete_pct", "ovr_complete_pct", "phys_complete_pct"),
    ("Actual Labor Units", "new_act_work_qty", "ovr_act_work_qty", "act_work_qty"),
    ("Remaining Labor Units", "new_remain_work_qty", "ovr_remain_work_qty", "remain_work_qty"),
    ("Actual Nonlabor Units", "new_act_equip_qty", "ovr_act_equip_qty", "act_equip_qty"),
    ("Remaining Nonlabor Units", "new_remain_equip_qty", "ovr_remain_equip_qty", "remain_equip_qty"),
    ("Expected Finish", "new_exp_end_date", "ovr_exp_end_date", "expect_end_date"),
    ("Suspend Date", "new_suspend_date", "ovr_suspend_date", "suspend_date"),
    ("Resume Date", "new_resume_date", "ovr_resume_date", "resume_date"),
    ("Constraint Date", "new_cstr_date", "ovr_cstr_date", "cstr_date"),
    ("Constraint Type", "new_cstr_type", "ovr_cstr_type", "cstr_type"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Held,
    Rejected,
    Approved,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    /// The activity's value now.
    pub current: Option<String>,
    pub submitted: Option<String>,
    pub overridden: Option<String>,
}

impl FieldChange {
    /// The value an approval applies: the override when there is one.
    pub fn effective(&self) -> Option<&str> {
        self.overridden.as_deref().or(self.submitted.as_deref())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Comment {
    pub date: Option<String>,
    pub user: Option<String>,
    pub text: Option<String>,
    pub rejected: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct StatusUpdate {
    pub transaction_id: i64,
    pub task_id: i64,
    pub project_id: i64,
    pub activity_id: String,
    pub activity_name: String,
    pub wbs_id: Option<i64>,
    pub resource_id: Option<i64>,
    pub submitted_by: Option<String>,
    pub submitted_date: Option<String>,
    pub state: State,
    pub approved_by: Option<String>,
    pub approval_date: Option<String>,
    pub held_date: Option<String>,
    pub rejected_by: Option<String>,
    pub rejected_date: Option<String>,
    pub resubmitted_by: Option<String>,
    pub resubmitted_date: Option<String>,
    pub changes: Vec<FieldChange>,
    pub overridden: bool,
    pub reviewers: Vec<String>,
    pub discussion: Vec<Comment>,
    /// Assignment-level changes in the same transaction (CHGTRSRC), shown for review.
    pub assignment_changes: usize,
    /// The CHGTASK and TASK rows as read: the bases of a reviewed decision.
    pub row: Row,
    pub task: Row,
}

fn key<const N: usize>(pairs: [(&str, &str); N]) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), Some(v.to_owned()))).collect()
}

fn text(row: &Row, column: &str) -> Option<String> {
    row.get(column).cloned().flatten().filter(|value| !value.is_empty())
}

fn number(row: &Row, column: &str) -> Option<i64> {
    text(row, column)?.parse().ok()
}

fn active(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter().filter(|row| text(row, "delete_date").is_none()).collect()
}

/// The review state from the stamp columns (dates compare as `YYYY-MM-DD HH:MM:SS` text).
pub fn state(row: &Row) -> State {
    let resubmitted = text(row, "resubmitted_date");
    let after_resubmission = |date: &Option<String>| match (date, &resubmitted) {
        (Some(date), Some(resubmitted)) => date >= resubmitted,
        (Some(_), None) => true,
        (None, _) => false,
    };
    let approved = text(row, "approval_date");
    let rejected = text(row, "rejected_date");
    if after_resubmission(&approved) && approved >= rejected {
        State::Approved
    } else if after_resubmission(&rejected) {
        State::Rejected
    } else if text(row, "held_date").is_some() {
        State::Held
    } else {
        State::Pending
    }
}

/// Every status update of the chosen projects, read in one rolled-back transaction.
pub fn queue(provider: &dyn Provider, projects: &[i64]) -> Result<Vec<StatusUpdate>, String> {
    let writer = provider.writer().ok_or("This kind of database has no transaction reader yet")?;
    eppm_pmdb::read(writer, |reader| {
        let mut out = Vec::new();
        let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
        for project in projects {
            let id = project.to_string();
            for row in active(reader.rows("CHGTASK", &key([("proj_id", id.as_str())]))?) {
                out.push(update(reader, row, &mut names)?);
            }
        }
        out.sort_by(|a, b| (a.project_id, &a.submitted_date, a.transaction_id, a.task_id).cmp(&(b.project_id, &b.submitted_date, b.transaction_id, b.task_id)));
        Ok(out)
    })
}

fn user_name(reader: &mut Reader<'_>, names: &mut BTreeMap<String, Option<String>>, id: Option<String>) -> Result<Option<String>, String> {
    let Some(id) = id else { return Ok(None) };
    if let Some(name) = names.get(&id) {
        return Ok(name.clone());
    }
    let name = reader.rows("USERS", &key([("user_id", id.as_str())]))?.first().and_then(|row| text(row, "user_name"));
    names.insert(id, name.clone());
    Ok(name)
}

fn update(reader: &mut Reader<'_>, row: Row, names: &mut BTreeMap<String, Option<String>>) -> Result<StatusUpdate, String> {
    let transaction = text(&row, "transaction_id").unwrap_or_default();
    let task_id = text(&row, "task_id").unwrap_or_default();
    let head = reader.rows("CHGHEAD", &key([("transaction_id", transaction.as_str())]))?.into_iter().next().unwrap_or_default();
    let task = reader.rows("TASK", &key([("task_id", task_id.as_str())]))?.into_iter().next().unwrap_or_default();
    let wbs = text(&task, "wbs_id");
    let mut reviewers = Vec::new();
    if let Some(wbs) = &wbs {
        for reviewer in reader.rows("WBSREVIEWERS", &key([("wbs_id", wbs.as_str())]))? {
            if let Some(name) = user_name(reader, names, text(&reviewer, "status_reviewer"))? {
                reviewers.push(name);
            }
        }
    }
    let mut discussion = Vec::new();
    for entry in active(reader.rows("DISCUSSION", &key([("task_id", task_id.as_str())]))?) {
        discussion.push(Comment {
            date: text(&entry, "discussion_date"),
            user: user_name(reader, names, text(&entry, "user_id"))?,
            text: text(&entry, "discussion_value"),
            rejected: text(&entry, "is_rejected").as_deref() == Some("Y"),
        });
    }
    discussion.sort_by(|a, b| a.date.cmp(&b.date));
    let assignment_changes = active(reader.rows("CHGTRSRC", &key([("transaction_id", transaction.as_str()), ("task_id", task_id.as_str())]))?).len();
    let changes: Vec<FieldChange> = FIELDS
.iter()
.map(|(field, new, ovr, column)| FieldChange { field, current: text(&task, column), submitted: text(&row, new), overridden: text(&row, ovr) })
.filter(|change| change.submitted.is_some() || change.overridden.is_some())
.collect();
    Ok(StatusUpdate {
        transaction_id: transaction.parse().unwrap_or_default(),
        task_id: task_id.parse().unwrap_or_default(),
        project_id: number(&row, "proj_id").unwrap_or_default(),
        activity_id: text(&task, "task_code").unwrap_or_default(),
        activity_name: text(&task, "task_name").unwrap_or_default(),
        wbs_id: wbs.and_then(|w| w.parse().ok()),
        resource_id: number(&task, "rsrc_id"),
        submitted_by: text(&head, "request_user_name"),
        submitted_date: text(&head, "transaction_date"),
        state: state(&row),
        approved_by: text(&row, "approval_user_name"),
        approval_date: text(&row, "approval_date"),
        held_date: text(&row, "held_date"),
        rejected_by: text(&row, "rejected_by"),
        rejected_date: text(&row, "rejected_date"),
        resubmitted_by: text(&row, "resubmitted_by"),
        resubmitted_date: text(&row, "resubmitted_date"),
        overridden: changes.iter().any(|change| change.overridden.is_some()),
        changes,
        reviewers,
        discussion,
        assignment_changes,
        row,
        task,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    Project,
    Resource,
    Review,
}

/// The group a card belongs to in the Status Updates list.
pub fn group(update: &StatusUpdate, grouping: Grouping) -> String {
    match grouping {
        Grouping::Project => format!("Project {}", update.project_id),
        Grouping::Resource => update.submitted_by.clone().unwrap_or_else(|| "Unknown submitter".into()),
        Grouping::Review => format!("{:?}", update.state),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "decision")]
pub enum Decision {
    Approve,
    Reject { reason: Option<String> },
    Hold,
    RemoveHold,
    /// New values by field label (see `FIELDS`); `None` clears an override.
    Override { values: BTreeMap<String, Option<String>> },
}

impl Decision {
    fn allowed(&self, state: State) -> bool {
        match self {
            Self::Approve | Self::Reject { .. } | Self::Override { .. } => matches!(state, State::Pending | State::Held),
            Self::Hold => state == State::Pending,
            Self::RemoveHold => state == State::Held,
        }
    }
}

fn change_key(update: &StatusUpdate) -> Row {
    key([("transaction_id", update.transaction_id.to_string().as_str()), ("task_id", update.task_id.to_string().as_str())])
}

fn set(pairs: Vec<(&str, Option<String>)>) -> Row {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// The reviewed-writer plan for one decision on the selected status updates. `actor` is the
/// reviewer's login and `actor_id` its USERS.user_id; `stamp` is the decision time.
pub fn plan(actor: &str, actor_id: i64, stamp: &str, updates: &[&StatusUpdate], decision: &Decision) -> Result<Plan, String> {
    if updates.is_empty() {
        return Err("Select at least one status update".into());
    }
    let mut seen = BTreeSet::new();
    let mut changes = Vec::new();
    for update in updates {
        if !seen.insert((update.transaction_id, update.task_id)) {
            return Err(format!("Status update {} for {} is selected twice", update.transaction_id, update.activity_id));
        }
        if !decision.allowed(update.state) {
            return Err(format!("{} ({:?}): this decision does not apply to a {:?} status update. Nothing was written.", update.activity_id, update.state, update.state));
        }
        let base = Some(update.row.clone());
        let review = |values: Row| Change { table: "CHGTASK".into(), operation: Operation::Update, key: change_key(update), values, base: base.clone() };
        match decision {
            Decision::Approve => {
                changes.push(review(set(vec![
                    ("approval_date", Some(stamp.into())),
                    ("approval_user_name", Some(actor.into())),
                    ("approval_user_id", Some(actor_id.to_string())),
                    ("last_approved_date", Some(stamp.into())),
                    ("held_date", None),
                ])));
                let mut applied = Row::new();
                for change in &update.changes {
                    let column = FIELDS.iter().find(|(field, ..)| *field == change.field).map(|(_, _, _, column)| *column).expect("known field");
                    applied.insert(column.to_owned(), change.effective().map(str::to_owned));
                }
                let finished = applied.get("act_end_date").cloned().flatten().is_some() || text(&update.task, "act_end_date").is_some();
                let started = applied.get("act_start_date").cloned().flatten().is_some() || text(&update.task, "act_start_date").is_some();
                let status = if finished { "TK_Complete" } else if started { "TK_Active" } else { "TK_NotStart" };
                if text(&update.task, "status_code").as_deref() != Some(status) {
                    applied.insert("status_code".into(), Some(status.into()));
                }
                applied.retain(|column, value| text(&update.task, column) != *value);
                if !applied.is_empty() {
                    changes.push(Change {
                        table: "TASK".into(),
                        operation: Operation::Update,
                        key: key([("task_id", update.task_id.to_string().as_str())]),
                        values: applied,
                        base: Some(update.task.clone()),
                    });
                }
            }
            Decision::Reject { reason } => {
                changes.push(review(set(vec![("rejected_by", Some(actor.into())), ("rejected_date", Some(stamp.into())), ("held_date", None)])));
                if let Some(reason) = reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
                    changes.push(Change {
                        table: "DISCUSSION".into(),
                        operation: Operation::Insert,
                        key: Row::new(),
                        values: set(vec![
                            ("task_id", Some(update.task_id.to_string())),
                            ("proj_id", Some(update.project_id.to_string())),
                            ("user_id", Some(actor_id.to_string())),
                            ("discussion_value", Some(reason.to_owned())),
                            ("discussion_date", Some(stamp.into())),
                            ("is_rejected", Some("Y".into())),
                        ]),
                        base: None,
                    });
                }
            }
            Decision::Hold => changes.push(review(set(vec![("held_date", Some(stamp.into()))]))),
            Decision::RemoveHold => changes.push(review(set(vec![("held_date", None)]))),
            Decision::Override { values } => {
                if values.is_empty() {
                    return Err("Give at least one new value to override".into());
                }
                let mut overrides = Row::new();
                for (field, value) in values {
                    let (_, _, column, _) = FIELDS.iter().find(|(label, ..)| label == field).ok_or_else(|| format!("{field} is not a status update field"))?;
                    overrides.insert((*column).to_owned(), value.clone());
                }
                changes.push(review(overrides));
            }
        }
    }
    Ok(Plan { actor: actor.to_owned(), stamp: stamp.to_owned(), changes })
}

fn agreed(agreement: DirectWrites) -> Result<(), String> {
    match agreement {
        DirectWrites::CompanyAgreed => Ok(()),
        DirectWrites::NotAgreed => Err(
            "EPPM publishes no status-review service, so SAM would write the database directly. Confirm the company agreed to direct EPPM database writes first. Nothing was written."
.into(),
),
    }
}

fn only_status(plan: &Plan) -> Result<(), String> {
    match plan.changes.iter().find(|change| eppm_pmdb::status_table(&change.table).is_none() || change.table == "TSDELEGATE") {
        Some(change) => Err(format!("{} is not a status-review table. Nothing was written.", change.table)),
        None => Ok(()),
    }
}

fn writer(provider: &dyn Provider) -> Result<&dyn compat_write::Writer, String> {
    provider.writer().ok_or_else(|| "Writing to this kind of database is not built yet".to_owned())
}

/// True when the plan writes one of the standard core tables (an Approve writes TASK).
pub fn writes_core(plan: &Plan) -> bool {
    plan.changes.iter().any(|change| compat_write::core_table(&change.table).is_some())
}

/// Reviewed decision, step 1: every row it would change. Nothing is written. `core` is the
/// workspace's or server's core-write setting; a plan writing TASK is refused unless it allows
/// this database.
pub fn preview(provider: &dyn Provider, plan: &Plan, agreement: DirectWrites, core: &CompatCoreWrites) -> Result<Evaluation, String> {
    agreed(agreement)?;
    only_status(plan)?;
    let gate = crate::compat_database::core_gate(provider, plan, core)?;
    compat_write::preview_gated(writer(provider)?, plan, &EppmDirectAuthority, &gate)
}

/// Reviewed decision, step 2: applies only the reviewed Preview, or writes nothing. The core-write
/// decision is made again for the Commit.
pub fn commit(provider: &dyn Provider, plan: &Plan, reviewed_sha256: &str, agreement: DirectWrites, core: &CompatCoreWrites) -> Result<Evaluation, String> {
    agreed(agreement)?;
    only_status(plan)?;
    let gate = crate::compat_database::core_gate(provider, plan, core)?;
    compat_write::commit_gated(writer(provider)?, plan, &EppmDirectAuthority, reviewed_sha256, &gate)
}

/// The user ID of a login, for the approval stamp.
pub fn user_id(provider: &dyn Provider, login: &str) -> Result<i64, String> {
    let rows = eppm_pmdb::select(writer(provider)?, &[("USERS", key([("user_name", login)]))])?;
    let users = active(rows.into_iter().next().unwrap_or_default());
    match users.as_slice() {
        [user] => number(user, "user_id").ok_or_else(|| format!("{login} has no user ID")),
        _ => Err(format!("{login} is not exactly one EPPM user")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pairs: &[(&str, &str)]) -> Row {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned()))).collect()
    }

    fn pending() -> StatusUpdate {
        let row = row(&[("transaction_id", "4"), ("task_id", "9"), ("proj_id", "2"), ("new_act_start_date", "2026-11-02 08:00:00"), ("new_remain_drtn", "16"), ("ovr_remain_drtn", "24")]);
        let task = self::row(&[("task_id", "9"), ("proj_id", "2"), ("task_code", "A100"), ("remain_drtn_hr_cnt", "40"), ("status_code", "TK_NotStart")]);
        StatusUpdate {
            transaction_id: 4,
            task_id: 9,
            project_id: 2,
            activity_id: "A100".into(),
            activity_name: "Pour".into(),
            wbs_id: None,
            resource_id: None,
            submitted_by: Some("tm".into()),
            submitted_date: Some("2026-11-03 09:00:00".into()),
            state: state(&row),
            approved_by: None,
            approval_date: None,
            held_date: None,
            rejected_by: None,
            rejected_date: None,
            resubmitted_by: None,
            resubmitted_date: None,
            changes: FIELDS
.iter()
.map(|(field, new, ovr, column)| FieldChange { field, current: text(&task, column), submitted: text(&row, new), overridden: text(&row, ovr) })
.filter(|c| c.submitted.is_some() || c.overridden.is_some())
.collect(),
            overridden: true,
            reviewers: vec![],
            discussion: vec![],
            assignment_changes: 0,
            row,
            task,
        }
    }

    #[test]
    fn states_follow_the_stamps() {
        assert_eq!(state(&row(&[])), State::Pending);
        assert_eq!(state(&row(&[("held_date", "2026-11-01 00:00:00")])), State::Held);
        assert_eq!(state(&row(&[("rejected_date", "2026-11-01 00:00:00")])), State::Rejected);
        assert_eq!(state(&row(&[("rejected_date", "2026-11-01 00:00:00"), ("resubmitted_date", "2026-11-02 00:00:00")])), State::Pending);
        assert_eq!(state(&row(&[("approval_date", "2026-11-03 00:00:00")])), State::Approved);
    }

    #[test]
    fn approval_applies_the_effective_values_and_stamps_the_review() {
        let update = pending();
        let plan = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Approve).unwrap();
        assert_eq!(plan.changes.len(), 2);
        assert_eq!(plan.changes[0].table, "CHGTASK");
        assert_eq!(plan.changes[0].values["approval_user_id"].as_deref(), Some("12"));
        let task = &plan.changes[1];
        assert_eq!(task.table, "TASK");
        assert_eq!(task.values["remain_drtn_hr_cnt"].as_deref(), Some("24"), "the override wins");
        assert_eq!(task.values["status_code"].as_deref(), Some("TK_Active"));
        assert!(task.base.is_some());
    }

    #[test]
    fn decisions_respect_the_state_and_reject_keeps_a_comment() {
        let update = pending();
        assert!(plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::RemoveHold).is_err());
        assert!(plan("rev", 12, "2026-11-04 10:00:00", &[&update, &update], &Decision::Hold).is_err());
        let rejected = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Reject { reason: Some("Dates disagree".into()) }).unwrap();
        assert_eq!(rejected.changes[1].table, "DISCUSSION");
        assert_eq!(rejected.changes[1].values["is_rejected"].as_deref(), Some("Y"));
        let values: BTreeMap<String, Option<String>> = [("Remaining Duration".to_owned(), Some("8".to_owned()))].into();
        let overridden = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Override { values }).unwrap();
        assert_eq!(overridden.changes[0].values["ovr_remain_drtn"].as_deref(), Some("8"));
        let unknown: BTreeMap<String, Option<String>> = [("Budget".to_owned(), None)].into();
        assert!(plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Override { values: unknown }).is_err());
    }

    /// A database that is never reached: the core-table gate must refuse before any read.
    struct Unreachable;

    impl Provider for Unreachable {
        fn read_snapshot(&self, _scope: crate::compat_database::ReadScope) -> Result<crate::compat_database::Snapshot, String> {
            Err("not reached".into())
        }
    }

    #[test]
    fn approve_writes_task_and_is_refused_with_the_core_gate_off() {
        let update = pending();
        let approve = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Approve).unwrap();
        assert!(writes_core(&approve));
        let off = CompatCoreWrites::default();
        for result in [
            preview(&Unreachable, &approve, DirectWrites::CompanyAgreed, &off),
            commit(&Unreachable, &approve, "any digest", DirectWrites::CompanyAgreed, &off),
        ] {
            let error = result.unwrap_err();
            assert!(error.contains("is off") && error.contains("Nothing was written"), "{error}");
        }
        // A hold writes no core table, so the gate lets it through to the writer (none here).
        let hold = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Hold).unwrap();
        assert!(!writes_core(&hold));
        let error = preview(&Unreachable, &hold, DirectWrites::CompanyAgreed, &off).unwrap_err();
        assert!(!error.contains("is off"), "{error}");
    }

    #[test]
    fn writes_need_the_agreement_and_status_tables_only() {
        assert!(agreed(DirectWrites::NotAgreed).is_err());
        let update = pending();
        let mut plan = plan("rev", 12, "2026-11-04 10:00:00", &[&update], &Decision::Hold).unwrap();
        assert!(only_status(&plan).is_ok());
        plan.changes[0].table = "PROJECT".into();
        assert!(only_status(&plan).is_err());
    }
}
