//! What a reader may see of a project (ADMINISTRATION-002 part 2, SAM-only).
//!
//! One layer in front of every project route removes from each successful JSON answer what the reader's access
//! items and resource access roots do not allow (sam_domain::privileges::redact_value): prices, costs, expenses
//! and finance without see costs; proficiency without see proficiency; the resource directory, assignments and
//! resource details without see resources, or outside the grant's resource roots. The file a project came from holds the same
//! data once more and is cut to match (sam_commands::reader_view). A Preview and a Commit answer
//! carry the whole project, so they are redacted exactly like a read. The reader's visibility is read from the
//! database at the moment of the request (a profile or grant edit applies from the next request on). A route that
//! spans several projects is redacted to the least any of the account's grants allows. A failure to look it up
//! other than "no such account or grant" refuses the request: the layer never lets an answer through unredacted.
use crate::{authz::Held, error::Failure, store::Store};
use axum::{
    body::{Body, Bytes, to_bytes},
    extract::{Request, State},
    http::{HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sam_domain::privileges::{Visibility, redact_value};
use std::{collections::VecDeque, sync::{Mutex, PoisonError}};

/// The largest project answer this layer will rewrite.
const MAX_REDACTED_BODY: usize = 256 * 1024 * 1024;

/// The project a request path names, or the whole group family. None for a path with no project data.
enum Scope {
    Project(String),
    Group,
}

fn scope_of(path: &str) -> Option<Scope> {
    if let Some(rest) = path.strip_prefix("/api/v1/projects/") {
        let id = rest.split('/').next().filter(|id| !id.is_empty())?;
        return Some(Scope::Project(percent_decode(id)));
    }
    path.starts_with("/api/v1/project-groups/").then_some(Scope::Group)
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len()
            && let Some(byte) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Store {
    /// What the account behind `digest` may see: of one project, or the least of all its grants for a group route.
    /// An account with no grant on a named project is refused as the project routes refuse it (NotFound).
    pub(crate) async fn visibility_for(&self, digest: [u8; 32], project: Option<&str>) -> Result<Visibility, Failure> {
        let client = self.pool().get().await?;
        let rows = client.query(
            "SELECT sp.profile_name, sp.privileges, m.resource_roots
             FROM sam_project_memberships m
             JOIN sam_active_credentials a ON a.account_id = m.account_id
             JOIN sam_security_profiles sp ON sp.profile_name = m.profile
             WHERE a.token_digest = $1 AND ($2::text IS NULL OR m.project_id = $2)",
            &[&digest.as_slice(), &project],
).await?;
        if rows.is_empty() {
            return if project.is_some() { Err(Failure::NotFound) } else { Ok(Visibility::full()) };
        }
        let mut least = Visibility::full();
        for row in rows {
            let held = Held::from_row_with_roots(row.get(0), row.get(1), row.get(2))?;
            least = least.intersect(&held.visibility());
        }
        Ok(least)
    }
}

pub(crate) async fn redact_project_responses(State(store): State<Store>, request: Request, next: Next) -> Response {
    let Some(scope) = scope_of(request.uri().path()) else { return next.run(request).await };
    let Some(digest) = crate::api::credential(request.headers()) else { return next.run(request).await };
    let project = match &scope {
        Scope::Project(id) => Some(id.as_str()),
        Scope::Group => None,
    };
    let visibility = match store.visibility_for(digest, project).await {
        Ok(visibility) => visibility,
        // The handler refuses these itself and sends no project data.
        Err(Failure::NotFound | Failure::Unauthorized) => return next.run(request).await,
        Err(error) => return error.into_response(),
    };
    let response = next.run(request).await;
    if visibility.is_full() || !response.status().is_success() {
        return response;
    }
    let is_json = response.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("json"));
    if !is_json {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, MAX_REDACTED_BODY).await {
        Ok(bytes) => bytes,
        Err(error) => return Failure::internal(error).into_response(),
    };
    let (out, removed) = match shown(bytes, visibility).await {
        Ok(shown) => shown,
        Err(error) => return error.into_response(),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    if let Ok(count) = HeaderValue::from_str(&removed.to_string()) {
        parts.headers.insert("sam-redacted", count);
    }
    Response::from_parts(parts, Body::from(out))
}

/// `bytes` without what `sees` hides, and how much was removed.
fn cut(bytes: &[u8], sees: &Visibility) -> Result<(Bytes, usize), Failure> {
    let refused = |message: String| Failure::internal(std::io::Error::other(message));
    let mut value: serde_json::Value = serde_json::from_slice(bytes)
.map_err(|_| refused("A project answer was not valid JSON, so it was not sent to a restricted reader.".into()))?;
    let removed = redact_value(&mut value, sees);
    sam_commands::reader_view::finish(&mut value, sees)
.map_err(|error| refused(format!("A project answer could not be prepared for a restricted reader: {error}")))?;
    let out = serde_json::to_vec(&value).map_err(|_| refused("A redacted project answer could not be written.".into()))?;
    Ok((out.into(), removed))
}

/// A large answer that was cut before: what it was (by checksum), for whom, and what it became.
struct Kept { whole: String, sees: Visibility, out: Bytes, removed: usize }
static KEPT: Mutex<VecDeque<Kept>> = Mutex::new(VecDeque::new());
/// An answer smaller than this is cut every time.
const LARGE: usize = 256 * 1024;
/// How many bytes of cut answers stay in memory.
const MOST_KEPT: usize = 32 * 1024 * 1024;

/// `cut`, away from the threads that serve everybody else. Everyone who looks at a live project reads it again after each
/// change, and people with the same access get the same answer, so a large one is made once and the others wait for it.
async fn shown(bytes: Bytes, sees: Visibility) -> Result<(Bytes, usize), Failure> {
    if bytes.len() < LARGE { return cut(&bytes, &sees); }
    tokio::task::spawn_blocking(move || {
        let whole = sam_domain::sha256(&bytes);
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = kept.iter().position(|one| one.whole == whole && one.sees == sees).and_then(|at| kept.remove(at)) {
            let answer = (one.out.clone(), one.removed);
            kept.push_front(one);
            return Ok(answer);
        }
        let (out, removed) = cut(&bytes, &sees)?;
        kept.push_front(Kept { whole, sees, out: out.clone(), removed });
        let mut total = 0;
        kept.retain(|one| { total += one.out.len(); total <= MOST_KEPT });
        Ok((out, removed))
    }).await.map_err(Failure::internal)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_large_answer_is_kept_for_people_with_the_same_access_only() {
        let answer = Bytes::from(serde_json::json!({"note": "n".repeat(LARGE), "unit_cost": "77.5", "assignments": [{"resource_id": "R1", "hours": "8"}]}).to_string());
        let no_costs = Visibility { costs: false, ..Visibility::full() };
        let no_resources = Visibility { resources: false, ..Visibility::full() };
        let (first, removed) = shown(answer.clone(), no_costs.clone()).await.unwrap();
        let (again, removed_again) = shown(answer.clone(), no_costs).await.unwrap();
        assert!(first == again && first.as_ptr() == again.as_ptr() && removed == 1 && removed_again == 1, "made once");
        let text = |bytes: &Bytes| String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!text(&first).contains("77.5") && text(&first).contains("R1"));
        let (other, _) = shown(answer, no_resources).await.unwrap();
        assert!(text(&other).contains("77.5") && !text(&other).contains("R1"));
    }

    #[test]
    fn scope_reads_the_project_or_the_group_family() {
        assert!(matches!(scope_of("/api/v1/projects/P1/wbs"), Some(Scope::Project(id)) if id == "P1"));
        assert!(matches!(scope_of("/api/v1/projects/P%201"), Some(Scope::Project(id)) if id == "P 1"));
        assert!(matches!(scope_of("/api/v1/project-groups/open"), Some(Scope::Group)));
        assert!(scope_of("/api/v1/projects").is_none());
        assert!(scope_of("/api/v1/admin/profiles").is_none());
    }
}
