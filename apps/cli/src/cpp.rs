use sam_commands::{
    Session,
    cpp_export::{self, Request},
    lan::PreviewCommit,
};
use sam_domain::cpp::{Change, Library};
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::path::Path;

pub const HELP: &str = "\
  workspace cpp-templates DB
  workspace cpp-template-preview DB CHANGE.json
  workspace cpp-template-commit DB CHANGE.json APPROVAL_SHA256
  workspace export-cpp DB PROJECT REVISION TEMPLATE BASELINE_ID|none NEW_ZIP [APPROVAL_SHA256]
  lan cpp-templates ORIGIN
  lan cpp-template-preview ORIGIN CHANGE.json
  lan cpp-template-commit ORIGIN CHANGE.json APPROVAL_SHA256
  lan export-cpp ORIGIN PROJECT REVISION TEMPLATE BASELINE_ID|none NEW_ZIP [APPROVAL_SHA256]
Export CPP reads the specified saved project revision. Run without a hash to review the package. The same command with the hash publishes the complete ZIP to a new file.";

fn change(filename: &str) -> Result<Change, String> {
    sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(filename))?)
}

fn request(library: Library, rev: &str, template: &str, baseline: &str) -> Result<Request, String> {
    let template = library
.templates
.get(&template.to_lowercase())
.ok_or("Unknown saved CPP template")?
.clone();
    let expected_revision = rev
.parse()
.map_err(|_| "CPP requires a saved numerical revision")?;
    Ok(Request {
        expected_revision,
        template,
        baseline_id: (baseline != "none").then(|| baseline.into()),
    })
}

pub fn workspace(args: &[&str]) -> Result<u8, String> {
    match args {
        ["cpp-templates", db] => {
            crate::print_json(&Workspace::open_read_only(Path::new(db))?.cpp_templates()?)?
        }
        ["cpp-template-preview", db, file] => crate::print_json(
            &Workspace::open_read_only(Path::new(db))?.preview_cpp_templates(&change(file)?)?,
)?,
        ["cpp-template-commit", db, file, hash] => crate::print_json(
            &Workspace::open(Path::new(db))?.commit_cpp_templates(&change(file)?, hash)?,
)?,
        [
            "export-cpp",
            db,
            project,
            revision,
            template,
            baseline,
            file,
            tail @ ..,
        ] if tail.len() <= 1 => {
            let store = Workspace::open_read_only(Path::new(db))?;
            let request = request(store.cpp_templates()?, revision, template, baseline)?;
            let plan = Session::open(&store, project)?.plan_cpp(&request)?;
            if let Some(hash) = tail.first() {
                cpp_export::publish(Path::new(file), plan.approved_bytes(hash)?)?;
            }
            crate::print_json(&plan.preview)?;
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}

pub fn lan(args: &[&str]) -> Result<u8, String> {
    let server_error = |e: sam_lan_client::RequestError| e.to_string();
    match args {
        ["cpp-templates", origin] => crate::print_json(
            &Client::from_env(origin)?
.cpp_templates()
.map_err(server_error)?,
)?,
        ["cpp-template-preview", origin, file] => crate::print_json(
            &Client::from_env(origin)?
.preview_cpp_templates(&change(file)?)
.map_err(server_error)?,
)?,
        ["cpp-template-commit", origin, file, hash] => {
            let approval = PreviewCommit {
                request: change(file)?,
                preview_sha256: (*hash).into(),
            };
            crate::print_json(
                &Client::from_env(origin)?
.commit_cpp_templates(&approval)
.map_err(server_error)?,
)?;
        }
        [
            "export-cpp",
            origin,
            project,
            revision,
            template,
            baseline,
            file,
            tail @ ..,
        ] if tail.len() <= 1 => {
            let client = Client::from_env(origin)?;
            let request = request(
                client.cpp_templates().map_err(server_error)?,
                revision,
                template,
                baseline,
)?;
            let preview = client
.preview_cpp(project, &request)
.map_err(server_error)?;
            if let Some(hash) = tail.first() {
                if *hash != preview.preview_sha256 {
                    return Err(
                        "CPP output differs from the approved Preview. No file was written.".into(),
);
                }
                let bytes = client
.read_cpp(
                        project,
                        &PreviewCommit {
                            request,
                            preview_sha256: (*hash).into(),
                        },
)
.map_err(server_error)?;
                if sam_domain::sha256(&bytes) != preview.report.sha256 {
                    return Err(
                        "The received CPP package differs from the approved Preview.".into(),
);
                }
                cpp_export::publish(Path::new(file), &bytes)?;
            }
            crate::print_json(&preview)?;
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
