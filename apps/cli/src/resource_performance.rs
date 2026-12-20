use sam_commands::{Session, lan::PreviewCommit, project_payload, usage_profile, user_preferences};
use sam_domain::{baselines::BaselineSlot, user_preferences::Change};
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde::de::DeserializeOwned;
use std::path::Path;

fn request<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    sam_compare::read_json(Path::new(path))
}

fn csv(session: &Session, output: &str) -> Result<(), String> {
    let csv = session
.baseline_fields(BaselineSlot::Project, None)?
.performance_csv()?;
    super::write_new(Path::new(output), csv.as_bytes())
}

pub fn workspace(args: &[&str]) -> Option<Result<u8, String>> {
    let open = |path: &str| Workspace::open_read_only(Path::new(path));
    let run = || -> Result<(), String> {
        match args {
            ["user-preferences", path] => super::print_json(&user_preferences::read(&open(path)?)?),
            ["preview-user-preferences", path, file] => {
                super::print_json(&user_preferences::preview(&open(path)?, &request(file)?)?)
            }
            // Without a code the command shows its Preview, as every two-step command does; `--approve CODE` and a bare code both save.
            ["commit-user-preferences", path, file] => {
                super::print_json(&user_preferences::preview(&open(path)?, &request(file)?)?)
            }
            ["commit-user-preferences", path, file, hash] => {
                super::direct_review::check_shape(hash)?;
                let approval = PreviewCommit {
                    request: request(file)?,
                    preview_sha256: (*hash).into(),
                };
                super::print_json(&user_preferences::commit(
                    &mut Workspace::open(Path::new(path))?,
                    &approval,
)?)
            }
            ["role-limits", path, id, file] => {
                let workspace = open(path)?;
                let prefs = workspace.user_preferences()?;
                let head = workspace.load(id)?;
                super::print_json(&usage_profile::role_limits(
                    &head.state.document,
                    &request(file)?,
                    prefs.settings.role_limit_source,
)?)
            }
            ["project-detail", path, id, file] => {
                super::print_json(&project_payload::read(&open(path)?, id, &request(file)?)?)
            }
            ["performance-fields", path, id, tail @ ..] => {
                let head = open(path)?.load(id)?;
                let session = Session::from_persisted_state(head.state, head.revision)?;
                match tail {
                    [] => super::print_json(&session.baseline_fields(BaselineSlot::Project, None)?),
                    [output] => csv(&session, output),
                    _ => Err("Use workspace performance-fields DB ID [NEW_CSV]".into()),
                }
            }
            _ => Err("Check the argument list: sam-scheduler help workspace shows every workspace command with its arguments.".into()),
        }
    };
    matches!(
        args.first(),
        Some(
            &("user-preferences"
                | "preview-user-preferences"
                | "commit-user-preferences"
                | "role-limits"
                | "project-detail"
                | "performance-fields")
)
)
.then(|| run().map(|()| 0))
}

pub fn lan(args: &[&str]) -> Option<Result<u8, String>> {
    let run = || -> Result<(), String> {
        let [op, origin, tail @ ..] = args else {
            return Err("Give the server origin.".into());
        };
        let client = Client::from_env(origin)?;
        let server_error = |error: sam_lan_client::RequestError| error.to_string();
        match (*op, tail) {
            ("user-preferences", []) => super::print_json(
                &client
.account_get::<sam_domain::user_preferences::Preferences>(
                        "/api/v1/me/preferences",
)
.map_err(server_error)?,
),
            ("preview-user-preferences", [file]) => super::print_json(
                &client
.account_post::<sam_domain::user_preferences::Preview>(
                        "/api/v1/me/preferences/preview",
                        &request::<Change>(file)?,
)
.map_err(server_error)?,
),
            ("commit-user-preferences", [file, hash]) => {
                let approval = PreviewCommit {
                    request: request::<Change>(file)?,
                    preview_sha256: (*hash).into(),
                };
                super::print_json(
                    &client
.account_post::<user_preferences::Saved>(
                            "/api/v1/me/preferences/commit",
                            &approval,
)
.map_err(server_error)?,
)
            }
            ("role-limits", [id, file]) => super::print_json(
                &client
.role_limits(id, &request(file)?)
.map_err(server_error)?,
),
            ("project-detail", [id, file]) => super::print_json(
                &client
.project_detail(id, &request(file)?)
.map_err(server_error)?,
),
            ("performance-fields", [id]) => super::print_json(
                &client
.performance_fields::<serde_json::Value>(id)
.map_err(server_error)?,
),
            ("performance-fields", [id, output]) => {
                let csv = client.performance_csv(id).map_err(server_error)?;
                super::write_new(Path::new(output), csv.as_bytes())
            }
            _ => Err("Check the argument list with lan help.".into()),
        }
    };
    matches!(
        args.first(),
        Some(
            &("user-preferences"
                | "preview-user-preferences"
                | "commit-user-preferences"
                | "role-limits"
                | "project-detail"
                | "performance-fields")
)
)
.then(|| run().map(|()| 0))
}
