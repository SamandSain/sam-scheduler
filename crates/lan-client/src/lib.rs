//! Shared transport for the SAM LAN desktop and command-line clients.
pub mod checkout;
pub use checkout::{CheckinStage, CheckoutStage};
pub mod discussion;
pub mod eppm;
pub mod draft;
pub mod funding_dictionary;
pub mod admin_dictionaries;
pub mod offline;
pub mod record_merge;
pub mod ldap;
pub mod project_copy;
pub mod project_rename;
mod planner_profiles;
pub mod reflection_project;
pub mod layouts;
pub mod notify;
pub mod portfolios;
pub mod obs;
pub mod global_security;
mod sign_in_store;
mod exchange_templates;
mod record_commit;
mod timesheet_approvals;
/// The 0.4 features' records on a shared project (r25).
pub mod shared_records;
use reqwest::{
    Certificate, Url,
    blocking::{Client as HttpClient, RequestBuilder, Response},
    header::{ACCEPT, HeaderMap},
    redirect::Policy,
};
use sam_commands::lan::{EditScheduleRequest, GroupLevelingRequest, GroupLevelingReview, GroupProject, OpenGroupRequest, PreviewCommit, PROJECT_VIEW_MEDIA_TYPE, PROJECT_VIEW_V2_MEDIA_TYPE, ProjectRead, ProjectRevision, SchedulePreview, ScheduleRequest};
use sam_commands::lan::{BaselineEditReceipt, BaselineEditRequest, BaselineRestoreReceipt, BaselineRestoreRequest};
use sam_commands::leveling_group::{OptionsReceipt as LevelingOptionsReceipt, OptionsRequest as LevelingOptionsRequest};
use sam_commands::project_group::{Request as GroupScheduleRequest, SavedProject, SharedOptionsRequest};
use serde::{Deserialize, de::DeserializeOwned};
use std::{env, fmt, net::IpAddr, path::Path, time::Duration};

#[derive(Clone)]
pub struct Client {
    http: HttpClient,
    origin: Url,
    token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Viewer,
    Editor,
}

pub struct OpenedProject {
    pub project: ProjectRevision,
    /// Earlier servers omit role metadata.
    pub role: Option<Role>,
}

pub struct OpenedVisibleProject {
    pub read: ProjectRead,
    pub role: Option<Role>,
    pub baseline_match: sam_domain::baselines::MatchMode,
    /// What the account's profile holds on this project (headers `sam-project-access`, `sam-resource-roots`);
    /// `None` from an older server, which gates nothing on the desktop.
    pub access: Option<sam_commands::privilege_templates::ReaderAccess>,
    /// N32: set when the server deferred large text in this full read (the account's Large text data fields
    /// option); `read` then holds `NOT_LOADED` placeholders and must not be edited, copied or exported.
    pub large_text: Option<sam_commands::project_payload::Deferral>,
}

#[derive(Debug)]
pub struct RequestError {
    pub status: Option<u16>,
    pub current_revision: Option<i64>,
    message: String,
}

impl fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RequestError {}

impl RequestError {
    /// A refusal built by the caller, with the status and wording a server response would carry.
    pub fn new(status: Option<u16>, current_revision: Option<i64>, message: impl Into<String>) -> Self {
        Self { status, current_revision, message: message.into() }
    }
}

impl Client {
    pub fn eps_namespaces(&self) -> Result<Vec<String>, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/eps");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn managed_eps(&self, namespace: &str) -> Result<sam_commands::lan::ManagedEps, RequestError> {
        self.project_response(self.send(self.http.get(self.eps_url(namespace)))?)
    }

    /// Ask the server to review a shared EPS change. Nothing is written.
    pub fn preview_eps(
        &self, namespace: &str, request: &sam_commands::lan::EpsRequest,
) -> Result<sam_commands::lan::EpsPreview, RequestError> {
        let mut url = self.eps_url(namespace);
        url.set_path("/api/v1/eps/directory/preview");
        self.project_response(self.send(self.http.post(url).json(request))?)
    }

    /// Commit exactly the approved Preview of a shared EPS change.
    pub fn commit_eps(
        &self, namespace: &str, approval: &PreviewCommit<sam_commands::lan::EpsRequest>,
) -> Result<sam_commands::lan::ManagedEps, RequestError> {
        let request = self.http.post(self.eps_url(namespace)).json(approval);
        let sent = record_commit::body_bytes(&request);
        let result = self.send(request).and_then(|response| self.project_response(response));
        self.after_record_commit(result, "/api/v1/eps/directory", &[("namespace", namespace)], sent.as_deref())
    }

    fn eps_url(&self, namespace: &str) -> Url {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/eps/directory");
        url.query_pairs_mut().append_pair("namespace", namespace);
        url
    }

    pub fn enterprise_codes(&self) -> Result<sam_domain::enterprise_codes::Saved, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/enterprise-codes");
        self.project_response(self.send(self.http.get(url))?)
    }

    /// One read of an administration resource (SAM job services). The path starts with /api/v1/admin/.
    pub fn admin_get<T: DeserializeOwned>(&self, path: &str) -> Result<T, RequestError> {
        let url = self.admin_url(path)?;
        self.project_response(self.send(self.http.get(url))?)
    }

    /// One write to an administration resource. A commit whose answer is lost has an unknown outcome:
    /// read the job or its runs again with admin_get before sending it a second time. For the company-wide
    /// records saved by one revision (and company calendars) the client reads them again itself and says
    /// what the server holds (record_commit, ADMINISTRATION-010).
    pub fn admin_post<T: DeserializeOwned>(&self, path: &str, body: &impl serde::Serialize) -> Result<T, RequestError> {
        let url = self.admin_url(path)?;
        let request = self.http.post(url).json(body);
        let sent = if record_commit::watched(path) { record_commit::body_bytes(&request) } else { None };
        let result = self.send(request).and_then(|response| self.project_response(response));
        self.after_record_commit(result, path, &[], sent.as_deref())
    }

    /// The company (Global) calendars of a migration namespace with the projects bound to each (administrator).
    pub fn company_calendars<T: DeserializeOwned>(&self, namespace: &str) -> Result<T, RequestError> {
        let mut url = self.admin_url("/api/v1/admin/company-calendars")?;
        url.query_pairs_mut().append_pair("namespace", namespace);
        self.project_response(self.send(self.http.get(url))?)
    }
    pub fn company_calendar_used_by(&self, namespace: &str, calendar_id: &str) -> Result<Vec<sam_commands::calendars::Usage>, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/company-calendar-used-by");
        url.query_pairs_mut().append_pair("namespace", namespace).append_pair("calendar_id", calendar_id);
        self.project_response(self.send(self.http.get(url))?)
    }

    /// The server's Preview of a reviewed company calendar request; writes nothing.
    pub fn preview_company_calendar<B: serde::Serialize, T: DeserializeOwned>(&self, request: &B) -> Result<T, RequestError> {
        self.admin_post("/api/v1/admin/company-calendars-preview", request)
    }
    /// Commit exactly the reviewed request a Preview approved.
    pub fn commit_company_calendar<B: serde::Serialize, T: DeserializeOwned>(&self, request: &B, approval: &str) -> Result<T, RequestError> {
        #[derive(serde::Serialize)]
        struct Commit<'a, B> {
            request: &'a B,
            approval: &'a str,
        }
        self.admin_post("/api/v1/admin/company-calendars", &Commit { request, approval })
    }

    /// One read of the signed-in account's own identity resources: the consent notice (/api/v1/consent) and the
    /// stored personal information (/api/v1/me/personal-info). Any enabled account may read them.
    pub fn account_get<T: DeserializeOwned>(&self, path: &str) -> Result<T, RequestError> {
        let url = self.account_url(path)?;
        self.project_response(self.send(self.http.get(url))?)
    }

    /// One write to the signed-in account's own identity resources: acknowledging the consent notice
    /// (/api/v1/consent/acknowledge). Acknowledging twice is harmless.
    pub fn account_post<T: DeserializeOwned>(&self, path: &str, body: &impl serde::Serialize) -> Result<T, RequestError> {
        let url = self.account_url(path)?;
        self.project_response(self.send(self.http.post(url).json(body))?)
    }

    fn account_url(&self, path: &str) -> Result<Url, RequestError> {
        if !matches!(path, "/api/v1/consent" | "/api/v1/consent/acknowledge" | "/api/v1/me/personal-info" | "/api/v1/me/preferences" | "/api/v1/me/preferences/preview" | "/api/v1/me/preferences/commit" | "/api/v1/me/mail" | "/api/v1/me/mail/test" | "/api/v1/preferences" | "/api/v1/me/password-preview" | "/api/v1/me/password") {
            return Err(RequestError::new(None, None, "Account requests use /api/v1/consent, /api/v1/me/personal-info or /api/v1/me/preferences."));
        }
        self.origin.join(path).map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))
    }

    fn admin_url(&self, path: &str) -> Result<Url, RequestError> {
        if !path.starts_with("/api/v1/admin/") {
            return Err(RequestError::new(None, None, "Administration requests use /api/v1/admin/ paths."));
        }
        self.origin.join(path).map_err(|error| RequestError::new(None, None, format!("Invalid SAM server URL: {error}")))
    }

    pub fn project_checker(&self, request: &sam_commands::project_checker::Request) -> Result<sam_commands::project_checker::Report, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/project-checker");
        self.project_response(self.send(self.http.post(url).json(request))?)
    }

    pub fn check_schedule(&self, project: &str, settings: &sam_domain::check_schedule::Settings) -> Result<sam_commands::ScheduleCheckReport, RequestError> {
        let url = self.project_url(project, Some("check-schedule"))?;
        self.project_response(self.send(self.http.post(url).json(settings))?)
    }

    pub fn project_catalog(&self) -> Result<sam_commands::lan::ProjectCatalog, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/projects");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn cpp_templates(&self) -> Result<sam_domain::cpp::Library, RequestError> {
        let url = self.origin.join("/api/v1/cpp-templates").expect("valid fixed CPP URL");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn preview_cpp_templates(&self, change: &sam_domain::cpp::Change) -> Result<sam_domain::cpp::Review, RequestError> {
        self.admin_post("/api/v1/admin/cpp-templates-preview", change)
    }

    pub fn commit_cpp_templates(
        &self, approval: &PreviewCommit<sam_domain::cpp::Change>,
) -> Result<sam_domain::cpp::Library, RequestError> {
        self.admin_post("/api/v1/admin/cpp-templates", approval)
    }

    pub fn preview_cpp(
        &self, id: &str, request: &sam_commands::cpp_export::Request,
) -> Result<sam_commands::cpp_export::Preview, RequestError> {
        let url = self.project_url(id, Some("cpp-export-preview"))?;
        self.project_response(self.send(self.http.post(url).json(request))?)
    }

    pub fn read_cpp(
        &self, id: &str, approval: &PreviewCommit<sam_commands::cpp_export::Request>,
) -> Result<Vec<u8>, RequestError> {
        use std::io::Read;
        let url = self.project_url(id, Some("cpp-export"))?;
        let response = self.send(self.http.post(url).json(approval))?;
        if !response.status().is_success() {
            return self.project_response(response);
        }
        let limit = sam_commands::MAX_FILE_BYTES;
        let mut bytes = Vec::new();
        response.take(limit + 1).read_to_end(&mut bytes)
.map_err(|e| RequestError::new(None, None, format!("Could not read the CPP package: {e}")))?;
        if bytes.len() as u64 > limit {
            return Err(RequestError::new(None, None, "The CPP package exceeds the download limit."));
        }
        Ok(bytes)
    }
    pub fn from_env(origin: &str) -> Result<Self, String> {
        if let Ok(token) = env::var("SAM_LAN_TOKEN") {
            return Self::with_token(origin, &token);
        }
        Self::from_saved_session(origin)
    }

    /// A client for one account token (a second client of the same project, or a test double).
    pub fn with_token(origin: &str, token: &str) -> Result<Self, String> {
        let origin = server_origin(origin)?;
        let token = token.to_owned();
        if token.len() != 64
            || !token
.bytes()
.all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("SAM_LAN_TOKEN must be the 64-character token for this SAM account.".into());
        }
        Ok(Self { http: http_client()?, origin, token })
    }

    pub fn open(&self, id: &str) -> Result<OpenedProject, RequestError> {
        let response = self.open_response(id, false)?;
        let role = project_role(response.headers());
        let project = self.project_response(response)?;
        Ok(OpenedProject { project, role })
    }

    /// The server's stored XER export of the project's current head, or None when the server has none, is
    /// older than the route, or the reply cannot be trusted: the caller then opens the project and builds the export.
    pub fn export_base(&self, id: &str) -> Option<sam_commands::xer_export::StoredExportBase> {
        let response = self.send(self.http.get(self.project_url(id, Some("export-base")).ok()?)).ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        sam_commands::xer_export::decode_base_wire(&response.bytes().ok()?).ok()
    }

    pub fn open_visible(&self, id: &str) -> Result<OpenedVisibleProject, RequestError> {
        self.visible_read(id, self.open_response(id, true)?)
    }

    /// N32/N33: as `open_visible`, offering to take large text on demand. The server defers only for an account whose
    /// Large text data fields option is on and only in a full read; otherwise this is exactly `open_visible`.
    pub fn open_visible_deferred(&self, id: &str) -> Result<OpenedVisibleProject, RequestError> {
        let request = self.http.get(self.project_url(id, None)?).header(ACCEPT, format!(
            "{PROJECT_VIEW_V2_MEDIA_TYPE}, {PROJECT_VIEW_MEDIA_TYPE}, {}",
            sam_commands::project_payload::PROJECT_DEFERRED_MEDIA_TYPE
));
        self.visible_read(id, self.send(request)?)
    }

    fn visible_read(&self, id: &str, response: Response) -> Result<OpenedVisibleProject, RequestError> {
        let role = project_role(response.headers());
        let access = reader_access(response.headers());
        let baseline_match = match response.headers().get("sam-baseline-match").and_then(|value| value.to_str().ok()) {
            Some("guid") => sam_domain::baselines::MatchMode::Guid,
            _ => sam_domain::baselines::MatchMode::ActivityId,
        };
        let deferred = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok())
.is_some_and(|value| value.trim().eq_ignore_ascii_case(sam_commands::project_payload::PROJECT_DEFERRED_MEDIA_TYPE));
        if !deferred {
            let read = self.project_response(response)?;
            return Ok(OpenedVisibleProject { read, role, access, baseline_match, large_text: None });
        }
        let opened: sam_commands::project_payload::DeferredRevision = self.project_response(response)?;
        let large_text = opened.large_text;
        if large_text.revision != opened.revision || large_text.project_id != id
            || opened.state.document.input.project.id != id || large_text.objects.is_empty()
        {
            return Err(RequestError::new(None, None, "The server returned a deferred read for a different project or revision."));
        }
        let read = ProjectRead::Full(Box::new(ProjectRevision { revision: opened.revision, state: opened.state }));
        Ok(OpenedVisibleProject { read, role, access, baseline_match, large_text: Some(large_text) })
    }

    pub fn performance_fields<T: DeserializeOwned>(&self, id: &str) -> Result<T, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("performance-fields"))?))?)
    }

    pub fn performance_csv(&self, id: &str) -> Result<String, RequestError> {
        let mut url = self.project_url(id, Some("performance-fields"))?;
        url.query_pairs_mut().append_pair("csv", "true");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn role_limits(&self, id: &str, request: &sam_domain::usage_grid::Request)
        -> Result<sam_commands::usage_grid::role_limits::RoleLimits, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("role-limits"))?).json(request))?)
    }

    pub fn project_detail(&self, id: &str, request: &sam_commands::project_payload::Request)
        -> Result<sam_commands::project_payload::Payload, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("project-detail"))?).json(request))?)
    }

    /// The layouts this account can see on a project: the ones shared with the project and its own.
    pub fn shared_layouts(&self, id: &str) -> Result<sam_commands::shared_layouts::Listing, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("layouts"))?))?)
    }
    /// Ask the server to review a change to a layout shared with the project. Nothing is written.
    pub fn preview_shared_layout(&self, id: &str, request: &sam_commands::shared_layouts::Request) -> Result<sam_commands::shared_layouts::Preview, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("layouts-preview"))?).json(request))?)
    }
    /// Commit exactly the approved Preview. A commit whose answer is lost has an unknown outcome:
    /// list the layouts again before sending it a second time.
    pub fn commit_shared_layout(&self, id: &str, approval: &PreviewCommit<sam_commands::shared_layouts::Request>) -> Result<sam_commands::shared_layouts::Receipt, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("layouts"))?).json(approval))?)
    }
    /// Save a layout you keep for yourself (or copy a shared one to yourself), with its expected revision.
    pub fn save_own_layout(&self, id: &str, request: &sam_commands::shared_layouts::Request) -> Result<sam_commands::shared_layouts::Receipt, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("layouts-own"))?).json(request))?)
    }

    /// The saved reports of a shared project (INTERFACE-020 part 2).
    pub fn shared_reports(&self, id: &str) -> Result<sam_commands::shared_reports::Listing, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("reports"))?))?)
    }
    /// Create, replace or delete one saved report with its expected revision (needs the layout-sharing privilege).
    pub fn save_shared_report(&self, id: &str, request: &sam_commands::shared_reports::Request) -> Result<sam_commands::shared_reports::Receipt, RequestError> {
        self.project_response(self.send(self.http.post(self.project_url(id, Some("reports"))?).json(request))?)
    }
    pub fn preview_shared_report(&self, id: &str, request: &sam_commands::shared_reports::Request) -> Result<sam_commands::shared_reports::Review, RequestError> {
        self.edit_request(id, "reports-preview", request)
    }
    pub fn commit_shared_report(&self, id: &str, approval: &PreviewCommit<sam_commands::shared_reports::Request>) -> Result<sam_commands::shared_reports::Receipt, RequestError> {
        self.edit_request(id, "reports-reviewed", approval)
    }
    /// Run a saved report on the project's current saved state; the server returns the sheet (`sam_report_sheet_v1`) as JSON.
    pub fn run_shared_report(&self, id: &str, name: &str) -> Result<sam_commands::ReportSheet, RequestError> {
        let body = sam_commands::shared_reports::RunRequest { name: name.into() };
        self.project_response(self.send(self.http.post(self.project_url(id, Some("reports-run"))?).json(&body))?)
    }

    pub fn edit_baselines(&self, id: &str, request: &BaselineEditRequest) -> Result<BaselineEditReceipt, RequestError> {
        let r=sam_commands::baseline_network::legacy(request);
        let current=self.open(id)?.project;
        if current.revision!=request.expected_revision{return Err(RequestError{status:Some(409),current_revision:Some(current.revision),message:format!("SAM LAN 409 revision_conflict. Current revision {}.",current.revision)});}
        let (expected,_)=sam_commands::baseline_network::preview(current,&r).map_err(|message|RequestError{status:None,current_revision:None,message})?;
        let actual=self.preview_baselines(id,&r)?;
        let actual_identity=sam_commands::baseline_network::identity(&r,&actual.project.state,&actual.baseline_report).map_err(|message|RequestError{status:None,current_revision:None,message})?;
        if actual.project.revision!=r.expected_revision || actual.preview_sha256!=actual_identity || actual.preview_sha256!=expected.preview_sha256{return Err(RequestError{status:Some(409),current_revision:None,message:"SAM LAN 409 preview_mismatch. Baseline maintenance differs from the requested operation. Refresh and Preview again.".into()});}
        let baseline_id=match &request.operation{sam_commands::lan::BaselineEdit::Capture{..}=>actual.baseline_report.captured_id.clone(),sam_commands::lan::BaselineEdit::ImportFromSource|sam_commands::lan::BaselineEdit::ImportSelected{..}=>actual.baseline_report.imported_ids.last().cloned(),sam_commands::lan::BaselineEdit::Copy{..}=>actual.baseline_report.copied_ids.last().cloned(),sam_commands::lan::BaselineEdit::Update{..}|sam_commands::lan::BaselineEdit::Rename{..}=>actual.baseline_report.replaced.last().map(|r|r.to.clone()),sam_commands::lan::BaselineEdit::Assign{baseline_id,..}=>baseline_id.clone()};
        let saved=self.commit_baselines(id,&PreviewCommit{request:r,preview_sha256:actual.preview_sha256})?;
        Ok(BaselineEditReceipt{revision:saved.revision,baseline_id})
    }

    pub fn preview_baselines(&self,id:&str,r:&sam_commands::baseline_network::Request)->Result<sam_commands::baseline_network::Preview,RequestError>{self.edit_request(id,"baseline-maintenance-preview",r)}
    pub fn commit_baselines(&self,id:&str,r:&PreviewCommit<sam_commands::baseline_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"baseline-maintenance",r)}

    pub fn preview_baseline_conversion(&self, id: &str, request: &sam_commands::baseline_conversion::Request) -> Result<sam_commands::baseline_conversion::Preview, RequestError> {
        self.edit_request(id, "baseline-conversion-preview", request)
    }

    pub fn commit_baseline_conversion(&self, id: &str, approval: &PreviewCommit<sam_commands::baseline_conversion::Request>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "baseline-conversion", approval)
    }

    pub fn restore_baseline(&self, id: &str, request: &BaselineRestoreRequest) -> Result<BaselineRestoreReceipt, RequestError> {
        self.edit_request(id, "restore-baseline", request)
    }

    pub fn edit_and_schedule(
        &self,
        id: &str,
        request: &EditScheduleRequest,
) -> Result<ProjectRevision, RequestError> {
        let preview_sha256: String = self.edit_request(id, "edit-schedule-preview", request)?;
        self.commit_edit(id, request, &preview_sha256)
    }

    pub fn commit_edit(
        &self, id: &str, request: &EditScheduleRequest, preview_sha256: &str,
) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "edit-schedule", &PreviewCommit {
            request, preview_sha256: preview_sha256.into(),
        })
    }

    pub fn preview_schedule(&self, id: &str, request: &ScheduleRequest) -> Result<SchedulePreview, RequestError> {
        self.edit_request(id, "schedule-preview", request)
    }

    pub fn preview_finance(&self,id:&str,request:&sam_commands::finance_network::Request)->Result<sam_commands::finance_network::Preview,RequestError>{self.edit_request(id,"finance-network-preview",request)}
    pub fn commit_finance(&self,id:&str,request:&PreviewCommit<sam_commands::finance_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"finance-network",request)}
    pub fn preview_udfs(&self,id:&str,request:&sam_commands::subject_udf::Request)->Result<sam_commands::subject_udf::Preview,RequestError>{self.edit_request(id,"udfs-preview",request)}
    pub fn commit_udfs(&self,id:&str,request:&PreviewCommit<sam_commands::subject_udf::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"udfs",request)}
    pub fn preview_codes(&self,id:&str,request:&sam_commands::structure_codes::Request)->Result<sam_commands::structure_codes::Preview,RequestError>{self.edit_request(id,"codes-preview",request)}
    pub fn commit_codes(&self,id:&str,request:&PreviewCommit<sam_commands::structure_codes::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"codes",request)}
    pub fn preview_activity_codes(&self,id:&str,request:&sam_commands::activity_code_definitions::Request)->Result<sam_commands::activity_code_definitions::Preview,RequestError>{self.edit_request(id,"activity-codes-preview",request)}
    pub fn commit_activity_codes(&self,id:&str,request:&PreviewCommit<sam_commands::activity_code_definitions::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"activity-codes",request)}
    pub fn preview_activity_udfs(&self,id:&str,request:&sam_commands::activity_udf_definitions::Request)->Result<sam_commands::activity_udf_definitions::Preview,RequestError>{self.edit_request(id,"activity-udfs-preview",request)}
    pub fn commit_activity_udfs(&self,id:&str,request:&PreviewCommit<sam_commands::activity_udf_definitions::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"activity-udfs",request)}
    pub fn preview_global_change(&self,id:&str,request:&sam_commands::global_change::Request)->Result<sam_commands::global_change::Preview,RequestError>{self.edit_request(id,"global-change-preview",request)}
    pub fn commit_global_change(&self,id:&str,request:&PreviewCommit<sam_commands::global_change::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"global-change",request)}
    pub fn preview_reflection(&self,id:&str,request:&sam_commands::reflections::Request)->Result<sam_commands::reflections::Preview,RequestError>{self.edit_request(id,"reflection-preview",request)}
    pub fn commit_reflection(&self,id:&str,request:&PreviewCommit<sam_commands::reflections::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"reflection",request)}
    pub fn preview_summary(&self,id:&str,request:&sam_commands::summaries::Request)->Result<sam_commands::summaries::Preview,RequestError>{self.edit_request(id,"summary-preview",request)}
    pub fn commit_summary(&self,id:&str,request:&PreviewCommit<sam_commands::summaries::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"summary",request)}
    pub fn preview_thresholds(&self,id:&str,request:&sam_commands::thresholds::Request)->Result<sam_commands::thresholds::Preview,RequestError>{self.edit_request(id,"thresholds-preview",request)}
    pub fn commit_thresholds(&self,id:&str,request:&PreviewCommit<sam_commands::thresholds::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"thresholds",request)}
    /// Project Details (STRUCTURE-016, -017, responsible managers STRUCTURE-004): the reviewed project-record route.
    pub fn preview_project_record(&self,id:&str,request:&sam_commands::project_record::Request)->Result<sam_commands::project_record::Preview,RequestError>{self.edit_request(id,"project-record-preview",request)}
    pub fn commit_project_record(&self,id:&str,request:&PreviewCommit<sam_commands::project_record::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"project-record",request)}
    pub fn preview_risks(&self,id:&str,request:&sam_commands::risk_network::Request)->Result<sam_commands::risk_network::Preview,RequestError>{self.edit_request(id,"risks-preview",request)}
    pub fn commit_risks(&self,id:&str,request:&PreviewCommit<sam_commands::risk_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"risks",request)}
    pub fn preview_top_down(&self,id:&str,request:&sam_commands::top_down_network::Request)->Result<sam_commands::top_down_network::Preview,RequestError>{self.edit_request(id,"top-down-preview",request)}
    pub fn commit_top_down(&self,id:&str,request:&PreviewCommit<sam_commands::top_down_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"top-down",request)}
    pub fn preview_controls(&self,id:&str,request:&sam_commands::controls_network::Request)->Result<sam_commands::controls_network::Preview,RequestError>{self.edit_request(id,"controls-network-preview",request)}
    pub fn commit_controls(&self,id:&str,request:&PreviewCommit<sam_commands::controls_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"controls-network",request)}
    pub fn preview_costs(&self,id:&str,request:&sam_commands::cost_network::Request)->Result<sam_commands::cost_network::Preview,RequestError>{self.edit_request(id,"cost-network-preview",request)}
    pub fn commit_costs(&self,id:&str,request:&PreviewCommit<sam_commands::cost_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"cost-network",request)}
    pub fn preview_resources(&self,id:&str,request:&sam_commands::resource_network::Request)->Result<sam_commands::resource_network::Preview,RequestError>{self.edit_request(id,"resource-network-preview",request)}
    pub fn commit_resources(&self,id:&str,request:&PreviewCommit<sam_commands::resource_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"resource-network",request)}
    pub fn preview_availability(&self,id:&str,request:&sam_commands::resource_network::Request)->Result<sam_commands::resource_network::Preview,RequestError>{self.edit_request(id,"resource-availability-preview",request)}
    pub fn commit_availability(&self,id:&str,request:&PreviewCommit<sam_commands::resource_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"resource-availability",request)}
    pub fn preview_distribution(&self,id:&str,request:&sam_commands::resource_network::Request)->Result<sam_commands::resource_network::Preview,RequestError>{self.edit_request(id,"resource-distribution-preview",request)}
    pub fn commit_distribution(&self,id:&str,request:&PreviewCommit<sam_commands::resource_network::Request>)->Result<ProjectRevision,RequestError>{self.edit_request(id,"resource-distribution",request)}
    pub fn preview_wbs_xlsx(&self, id: &str, request: &sam_commands::wbs_xlsx::Request) -> Result<sam_commands::wbs_xlsx::Preview, RequestError> {
        self.edit_request(id, "wbs-xlsx-preview", request)
    }

    pub fn commit_wbs_xlsx(&self, id: &str, request: &PreviewCommit<sam_commands::wbs_xlsx::Request>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "wbs-xlsx", request)
    }

    pub fn preview_wbs(&self, id: &str, request: &sam_commands::wbs::Request) -> Result<SchedulePreview, RequestError> {
        self.edit_request(id, "wbs-preview", request)
    }

    pub fn commit_wbs(&self, id: &str, request: &PreviewCommit<sam_commands::wbs::Request>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "wbs", request)
    }

    pub fn preview_activity_network(&self, id: &str, request: &sam_commands::activity_network::Request) -> Result<SchedulePreview, RequestError> {
        self.edit_request(id, "activity-network-preview", request)
    }

    pub fn commit_activity_network(&self, id: &str, request: &PreviewCommit<sam_commands::activity_network::Request>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "activity-network", request)
    }

    pub fn preview_calendars(&self, id: &str, request: &sam_commands::calendars::Request) -> Result<SchedulePreview, RequestError> {
        self.edit_request(id, "calendars-preview", request)
    }
    pub fn calendar_used_by(&self, id: &str, calendar_id: &str) -> Result<Vec<sam_commands::calendars::Usage>, RequestError> {
        let mut url = self.project_url(id, Some("calendar-used-by"))?;
        url.query_pairs_mut().append_pair("calendar_id", calendar_id);
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn calendar_conversion(&self, id: &str, request: &sam_commands::calendars::ConversionRequest) -> Result<sam_commands::calendars::Conversion, RequestError> {
        self.edit_request(id, "calendar-conversion", request)
    }

    pub fn commit_calendars(&self, id: &str, request: &PreviewCommit<sam_commands::calendars::Request>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "calendars", request)
    }

    pub fn commit_schedule(&self, id: &str, request: &PreviewCommit<ScheduleRequest>) -> Result<ProjectRevision, RequestError> {
        self.edit_request(id, "schedule", request)
    }

    pub fn schedule_group(&self, request: &GroupScheduleRequest) -> Result<Vec<SavedProject>, RequestError> {
        let preview_sha256: String = self.group_request("schedule-preview", request)?;
        self.commit_group(&PreviewCommit { request: request.clone(), preview_sha256 })
    }

    pub fn commit_group(&self, request: &PreviewCommit<GroupScheduleRequest>) -> Result<Vec<SavedProject>, RequestError> {
        self.group_request("schedule", request)
    }

    pub fn preview_group_options(&self, request: &SharedOptionsRequest) -> Result<sam_commands::project_group::OptionsPreview, RequestError> {
        self.group_request("options-preview", request)
    }

    /// Options-only save for the group. Nothing is calculated.
    pub fn save_group_options(&self, request: &PreviewCommit<SharedOptionsRequest>) -> Result<Vec<SavedProject>, RequestError> {
        self.group_request("options", request)
    }

    pub fn open_group(&self, projects: Vec<String>) -> Result<Vec<GroupProject>, RequestError> {
        self.group_request("open", &OpenGroupRequest { projects })
    }

    pub fn preview_conversion(&self, request: &sam_commands::compat_conversion::Request) -> Result<sam_commands::compat_conversion::Preview, RequestError> {
        self.group_request("conversion-preview", request)
    }

    pub fn commit_conversion(&self, request: &PreviewCommit<sam_commands::compat_conversion::Request>) -> Result<Vec<SavedProject>, RequestError> {
        self.group_request("conversion", request)
    }

    pub fn save_group_leveling_options(&self, request: &LevelingOptionsRequest) -> Result<LevelingOptionsReceipt, RequestError> {
        self.group_request("leveling-options", request)
    }

    pub fn preview_group_leveling(&self, request: &GroupLevelingRequest) -> Result<GroupLevelingReview, RequestError> {
        self.group_request("leveling-preview", request)
    }

    pub fn accept_group_leveling(&self, request: &PreviewCommit<GroupLevelingRequest>) -> Result<Vec<SavedProject>, RequestError> {
        self.group_request("leveling", request)
    }

    fn group_request<T: DeserializeOwned>(
        &self, operation: &str, request: &impl serde::Serialize,
) -> Result<T, RequestError> {
        let url = self.origin.join(&format!("/api/v1/project-groups/{operation}")).map_err(|error| RequestError {
            status: None,
            current_revision: None,
            message: format!("Invalid SAM server URL: {error}"),
        })?;
        let request = self.http.post(url).json(request);
        let saved_from = if operation.ends_with("preview") { None } else { commit_revisions(&request, None) };
        let result = self.send(request).and_then(|response| self.project_response(response));
        self.after_commit(result, saved_from)
    }

    /// A commit whose answer never arrived (or arrived unreadable) has an unknown outcome. Read
    /// the head again and say plainly whether the save landed, instead of leaving the user to guess.
    fn after_commit<T>(
        &self, result: Result<T, RequestError>, saved_from: Option<Vec<(String, i64)>>,
) -> Result<T, RequestError> {
        let (Err(error), Some(saved_from)) = (&result, saved_from) else { return result };
        if !outcome_unknown(error) {
            return result;
        }
        let mut lines = Vec::new();
        let mut head_seen = None;
        for (project, before) in &saved_from {
            match self.open(project) {
                Ok(opened) => {
                    head_seen = Some(opened.project.revision);
                    // The client holds only the request, not the approved state, so it cannot tie a moved head
                    // to its own change: `None` makes the statement say so instead of saying Saved.
                    lines.push(save_status_sentence(project, *before, opened.project.revision, None));
                }
                Err(check) => lines.push(format!(
                    "The outcome for {project} could not be checked ({check}). When the server answers, run lan save-status SERVER_ORIGIN {project} {before} [APPROVED_STATE]. APPROVED_STATE is the digest of the approved Preview's state, or the saved Preview file."
)),
            }
        }
        if lines.is_empty() {
            lines.push("The outcome is unknown. Open the project again and compare its revision with the one you previewed before saving.".into());
        }
        let message = format!("{} {}", error.message.trim_end(), lines.join(" "));
        Err(RequestError { status: error.status, current_revision: head_seen.or(error.current_revision), message })
    }

    /// Says plainly whether a save made from `before_revision` is stored, from the server's head.
    pub fn save_status(&self, id: &str, before_revision: i64, approved_state_digest: Option<&str>) -> Result<String, RequestError> {
        let opened = self.open(id)?;
        let approved = approved_state_digest
.map(|approved| sam_commands::lan::state_digest(&opened.project.state).is_ok_and(|stored| stored == approved));
        Ok(save_status_sentence(id, before_revision, opened.project.revision, approved))
    }

    fn project_url(&self, id: &str, action: Option<&str>) -> Result<Url, RequestError> {
        let mut url = self.origin.clone();
        {
            let mut path = url.path_segments_mut().map_err(|_| RequestError {
                status: None,
                current_revision: None,
                message: "Invalid SAM server URL.".into(),
            })?;
            path.extend(["api", "v1", "projects", id]);
            if let Some(action) = action {
                path.push(action);
            }
        }
        Ok(url)
    }

    fn open_response(&self, id: &str, supports_view: bool) -> Result<Response, RequestError> {
        let mut request = self.http.get(self.project_url(id, None)?);
        if supports_view {
            request = request.header(ACCEPT, format!("{PROJECT_VIEW_V2_MEDIA_TYPE}, {PROJECT_VIEW_MEDIA_TYPE}"));
        }
        self.send(request)
    }

    fn edit_request<T: DeserializeOwned>(
        &self, id: &str, action: &str, data: &impl serde::Serialize,
) -> Result<T, RequestError> {
        let request = self.http.post(self.project_url(id, Some(action))?).json(data);
        let saved_from = if action.ends_with("preview") { None } else { commit_revisions(&request, Some(id)) };
        let result = self.send(request).and_then(|response| self.project_response(response));
        self.after_commit(result, saved_from)
    }

    fn send(&self, request: RequestBuilder) -> Result<Response, RequestError> {
        let prepared = request.bearer_auth(&self.token).build().map_err(|error| RequestError {
            status: None, current_revision: None,
            message: format!("Prepare SAM LAN request: {error}").replace(&self.token, "[redacted]"),
        })?;
        let limit = sam_domain::request_policy::limit_for_path(prepared.url().path());
        if prepared.body().and_then(reqwest::blocking::Body::as_bytes).is_some_and(|body| body.len() > limit) {
            return Err(RequestError { status: Some(413), current_revision: None,
                message: format!("SAM LAN 413 request_too_large. {}", sam_domain::request_policy::refusal(limit)) });
        }
        self.http.execute(prepared).map_err(|error| RequestError {
            status: None, current_revision: None,
            message: format!("Connect to SAM LAN: {error}{}", if error.is_connect() { "" } else { MAY_HAVE_ARRIVED })
.replace(&self.token, "[redacted]"),
        })
    }

    fn project_response<T: DeserializeOwned>(&self, response: Response) -> Result<T, RequestError> {
        let status = response.status();
        if status.is_success() {
            return response.json().map_err(|error| RequestError {
                status: Some(status.as_u16()),
                current_revision: None,
                message: format!("Invalid SAM project response: {error}")
.replace(&self.token, "[redacted]"),
            });
        }
        let Ok(body) = response.json::<ApiError>() else {
            return Err(RequestError {
                status: Some(status.as_u16()),
                current_revision: None,
                message: if status.as_u16() == 413 {
                    "SAM LAN 413 request_too_large. The server or proxy refused the request size. Split the changes and Preview again.".into()
                } else { format!("SAM LAN request failed with HTTP {}.", status.as_u16()) },
            });
        };
        let revision = body.current_revision.map_or_else(String::new, |revision| {
            format!(" Current revision {revision}.")
        });
        let message = format!(
            "SAM LAN {} {}. {}{revision}",
            status.as_u16(),
            body.error,
            body.message
);
        Err(RequestError {
            status: Some(status.as_u16()),
            current_revision: body.current_revision,
            message: message.replace(&self.token, "[redacted]"),
        })
    }
}

/// Added to a transport error that happened after the request was sent, so the save may have landed.
const MAY_HAVE_ARRIVED: &str = " The request may have reached the server.";

/// True when a commit's answer is missing or unusable: the request may have been applied.
fn outcome_unknown(error: &RequestError) -> bool {
    match error.status {
        None => error.message.contains(MAY_HAVE_ARRIVED),
        Some(status) if status >= 500 => true,
        Some(_) => error.message.starts_with("Invalid SAM project response"),
    }
}

/// The plain statement of what the server holds, compared with the revision the save started from.
/// "Saved" needs the approved state: the stored head must be exactly it. Same text as sam-storage.
fn save_status_sentence(project: &str, before: i64, head: i64, approved: Option<bool>) -> String {
    let many = if head > before + 1 { ", more than one save since your Preview" } else { "" };
    if head < before {
        return format!("{project} is at revision {head}, older than the revision {before} you saved from. Open it again before saving.");
    }
    match (approved, head == before) {
        (Some(true), false) => format!("Saved: your change is stored. {project} moved from revision {before} to revision {head}. Do not send the old approval again; run a fresh Preview if more changes are needed."),
        (Some(true), true) => format!("Not saved: {project} is still at revision {head}, and it already holds the approved state, so nothing needed to change."),
        (_, true) => format!("Not saved: {project} is still at revision {head}, as it was before the save. Run a fresh Preview and commit that. While nothing else has changed, sending the same approval again would also commit, because it still matches."),
        (Some(false), false) => format!("Not saved: your change is not stored. Another change was saved since your Preview: {project} moved from revision {before} to revision {head}{many}. Open it and check its history. Sending the old approval again is refused with nothing written; to make your change, run a fresh Preview."),
        (None, false) => format!("Not confirmed: {project} moved from revision {before} to revision {head}{many}. That may be your save or another person's save, and the revision numbers cannot tell which. Check again with the approved state's digest (or the saved Preview file) to learn whether your change is stored, or open its history. Sending the old approval again is refused with nothing written."),
    }
}

#[derive(Deserialize)]
struct CommitProbe {
    #[serde(default)]
    preview_sha256: Option<String>,
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    request: Option<InnerProbe>,
}

#[derive(Deserialize)]
struct InnerProbe {
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    projects: Option<Vec<MemberProbe>>,
}

#[derive(Deserialize)]
struct MemberProbe {
    id: String,
    revision: i64,
}

/// When the prepared request is a commit (it carries an approval or an expected revision), the
/// projects and revisions it saves from. `Some(empty)` means a commit with no revision to compare.
fn commit_revisions(request: &RequestBuilder, project: Option<&str>) -> Option<Vec<(String, i64)>> {
    let body = request.try_clone()?.build().ok()?;
    let bytes = body.body()?.as_bytes()?;
    let probe: CommitProbe = sam_domain::strict_json::parse(bytes).ok()?;
    if probe.preview_sha256.is_none() && probe.expected_revision.is_none() {
        return None;
    }
    let inner = probe.request;
    let mut revisions = Vec::new();
    if let Some(members) = inner.as_ref().and_then(|inner| inner.projects.as_ref()) {
        revisions.extend(members.iter().map(|member| (member.id.clone(), member.revision)));
    } else if let (Some(project), Some(revision)) =
        (project, probe.expected_revision.or(inner.and_then(|inner| inner.expected_revision)))
    {
        revisions.push((project.to_owned(), revision));
    }
    Some(revisions)
}

fn http_client() -> Result<HttpClient, String> {
    let mut builder = HttpClient::builder().no_proxy().redirect(Policy::none()).timeout(Duration::from_secs(60));
    if let Some(path) = env::var_os("SAM_LAN_CA") {
        let bytes = sam_compare::read_bounded(Path::new(&path))?;
        let certificate = Certificate::from_pem(&bytes)
.map_err(|_| "SAM_LAN_CA must identify a readable PEM certificate.")?;
        builder = builder.add_root_certificate(certificate);
    }
    builder.build().map_err(|error| error.to_string())
}

fn server_origin(origin: &str) -> Result<Url, String> {
    let url = Url::parse(origin).map_err(|_| "Enter a valid SAM server URL.")?;
    let host = url.host_str().ok_or("The SAM server URL needs a host.")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("Use the SAM server origin, such as https://sam.example:8443.".into());
    }
    let loopback = host == "localhost"
        || host
.trim_matches(['[', ']'])
.parse::<IpAddr>()
.is_ok_and(|ip| ip.is_loopback());
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err("Use HTTPS to connect to a SAM LAN server.".into());
    }
    Ok(url)
}

fn reader_access(headers: &HeaderMap) -> Option<sam_commands::privilege_templates::ReaderAccess> {
    use sam_commands::privilege_templates::{ACCESS_HEADER, ROOTS_HEADER, ReaderAccess};
    let mut lists = headers.get_all(ACCESS_HEADER).iter();
    let list = lists.next()?.to_str().ok()?;
    if lists.next().is_some() {
        return None;
    }
    let roots = headers.get(ROOTS_HEADER).and_then(|v| v.to_str().ok());
    ReaderAccess::from_headers(list, roots)
}

fn project_role(headers: &HeaderMap) -> Option<Role> {
    let mut roles = headers.get_all("sam-project-role").iter();
    let role = roles.next()?.as_bytes();
    if roles.next().is_some() {
        return None;
    }
    match role {
        b"viewer" => Some(Role::Viewer),
        b"editor" => Some(Role::Editor),
        _ => None,
    }
}

#[derive(Deserialize)]
struct ApiError {
    error: String,
    message: String,
    current_revision: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn role_metadata_is_optional_and_requires_one_recognized_value() {
        let mut headers = HeaderMap::new();
        assert_eq!(project_role(&headers), None);
        headers.insert("sam-project-role", HeaderValue::from_static("viewer"));
        assert_eq!(project_role(&headers), Some(Role::Viewer));
        headers.insert("sam-project-role", HeaderValue::from_static("editor"));
        assert_eq!(project_role(&headers), Some(Role::Editor));
        headers.append("sam-project-role", HeaderValue::from_static("viewer"));
        assert_eq!(project_role(&headers), None);
        headers.insert("sam-project-role", HeaderValue::from_static("unknown"));
        assert_eq!(project_role(&headers), None);
    }
}

#[cfg(test)]
mod body_policy_contract {
    use super::*;
    #[test]
    fn oversized_preview_is_refused_before_connection() {
        let client = Client { http: HttpClient::new(), origin: Url::parse("http://127.0.0.1:1").unwrap(), token: "private-token".into() };
        let request = client.http.post("http://127.0.0.1:1/api/v1/projects/X/resource-availability-preview")
.body(vec![b' '; sam_domain::request_policy::limit_for_path("-preview") + 1]);
        let error = client.send(request).unwrap_err();
        assert_eq!(error.status, Some(413));
        assert!(error.message.contains("request_too_large"));
        assert!(!error.message.contains("private-token"));
    }
}

#[cfg(test)]
mod activity_network_calls {
    use super::*;
    use sam_commands::{activity_network, lan::{PreviewCommit, preview_identity}};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    struct Captured {
        line: String,
        authorization: String,
        body: Vec<u8>,
    }

    /// One plain-HTTP loopback exchange: capture the request, answer with `status` and `json`.
    fn serve_once(status: u16, json: String) -> (String, std::thread::JoinHandle<Captured>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head_end, length) = loop {
                let n = stream.read(&mut chunk).unwrap();
                bytes.extend_from_slice(&chunk[..n]);
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
                    let length = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |v| v.trim().parse::<usize>().unwrap());
                    break (end + 4, length);
                }
            };
            while bytes.len() < head_end + length {
                let n = stream.read(&mut chunk).unwrap();
                bytes.extend_from_slice(&chunk[..n]);
            }
            let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
            let line = head.lines().next().unwrap().to_string();
            let authorization = head.lines().find_map(|l| l.strip_prefix("authorization: ").or_else(|| l.strip_prefix("Authorization: "))).unwrap_or("").to_string();
            let body = bytes[head_end..head_end + length].to_vec();
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len());
            stream.write_all(reply.as_bytes()).unwrap();
            Captured { line, authorization, body }
        });
        (origin, handle)
    }

    fn project() -> ProjectRevision {
        let mut s = sam_commands::Session::new(sam_commands::new_document("LC1", "Client", "2150-01-05 08:00").unwrap()).unwrap();
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Alpha","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
        ProjectRevision { revision: 1, state: s.state().clone() }
    }
    fn request(revision: i64) -> activity_network::Request {
        serde_json::from_value(serde_json::json!({"expected_revision":revision,"changes":[{"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Renamed","wbs":"ROOT","duration_hours":8,"activity_type":null}],"schedule":false})).unwrap()
    }
    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn preview_and_commit_use_the_activity_network_routes_with_the_same_request_and_approval() {
        let current = project();
        let request = request(current.revision);
        let session = activity_network::stage(current.clone(), &request).unwrap();
        let hash = preview_identity([(session.revision(), session.state())]).unwrap();
        let staged = ProjectRevision { revision: session.revision(), state: session.state().clone() };

        let reply = serde_json::to_string(&SchedulePreview { project: staged.clone(), preview_sha256: hash.clone() }).unwrap();
        let (origin, handle) = serve_once(200, reply);
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let preview = client.preview_activity_network("LC1", &request).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/activity-network-preview HTTP/1.1");
        assert_eq!(seen.authorization, format!("Bearer {TOKEN}"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&seen.body).unwrap(), serde_json::to_value(&request).unwrap());
        assert_eq!(preview.preview_sha256, hash);
        assert_eq!(preview.project.state.document.activity_names["A"], "Renamed");

        let saved = ProjectRevision { revision: current.revision + 1, state: staged.state.clone() };
        let (origin, handle) = serve_once(200, serde_json::to_string(&saved).unwrap());
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let approval = PreviewCommit { request: request.clone(), preview_sha256: hash.clone() };
        let committed = client.commit_activity_network("LC1", &approval).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/activity-network HTTP/1.1");
        let body: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
        assert_eq!(body["preview_sha256"], serde_json::json!(hash));
        assert_eq!(body["request"], serde_json::to_value(&request).unwrap());
        assert_eq!(committed.revision, current.revision + 1);
    }

    #[test]
    fn a_mismatch_a_stale_revision_and_a_lost_permission_come_back_as_refusals_with_their_status() {
        let approval = PreviewCommit { request: request(1), preview_sha256: "0".repeat(64) };
        for (status, error, message, revision) in [
            (409, "preview_mismatch", "The approved Preview no longer matches.", None),
            (409, "revision_conflict", "The project changed.", Some(7)),
            (403, "forbidden", "This account cannot edit this project.", None),
            (422, "invalid_edit", "Unknown activity", None),
        ] {
            let body = match revision {
                Some(r) => format!(r#"{{"error":"{error}","message":"{message}","current_revision":{r}}}"#),
                None => format!(r#"{{"error":"{error}","message":"{message}"}}"#),
            };
            let (origin, handle) = serve_once(status, body);
            let client = Client::with_token(&origin, TOKEN).unwrap();
            let Err(failure) = client.commit_activity_network("LC1", &approval) else { panic!("a refused commit must be an error") };
            handle.join().unwrap();
            assert_eq!(failure.status, Some(status));
            assert_eq!(failure.current_revision, revision);
            assert!(failure.to_string().contains(error) && failure.to_string().contains(message), "{failure}");
            assert!(!failure.to_string().contains(TOKEN));
        }
    }

    fn controls_request(revision: i64) -> sam_commands::controls_network::Request {
        serde_json::from_value(serde_json::json!({"expected_revision":revision,"comparison_slot":"project","changes":[
            {"command":"save_issue","issue":{"id":"I1","title":"Permit","description":"Needs two stamps","status":"open"},"replace":false}]})).unwrap()
    }

    #[test]
    fn issue_preview_and_commit_use_the_controls_routes_with_the_same_request_and_approval() {
        use sam_commands::controls_network;
        let current = project();
        let request = controls_request(current.revision);
        let session = controls_network::stage(current.clone(), &request).unwrap();
        let preview = controls_network::preview(&session, request.comparison_slot).unwrap();
        let hash = preview.preview_sha256.clone();
        let staged = ProjectRevision { revision: session.revision(), state: session.state().clone() };

        let (origin, handle) = serve_once(200, serde_json::to_string(&preview).unwrap());
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let reply = client.preview_controls("LC1", &request).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/controls-network-preview HTTP/1.1");
        assert_eq!(seen.authorization, format!("Bearer {TOKEN}"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&seen.body).unwrap(), serde_json::to_value(&request).unwrap());
        assert_eq!(reply.preview_sha256, hash);
        assert_eq!(reply.project.state.document.project_issues.len(), 1);

        let saved = ProjectRevision { revision: current.revision + 1, state: staged.state };
        let (origin, handle) = serve_once(200, serde_json::to_string(&saved).unwrap());
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let approval = PreviewCommit { request: request.clone(), preview_sha256: hash.clone() };
        let committed = client.commit_controls("LC1", &approval).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/controls-network HTTP/1.1");
        let body: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
        assert_eq!(body["preview_sha256"], serde_json::json!(hash));
        assert_eq!(body["request"], serde_json::to_value(&request).unwrap());
        assert_eq!(committed.revision, current.revision + 1);
    }

    #[test]
    fn an_issue_commit_refusal_carries_its_status_and_never_the_token() {
        let approval = PreviewCommit { request: controls_request(1), preview_sha256: "0".repeat(64) };
        for (status, error, message, revision) in [
            (409, "preview_mismatch", "The approved Preview no longer matches.", None),
            (409, "revision_conflict", "The project changed.", Some(7)),
            (403, "forbidden", "This account cannot edit this project.", None),
            (422, "invalid_edit", "Issue already exists", None),
        ] {
            let body = match revision {
                Some(r) => format!(r#"{{"error":"{error}","message":"{message}","current_revision":{r}}}"#),
                None => format!(r#"{{"error":"{error}","message":"{message}"}}"#),
            };
            let (origin, handle) = serve_once(status, body);
            let client = Client::with_token(&origin, TOKEN).unwrap();
            let Err(failure) = client.commit_controls("LC1", &approval) else { panic!("a refused commit must be an error") };
            handle.join().unwrap();
            assert_eq!(failure.status, Some(status));
            assert_eq!(failure.current_revision, revision);
            assert!(failure.to_string().contains(error) && failure.to_string().contains(message), "{failure}");
            assert!(!failure.to_string().contains(TOKEN));
        }
    }

    fn resource_request(revision: i64) -> sam_commands::resource_network::Request {
        serde_json::from_value(serde_json::json!({"expected_revision":revision,"changes":[
            {"command":"add_resource","id":"CREW","name":"Crew","resource_type":"labor"}],"schedule":false})).unwrap()
    }

    #[test]
    fn resource_preview_and_commit_use_the_resource_routes_with_the_same_request_and_approval() {
        use sam_commands::resource_network;
        let current = project();
        let request = resource_request(current.revision);
        let session = resource_network::stage(current.clone(), &request).unwrap();
        let preview = resource_network::preview(&session).unwrap();
        let hash = preview.preview_sha256.clone();
        let staged = ProjectRevision { revision: session.revision(), state: session.state().clone() };

        let (origin, handle) = serve_once(200, serde_json::to_string(&preview).unwrap());
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let reply = client.preview_resources("LC1", &request).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/resource-network-preview HTTP/1.1");
        assert_eq!(seen.authorization, format!("Bearer {TOKEN}"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&seen.body).unwrap(), serde_json::to_value(&request).unwrap());
        assert_eq!(reply.preview_sha256, hash);
        assert_eq!(reply.resource_report.directory.len(), 1);

        let saved = ProjectRevision { revision: current.revision + 1, state: staged.state };
        let (origin, handle) = serve_once(200, serde_json::to_string(&saved).unwrap());
        let client = Client::with_token(&origin, TOKEN).unwrap();
        let approval = PreviewCommit { request: request.clone(), preview_sha256: hash.clone() };
        let committed = client.commit_resources("LC1", &approval).unwrap();
        let seen = handle.join().unwrap();
        assert_eq!(seen.line, "POST /api/v1/projects/LC1/resource-network HTTP/1.1");
        let body: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
        assert_eq!(body["preview_sha256"], serde_json::json!(hash));
        assert_eq!(body["request"], serde_json::to_value(&request).unwrap());
        assert_eq!(committed.revision, current.revision + 1);
    }

    #[test]
    fn a_resource_commit_refusal_carries_its_status_and_never_the_token() {
        let approval = PreviewCommit { request: resource_request(1), preview_sha256: "0".repeat(64) };
        for (status, error, message, revision) in [
            (409, "preview_mismatch", "The approved Preview no longer matches.", None),
            (409, "revision_conflict", "The project changed.", Some(7)),
            (403, "forbidden", "This account cannot edit this project.", None),
            (422, "invalid_edit", "Resource is still assigned", None),
        ] {
            let body = match revision {
                Some(r) => format!(r#"{{"error":"{error}","message":"{message}","current_revision":{r}}}"#),
                None => format!(r#"{{"error":"{error}","message":"{message}"}}"#),
            };
            let (origin, handle) = serve_once(status, body);
            let client = Client::with_token(&origin, TOKEN).unwrap();
            let Err(failure) = client.commit_resources("LC1", &approval) else { panic!("a refused commit must be an error") };
            handle.join().unwrap();
            assert_eq!(failure.status, Some(status));
            assert_eq!(failure.current_revision, revision);
            assert!(failure.to_string().contains(error) && failure.to_string().contains(message), "{failure}");
            assert!(!failure.to_string().contains(TOKEN));
        }
    }
}

#[cfg(test)]
mod save_recovery_contract {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn builder(body: serde_json::Value) -> RequestBuilder {
        reqwest::blocking::Client::new().post("http://127.0.0.1:9/x").json(&body)
    }

    #[test]
    fn a_commit_names_the_revision_it_saves_from() {
        let single = builder(serde_json::json!({"request": {"expected_revision": 4, "changes": []}, "preview_sha256": "ab"}));
        assert_eq!(commit_revisions(&single, Some("P1")), Some(vec![("P1".into(), 4)]));
        let capture = builder(serde_json::json!({"expected_revision": 7, "operation": {"kind": "capture", "name": "n"}}));
        assert_eq!(commit_revisions(&capture, Some("P1")), Some(vec![("P1".into(), 7)]));
        let group = builder(serde_json::json!({"request": {"projects": [{"id": "A", "revision": 2}, {"id": "B", "revision": 5}], "options_from": "A"}, "preview_sha256": "ab"}));
        assert_eq!(commit_revisions(&group, None), Some(vec![("A".into(), 2), ("B".into(), 5)]));
        let read = builder(serde_json::json!({"projects": ["A"]}));
        assert_eq!(commit_revisions(&read, None), None);
    }

    #[test]
    fn only_a_missing_or_unusable_answer_means_the_outcome_is_unknown() {
        let sent = RequestError::new(None, None, format!("Connect to SAM LAN: timed out.{MAY_HAVE_ARRIVED}"));
        let refused = RequestError::new(None, None, "Connect to SAM LAN: connection refused");
        assert!(outcome_unknown(&sent));
        assert!(!outcome_unknown(&refused), "a connection that never opened cannot have saved");
        assert!(outcome_unknown(&RequestError::new(Some(500), None, "SAM LAN 500 server_error.")));
        assert!(!outcome_unknown(&RequestError::new(Some(409), Some(3), "SAM LAN 409 conflict.")));
        assert!(!outcome_unknown(&RequestError::new(Some(403), None, "SAM LAN 403 forbidden.")));
        assert!(outcome_unknown(&RequestError::new(Some(200), None, "Invalid SAM project response: eof")));
    }

    #[test]
    fn the_statement_says_saved_only_when_the_stored_head_is_the_approved_state() {
        let not_saved = save_status_sentence("P1", 4, 4, None);
        assert!(not_saved.starts_with("Not saved:") && not_saved.contains("fresh Preview") && not_saved.contains("would also commit"));
        assert!(save_status_sentence("P1", 4, 5, None).starts_with("Not confirmed:"), "a head moved by one is not proof of the caller's save");
        assert!(!save_status_sentence("P1", 4, 5, None).contains("Saved:"));
        let other = save_status_sentence("P1", 4, 5, Some(false));
        assert!(other.starts_with("Not saved:") && other.contains("Another change was saved since your Preview") && other.contains("refused with nothing written"));
        assert!(save_status_sentence("P1", 4, 7, Some(false)).contains("more than one save since your Preview"));
        assert!(save_status_sentence("P1", 4, 5, Some(true)).starts_with("Saved:"));
        assert!(save_status_sentence("P1", 4, 2, None).contains("older than"));
    }

    #[test]
    fn a_lost_answer_to_a_commit_is_reported_with_the_recovery_command() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // The commit: read it, then close without answering. The re-read gets a 404.
            let (mut first, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 8192];
            let _ = first.read(&mut buffer);
            drop(first);
            let (mut second, _) = listener.accept().unwrap();
            let _ = second.read(&mut buffer);
            let _ = second.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        });
        let client = Client::with_token(&format!("http://127.0.0.1:{port}"), &"a".repeat(64)).unwrap();
        let request = PreviewCommit { request: sam_commands::lan::EditScheduleRequest {
            expected_revision: 3, activity_id: "A1".into(), duration_hours: sam_domain::schedule::Hours::parse("8").unwrap() }, preview_sha256: "ab".into() };
        let error = client.edit_request::<ProjectRevision>("P1", "edit-schedule", &request).err().unwrap();
        server.join().unwrap();
        assert!(error.message.contains("may have reached the server"), "{}", error.message);
        assert!(error.message.contains("could not be checked") && error.message.contains("lan save-status SERVER_ORIGIN P1 3"), "{}", error.message);
    }
}
