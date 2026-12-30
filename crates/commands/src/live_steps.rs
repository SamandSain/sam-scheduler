//! What was done to a shared project since a version somebody has: the changes themselves, in the place of the whole project once
//! more. Everybody in a live project follows each save of the others; in a large project with many people that was the project sent
//! again to each of them at every save. An app makes the same changes on the version it has and compares the result with the
//! server's checksum; when anything is different (another version of SAM, a step that is not kept), it reads the project whole.
use crate::{Result, activity_network::{self, Change, Request}, constraint_descriptions::{Actor, as_actor}, lan::ProjectRevision};
use serde::{Deserialize, Serialize};

/// The most steps the server keeps of a project, and so the most an app makes at once.
pub const MOST: usize = 40;

/// One save: the changes that made version `to` out of version `from`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub from: i64,
    pub to: i64,
    /// The account that saved it: it stands beside what it wrote on a constraint.
    pub by: String,
    /// When, as the server recorded it.
    pub at: String,
    pub changes: Vec<Change>,
    pub schedule: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steps {
    pub steps: Vec<Step>,
    /// SHA-256 of the project's state as the last step left it and as the server stores it.
    pub sha256: String,
}

/// `project` with the steps made on it; refused when they do not lead from it to what the server has.
pub fn apply(project: ProjectRevision, steps: Steps) -> Result<ProjectRevision> {
    if steps.steps.is_empty() || steps.steps.len() > MOST { return Err("There are no steps to make.".into()); }
    let mut project = project;
    for Step { from, to, by, at, changes, schedule } in steps.steps {
        if from != project.revision || to <= from { return Err("These steps do not follow this version.".into()); }
        let request = Request { expected_revision: from, changes, schedule };
        let session = as_actor(Actor { name: by, at: Some(at) }, || activity_network::stage(project, &request))?;
        project = ProjectRevision { revision: to, state: session.into_state() };
    }
    let made = serde_json::to_vec(&project.state).map_err(|e| e.to_string())?;
    if sam_domain::sha256(&made) != steps.sha256 { return Err("These steps lead to something else here than on the server.".into()); }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    fn project() -> ProjectRevision {
        let mut s = Session::new(new_document("P", "Steps", "2027-01-04 08:00").unwrap()).unwrap();
        for id in ["A", "B"] { s.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 16})).unwrap()).unwrap(); }
        ProjectRevision { revision: 1, state: s.state().clone() }
    }
    fn copy(p: &ProjectRevision) -> ProjectRevision { serde_json::from_slice(&serde_json::to_vec(p).unwrap()).unwrap() }
    /// The server's side of a save: the next version, and the step that says how.
    fn save(p: &ProjectRevision, by: &str, changes: serde_json::Value, schedule: bool) -> (ProjectRevision, Step) {
        let changes: Vec<Change> = serde_json::from_value(changes).unwrap();
        let request = Request { expected_revision: p.revision, changes: changes.clone(), schedule };
        let at = "2027-01-05T09:30:00Z".to_owned(); // not the time of the test
        let session = as_actor(Actor { name: by.into(), at: Some(at.clone()) }, || activity_network::stage(copy(p), &request)).unwrap();
        let next = ProjectRevision { revision: p.revision + 1, state: session.into_state() };
        (copy(&next), Step { from: p.revision, to: next.revision, by: by.into(), at, changes, schedule })
    }
    fn sum(p: &ProjectRevision) -> String { sam_domain::sha256(&serde_json::to_vec(&p.state).unwrap()) }

    #[test]
    fn the_steps_lead_to_exactly_what_the_server_has() {
        let one = project();
        let (two, first) = save(&one, "dana", json!([{"command": "add_relationship", "predecessor": "A", "successor": "B", "relationship_type": "FS", "lag_hours": 0}]), true);
        let (three, second) = save(&two, "luis", json!([{"command": "set_activity_constraints", "id": "B", "primary": {"kind": "start_on_or_after", "date": "2027-02-01 08:00", "description": "Crane"}}]), true);
        let steps = Steps { steps: vec![first, second], sha256: sum(&three) };
        let sent: Steps = serde_json::from_slice(&serde_json::to_vec(&steps).unwrap()).unwrap();
        let made = apply(copy(&one), sent).unwrap();
        assert_eq!((made.revision, serde_json::to_value(&made.state).unwrap()), (3, serde_json::to_value(&three.state).unwrap()));
        // From another version, with a step missing, or with another result: refused, and the app reads the project whole.
        assert!(apply(copy(&two), steps.clone()).is_err());
        assert!(apply(copy(&one), Steps { steps: vec![steps.steps[1].clone()], ..steps.clone() }).is_err());
        assert!(apply(copy(&one), Steps { sha256: sum(&two), ..steps.clone() }).is_err());
        assert!(apply(copy(&one), Steps { steps: Vec::new(), ..steps }).is_err());
    }
}
