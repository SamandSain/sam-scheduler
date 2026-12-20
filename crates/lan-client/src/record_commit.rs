//! remainder). SAM's own behaviour; the standard behaviour was not compared. A project commit whose answer is
//! lost already reads the project's head again (`after_commit`). This does the same for the records that
//! are saved by one revision outside a project: the EPS directory, the enterprise code dictionary, the
//! CPP template library, the currency and funding dictionaries, Admin Categories, global security,
//! Admin Preferences, the OBS (edit and import) and the portfolios. Company calendars carry per-calendar
//! and per-project pins and are receipted by batch, so a lost answer there gets a plain statement that the
//! same reviewed request may be sent again instead of a revision statement.
use crate::{Client, RequestError, outcome_unknown};
use crate::RequestBuilder;
use serde::Deserialize;

/// Where the read answer of a record holds its revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RevisionAt {
    /// `{"revision": n,...}`
    Top,
    /// `{"directory": {"revision": n,...},...}` (the managed EPS)
    Directory,
}

/// A company-wide record saved by one revision: the path its commit is posted to, the path it is read
/// from, where the read answer holds its revision, and the name a sentence uses.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) commit: &'static str,
    pub(crate) read: &'static str,
    pub(crate) revision: RevisionAt,
    pub(crate) name: &'static str,
}

const fn record(commit: &'static str, read: &'static str, revision: RevisionAt, name: &'static str) -> Record {
    Record { commit, read, revision, name }
}

pub(crate) const RECORDS: [Record; 11] = [
    record("/api/v1/eps/directory", "/api/v1/eps/directory", RevisionAt::Directory, "the EPS directory"),
    record("/api/v1/admin/enterprise-codes", "/api/v1/enterprise-codes", RevisionAt::Top, "the enterprise code dictionary"),
    record("/api/v1/admin/cpp-templates", "/api/v1/cpp-templates", RevisionAt::Top, "the CPP template library"),
    record("/api/v1/admin/currencies", "/api/v1/currencies", RevisionAt::Top, "the currency dictionary"),
    record("/api/v1/admin/funding-dictionary", "/api/v1/funding-dictionary", RevisionAt::Top, "the funding dictionary"),
    record("/api/v1/admin/admin-categories", "/api/v1/admin-categories", RevisionAt::Top, "the Admin Categories"),
    record("/api/v1/admin/global-security", "/api/v1/admin/global-security", RevisionAt::Top, "the global security settings"),
    record("/api/v1/admin/preferences", "/api/v1/admin/preferences", RevisionAt::Top, "the Admin Preferences"),
    record("/api/v1/admin/obs", "/api/v1/obs", RevisionAt::Top, "the OBS"),
    record("/api/v1/admin/obs-import", "/api/v1/obs", RevisionAt::Top, "the OBS"),
    record("/api/v1/portfolios", "/api/v1/portfolios", RevisionAt::Top, "the portfolios"),
];

/// The company calendar commit (single objects and lifecycle batches).
pub(crate) const COMPANY_CALENDARS: &str = "/api/v1/admin/company-calendars";

pub(crate) fn record_for(commit_path: &str) -> Option<&'static Record> {
    RECORDS.iter().find(|record| record.commit == commit_path)
}

/// True for a commit path whose lost answer this module explains.
pub(crate) fn watched(commit_path: &str) -> bool {
    commit_path == COMPANY_CALENDARS || record_for(commit_path).is_some()
}

/// The body a prepared request will send (None when it has none or cannot be built).
pub(crate) fn body_bytes(request: &RequestBuilder) -> Option<Vec<u8>> {
    let built = request.try_clone()?.build().ok()?;
    built.body()?.as_bytes().map(<[u8]>::to_vec)
}

#[derive(Deserialize)]
struct Leaf {
    #[serde(default)]
    expected_revision: Option<i64>,
}

#[derive(Deserialize)]
struct Inner {
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    change: Option<Leaf>,
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    expected_revision: Option<i64>,
    #[serde(default)]
    request: Option<Inner>,
}

/// The revision a commit body was reviewed against: an OBS change on its own (`expected_revision`), an
/// approval of a change (`request.expected_revision`: CPP templates, global security, OBS import), or an
/// approval of a request holding a change (`request.change.expected_revision`: EPS and the dictionaries).
pub(crate) fn expected_revision(body: &[u8]) -> Option<i64> {
    let probe: Probe = sam_domain::strict_json::parse(body).ok()?;
    let inner = probe.request;
    probe.expected_revision.or_else(|| {
        let inner = inner?;
        inner.expected_revision.or(inner.change.and_then(|change| change.expected_revision))
    })
}

#[derive(Deserialize)]
struct Top {
    revision: i64,
}

#[derive(Deserialize)]
struct InDirectory {
    directory: Top,
}

/// The revision in a record's read answer.
pub(crate) fn revision_in(at: RevisionAt, answer: &[u8]) -> Option<i64> {
    // A read answer is not a request: it is not held to the request size limit.
    let all = answer.len();
    match at {
        RevisionAt::Top => sam_domain::strict_json::parse_bounded::<Top>(answer, all).ok().map(|top| top.revision),
        RevisionAt::Directory => sam_domain::strict_json::parse_bounded::<InDirectory>(answer, all).ok().map(|eps| eps.directory.revision),
    }
}

/// The plain statement of what the server holds, compared with the revision the change was reviewed
/// against. The client holds only the request, so a moved revision is never called "Saved".
pub(crate) fn record_status_sentence(name: &str, before: i64, now: i64) -> String {
    let many = if now > before + 1 { ", more than one change since your Preview" } else { "" };
    if now < before {
        return format!("{name} is at revision {now}, older than the revision {before} your change was reviewed against. Read it again before changing it.");
    }
    if now == before {
        return format!("Not saved: {name} is still at revision {now}, as it was before the commit. Review the change again and commit that. While nothing else has changed, sending the same approval again would also commit, because it still matches.");
    }
    format!("Not confirmed: {name} moved from revision {before} to revision {now}{many}. That may be your change or another person's, and the revision numbers cannot tell which. Read it again to see whether it holds your change. Sending the old approval again is refused with nothing written.")
}

/// Company calendar commits are kept by batch ID and request digest on the server: the same reviewed
/// request sent again is applied once, or answered as already applied ("repeated") with nothing more
/// written, or refused when the calendar or a bound project changed since.
pub(crate) fn calendars_sentence() -> &'static str {
    "Not confirmed: the company calendar commit may or may not have been applied. Sending the same reviewed request again is safe: it is applied once, or the server answers that this batch was already applied (repeated) and writes nothing more, or it is refused with nothing written if the calendar or a bound project changed since. Or read the company calendars and the projects bound to them again first."
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// A company-wide record commit whose answer never arrived (or arrived unreadable) has an unknown
    /// outcome: read the record again and say plainly what the server holds. `body` is the sent body.
    pub(crate) async fn after_record_commit<T>(
        &self, result: Result<T, RequestError>, commit_path: &str, query: &[(&str, &str)], body: Option<&[u8]>,
) -> Result<T, RequestError> {
        let Err(error) = &result else { return result };
        if !outcome_unknown(error) {
            return result;
        }
        let statement = if commit_path == COMPANY_CALENDARS {
            calendars_sentence().to_owned()
        } else {
            let (Some(record), Some(before)) = (record_for(commit_path), body.and_then(expected_revision)) else {
                return result;
            };
            match self.record_revision(record, query).await {
                Ok(now) => record_status_sentence(record.name, before, now),
                Err(check) => format!(
                    "The outcome for {} could not be checked ({check}). Read it again before sending the change a second time; an approval reviewed against revision {before} is refused once the revision has moved.",
                    record.name
),
            }
        };
        Err(RequestError {
            status: error.status,
            current_revision: error.current_revision,
            message: format!("{} {statement}", error.message.trim_end()),
        })
    }

    async fn record_revision(&self, record: &Record, query: &[(&str, &str)]) -> Result<i64, RequestError> {
        let mut url = self.origin.join(record.read).map_err(|e| RequestError::new(None, None, format!("Invalid SAM server URL: {e}")))?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        let response = self.send(self.http.get(url)).await?;
        if !response.status().is_success() {
            return self.project_response(response).await;
        }
        let answer = response.bytes().await.map_err(|e| RequestError::new(None, None, format!("read the answer: {e}")))?;
        revision_in(record.revision, &answer)
.ok_or_else(|| RequestError::new(None, None, format!("the answer for {} has no revision", record.name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_record_commit_path_is_listed_once_and_previews_are_not_records() {
        for record in &RECORDS {
            assert_eq!(RECORDS.iter().filter(|other| other.commit == record.commit).count(), 1, "{}", record.commit);
            assert_eq!(record_for(record.commit), Some(record));
            assert!(watched(record.commit));
            assert!(!watched(&format!("{}-preview", record.commit)));
        }
        assert!(!watched("/api/v1/eps/directory/preview"));
        assert!(watched(COMPANY_CALENDARS) && record_for(COMPANY_CALENDARS).is_none(), "company calendars have no single revision");
        assert!(!watched("/api/v1/admin/company-calendars-preview"));
        assert!(!watched("/api/v1/admin/jobs"));
    }

    #[test]
    fn the_reviewed_revision_is_read_from_each_commit_shape() {
        assert_eq!(expected_revision(br#"{"expected_revision": 3, "upsert": {}}"#), Some(3), "OBS change");
        assert_eq!(expected_revision(br#"{"request": {"expected_revision": 4}, "preview_sha256": "x"}"#), Some(4), "approval of a change");
        assert_eq!(
            expected_revision(br#"{"request": {"change": {"expected_revision": 5}}, "preview_sha256": "x"}"#),
            Some(5),
            "approval of a request holding a change"
);
        assert_eq!(expected_revision(br#"{"request": {}, "approval": "x"}"#), None);
        assert_eq!(expected_revision(b"not json"), None);
    }

    #[test]
    fn the_stored_revision_is_read_from_each_answer_shape() {
        assert_eq!(revision_in(RevisionAt::Top, br#"{"revision": 7, "types": []}"#), Some(7));
        assert_eq!(revision_in(RevisionAt::Directory, br#"{"directory": {"revision": 9, "nodes": {}}, "projects": []}"#), Some(9));
        assert_eq!(revision_in(RevisionAt::Top, br#"{"directory": {"revision": 9}}"#), None);
    }

    #[test]
    fn a_moved_revision_is_never_called_saved() {
        let same = record_status_sentence("the OBS", 4, 4);
        assert!(same.starts_with("Not saved: the OBS is still at revision 4"), "{same}");
        let moved = record_status_sentence("the OBS", 4, 5);
        assert!(moved.starts_with("Not confirmed: the OBS moved from revision 4 to revision 5.") && !moved.contains("Saved"), "{moved}");
        let many = record_status_sentence("the OBS", 4, 7);
        assert!(many.contains("more than one change since your Preview"), "{many}");
        let older = record_status_sentence("the OBS", 4, 2);
        assert!(older.contains("older than the revision 4"), "{older}");
        assert!(calendars_sentence().starts_with("Not confirmed:"));
    }
}
