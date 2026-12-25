use super::{Account, Store, migration::{BATCH_LOCK, identity, invalid}};
use crate::error::Failure;
use sam_commands::lan::{EpsPreview, EpsRequest, ManagedEps, eps_preview_identity};
use sam_domain::eps::{Directory, Node, validate_hierarchy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::{IsolationLevel, Transaction};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    expected_revision: i64,
    #[serde(default)]
    nodes: Vec<NodeChange>,
    #[serde(default)]
    placements: Vec<PlacementChange>,
    #[serde(default)]
    remove_nodes: Vec<String>,
    #[serde(default)]
    remove_placements: Vec<String>,
    #[serde(default)]
    order: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeChange {
    source_id: String,
    name: String,
    parent_source_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlacementChange {
    project_source_id: String,
    eps_source_id: String,
}


#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Placement {
    project_id: String,
    eps_source_id: String,
}

#[derive(Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Snapshot {
    revision: i64,
    nodes: BTreeMap<String, Node>,
    placements: BTreeMap<String, Placement>,
    /// Explicit sibling order (the nodes with a saved position, in position order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<String>,
}

impl Snapshot {
    pub(super) fn into_directory(self) -> Directory {
        managed_directory(self, BTreeMap::new()).directory
    }

    pub(super) fn check_scope(&self, expected_revision: i64, owner: &str) -> Result<(), Failure> {
        if self.revision != expected_revision {
            return Err(invalid(format!(
                "Expected EPS directory revision {expected_revision}, current revision {}.", self.revision,
)));
        }
        if !self.nodes.contains_key(owner) {
            return Err(invalid(format!("EPS node {owner} is missing from this source namespace.")));
        }
        Ok(())
    }

    pub(super) fn includes_project(&self, owner: &str, source: &str, project: &str) -> bool {
        let Some(placement) = self.placements.get(source).filter(|placement| placement.project_id == project) else {
            return false;
        };
        let mut node = placement.eps_source_id.as_str();
        for _ in 0..self.nodes.len() {
            if node == owner {
                return true;
            }
            let Some(parent) = self.nodes.get(node).and_then(|entry| entry.parent_source_id.as_deref()) else {
                return false;
            };
            node = parent;
        }
        false
    }
}

impl Change {
    pub(super) fn validate(&self) -> Result<(), Failure> {
        if self.expected_revision < 0 || (self.nodes.is_empty() && self.placements.is_empty()
            && self.remove_nodes.is_empty() && self.remove_placements.is_empty() && self.order.is_none())
        {
            return Err(invalid("Supply an EPS revision and at least one change."));
        }
        let mut ids = BTreeSet::new();
        for node in &self.nodes {
            if !identity(&node.source_id) || !identity(&node.name)
                || node.parent_source_id.as_deref().is_some_and(|parent| !identity(parent))
                || !ids.insert(&node.source_id)
            {
                return Err(invalid("EPS node IDs must be distinct and all node fields must be valid."));
            }
        }
        for node in &self.remove_nodes {
            if !identity(node) || !ids.insert(node) {
                return Err(invalid("An EPS node must have a valid ID and appear only once in the batch."));
            }
        }
        let mut listed = BTreeSet::new();
        for id in self.order.iter().flatten() {
            if !identity(id) || !listed.insert(id) {
                return Err(invalid("The EPS order must list each valid node ID once."));
            }
        }
        ids.clear();
        for placement in &self.placements {
            if !identity(&placement.project_source_id) || !identity(&placement.eps_source_id)
                || !ids.insert(&placement.project_source_id)
            {
                return Err(invalid("Supply one valid EPS placement per source project."));
            }
        }
        for project in &self.remove_placements {
            if !identity(project) || !ids.insert(project) {
                return Err(invalid("A source project must have a valid ID and appear only once in the placement changes."));
            }
        }
        Ok(())
    }
}


impl Store {
    pub(crate) async fn set_eps_manager(
        &self, namespace: &str, account: &str, grant: bool,
) -> Result<(), Failure> {
        let client = self.pool.get().await?;
        if grant {
            let updated = client.execute(
                "INSERT INTO sam_eps_managers (source_namespace, account_id)
                 SELECT d.source_namespace, a.account_id FROM sam_migration_eps_directories d CROSS JOIN sam_accounts a
                 WHERE d.source_namespace = $1 AND a.account_id = $2 AND a.deleted_at IS NULL
                 ON CONFLICT (source_namespace, account_id) DO UPDATE SET account_id = excluded.account_id",
                &[&namespace, &account],
).await?;
            if updated == 0 {
                return Err(invalid("Supply an existing EPS namespace and SAM account."));
            }
        } else {
            client.execute(
                "DELETE FROM sam_eps_managers WHERE source_namespace = $1 AND account_id = $2",
                &[&namespace, &account],
).await?;
        }
        Ok(())
    }

    pub(crate) async fn managed_eps_namespaces(&self, account: &Account) -> Result<Vec<String>, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().read_only(true)
.isolation_level(IsolationLevel::RepeatableRead).start().await?;
        crate::authz::authorize_active(&tx, account).await?;
        // An administrator manages every namespace of the server, and an editor that may add projects places them in any of
        // them; any other account only those it was granted.
        let rows = if crate::authz::authorize_add_projects(&tx, account, false).await.is_ok() {
            tx.query("SELECT source_namespace FROM sam_migration_eps_directories ORDER BY source_namespace", &[]).await?
        } else {
            tx.query(
                "SELECT g.source_namespace FROM sam_eps_managers g JOIN sam_active_credentials a USING (account_id)
                 WHERE a.account_id = $1 AND a.token_digest = $2 ORDER BY g.source_namespace",
                &[&account.id, &account.token_digest.as_slice()],
).await?
        };
        tx.commit().await?;
        Ok(rows.into_iter().map(|row| row.get(0)).collect())
    }

    pub(crate) async fn managed_eps(
        &self, namespace: &str, account: &Account,
) -> Result<ManagedEps, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().read_only(true)
.isolation_level(IsolationLevel::RepeatableRead).start().await?;
        let manages = match require_manager(&tx, namespace, account, false).await {
            Err(Failure::EpsForbidden) => { crate::authz::authorize_add_projects(&tx, account, false).await.map_err(|_| Failure::EpsForbidden)?; false }
            other => { other?; true }
        };
        let mut result = managed_directory(read(&tx, namespace).await?, mapped_projects(&tx, namespace).await?);
        if !manages {
            // Whoever only adds projects sees the tree, and in it only the projects they have a role on.
            let own: BTreeSet<String> = tx.query("SELECT project_id FROM sam_project_memberships WHERE account_id = $1", &[&account.id]).await?
.into_iter().map(|row| row.get(0)).collect();
            result.directory.placements.retain(|project, _| own.contains(project));
            result.projects.retain(|project| own.contains(project));
        }
        tx.commit().await?;
        Ok(result)
    }

    /// Preview a shared EPS change: validates it against the saved directory and writes nothing.
    pub(crate) async fn preview_managed_eps(
        &self, namespace: &str, account: &Account, request: EpsRequest,
) -> Result<EpsPreview, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().read_only(true)
.isolation_level(IsolationLevel::RepeatableRead).start().await?;
        require_manager(&tx, namespace, account, false).await?;
        let current = read(&tx, namespace).await?;
        let mappings = mapped_projects(&tx, namespace).await?;
        let (preview, _) = plan_change(namespace, &request, current, &mappings)?;
        require_no_scoped_codes(&tx, namespace, &request.change.remove_nodes).await?;
        tx.commit().await?;
        Ok(preview)
    }

    /// Commit exactly the approved Preview. The grant, revision and Preview are rechecked under the
    /// reviewed-batch lock; any mismatch leaves the directory untouched.
    pub(crate) async fn commit_managed_eps(
        &self, namespace: &str, account: &Account, request: EpsRequest, preview_sha256: &str,
) -> Result<ManagedEps, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        require_manager(&tx, namespace, account, true).await?;
        let current = read(&tx, namespace).await?;
        let mappings = mapped_projects(&tx, namespace).await?;
        let (preview, change) = plan_change(namespace, &request, current, &mappings)?;
        if preview.preview_sha256 != preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let result = managed_directory(apply_current(&tx, namespace, change, read(&tx, namespace).await?).await?, mappings);
        if result.directory != preview.after {
            return Err(Failure::PreviewMismatch);
        }
        // ADMINISTRATION-010: failure points on the publishing commit.
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(result)
    }

    pub(crate) async fn read_migration_eps(&self, namespace: &str) -> Result<Snapshot, Failure> {
        if !identity(namespace) {
            return Err(invalid("Supply a valid source namespace."));
        }
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction()
.read_only(true)
.isolation_level(IsolationLevel::RepeatableRead)
.start().await?;
        let snapshot = read(&tx, namespace).await?;
        tx.commit().await?;
        Ok(snapshot)
    }
}

fn plan_change(
    namespace: &str, request: &EpsRequest, current: Snapshot, mappings: &BTreeMap<String, String>,
) -> Result<(EpsPreview, Change), Failure> {
    if current.revision != request.change.expected_revision {
        return Err(Failure::EpsConflict(current.revision));
    }
    let revision = current.revision;
    let before = managed_directory(current, mappings.clone()).directory;
    let projects: BTreeSet<String> = mappings.keys().cloned().collect();
    let plan = before.plan(&request.change, &request.new_nodes, &projects).map_err(invalid)?;
    let source_id = |project: &str| mappings.get(project).cloned().ok_or_else(|| {
        invalid(format!("Project {project} is not mapped in this EPS namespace."))
    });
    let change = Change {
        expected_revision: revision,
        nodes: request.change.nodes.iter().map(|(source_id, node)| NodeChange {
            source_id: source_id.clone(), name: node.name.clone(), parent_source_id: node.parent_source_id.clone(),
        }).collect(),
        placements: request.change.placements.iter().map(|(project, eps_source_id)| {
            Ok(PlacementChange { project_source_id: source_id(project)?, eps_source_id: eps_source_id.clone() })
        }).collect::<Result<_, Failure>>()?,
        remove_nodes: request.change.remove_nodes.clone(),
        remove_placements: request.change.remove_placements.iter().map(|id| source_id(id)).collect::<Result<_, _>>()?,
        order: request.change.order.clone(),
    };
    change.validate()?;
    let preview_sha256 = eps_preview_identity(namespace, request, &before, &plan.after).map_err(invalid)?;
    Ok((EpsPreview { namespace: namespace.into(), before, after: plan.after, lines: plan.lines, preview_sha256 }, change))
}

use crate::authz::authorize_eps_manager as require_manager;

/// A node that owns an EPS-scoped company activity code cannot be deleted: the code names it.
/// Refused in plain words at Preview and again, under the lock, at Commit.
async fn require_no_scoped_codes(
    tx: &Transaction<'_>, namespace: &str, removed: &[String],
) -> Result<(), Failure> {
    if removed.is_empty() {
        return Ok(());
    }
    let row = tx.query_opt(
        "SELECT eps_owner_source_id, source_id, definition->>'name' FROM sam_company_objects
         WHERE source_namespace = $1 AND kind = 'activity_code' AND eps_owner_source_id = ANY($2)
         ORDER BY eps_owner_source_id, source_id LIMIT 1",
        &[&namespace, &removed],
).await?;
    if let Some(row) = row {
        let (node, code, name): (String, String, Option<String>) = (row.get(0), row.get(1), row.get(2));
        return Err(invalid(format!(
            "EPS node {node} owns the EPS-scoped activity code {code} ({}). Remove that code or move it to another node before deleting the node.",
            name.unwrap_or_default(),
)));
    }
    Ok(())
}

async fn mapped_projects(tx: &Transaction<'_>, namespace: &str) -> Result<BTreeMap<String, String>, Failure> {
    let rows = tx.query(
        "SELECT m.project_id, m.source_id FROM sam_migration_projects m
         JOIN sam_projects p ON p.project_id = m.project_id
         WHERE m.source_namespace = $1 AND p.converted_into IS NULL",
        &[&namespace],
).await?;
    Ok(rows.into_iter().map(|row| (row.get(0), row.get(1))).collect())
}

fn managed_directory(snapshot: Snapshot, mappings: BTreeMap<String, String>) -> ManagedEps {
    ManagedEps {
        directory: Directory {
            revision: snapshot.revision,
            nodes: snapshot.nodes,
            placements: snapshot.placements.into_values()
.map(|p| (p.project_id, p.eps_source_id)).collect(),
            order: snapshot.order,
            // A shared namespace keeps no renamed root: The standard names.
            root: None,
        },
        projects: mappings.into_keys().collect(),
    }
}

pub(super) async fn read(tx: &Transaction<'_>, namespace: &str) -> Result<Snapshot, Failure> {
    let Some(directory) = tx.query_opt(
        "SELECT revision FROM sam_migration_eps_directories WHERE source_namespace = $1",
        &[&namespace],
).await? else {
        return Ok(Snapshot::default());
    };
    let node_rows = tx.query(
        "SELECT source_id, name, parent_source_id, position FROM sam_migration_eps_nodes
         WHERE source_namespace = $1",
        &[&namespace],
).await?;
    let mut positions: Vec<(i32, String)> = node_rows.iter()
.filter_map(|row| row.get::<_, Option<i32>>(3).map(|position| (position, row.get(0)))).collect();
    positions.sort();
    let order = positions.into_iter().map(|(_, id)| id).collect();
    let nodes = node_rows.into_iter().map(|row| {
        (row.get(0), Node { name: row.get(1), parent_source_id: row.get(2) })
    }).collect();
    let placements = tx.query(
        "SELECT e.project_source_id, p.project_id, e.eps_source_id
           FROM sam_migration_eps_placements e
           JOIN sam_migration_projects p
             ON (p.source_namespace, p.source_id) = (e.source_namespace, e.project_source_id)
          WHERE e.source_namespace = $1",
        &[&namespace],
).await?.into_iter().map(|row| {
        (row.get(0), Placement { project_id: row.get(1), eps_source_id: row.get(2) })
    }).collect();
    Ok(Snapshot { revision: directory.get(0), nodes, placements, order })
}

/// The migration transaction already holds the exclusive reviewed-batch lock.
pub(super) async fn apply(
    tx: &Transaction<'_>, namespace: &str, change: Change,
) -> Result<Snapshot, Failure> {
    let current = read(tx, namespace).await?;
    apply_current(tx, namespace, change, current).await
}

/// Place a native project in the reviewed node under the existing EPS batch lock.
pub(super) async fn place_new_project(
    tx: &Transaction<'_>, namespace: &str, node: &str, project: &str,
) -> Result<(), Failure> {
    let current = read(tx, namespace).await?;
    current.check_scope(current.revision, node)?;
    let source_id = format!("native:{project}");
    let inserted = tx.execute(
        "INSERT INTO sam_migration_projects (source_namespace, source_id, project_id)
         VALUES ($1, $2, $3) ON CONFLICT (source_namespace, source_id) DO NOTHING",
        &[&namespace, &source_id, &project],
).await?;
    if inserted != 1 {
        return Err(invalid("This native project source ID is already mapped."));
    }
    let change = Change {
        expected_revision: current.revision,
        nodes: vec![], remove_nodes: vec![], remove_placements: vec![], order: None,
        placements: vec![PlacementChange { project_source_id: source_id, eps_source_id: node.into() }],
    };
    apply_current(tx, namespace, change, current).await?;
    Ok(())
}

/// Caller holds the exclusive batch lock through owner, destination and EPS writes.
pub(super) async fn place_restored_project(
    tx: &Transaction<'_>, owner: &str, destination: &str, account: &Account,
) -> Result<(), Failure> {
    let Some(placement) = tx.query_opt(
        "SELECT e.source_namespace, e.eps_source_id
         FROM sam_migration_eps_placements e JOIN sam_migration_projects p
           ON (e.source_namespace, e.project_source_id) = (p.source_namespace, p.source_id)
         WHERE p.project_id = $1",
        &[&owner],
).await? else {
        return Ok(());
    };
    let namespace: &str = placement.get(0);
    let node: &str = placement.get(1);
    require_manager(tx, namespace, account, true).await?;
    let source_id = format!("restore:{destination}");
    let mapped = tx.execute(
        "INSERT INTO sam_migration_projects (source_namespace, source_id, project_id)
         VALUES ($1, $2, $3) ON CONFLICT (source_namespace, source_id) DO NOTHING",
        &[&namespace, &source_id, &destination],
).await?;
    if mapped != 1 {
        return Err(invalid("This restored project source ID is already mapped."));
    }
    let current = read(tx, namespace).await?;
    let change = Change {
        expected_revision: current.revision,
        nodes: vec![],
        placements: vec![PlacementChange { project_source_id: source_id, eps_source_id: node.into() }],
        remove_nodes: vec![],
        remove_placements: vec![],
        order: None,
    };
    apply_current(tx, namespace, change, current).await?;
    Ok(())
}

/// STRUCTURE-015 part 2: place a project copy in the EPS node its source sits in. Returns the namespace and node, or
/// nothing when the source is not placed. The caller holds the batch lock and has checked `account` manages the namespace.
pub(super) async fn place_copied_project(
    tx: &Transaction<'_>, owner: &str, destination: &str,
) -> Result<Option<(String, String)>, Failure> {
    let Some(placement) = tx.query_opt(
        "SELECT e.source_namespace, e.eps_source_id
         FROM sam_migration_eps_placements e JOIN sam_migration_projects p
           ON (e.source_namespace, e.project_source_id) = (p.source_namespace, p.source_id)
         WHERE p.project_id = $1",
        &[&owner],
).await? else {
        return Ok(None);
    };
    let namespace: String = placement.get(0);
    let node: String = placement.get(1);
    let source_id = format!("copy:{destination}");
    let mapped = tx.execute(
        "INSERT INTO sam_migration_projects (source_namespace, source_id, project_id)
         VALUES ($1, $2, $3) ON CONFLICT (source_namespace, source_id) DO NOTHING",
        &[&namespace, &source_id, &destination],
).await?;
    if mapped != 1 {
        return Err(invalid("This copied project source ID is already mapped."));
    }
    let current = read(tx, &namespace).await?;
    let change = Change {
        expected_revision: current.revision,
        nodes: vec![],
        placements: vec![PlacementChange { project_source_id: source_id, eps_source_id: node.clone() }],
        remove_nodes: vec![],
        remove_placements: vec![],
        order: None,
    };
    apply_current(tx, &namespace, change, current).await?;
    Ok(Some((namespace, node)))
}

/// Remove the active EPS placement under the batch lock, preserving source bindings.
pub(super) async fn retire_project_placement(tx: &Transaction<'_>, project: &str) -> Result<bool, Failure> {
    let Some(mapping) = tx.query_opt(
        "SELECT source_namespace, source_id FROM sam_migration_projects WHERE project_id = $1", &[&project],
).await? else {
        return Ok(false);
    };
    let namespace: String = mapping.get(0);
    let source_id: String = mapping.get(1);
    let current = read(tx, &namespace).await?;
    if !current.placements.contains_key(&source_id) {
        return Ok(false);
    }
    apply_current(tx, &namespace, Change {
        expected_revision: current.revision,
        nodes: vec![],
        placements: vec![],
        remove_nodes: vec![],
        remove_placements: vec![source_id],
        order: None,
    }, current).await?;
    Ok(true)
}

/// Release a deleted project's EPS placement and remove its company and source mappings.
pub(super) async fn release_project_mapping(tx: &Transaction<'_>, project: &str) -> Result<bool, Failure> {
    let Some(_) = tx.query_opt(
        "SELECT source_namespace, source_id FROM sam_migration_projects WHERE project_id = $1", &[&project],
).await? else {
        return Ok(false);
    };
    let placed = retire_project_placement(tx, project).await?;
    tx.execute("DELETE FROM sam_company_projections WHERE project_id = $1", &[&project]).await?;
    tx.execute("DELETE FROM sam_migrated_baseline_history WHERE project_id = $1", &[&project]).await?;
    tx.execute("DELETE FROM sam_migration_projects WHERE project_id = $1", &[&project]).await?;
    Ok(placed)
}

async fn apply_current(
    tx: &Transaction<'_>, namespace: &str, change: Change, current: Snapshot,
) -> Result<Snapshot, Failure> {
    if current.revision != change.expected_revision {
        return Err(invalid(format!(
            "Expected EPS directory revision {}, current revision {}.",
            change.expected_revision, current.revision,
)));
    }
    let mut next = current.clone();
    for node in change.nodes {
        next.nodes.insert(node.source_id, Node { name: node.name, parent_source_id: node.parent_source_id });
    }
    require_no_scoped_codes(tx, namespace, &change.remove_nodes).await?;
    for id in &change.remove_nodes {
        if next.nodes.remove(id).is_none() {
            return Err(invalid(format!("EPS node {id} is not in this source namespace.")));
        }
    }
    validate_hierarchy(&next.nodes).map_err(invalid)?;
    next.order.retain(|id| next.nodes.contains_key(id));
    if let Some(order) = change.order {
        if let Some(unknown) = order.iter().find(|id| !next.nodes.contains_key(*id)) {
            return Err(invalid(format!("The EPS order names {unknown}, which is not an EPS node.")));
        }
        next.order = order;
    }
    for placement in change.placements {
        if !next.nodes.contains_key(&placement.eps_source_id) {
            return Err(invalid(format!("EPS node {} is missing from this source namespace.", placement.eps_source_id)));
        }
        let mapped = tx.query_opt(
            "SELECT project_id FROM sam_migration_projects
             WHERE source_namespace = $1 AND source_id = $2",
            &[&namespace, &placement.project_source_id],
).await?.ok_or_else(|| invalid(format!("Project {} has no reviewed source mapping.", placement.project_source_id)))?;
        next.placements.insert(placement.project_source_id, Placement {
            project_id: mapped.get(0), eps_source_id: placement.eps_source_id,
        });
    }
    for id in &change.remove_placements {
        if next.placements.remove(id).is_none() {
            return Err(invalid(format!("Project {id} has no saved EPS placement in this source namespace.")));
        }
    }
    for (project, placement) in &next.placements {
        if !next.nodes.contains_key(&placement.eps_source_id) {
            return Err(invalid(format!(
                "EPS node {} still contains project {project}. Move or remove that placement first.",
                placement.eps_source_id,
)));
        }
    }
    if next == current {
        return Ok(current);
    }
    next.revision = current.revision.checked_add(1).ok_or(Failure::Invariant("EPS revisions exhausted."))?;
    tx.execute(
        "INSERT INTO sam_migration_eps_directories (source_namespace, revision) VALUES ($1, $2)
         ON CONFLICT (source_namespace) DO UPDATE SET revision = excluded.revision",
        &[&namespace, &next.revision],
).await?;
    for (id, node) in next.nodes.iter().filter(|(id, node)| current.nodes.get(*id) != Some(*node)) {
        tx.execute(
            "INSERT INTO sam_migration_eps_nodes (source_namespace, source_id, name, parent_source_id)
             VALUES ($1, $2, $3, $4) ON CONFLICT (source_namespace, source_id)
             DO UPDATE SET name = excluded.name, parent_source_id = excluded.parent_source_id",
            &[&namespace, id, &node.name, &node.parent_source_id],
).await?;
    }
    for (id, placement) in next.placements.iter().filter(|(id, placement)| current.placements.get(*id) != Some(*placement)) {
        tx.execute(
            "INSERT INTO sam_migration_eps_placements (source_namespace, project_source_id, eps_source_id)
             VALUES ($1, $2, $3) ON CONFLICT (source_namespace, project_source_id)
             DO UPDATE SET eps_source_id = excluded.eps_source_id",
            &[&namespace, id, &placement.eps_source_id],
).await?;
    }
    if next.order != current.order {
        tx.execute(
            "UPDATE sam_migration_eps_nodes SET position = NULL WHERE source_namespace = $1",
            &[&namespace],
).await?;
        for (position, id) in next.order.iter().enumerate() {
            let position = i32::try_from(position).map_err(|_| Failure::Invariant("EPS order is too long."))?;
            tx.execute(
                "UPDATE sam_migration_eps_nodes SET position = $3 WHERE source_namespace = $1 AND source_id = $2",
                &[&namespace, id, &position],
).await?;
        }
    }
    tx.execute(
        "DELETE FROM sam_migration_eps_placements
         WHERE source_namespace = $1 AND project_source_id = ANY($2)",
        &[&namespace, &change.remove_placements],
).await?;
    tx.execute(
        "DELETE FROM sam_migration_eps_nodes WHERE source_namespace = $1 AND source_id = ANY($2)",
        &[&namespace, &change.remove_nodes],
).await?;
    Ok(next)
}

/// Focused checks for the EPS-scoped code refusal and the in-transaction `disabled` re-check.
/// They need a disposable PostgreSQL schema that the tests migrate at startup:
/// set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without running.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::token_digest;
    use serde_json::json;

    async fn exec(store: &Store, sql: &str, args: &[&(dyn tokio_postgres::types::ToSql + Sync)]) {
        store.pool().get().await.unwrap().execute(sql, args).await.unwrap();
    }

    async fn fixture(store: &Store, tag: &str) -> (String, Account) {
        let namespace = format!("TEST-{tag}");
        let account_id = format!("tester-{tag}");
        let token = format!("{:064x}", u128::from_str_radix(&tag.replace('-', ""), 36).unwrap_or(7));
        let digest = token_digest(&token).unwrap();
        store.provision_account(&account_id, digest).await.unwrap();
        exec(store, "INSERT INTO sam_migration_eps_directories (source_namespace, revision) VALUES ($1, 1)", &[&namespace]).await;
        for (id, parent) in [("ROOT", None), ("OWN", Some("ROOT")), ("SPARE", Some("ROOT"))] {
            exec(store, "INSERT INTO sam_migration_eps_nodes (source_namespace, source_id, name, parent_source_id) VALUES ($1, $2, $2, $3)",
                &[&namespace, &id, &parent]).await;
        }
        exec(store, "INSERT INTO sam_eps_managers (source_namespace, account_id) VALUES ($1, $2)", &[&namespace, &account_id]).await;
        exec(store, "INSERT INTO sam_company_objects (source_namespace, kind, source_id, revision, definition, eps_owner_source_id)
                     VALUES ($1, 'activity_code', 'C1', 1, '{\"id\":\"C1\",\"name\":\"Phase\"}'::jsonb, 'OWN')", &[&namespace]).await;
        // A minimal saved state with what the catalog reads: the name and the project dates.
        let project = format!("P-{tag}");
        store.pool().get().await.unwrap().batch_execute(&format!(
            "BEGIN; INSERT INTO sam_projects (project_id, head_revision) VALUES ('{project}', 1);
             INSERT INTO sam_project_revisions (project_id, revision, state_payload) VALUES ('{project}', 1, '{{\"document\":{{\"name\":\"Catalog check\",\"input\":{{\"project\":{{\"planned_start\":\"2027-01-04 08:00\",\"data_date\":\"2027-01-04 08:00\",\"must_finish_by\":null}}}}}}}}'::bytea);
             INSERT INTO sam_project_memberships (project_id, account_id, profile) VALUES ('{project}', '{account_id}', 'Editor'); COMMIT;"
)).await.unwrap();
        (namespace, store.account(digest).await.unwrap())
    }

    fn request(change: serde_json::Value) -> EpsRequest {
        serde_json::from_value(json!({"change": change})).unwrap()
    }

    #[tokio::test]
    async fn deleting_a_node_that_owns_an_eps_scoped_code_is_refused_in_plain_words_with_nothing_written() {
        let Some(store) = Store::connect_test_database().await else { return };
        let tag = format!("a{}", std::process::id());
        let (namespace, account) = fixture(&store, &tag).await;
        let delete = request(json!({"expected_revision": 1, "remove_nodes": ["OWN"]}));
        let refused = store.preview_managed_eps(&namespace, &account, delete.clone()).await.err()
.expect("Preview must refuse a node that owns an EPS-scoped code");
        let text = refused.to_string();
        assert!(text.contains("OWN") && text.contains("C1") && text.contains("Remove that code or move it"), "{text}");
        assert!(!matches!(refused, Failure::Internal(_)), "{text}");
        // A node without a code still previews and commits.
        let ok = request(json!({"expected_revision": 1, "remove_nodes": ["SPARE"]}));
        let preview = store.preview_managed_eps(&namespace, &account, ok).await.unwrap();
        // The code appears after that Preview: Commit refuses the same way, nothing is written.
        exec(&store, "UPDATE sam_company_objects SET eps_owner_source_id = 'SPARE' WHERE source_namespace = $1", &[&namespace]).await;
        let ok = request(json!({"expected_revision": 1, "remove_nodes": ["SPARE"]}));
        let late = store.commit_managed_eps(&namespace, &account, ok, &preview.preview_sha256).await.err()
.expect("Commit must refuse a node whose code appeared after Preview");
        assert!(late.to_string().contains("SPARE") && late.to_string().contains("C1"), "{late}");
        assert!(!matches!(late, Failure::Internal(_)));
        let client = store.pool().get().await.unwrap();
        let nodes: i64 = client.query_one("SELECT count(*) FROM sam_migration_eps_nodes WHERE source_namespace = $1", &[&namespace]).await.unwrap().get(0);
        let revision: i64 = client.query_one("SELECT revision FROM sam_migration_eps_directories WHERE source_namespace = $1", &[&namespace]).await.unwrap().get(0);
        assert_eq!((nodes, revision), (3, 1), "nothing may be written");
    }

    #[tokio::test]
    async fn sibling_order_and_a_copied_branch_are_saved_read_back_and_reflected_in_the_preview() {
        let Some(store) = Store::connect_test_database().await else { return };
        let tag = format!("c{}", std::process::id());
        let (namespace, account) = fixture(&store, &tag).await;
        let before = store.managed_eps(&namespace, &account).await.unwrap().directory;
        assert_eq!(before.children(Some("ROOT")), ["OWN", "SPARE"]);
        // Move SPARE above OWN: Preview says so in words, Commit saves it and a re-read shows it.
        let change = before.move_sibling("SPARE", sam_domain::eps::Shift::Up).unwrap();
        let reorder = EpsRequest { change, new_nodes: vec![] };
        let preview = store.preview_managed_eps(&namespace, &account, reorder.clone()).await.unwrap();
        assert!(preview.lines.iter().any(|l| l.starts_with("Reorder the nodes under")), "{:?}", preview.lines);
        let saved = store.commit_managed_eps(&namespace, &account, reorder, &preview.preview_sha256).await.unwrap();
        assert_eq!(saved.directory, preview.after);
        let again = store.managed_eps(&namespace, &account).await.unwrap().directory;
        assert_eq!(again.children(Some("ROOT")), ["SPARE", "OWN"]);
        assert_eq!(again.revision, 2);
        // Copy the ROOT branch: three new nodes, the order is kept, and the project placements stay.
        let (change, new_nodes) = again.copy_subtree("ROOT", None).unwrap();
        let copy = EpsRequest { change, new_nodes };
        let preview = store.preview_managed_eps(&namespace, &account, copy.clone()).await.unwrap();
        let saved = store.commit_managed_eps(&namespace, &account, copy, &preview.preview_sha256).await.unwrap();
        assert_eq!(saved.directory.children(Some("ROOT-COPY")), ["SPARE-COPY", "OWN-COPY"]);
        assert_eq!(saved.directory.nodes["ROOT-COPY"].name, "Copy of ROOT");
        let again = store.managed_eps(&namespace, &account).await.unwrap().directory;
        assert_eq!(again, saved.directory);
    }

    #[tokio::test]
    async fn a_request_authenticated_before_the_account_was_disabled_is_refused_inside_the_transaction() {
        let Some(store) = Store::connect_test_database().await else { return };
        let tag = format!("b{}", std::process::id());
        let (namespace, account) = fixture(&store, &tag).await;
        assert_eq!(store.managed_eps_namespaces(&account).await.unwrap(), vec![namespace.clone()]);
        // Authentication already passed (`account` exists); the account is now disabled.
        exec(&store, "UPDATE sam_accounts SET disabled = true WHERE account_id = $1", &[&account.id]).await;
        assert!(matches!(store.managed_eps_namespaces(&account).await.err(), Some(Failure::Unauthorized)), "namespace list");
        assert!(matches!(store.managed_eps(&namespace, &account).await.err(), Some(Failure::EpsForbidden)), "read");
        let change = request(json!({"expected_revision": 1, "remove_nodes": ["SPARE"]}));
        assert!(matches!(store.preview_managed_eps(&namespace, &account, change.clone()).await.err(), Some(Failure::EpsForbidden)), "preview");
        assert!(matches!(store.commit_managed_eps(&namespace, &account, change, "0").await.err(), Some(Failure::EpsForbidden)), "commit");
        assert!(matches!(store.project_catalog(&account).await.err(), Some(Failure::Unauthorized)), "catalog read");
        exec(&store, "UPDATE sam_accounts SET disabled = false WHERE account_id = $1", &[&account.id]).await;
        assert_eq!(store.project_catalog(&account).await.unwrap().projects.len(), 1, "the enabled account sees its project");
        exec(&store, "UPDATE sam_accounts SET disabled = true WHERE account_id = $1", &[&account.id]).await;
        let client = store.pool().get().await.unwrap();
        let nodes: i64 = client.query_one("SELECT count(*) FROM sam_migration_eps_nodes WHERE source_namespace = $1", &[&namespace]).await.unwrap().get(0);
        assert_eq!(nodes, 3, "nothing may be written");
    }
    #[tokio::test]
    async fn migrate_makes_one_default_eps_and_an_administrator_without_a_manager_row_manages_it() {
        let Some(store) = Store::connect_test_database().await else { return };
        store.migrate().await.unwrap();
        let count = |sql: &'static str| {
            let store = store.clone();
            async move { store.pool().get().await.unwrap().query_one(sql, &[]).await.unwrap().get::<_, i64>(0) }
        };
        let directories = count("SELECT count(*) FROM sam_migration_eps_directories").await;
        assert!(directories >= 1, "a migrated server always has an EPS to start from");
        // Running it again changes nothing. Only the EPS a migration makes is counted: other checks make theirs in this database
        // at the same time.
        const MADE: [&str; 2] = ["SELECT count(*) FROM sam_migration_eps_directories WHERE source_namespace = 'Company'", "SELECT count(*) FROM sam_migration_eps_nodes WHERE source_namespace = 'Company'"];
        assert_eq!(crate::store::DEFAULT_EPS_NAMESPACE, "Company");
        let made = [count(MADE[0]).await, count(MADE[1]).await];
        store.migrate().await.unwrap();
        assert_eq!([count(MADE[0]).await, count(MADE[1]).await], made);
        // An administrator (no manager row) lists, previews and commits; an ordinary account is refused.
        let (admin_id, plain_id) = (format!("epsadmin{}", std::process::id()), format!("epsplain{}", std::process::id()));
        let mut accounts = Vec::new();
        for (id, seed) in [(&admin_id, 11u128), (&plain_id, 12u128)] {
            let digest = token_digest(&format!("{:064x}", seed + std::process::id() as u128 * 100)).unwrap();
            store.provision_account(id, digest).await.unwrap();
            accounts.push(store.account(digest).await.unwrap());
        }
        exec(&store, "INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&admin_id]).await;
        let (admin, plain) = (&accounts[0], &accounts[1]);
        let namespaces = store.managed_eps_namespaces(admin).await.unwrap();
        assert!(namespaces.iter().any(|name| name == crate::store::DEFAULT_EPS_NAMESPACE) || directories > 1, "the administrator sees the namespaces");
        assert!(store.managed_eps_namespaces(plain).await.unwrap().is_empty(), "an ordinary account manages none");
        let namespace = namespaces[0].clone();
        let current = store.managed_eps(&namespace, admin).await.unwrap().directory;
        let node = format!("N{}", std::process::id());
        let add = request(json!({"expected_revision": current.revision, "nodes": {(node.clone()): {"name": "Added", "parent_source_id": null}}}));
        let add = EpsRequest { new_nodes: vec![node.clone()], ..add };
        let preview = store.preview_managed_eps(&namespace, admin, add.clone()).await.unwrap();
        let saved = store.commit_managed_eps(&namespace, admin, add.clone(), &preview.preview_sha256).await.unwrap();
        assert!(saved.directory.nodes.contains_key(&node));
        assert!(matches!(store.preview_managed_eps(&namespace, plain, add).await.err(), Some(Failure::EpsForbidden)));
    }
}
