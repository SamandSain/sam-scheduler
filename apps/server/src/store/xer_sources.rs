//! Store each retained XER once and publish its immutable revision roles
//! in the same transaction as the project save.
use crate::error::Failure;
use sam_domain::{
    workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB, MAX_PROJECT_JSON_BYTES, ProjectState},
    workspace_sources::{Slots, attachments},
};
use std::{borrow::Cow, collections::BTreeMap};
use tokio_postgres::{GenericClient, Transaction};

pub(crate) async fn materialize<'a>(db: &impl GenericClient, payload: &'a [u8]) -> Result<Cow<'a, [u8]>, Failure> {
    let whole = whole(db, payload).await?;
    check_shared_locations(std::str::from_utf8(&whole).map_err(Failure::internal)?)?;
    Ok(whole)
}

/// A stored revision as the project it holds. A large one takes a while to read, so that is done away from the threads that
/// answer everybody else, and only once.
pub(crate) async fn read_state(db: &impl GenericClient, payload: &[u8]) -> Result<ProjectState, Failure> {
    let whole = whole(db, payload).await?.into_owned();
    tokio::task::spawn_blocking(move || {
        let state: ProjectState = serde_json::from_slice(&whole)?;
        if names_a_source(std::str::from_utf8(&whole).map_err(Failure::internal)?) {
            sam_commands::require_shared_activity_state(&state).map_err(Failure::Invalid)?;
        }
        Ok(state)
    }).await.map_err(Failure::internal)?
}

async fn whole<'a>(db: &impl GenericClient, payload: &'a [u8]) -> Result<Cow<'a, [u8]>, Failure> {
    if payload.len() > MAX_PROJECT_JSON_BYTES {
        return Err(Failure::Invariant("Stored project exceeds its byte limit."));
    }
    let text = std::str::from_utf8(payload).map_err(Failure::internal)?;
    let slots = Slots::inspect(text).map_err(Failure::Invalid)?;
    let mut sources = BTreeMap::new();
    for digest in slots.detached_digests() {
        if let std::collections::btree_map::Entry::Vacant(entry) = sources.entry(digest) {
            let row = db.query_opt("SELECT bytes FROM sam_xer_sources WHERE sha256=$1", &[&digest]).await?
.ok_or(Failure::Invariant("A project revision references a missing XER attachment."))?;
            entry.insert(row.get::<_, Vec<u8>>(0));
        }
    }
    if sources.is_empty() { return Ok(Cow::Borrowed(payload)); }
    let restored = slots.materialize(|digest| {
        sources.get(digest).map(Vec::as_slice).ok_or_else(|| "A project revision references a missing XER attachment.".into())
    }).map_err(Failure::Invalid)?;
    if restored.len() > MAX_PROJECT_JSON_BYTES {
        return Err(Failure::Invariant("Stored project exceeds its byte limit."));
    }
    Ok(Cow::Owned(restored.into_bytes()))
}

fn names_a_source(payload: &str) -> bool { payload.contains("private_location") || payload.contains("source_xer") }

fn check_shared_locations(payload: &str) -> Result<(), Failure> {
    if names_a_source(payload) {
        let state: ProjectState = serde_json::from_str(payload)?;
        sam_commands::require_shared_activity_state(&state).map_err(Failure::Invalid)?;
    }
    Ok(())
}

pub(crate) async fn insert_revision(
    tx: &Transaction<'_>,
    project: &str,
    revision: i64,
    payload: &[u8],
    state: &ProjectState,
    editor: Option<&str>,
) -> Result<(), Failure> {
    let doc = &state.document;
    sam_commands::require_shared_activity_state(state).map_err(Failure::Invalid)?;
    if payload.len().saturating_sub(doc.xer_payload_allowance()) > MAX_PROJECT_DATA_BYTES {
        return Err(Failure::Invalid(format!("Project data exceeds the {MAX_PROJECT_DATA_MIB} MiB storage limit.")));
    }
    let sources = attachments(doc);
    let compact = if sources.iter().any(Option::is_some) {
        let text = std::str::from_utf8(payload).map_err(Failure::internal)?;
        let compact = Slots::inspect(text).and_then(|slots| slots.detach(doc)).map_err(Failure::Invalid)?;
        for source in sources.into_iter().flatten() {
            // Nearly every save finds the file there already: PostgreSQL then checks it by its digest, and the file, often the
            // biggest part of a project, is not sent to it again.
            const STORED: &str = "SELECT encode(sha256(bytes), 'hex') = $1 AND octet_length(bytes) = $2 FROM sam_xer_sources WHERE sha256 = $1 FOR KEY SHARE";
            let length = i32::try_from(source.bytes.len()).map_err(|_| Failure::Invariant("A retained XER is longer than PostgreSQL stores."))?;
            let stored = match tx.query_opt(STORED, &[&source.sha256, &length]).await? {
                Some(row) => row,
                None => {
                    tx.execute("INSERT INTO sam_xer_sources(sha256,bytes) VALUES ($1,$2) ON CONFLICT (sha256) DO NOTHING", &[&source.sha256, &source.bytes]).await?;
                    tx.query_one(STORED, &[&source.sha256, &length]).await?
                }
            };
            if !stored.get::<_, bool>(0) {
                return Err(Failure::Invariant("Retained XER conflicts with its stored SHA-256."));
            }
        }
        Cow::Owned(compact.into_bytes())
    } else {
        Cow::Borrowed(payload)
    };
    tx.execute(
        "INSERT INTO sam_project_revisions (project_id, revision, state_payload, editor_account_id)
         VALUES ($1, $2, $3, $4)", &[&project, &revision, &compact.as_ref(), &editor],
).await?;
    for (role, source) in ["active", "original"].into_iter().zip(sources) {
        if let Some(source) = source {
            tx.execute(
                "INSERT INTO sam_revision_xer_sources(project_id,revision,role,sha256) VALUES ($1,$2,$3,$4)",
                &[&project, &revision, &role, &source.sha256],
).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn postgres_revisions_share_one_verified_blob_and_rollback_together() {
        let Some(store) = crate::store::Store::connect_test_database().await else { return };
        let id = format!("R7-XER-SOURCE-{}", std::process::id());
        let document = sam_commands::new_document(&id, "Source storage", "2026-11-09 08:00").unwrap();
        let mut state = sam_commands::Session::new(document).unwrap().state().clone();
        let bytes = id.as_bytes().to_vec();
        let digest = sam_domain::sha256(&bytes);
        let source = sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: digest.clone(), bytes };
        state.document.source_xer = Some(source.clone());
        state.document.original_source_xer = Some(source);
        let mut client = store.pool().get().await.unwrap();
        let tx = client.transaction().await.unwrap();
        tx.execute("INSERT INTO sam_projects(project_id,head_revision) VALUES($1,1)", &[&id]).await.unwrap();
        let first = serde_json::to_vec(&state).unwrap();
        insert_revision(&tx, &id, 1, &first, &state, None).await.unwrap();
        state.document.name = "Updated project".into();
        let second = serde_json::to_vec(&state).unwrap();
        insert_revision(&tx, &id, 2, &second, &state, None).await.unwrap();
        let rows = tx.query(
            "SELECT state_payload FROM sam_project_revisions WHERE project_id=$1 ORDER BY revision",
            &[&id],
).await.unwrap();
        for (row, full) in rows.iter().zip([first, second]) {
            let compact: &[u8] = row.get(0);
            assert!(compact.len() < full.len());
            assert_eq!(materialize(&*tx, compact).await.unwrap().as_ref(), full.as_slice());
        }
        let counts = tx.query_one(
            "SELECT (SELECT count(*) FROM sam_xer_sources WHERE sha256=$1),
                    (SELECT count(*) FROM sam_revision_xer_sources WHERE project_id=$2)",
            &[&digest, &id],
).await.unwrap();
        assert_eq!((counts.get::<_, i64>(0), counts.get::<_, i64>(1)), (1, 4));
        tx.rollback().await.unwrap();
        assert!(client.query_opt("SELECT sha256 FROM sam_xer_sources WHERE sha256=$1", &[&digest]).await.unwrap().is_none());
    }
}
