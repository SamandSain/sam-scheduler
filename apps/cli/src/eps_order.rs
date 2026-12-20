//! EPS node order and branch copy from the command line (STRUCTURE-001 part 2): one-place moves
//! and branch copies are built by `Directory::move_sibling` / `Directory::copy_subtree`, so the CLI
//! and the desktop make exactly the same change. A standalone workspace saves it directly; for a
//! shared namespace the command only writes the request file, which `lan preview-eps` and
//! `lan commit-eps` then review and save.
use std::path::Path;

use sam_domain::eps::{Change, Directory, Shift};

fn shift(word: &str) -> Result<Shift, String> {
    match word {
        "up" => Ok(Shift::Up),
        "down" => Ok(Shift::Down),
        _ => Err("Use up or down.".into()),
    }
}

/// The change and the node IDs it creates for `args` (`move NODE up|down` or `copy NODE [PARENT]`).
pub(crate) fn build(directory: &Directory, args: &[&str]) -> Result<(Change, Vec<String>), String> {
    match args {
        ["move", node, direction] => Ok((directory.move_sibling(node, shift(direction)?)?, Vec::new())),
        ["copy", node] => directory.copy_subtree(node, directory.nodes.get(*node)
.ok_or_else(|| format!("EPS node {node} does not exist."))?.parent_source_id.as_deref()),
        ["copy", node, parent] => directory.copy_subtree(node, Some(parent)),
        _ => Err("Use move NODE_ID up|down, copy NODE_ID (beside it) or copy NODE_ID PARENT_ID.".into()),
    }
}

/// `workspace eps-move DB NODE up|down` and `workspace eps-copy DB NODE [PARENT]`: two steps like every change that saves.
/// The first run builds the change on the saved EPS (so it refuses what the save would refuse), prints it with an approval
/// code and saves nothing; the same command with `--approve CODE` saves exactly that.
pub(crate) fn workspace(path: &str, args: &[&str], approval: &[&str]) -> Result<(), String> {
    {
        let read = sam_storage::Workspace::open_read_only(Path::new(path))?;
        let directory = read.eps_directory()?;
        let (_, created) = build(&directory, args)?;
        let lines = vec![match args {
            ["move", node, direction] => format!("Move the EPS node {node} {direction} one place among its siblings."),
            _ => format!("Copy the EPS branch {} with its sub-nodes; the new nodes are {}.", args.get(1).copied().unwrap_or(""), created.join(", ")),
        }];
        if !super::direct_review::confirmed("eps-order", &lines, &(args, &directory), approval.first().copied())? {
            return Ok(());
        }
    }
    let mut store = sam_storage::Workspace::open(Path::new(path))?;
    let (change, created) = build(&store.eps_directory()?, args)?;
    let saved = store.apply_eps(change)?;
    super::print_json(&serde_json::json!({"created": created, "directory": saved}))
}

/// `lan eps-order-request ORIGIN NAMESPACE NEW_REQUEST.json move|copy...`: writes the request.
pub(crate) fn lan_request(directory: &Directory, output: &str, args: &[&str]) -> Result<(), String> {
    let (change, created) = build(directory, args)?;
    let request = sam_commands::lan::EpsRequest { change, new_nodes: created };
    super::write_new(Path::new(output), &serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)
}
