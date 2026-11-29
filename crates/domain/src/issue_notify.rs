//! Issue Notify (CONTROLS-017, workflow CTL-32): an e-mail about one project issue, with an editable subject and body,
//! recipients picked from the project's members or typed in by hand, and each notification kept in the issue's
//! history. The behaviour follows the 22.12 release help "Send E-Mail About an Issue" (documented, not captured).
//! Notify is shared-only and qualified on SAM's own specification plus SAM's local mail capture: nothing here, and no
use crate::{mail_settings::check_address, project_issues::{IssuePriority, IssueStatus, ProjectIssue}};
use serde::{Deserialize, Serialize};

pub const MAX_RECIPIENTS: usize = 50;
pub const MAX_SUBJECT: usize = 200;
pub const MAX_BODY: usize = 10_000;

/// One Notify request: the issue, the final recipient list (selected and typed addresses, with removals already
/// applied), and the subject and body as the user edited them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Notify {
    pub issue_id: String,
    pub to: Vec<String>,
    pub subject: String,
    pub body: String,
}

/// A project member offered by the recipient selector. `address` is the sender address of the member's own saved
/// SMTP E-Mail settings; a member without one cannot be picked (the selector says so).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Member {
    pub account_id: String,
    pub address: Option<String>,
}

/// One entry of an issue's notification history.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub seq: i64,
    pub issue_id: String,
    pub sender: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub body: String,
    pub recorded_at: String,
}

fn text_ok(label: &str, value: &str, max: usize, allow_newlines: bool) -> Result<(), String> {
    if value.chars().count() > max {
        return Err(format!("Notify: the {label} may not be longer than {max} characters."));
    }
    if value.chars().any(|c| c.is_control() && !(allow_newlines && matches!(c, '\n' | '\r' | '\t'))) {
        return Err(format!("Notify: the {label} may not contain control characters."));
    }
    Ok(())
}

impl Notify {
    /// The request as it will be recorded, or why it cannot be. Subject and addresses are trimmed; an address
    /// listed twice (in any letter case) is kept once; the list must hold 1 to 50 valid addresses.
    pub fn clean(&self) -> Result<Notify, String> {
        let issue_id = self.issue_id.trim().to_owned();
        if issue_id.is_empty() { return Err("Notify: choose an issue.".into()); }
        let subject = self.subject.trim().to_owned();
        if subject.is_empty() { return Err("Notify: the subject is required.".into()); }
        text_ok("subject", &subject, MAX_SUBJECT, false)?;
        text_ok("message", &self.body, MAX_BODY, true)?;
        let mut to: Vec<String> = Vec::new();
        for raw in &self.to {
            let address = raw.trim();
            check_address("a recipient address", address).map_err(|e| format!("{e} ({address:?})"))?;
            if !to.iter().any(|seen| seen.eq_ignore_ascii_case(address)) { to.push(address.to_owned()); }
        }
        if to.is_empty() { return Err("Notify: add at least one recipient.".into()); }
        if to.len() > MAX_RECIPIENTS { return Err(format!("Notify: at most {MAX_RECIPIENTS} recipients.")); }
        Ok(Notify { issue_id, to, subject, body: self.body.clone() })
    }
}

fn status_word(status: IssueStatus) -> &'static str {
    match status { IssueStatus::Open => "Open", IssueStatus::Closed => "Closed", IssueStatus::OnHold => "On Hold" }
}

fn priority_word(priority: IssuePriority) -> &'static str {
    match priority { IssuePriority::Low => "Low", IssuePriority::Normal => "Normal", IssuePriority::High => "High" }
}

/// text (resource ID and name), if the issue has one.
pub fn draft(issue: &ProjectIssue, owner: Option<&str>) -> (String, String) {
    let mut lines = vec![
        format!("Issue {}: {}", issue.id, issue.title),
        format!("Status: {}. Priority: {}.", status_word(issue.status), priority_word(issue.priority)),
    ];
    if let Some(owner) = owner { lines.push(format!("Owner: {owner}")); }
    if !issue.activity_ids.is_empty() { lines.push(format!("Activities: {}", issue.activity_ids.join(", "))); }
    if !issue.description.is_empty() { lines.push(String::new()); lines.push(issue.description.clone()); }
    (format!("Issue {}: {}", issue.id, issue.title), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Notify {
        Notify { issue_id: "ISS-1".into(), to: vec!["a@example.invalid".into()], subject: "Subject".into(), body: "Body".into() }
    }

    #[test]
    fn a_valid_request_is_kept() {
        assert_eq!(request().clean().unwrap(), request());
    }

    #[test]
    fn subject_is_required_and_trimmed() {
        assert!(Notify { subject: "  ".into(), ..request() }.clean().is_err());
        assert_eq!(Notify { subject: "  Hi ".into(), ..request() }.clean().unwrap().subject, "Hi");
        assert!(Notify { subject: "x".repeat(MAX_SUBJECT + 1), ..request() }.clean().is_err());
        assert!(Notify { subject: "a\nb".into(), ..request() }.clean().is_err());
    }

    #[test]
    fn body_may_be_empty_and_multiline_but_bounded() {
        assert!(Notify { body: String::new(), ..request() }.clean().is_ok());
        assert!(Notify { body: "a\nb\tc".into(), ..request() }.clean().is_ok());
        assert!(Notify { body: "a\u{7}b".into(), ..request() }.clean().is_err());
        assert!(Notify { body: "x".repeat(MAX_BODY + 1), ..request() }.clean().is_err());
    }

    #[test]
    fn recipients_are_checked_deduplicated_and_counted() {
        assert!(Notify { to: vec![], ..request() }.clean().is_err());
        assert!(Notify { to: vec!["nobody".into()], ..request() }.clean().is_err());
        let two = Notify { to: vec!["a@example.invalid".into(), " A@Example.invalid ".into(), "b@example.invalid".into()], ..request() };
        assert_eq!(two.clean().unwrap().to, vec!["a@example.invalid".to_string(), "b@example.invalid".to_string()]);
        let many = Notify { to: (0..=MAX_RECIPIENTS).map(|i| format!("u{i}@example.invalid")).collect(), ..request() };
        assert!(many.clean().is_err());
    }

    #[test]
    fn the_draft_names_the_issue() {
        let issue = ProjectIssue { id: "ISS-1".into(), title: "Crane late".into(), description: "Needs a date.".into(),
            status: IssueStatus::Open, owner_resource_id: Some("R1".into()), priority: IssuePriority::High, activity_ids: vec!["A10".into()], identified_by: None, date_identified: None, tracking: Default::default() };
        let (subject, body) = draft(&issue, Some("R1 | Pat"));
        assert_eq!(subject, "Issue ISS-1: Crane late");
        assert!(body.contains("Priority: High") && body.contains("Owner: R1 | Pat") && body.contains("Activities: A10") && body.ends_with("Needs a date."));
    }
}
