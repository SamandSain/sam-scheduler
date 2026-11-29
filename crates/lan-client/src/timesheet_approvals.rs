//! Timesheet approval on SAM's shared server. A commit whose answer is lost has an
//! unknown outcome: read the book again (its revision and the request's idempotency key show
//! whether it was applied) before sending anything a second time.
use crate::{Client, RequestError};
use sam_commands::{
    lan::PreviewCommit,
    timesheet_approval::{Preview, Request},
};
use sam_domain::timesheets::Book;

impl Client {
    pub fn timesheet_approvals(&self) -> Result<Book, RequestError> {
        self.admin_get("/api/v1/admin/timesheet-approvals")
    }

    pub fn preview_timesheet_approval(&self, request: &Request) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/timesheet-approvals-preview", request)
    }

    pub fn commit_timesheet_approval(&self, approval: &PreviewCommit<Request>) -> Result<Preview, RequestError> {
        self.admin_post("/api/v1/admin/timesheet-approvals", approval)
    }
}
