//! The names of sam-commands that need a local workspace, for the browser build (main.rs renames this crate to
//! `sam_commands`): everything else is sam-commands itself, re-exported. Each function here has the real signature and answers
//! that there is no local workspace, so the desktop compiles unchanged. Generated from the signatures in sam-commands.
#![allow(unused_variables, unused_imports, clippy::all)]

pub use sam_commands::*;

/// The sentence for anything that needs a local workspace.
const NOT_IN_BROWSER: sam_storage_web::NoWorkspace = sam_storage_web::NO_WORKSPACE;

mod root_stubs {
    use crate::NOT_IN_BROWSER;
    use sam_commands::*;
    use sam_storage_web::Workspace;
    use std::path::Path;
    pub fn export_revision(store: &Workspace, id: &str, revision: i64, path: &Path) -> Result<RecoveryExport, String> {
        Err(NOT_IN_BROWSER.into())
    }

    use sam_domain::workspace::ProjectDocument;
    pub fn import_workspace_projects(store: &mut Workspace, documents: Vec<ProjectDocument>) -> Result<Vec<i64>, String> {
        Err(NOT_IN_BROWSER.into())
    }

    pub fn workspace_global_data(store: &Workspace) -> Result<sam_exchange::project_import::GlobalData, String> {
        Err(NOT_IN_BROWSER.into())
    }


}
pub use root_stubs::{export_revision, import_workspace_projects, workspace_global_data};

pub mod local_records {
    pub use sam_commands::local_records::*;
    use super::NOT_IN_BROWSER;
    use sam_storage_web::Workspace;
    use std::path::Path;
    pub fn bring_in_side_folders(store: &Workspace) -> Result<Option<String>, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn side_folders_note(workspace: &Path) -> Option<String> {
        None
    }
}

pub mod admin_preferences {
    pub use sam_commands::admin_preferences::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::admin_preferences::Preferences;
    use sam_storage_web::Workspace;
    pub fn read(workspace: &Workspace) -> Result<Preferences, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Preferences, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod currencies {
    pub use sam_commands::currencies::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::currencies::Saved;
    use sam_storage_web::Workspace;
    pub fn read(workspace: &Workspace) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_in_workspace(workspace: &mut Workspace, request: PreviewCommit<Request>) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod admin_categories {
    pub use sam_commands::admin_categories::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::categories::Saved;
    use sam_domain::categories::Usage;
    use sam_storage_web::Workspace;
    pub fn read(workspace: &Workspace) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_checked(workspace: &mut Workspace, request: PreviewCommit<Request>, usage: &Usage) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod finance_dictionary {
    pub use sam_commands::finance_dictionary::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::finance_dictionary::Saved;
    use sam_storage_web::Workspace;
    pub fn read(workspace: &Workspace) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_in_workspace(workspace: &mut Workspace, request: PreviewCommit<Request>) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn enterprise_report_in_workspace(workspace: &Workspace) -> Result<serde_json::Value, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn seed_default_calendar(path: &std::path::Path, project_id: &str) -> Result<bool, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn seed_default_calendar_in(store: &mut Workspace, project_id: &str) -> Result<bool, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod calendars {
    pub use sam_commands::calendars::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::ProjectRevision;
    use sam_commands::lan::SchedulePreview;
    use std::path::Path;
    pub fn preview_workspace(store: &sam_storage_web::Workspace, id: &str, request: &Request) -> Result<SchedulePreview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn stage_catalog(store: &sam_storage_web::Workspace, request: &CatalogRequest) -> Result<CatalogStage, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_workspace(path: &Path, id: &str, request: &Request, approval: &str) -> Result<ProjectRevision, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_catalog(path: &Path, request: &CatalogRequest, approval: &str) -> Result<serde_json::Value, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn catalog_used_by(store: &sam_storage_web::Workspace, id: &str) -> Result<Vec<Usage>, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod timesheet_approval {
    pub use sam_commands::timesheet_approval::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::timesheets::Book;
    pub fn read(workspace: &sam_storage_web::Workspace, actor: &str) -> Result<Book, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &sam_storage_web::Workspace, actor: &str, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit(workspace: &mut sam_storage_web::Workspace, actor: &str, approval: &PreviewCommit<Request>) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod structure_codes {
    pub use sam_commands::structure_codes::*;
    pub mod enterprise {
        pub use sam_commands::structure_codes::enterprise::*;
        use crate::NOT_IN_BROWSER;
        use sam_commands::lan::PreviewCommit;
        use sam_domain::enterprise_codes::Saved;
        use sam_storage_web::Workspace;
        pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
            Err(NOT_IN_BROWSER.into())
        }
        pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<Saved, String> {
            Err(NOT_IN_BROWSER.into())
        }
    }
}

pub mod global_dictionaries {
    pub use sam_commands::global_dictionaries::*;
    use sam_domain::enterprise_codes::Saved;
    use sam_storage_web::GlobalCalendar;
    /// Every enterprise dictionary of the workspace, read once for a window (a local workspace's, so never read in the browser).
    #[derive(Clone, Debug)]
    pub struct WorkspaceDictionaries {
        pub lists: GlobalDictionaries,
        pub codes: Saved,
        pub calendars: Vec<(String, GlobalCalendar)>,
    }
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_domain::global_dictionaries::GlobalDictionaries;
    use sam_storage_web::Workspace;
    pub fn preview(workspace: &Workspace, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit(workspace: &mut Workspace, commit: PreviewCommit<Request>) -> Result<GlobalDictionaries, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn workspace_view(workspace: &Workspace) -> Result<WorkspaceDictionaries, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod xer_export {
    pub use sam_commands::xer_export::*;
    use super::NOT_IN_BROWSER;
    use std::path::Path;
    pub fn export_from_base(base: sam_storage_web::export_base::StoredExportBase, path: &Path, date: &str, currency: &str, mode: Mode, version: Option<&str>, obs: Option<&sam_domain::obs::Directory>) -> Result<Option<(Preview, Vec<u8>)>, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn build_export_base(workspace: &Path, project: &str) -> Result<bool, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod project_creation {
    pub use sam_commands::project_creation::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::Session;
    use sam_storage_web::Workspace;
    pub fn preview(store: &Workspace, session: &Session) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit(store: &mut Workspace, session: &mut Session, approved: &str) -> Result<i64, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod obs_xer {
    pub use sam_commands::obs_xer::*;
    use super::NOT_IN_BROWSER;
    use sam_domain::obs::Change;
    use sam_domain::obs::Directory;
    pub fn commit_import(store: &mut sam_storage_web::Workspace, change: &Change, approved: &str) -> Result<Directory, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod obs_import {
    pub use sam_commands::obs_import::*;
    use super::NOT_IN_BROWSER;
    use sam_domain::obs::ImportPolicy;
    use sam_domain::workspace::ProjectDocument;
    use sam_storage_web::Workspace;
    pub fn commit_with_policy(store: &mut Workspace, members: Vec<(i64, ProjectDocument)>, policy: ImportPolicy, approved: &str) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview_with_policy(store: &Workspace, members: &[(i64, ProjectDocument)], policy: ImportPolicy) -> Result<Option<Preview>, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub trait FileRequestLocal {
        fn preview_local_workbook(&self, store: &Workspace) -> Result<Preview, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn commit_local_workbook(&self, store: &mut Workspace, approved: &str) -> Result<Preview, String> {
            Err(NOT_IN_BROWSER.into())
        }
    }
    impl FileRequestLocal for FileRequest {}
}

pub mod xer_import_actions {
    pub use sam_commands::xer_import_actions::*;
    use super::NOT_IN_BROWSER;
    use sam_domain::obs::ImportPolicy;
    use sam_exchange::project_import::Preview;
    use sam_storage_web::Workspace;
    use std::collections::BTreeMap;
    pub fn commit_reviewed_with_policy(store: &mut Workspace, previews: Vec<Preview>, choices: &BTreeMap<String, ImportAction>, policy: ImportPolicy, approval: &str) -> Result<ImportOutcome, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn review_with_policy(store: &Workspace, previews: &[Preview], choices: &BTreeMap<String, ImportAction>, policy: ImportPolicy) -> Result<ImportReview, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod step_templates {
    pub use sam_commands::step_templates::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::Session;
    use sam_storage_web::Workspace;
    pub fn adopt(store: &mut Workspace, session: &mut Session) -> Result<Vec<String>, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod external_report {
    pub use sam_commands::external_report::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::Session;
    use sam_storage_web::Workspace;
    pub fn external_report(session: &Session, workspace: Option<&Workspace>) -> Result<ExternalReport, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod baseline_conversion {
    pub use sam_commands::baseline_conversion::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_commands::lan::ProjectRevision;
    use sam_storage_web::Workspace;
    pub fn preview_workspace(workspace: &Workspace, owner: &str, request: &Request) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_workspace(workspace: &mut Workspace, owner: &str, approved: &PreviewCommit<Request>) -> Result<ProjectRevision, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod baseline_network {
    pub use sam_commands::baseline_network::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::lan::PreviewCommit;
    use sam_commands::lan::ProjectRevision;
    pub fn commit_workspace(workspace: &mut sam_storage_web::Workspace, id: &str, approval: &PreviewCommit<Request>) -> Result<ProjectRevision, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod project_checker {
    pub use sam_commands::project_checker::*;
    use super::NOT_IN_BROWSER;
    pub fn read_workspace(workspace: &sam_storage_web::Workspace, request: &Request) -> Result<Report, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

/// Window Analysis and Time Impact read files the page holds and the open project it keeps in memory, with no workspace:
/// they are sam-commands' own (the stand-ins for a workspace's revisions answer in updates.rs).
pub mod window_analysis {
    pub use sam_commands::window_analysis::*;
}

pub mod time_impact {
    pub use sam_commands::time_impact::*;
}

pub mod wbs_xlsx {
    pub use sam_commands::wbs_xlsx::*;
    use super::NOT_IN_BROWSER;
    pub fn local(store: &mut sam_storage_web::Workspace, id: &str, request: &Request, approved: Option<&str>) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod leveling_group {
    pub use sam_commands::leveling_group::*;
    use super::NOT_IN_BROWSER;
    use sam_commands::project_group::ExpectedProject;
    use sam_domain::leveling::GroupLevelingProposal;
    use sam_domain::leveling::GroupLevelingRequest;
    use sam_storage_web::Workspace;
    use std::path::Path;
    pub fn save_options(store: &mut Workspace, request: OptionsRequest) -> Result<OptionsReceipt, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn prepare_leveling(store: &Workspace, request: GroupLevelingRequest) -> Result<GroupLevelingProposal, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn accept_leveling(store: &mut Workspace, proposal: GroupLevelingProposal, backup: &Path) -> Result<Vec<ExpectedProject>, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod project_group {
    pub use sam_commands::project_group::*;
    use sam_exchange::source_group;
    use super::NOT_IN_BROWSER;
    use sam_commands::Session;
    use sam_storage_web::Workspace;
    use std::path::Path;
    pub fn commit(store: &mut Workspace, members: &mut [&mut Session]) -> Result<Vec<SavedProject>, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit_xer_saved(store: &Workspace, request: ExportRequest, path: &Path, approved: &str) -> Result<source_group::Report, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview_xer_saved(store: &Workspace, request: ExportRequest, path: &Path) -> Result<ExportPreview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn persist_options(store: &mut Workspace, members: &mut [&mut Session], source: &str, choice: SavedOptions, preview_sha256: &str) -> Result<Vec<SavedProject>, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview_local_options(store: &Workspace, members: &[&mut Session], source: &str, choice: SavedOptions) -> Result<OptionsPreview, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod project_rename {
    pub use sam_commands::project_rename::*;
    use super::NOT_IN_BROWSER;
    use sam_storage_web::Workspace;
    pub fn workspace_lines(store: &Workspace, old: &str, new: &str) -> Result<Vec<crate::ReviewLine>, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod user_preferences {
    pub use sam_commands::user_preferences::*;
    use super::NOT_IN_BROWSER;
    use sam_domain::user_preferences::Change;
    use sam_domain::user_preferences::Preferences;
    use sam_domain::user_preferences::Preview;
    use sam_storage_web::Workspace;
    pub fn read(workspace: &Workspace) -> Result<Preferences, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn save(workspace: &mut Workspace, change: &Change) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn preview(workspace: &Workspace, change: &Change) -> Result<Preview, String> {
        Err(NOT_IN_BROWSER.into())
    }
    pub fn commit(workspace: &mut Workspace, approval: &crate::lan::PreviewCommit<Change>) -> Result<Saved, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

pub mod spreadsheet_range {
    pub use sam_commands::spreadsheet_range::*;
    use super::NOT_IN_BROWSER;
    pub fn commit_local(store: &mut sam_storage_web::Workspace, project: &str, approval: &crate::lan::PreviewCommit<sam_commands::resource_network::Request>) -> Result<i64, String> {
        Err(NOT_IN_BROWSER.into())
    }
}

/// Methods of `Session` that need a local workspace. Bring this trait into scope where `Session::open` and the others are called.
mod session_local {
    use crate::NOT_IN_BROWSER;
    use sam_commands::*;
    use sam_storage_web::Workspace;
    use std::path::Path;
    use sam_domain::leveling::WorkspaceLevelingProposal;
    use sam_commands::Session;
    pub trait SessionLocal {
        fn open(store: &Workspace, id: &str) -> Result<Self, String> where Self: Sized {
            Err(NOT_IN_BROWSER.into())
        }
        fn open_deferred(store: &Workspace, id: &str) -> Result<Self, String> where Self: Sized {
            Err(NOT_IN_BROWSER.into())
        }
        fn recover(store: &Workspace, id: &str, revision: i64) -> Result<Self, String> where Self: Sized {
            Err(NOT_IN_BROWSER.into())
        }
        fn restore_baseline_project(store: &mut Workspace, owner_id: &str, expected_revision: i64, baseline_id: &str, destination_id: &str) -> Result<(i64, i64), String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn shared_review_lines(&self, store: &Workspace, preview: &ReviewPreview) -> Result<Vec<ReviewLine>, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn save(&mut self, store: &mut Workspace) -> Result<i64, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn restore(&mut self, store: &Workspace, revision: i64) -> Result<(), String> {
            Err(NOT_IN_BROWSER.into())
        }
        /// The browser has no workspace (the type cannot be made), so the Schedule preview runs in memory.
        fn preview_schedule(&self, workspace: Option<&Workspace>, data_date: Option<&str>) -> Result<ReviewPreview, String>;
        fn prepare_workspace_leveling(&self, store: &Workspace, request: &[u8]) -> Result<WorkspaceLevelingProposal, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn other_projects_scope(&self, store: &Workspace, priority_cutoff: u8) -> Result<Option<sam_domain::leveling::ClosedProjectScope>, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn commit_project_rename_preview(&mut self, store: &mut Workspace, preview: ReviewPreview) -> Result<i64, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn commit_conversion_preview(&mut self, store: &mut Workspace, preview: ReviewPreview) -> Result<i64, String> {
            Err(NOT_IN_BROWSER.into())
        }
        fn accept_leveling(&mut self, store: &mut Workspace, proposal: &[u8], backup: &Path) -> Result<i64, String> {
            Err(NOT_IN_BROWSER.into())
        }
    }
    impl SessionLocal for Session {
        fn preview_schedule(&self, _workspace: Option<&Workspace>, data_date: Option<&str>) -> Result<ReviewPreview, String> {
            Session::preview_schedule_standalone(self, data_date)
        }
    }

}
pub use session_local::SessionLocal;
