//! Exercises for a class (apps/server/src/exercises.rs): what there is to do, and what was handed in.
use super::{Client, RequestError};
use sam_commands::exercises::{Change, Changed, Exercises, Results};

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
}
