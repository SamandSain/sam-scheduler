use sam_commands::lan::PreviewCommit;
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde::de::DeserializeOwned;
use std::path::Path;

pub(super) const HELP: &str = "  planner workspace DB profiles | preview-layout-or-rule REQUEST.json | commit-layout-or-rule REQUEST.json SHA256\n  planner workspace DB preview-new-project REQUEST.json | commit-new-project REQUEST.json SHA256\n  planner lan ORIGIN <same operations>";

fn read<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(path))?)
}

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    use super::print_json;
    if let ["workspace", db, command @ ..] = args {
        let path = Path::new(db);
        match command {
            ["profiles"] => print_json(&Workspace::open_read_only(path)?.planner_profiles()?)?,
            ["preview-layout-or-rule", file] => {
                print_json(&Workspace::open_read_only(path)?.preview_planner_profiles(&read(file)?)?)?;
            }
            ["commit-layout-or-rule", file, sha] => {
                print_json(&Workspace::open(path)?.commit_planner_profiles(&read(file)?, sha)?)?;
            }
            ["preview-new-project", file] => {
                let request = read(file)?;
                let state = sam_commands::new_project::state(&request)?;
                print_json(&Workspace::open_read_only(path)?.preview_new_project(&request, &state)?)?;
            }
            ["commit-new-project", file, sha] => {
                let request = read(file)?;
                let state = sam_commands::new_project::state(&request)?;
                print_json(&Workspace::open(path)?.commit_new_project(&request, &state, sha)?)?;
            }
            _ => return Err(HELP.into()),
        }
    } else if let ["lan", origin, command @ ..] = args {
        let client = Client::from_env(origin)?;
        let fail = |e: sam_lan_client::RequestError| e.to_string();
        match command {
            ["profiles"] => print_json(&client.planner_profiles().map_err(fail)?)?,
            ["preview-layout-or-rule", file] => print_json(&client.preview_planner_profiles(&read(file)?).map_err(fail)?)?,
            ["commit-layout-or-rule", file, sha] => {
                let approval = PreviewCommit { request: read(file)?, preview_sha256: (*sha).into() };
                print_json(&client.commit_planner_profiles(&approval).map_err(fail)?)?;
            }
            ["preview-new-project", file] => print_json(&client.preview_new_project(&read(file)?).map_err(fail)?)?,
            ["commit-new-project", file, sha] => {
                let approval = PreviewCommit { request: read(file)?, preview_sha256: (*sha).into() };
                print_json(&client.commit_new_project(&approval).map_err(fail)?)?;
            }
            _ => return Err(HELP.into()),
        }
    } else {
        return Err(HELP.into());
    }
    Ok(0)
}
