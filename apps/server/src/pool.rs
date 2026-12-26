//! One pool of people and machines over all projects: who and what is needed where in the next weeks, and what two projects need at
//! the same time. Whoever asks sees the projects they may open, and of these only the ones whose resources they may see. The same
//! person or machine is the one with the same name.
use crate::{authz::{self, Privilege}, company_home::{BEGUN, LONG_ENOUGH, ONE_AT_A_TIME}, error::Failure, store::{Account, Store, xer_sources}};
use chrono::{NaiveDate, TimeDelta};
use sam_commands::pool::{self, Need};
use sam_domain::workspace::ProjectState;
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};
use tokio_postgres::Client;

const WEEKS: i64 = 16;
/// A project larger than this is not worked out on a small server.
const LARGEST: i64 = 60 << 20;

#[derive(Debug, Serialize)]
pub(crate) struct Pool {
    /// The Monday of each week told of.
    weeks: Vec<String>,
    resources: Vec<Resource>,
    /// Projects whose resources whoever asks may not see.
    hidden: usize,
    /// Not everything is worked out yet: ask again.
    more: bool,
}

#[derive(Debug, Serialize)]
struct Resource {
    name: String,
    thing: bool,
    /// Tenths of an hour in a week; none when no project says.
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    projects: Vec<Wanted>,
}

/// The tenths of an hour one project needs it in each week.
#[derive(Debug, Serialize)]
struct Wanted { id: String, name: String, hours: Vec<u32> }

/// What is said about one version, worked out once and kept; None when it is not worked out yet and `may_work` is false.
pub(crate) async fn kept<T: serde::de::DeserializeOwned + Serialize + Send + 'static>(
    client: &Client, project: &str, revision: i64, kind: &str, format: i32, may_work: bool, of: impl FnOnce(&ProjectState) -> Result<Vec<T>, String> + Send + 'static,
) -> Result<Option<Vec<T>>, Failure> {
    if let Some(row) = client.query_opt("SELECT value FROM sam_project_kept WHERE project_id = $1 AND revision = $2 AND kind = $3 AND format = $4", &[&project, &revision, &kind, &format]).await? {
        if let Ok(kept) = serde_json::from_value(row.get(0)) { return Ok(Some(kept)); }
    }
    if !may_work { return Ok(None); }
    let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
    let row = client.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2 AND octet_length(state_payload)::bigint <= $3", &[&project, &revision, &LARGEST]).await?;
    let found = match row {
        None => Vec::new(),
        Some(row) => {
            let bytes = xer_sources::materialize(client, row.get(0)).await?.into_owned();
            let found = tokio::task::spawn_blocking(move || -> Result<_, serde_json::Error> { Ok(of(&serde_json::from_slice::<ProjectState>(&bytes)?)) }).await.map_err(Failure::internal)??;
            // One schedule that cannot be worked out keeps nobody from the others.
            found.unwrap_or_else(|error| { crate::logging::problem(&format!("{kind} of project {project} could not be worked out: {error}")); Vec::new() })
        }
    };
    client.execute("INSERT INTO sam_project_kept (project_id, revision, kind, format, value) SELECT project_id, revision, $3, $4, $5 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2
        ON CONFLICT (project_id, revision, kind) DO UPDATE SET format = excluded.format, value = excluded.value", &[&project, &revision, &kind, &format, &serde_json::to_value(&found)?]).await?;
    Ok(Some(found))
}

impl Store {
    /// The weeks from the one `today` is in.
    pub(crate) async fn pool_of_everything(&self, account: &Account, today: NaiveDate) -> Result<Pool, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let catalog = self.project_catalog(account).await?;
        let began = Instant::now();
        let first = pool::monday(today);
        let weeks: Vec<String> = (0..WEEKS).map(|n| (first + TimeDelta::weeks(n)).to_string()).collect();
        let mut client = self.pool().get().await?;
        let mut allowed = Vec::new();
        let tx = client.build_transaction().read_only(true).start().await?;
        for p in &catalog.projects {
            let sees = authz::authorize_project(&tx, account, &p.id, Privilege::View, false).await?.visibility();
            if sees.resources && matches!(sees.roots, sam_domain::privileges::ResourceRoots::All) { allowed.push(p); }
        }
        tx.commit().await?;
        let (mut more, mut all) = (false, BTreeMap::<String, Resource>::new());
        for p in &allowed {
            // Finished and planned-only work asks for nobody.
            let Some(found) = kept::<Need>(&client, &p.id, p.revision, "needs", pool::FORMAT, began.elapsed() <= LONG_ENOUGH, pool::needs).await? else { more = true; continue };
            for need in found {
                let hours: Vec<u32> = weeks.iter().map(|week| need.weeks.get(week).copied().unwrap_or(0)).collect();
                if hours.iter().all(|h| *h == 0) || need.name.is_empty() { continue; }
                let one = all.entry(need.name.to_lowercase()).or_insert_with(|| Resource { name: need.name.clone(), thing: need.thing, limit: None, projects: Vec::new() });
                one.limit = one.limit.max(need.limit);
                match one.projects.iter_mut().find(|w| w.id == p.id) {
                    // Two entries of one name in one project are the same person.
                    Some(wanted) => wanted.hours.iter_mut().zip(&hours).for_each(|(a, b)| *a += b),
                    None => one.projects.push(Wanted { id: p.id.clone(), name: p.name.clone(), hours }),
                }
            }
        }
        Ok(Pool { weeks, resources: all.into_values().collect(), hidden: catalog.projects.len() - allowed.len(), more })
    }
}
