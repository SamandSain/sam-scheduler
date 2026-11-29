//! Project issue editor state. Commands are checked against the current document.
use sam_commands::Command;
use sam_domain::{project_issues::{self, IssuePriority, IssueStatus, ProjectIssue}, workspace::ProjectDocument};

#[derive(Debug, Clone)]
pub struct IssueDraft {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: IssueStatus,
    pub priority: IssuePriority,
    /// The owner resource; empty is none.
    pub owner_resource_id: String,
    pub activity_ids: Vec<String>,
    /// Identified By (CONTROLS-009); empty is none.
    pub identified_by: String,
    /// Date Identified, YYYY-MM-DD (CONTROLS-009); empty is none.
    pub date_identified: String,
    /// UI-06 links; each empty is none. History notes are not edited here (Issue History adds them).
    pub wbs_id: String,
    pub resource_id: String,
    pub threshold_parameter: String,
    pub tracking_layout: String,
    /// The standard Lower Threshold, Upper Threshold and Actual Value boxes; empty is none.
    pub lower_value: String,
    pub upper_value: String,
    pub actual_value: String,
    original: Option<ProjectIssue>,
}

fn some(text: &str) -> Option<String> { (!text.is_empty()).then(|| text.to_owned()) }

impl IssueDraft {
    pub fn new(original: Option<ProjectIssue>) -> Self {
        let row = original.clone().unwrap_or(ProjectIssue { id: String::new(), title: String::new(), description: String::new(), status: IssueStatus::Open, owner_resource_id: None, priority: Default::default(), activity_ids: vec![], identified_by: None, date_identified: None, tracking: Default::default() });
        let t = row.tracking;
        Self { id: row.id, title: row.title, description: row.description, status: row.status, priority: row.priority, owner_resource_id: row.owner_resource_id.unwrap_or_default(), activity_ids: row.activity_ids,
            identified_by: row.identified_by.unwrap_or_default(), date_identified: row.date_identified.unwrap_or_default(),
            wbs_id: t.wbs_id.unwrap_or_default(), resource_id: t.resource_id.unwrap_or_default(),
            threshold_parameter: t.threshold_parameter.unwrap_or_default(), tracking_layout: t.tracking_layout.unwrap_or_default(),
            lower_value: t.lower_value.unwrap_or_default(), upper_value: t.upper_value.unwrap_or_default(), actual_value: t.actual_value.unwrap_or_default(), original }
    }

    pub fn changed(&self) -> bool {
        let current = self.issue();
        match &self.original {
            Some(original) => *original != current,
            None => !self.id.is_empty() || !self.title.is_empty() || !self.description.is_empty() || self.status != IssueStatus::Open
                || self.priority != IssuePriority::Normal || !self.owner_resource_id.is_empty() || !self.activity_ids.is_empty()
                || !self.identified_by.is_empty() || !self.date_identified.is_empty()
                || !current.tracking.is_empty(),
        }
    }

    fn issue(&self) -> ProjectIssue {
        let history = self.original.as_ref().map(|o| o.tracking.history.clone()).unwrap_or_default();
        let tracking = sam_domain::project_issues::IssueTracking {
            wbs_id: some(&self.wbs_id), resource_id: some(&self.resource_id),
            threshold_parameter: some(&self.threshold_parameter), tracking_layout: some(&self.tracking_layout), history,
            lower_value: some(self.lower_value.trim()), upper_value: some(self.upper_value.trim()), actual_value: some(self.actual_value.trim()),
        };
        ProjectIssue { id: self.id.clone(), title: self.title.clone(), description: self.description.clone(), status: self.status, owner_resource_id: if self.owner_resource_id.is_empty() { None } else { Some(self.owner_resource_id.clone()) }, priority: self.priority, activity_ids: self.activity_ids.clone(),
            identified_by: Some(self.identified_by.trim()).filter(|t| !t.is_empty()).map(str::to_owned),
            date_identified: Some(self.date_identified.trim()).filter(|t| !t.is_empty()).map(str::to_owned), tracking }
    }

    /// Issue History > Add: the exact stored issue with one note appended, for the same reviewed SaveIssue route.
    pub fn note_command(original: &ProjectIssue, doc: &ProjectDocument, at: &str, by: &str, text: &str) -> Result<Command, String> {
        let rows = project_issues::edit_document(doc)?;
        if !rows.iter().any(|row| row == original) {
            return Err("The issue changed since its history was opened. Open Issue History again.".into());
        }
        let mut issue = original.clone();
        issue.tracking.history.push(sam_domain::project_issues::IssueNote { at: at.to_owned(), by: by.to_owned(), text: text.trim_end().to_owned() });
        issue.validate()?;
        Ok(Command::SaveIssue { issue, replace: true })
    }

    pub fn command(&self, doc: &ProjectDocument) -> Result<Command, String> {
        let rows = project_issues::edit_document(doc)?;
        if let Some(original) = &self.original {
            if !rows.iter().any(|row| row == original) {
                return Err("The issue changed since editing began. Discard and select it again.".into());
            }
            if self.id != original.id {
                return Err("An existing issue ID cannot be changed.".into());
            }
        }
        let issue = self.issue();
        issue.validate()?;
        Ok(Command::SaveIssue { issue, replace: self.original.is_some() })
    }

    /// Build a removal only for the exact record the user selected for confirmation.
    pub fn removal_command(original: &ProjectIssue, doc: &ProjectDocument) -> Result<Command, String> {
        let rows = project_issues::edit_document(doc)?;
        if !rows.iter().any(|row| row == original) {
            return Err("The issue changed since removal was requested. Select it again.".into());
        }
        Ok(Command::RemoveIssue { id: original.id.clone() })
    }
}

#[cfg(test)]
mod tests {
    mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
    use super::*;
    use sam_commands::{new_document, Session};

    #[test]
    fn draft_detects_stale_records_and_refuses_opaque_records() {
        let mut session = Session::new(new_document("DRAFT", "Draft", "2156-01-01 08:00").unwrap()).unwrap();
        let mut draft = IssueDraft::new(None);
        assert!(!draft.changed());
        draft.id = "I-1".into();
        draft.title = "Access".into();
        assert!(draft.changed());
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let original = project_issues::edit_document(session.document()).unwrap().remove(0);
        let mut editor = IssueDraft::new(Some(original.clone()));
        assert!(!editor.changed());
        editor.description = "Work underway".into();
        let mut concurrent = original;
        concurrent.title = "Access changed".into();
        session.execute(Command::SaveIssue { issue: concurrent, replace: true }).unwrap();
        assert!(editor.command(session.document()).unwrap_err().contains("changed since"));
        assert_eq!(editor.description, "Work underway");
        let mut opaque = session.document().clone();
        opaque.project_issues.push(serde_json::json!({"kind":"future"}));
        assert!(editor.command(&opaque).is_err());
    }

    #[test]
    fn unfinished_issue_blocks_commit_export_history_and_project_transition() {
        use crate::app::{Action, App};
        let _test_temp = test_temp::TempDir::new();
        let root = _test_temp.path().join(format!("guard-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        let mut app = App::new(root.join("workspace.db"));
        app.session = Some(Session::new(new_document("ISSUEGUARD", "Guard", "2157-01-01 08:00").unwrap()).unwrap());
        app.apply(Command::AddWbs { id: "W".into(), name: "Work".into(), parent: app.project_root() }).unwrap();
        let before = serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap();
        let mut draft = IssueDraft::new(None);
        draft.title = "Unfinished".into();
        app.issue_draft = Some(draft);
        assert!(app.project_save_status().contains("Unsaved entry"));
        assert!(app.save().unwrap_err().contains("issue you are editing"));
        let output = root.join("export.sam.json");
        assert!(app.export_sam_project(&output).is_err());
        assert!(!output.exists());
        app.undo_redo(false);
        assert_eq!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
        assert!(app.perform(Action::Close, &eframe::egui::Context::default()).is_err());
        assert!(app.session.is_some());
        assert_eq!(app.issue_draft.as_ref().unwrap().title, "Unfinished");
        app.issue_draft = None;
        app.undo_redo(false);
        assert_ne!(serde_json::to_value(app.session.as_ref().unwrap().document()).unwrap(), before);
    }

    #[test]
    fn unfinished_issue_blocks_each_file_export_without_blocking_backup() {
        use crate::dialogs::FileAction;
        for action in [FileAction::ExportSam, FileAction::ExportCsv, FileAction::ExportXer,
            FileAction::ExportXerNames, FileAction::ExportXerSourceEdits, FileAction::ExportSource] {
            assert!(action.check_issue_draft(true).is_err(), "{action:?}");
            assert!(action.check_issue_draft(false).is_ok(), "{action:?}");
        }
        assert!(FileAction::Backup.check_issue_draft(true).is_ok());
    }

    #[test]
    fn identified_by_and_date_round_trip_and_are_checked() {
        let mut session = Session::new(new_document("IDENT", "Identified", "2158-01-01 08:00").unwrap()).unwrap();
        let mut draft = IssueDraft::new(None);
        draft.id = "I-1".into();
        draft.title = "Access".into();
        draft.identified_by = " Site engineer ".into();
        draft.date_identified = "2158-01-03".into();
        assert!(draft.changed());
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let saved = project_issues::edit_document(session.document()).unwrap().remove(0);
        assert_eq!((saved.identified_by.as_deref(), saved.date_identified.as_deref()), (Some("Site engineer"), Some("2158-01-03")));
        let mut editor = IssueDraft::new(Some(saved));
        assert_eq!((editor.identified_by.as_str(), editor.date_identified.as_str()), ("Site engineer", "2158-01-03"));
        assert!(!editor.changed());
        editor.date_identified = "2158-02-30".into();
        assert!(editor.command(session.document()).unwrap_err().contains("Date identified"));
        editor.date_identified.clear();
        editor.identified_by.clear();
        assert!(editor.changed());
        let Command::SaveIssue { issue, replace: true } = editor.command(session.document()).unwrap() else { panic!("a replacing save") };
        assert_eq!((issue.identified_by, issue.date_identified), (None, None));
    }

    #[test]
    fn history_note_appends_to_the_exact_issue_and_links_round_trip() {
        let mut session = Session::new(new_document("NOTE", "Note", "2158-01-01 08:00").unwrap()).unwrap();
        let mut draft = IssueDraft::new(None);
        draft.id = "I-1".into();
        draft.title = "Access".into();
        draft.threshold_parameter = sam_domain::thresholds::Parameter::FreeFloatHours.name().into();
        draft.tracking_layout = "Float".into();
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let stored = project_issues::edit_document(session.document()).unwrap().remove(0);
        assert_eq!(stored.tracking.tracking_layout.as_deref(), Some("Float"));
        assert!(!IssueDraft::new(Some(stored.clone())).changed());
        session.execute(IssueDraft::note_command(&stored, session.document(), "2158-01-02 08:15", "planner", "Called site\n").unwrap()).unwrap();
        let noted = project_issues::edit_document(session.document()).unwrap().remove(0);
        assert_eq!(noted.tracking.history.len(), 1);
        assert_eq!(noted.tracking.history[0].text, "Called site");
        assert!(IssueDraft::note_command(&stored, session.document(), "2158-01-02 08:20", "planner", "Stale").unwrap_err().contains("changed"));
        assert!(IssueDraft::note_command(&noted, session.document(), "bad date", "planner", "Text").is_err());
    }

    #[test]
    fn confirmed_removal_checks_exact_record_and_opaque_rows() {
        let mut session = Session::new(new_document("REMOVE", "Remove", "2158-01-01 08:00").unwrap()).unwrap();
        let mut draft = IssueDraft::new(None);
        draft.id = "I-1".into();
        draft.title = "Access".into();
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let selected = project_issues::edit_document(session.document()).unwrap().remove(0);
        let mut changed = selected.clone();
        changed.title = "Changed".into();
        session.execute(Command::SaveIssue { issue: changed.clone(), replace: true }).unwrap();
        assert!(IssueDraft::removal_command(&selected, session.document()).unwrap_err().contains("changed"));
        let mut opaque = session.document().clone();
        opaque.project_issues.push(serde_json::json!({"kind":"future"}));
        assert!(IssueDraft::removal_command(&changed, &opaque).is_err());
        session.execute(IssueDraft::removal_command(&changed, session.document()).unwrap()).unwrap();
        assert!(project_issues::edit_document(session.document()).unwrap().is_empty());
    }
}
