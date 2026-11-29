use crate::{Client, RequestError};
use sam_commands::lan::PreviewCommit;
use sam_domain::{admin_preferences::Preferences, new_project, planner_profiles as profiles};

impl Client {
    pub fn planner_profiles(&self) -> Result<profiles::Listing, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/planner-profiles");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn preview_planner_profiles(&self, request: &profiles::Request) -> Result<profiles::Preview, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/planner-profiles-preview");
        self.project_response(self.send(self.http.post(url).json(request))?)
    }

    pub fn commit_planner_profiles(&self, approval: &PreviewCommit<profiles::Request>) -> Result<profiles::Preview, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/planner-profiles");
        self.project_response(self.send(self.http.post(url).json(approval))?)
    }

    pub fn project_creation_preferences(&self) -> Result<Preferences, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/preferences");
        self.project_response(self.send(self.http.get(url))?)
    }

    pub fn preview_new_project(&self, request: &new_project::Request) -> Result<new_project::Preview, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/new-project-preview");
        self.project_response(self.send(self.http.post(url).json(request))?)
    }

    pub fn commit_new_project(&self, approval: &PreviewCommit<new_project::Request>) -> Result<new_project::Receipt, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/new-project");
        self.project_response(self.send(self.http.post(url).json(approval))?)
    }
}
