//! Exercises for a class (apps/server/src/exercises.rs): what there is to do, and what was handed in.
use super::{Client, RequestError};
use sam_commands::exercises::{Change, Changed, Exercises, Groups, Results, Work};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn exercises(&self) -> Result<Exercises, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/exercises");
        self.send_project(self.http.get(url)).await
    }

    /// Makes one change. It is saved when this answers.
    pub async fn change_exercises(&self, change: &Change) -> Result<Changed, RequestError> {
        let mut url = self.origin.clone();
        url.set_path("/api/v1/exercises");
        self.send_project(self.http.post(url).json(change)).await
    }

    /// Everybody of the class, for a teacher.
    pub async fn exercise_results(&self, id: i64) -> Result<Results, RequestError> {
        let mut url = self.origin.clone();
        url.set_path(&format!("/api/v1/admin/exercises/{id}"));
        self.send_project(self.http.get(url)).await
    }

    /// Who works with whom, for a teacher.
    pub async fn exercise_groups(&self, id: i64) -> Result<Groups, RequestError> {
        let mut url = self.origin.clone();
        url.set_path(&format!("/api/v1/admin/exercises/{id}/groups"));
        self.send_project(self.http.get(url)).await
    }

    /// Who did what in one copy, for a teacher.
    pub async fn exercise_work(&self, id: i64, project: &str) -> Result<Work, RequestError> {
        let mut url = self.origin.clone();
        url.path_segments_mut().map_err(|()| RequestError::new(None, None, "The server's address cannot be used."))?.pop_if_empty().extend(["api", "v1", "admin", "exercises", &id.to_string(), "work", project]);
        self.send_project(self.http.get(url)).await
    }
}
