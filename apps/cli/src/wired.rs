//! Command-line commands for seven capabilities that the shared server or the command layer already had but the
//! command line did not: Top-Down Estimation, Tracking, Admin Categories, Admin
//! Preferences, E-Mail settings, the Enterprise Funding Sources dictionary and Financial Period Calendars.
//!
//! Every write is the existing reviewed Preview then Commit: a Preview prints the exact lines and a fingerprint and
//! writes nothing; the Commit takes the same request file and that fingerprint, recomputes the Preview from what is
//! saved now and saves only if it is the same. Output is JSON; errors are the plain-words errors every command uses.
//! `WIRED` lists the commands in one table (name, scope, kind, family, usage, administration-only) so the agent
//! registry can describe them without reading this file. Administration-only commands are for people on the command
//! line; they stay out of the agent scope.
use sam_commands::{
    admin_categories, admin_preferences, finance_dictionary,
    lan::{PreviewCommit, ProjectRevision},
    mail_review, top_down, top_down_network, tracking, Session,
};
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde::de::DeserializeOwned;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Reads and writes nothing.
    Read,
    /// Shows the exact change and its fingerprint; writes nothing.
    Preview,
    /// Saves exactly the change a Preview showed, only when the fingerprint still matches.
    Commit,
    /// Records a message in SAM's local mail capture list. Nothing is sent and no setting changes.
    Capture,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // kind and family are read by the agent registry
pub struct Wired {
    /// The command word after `workspace` or `lan`.
    pub name: &'static str,
    /// `workspace` (a local database) or `lan` (a shared server).
    pub scope: &'static str,
    pub kind: Kind,
    /// The capability, as the desktop menu names it.
    pub family: &'static str,
    /// The arguments after the command word.
    pub usage: &'static str,
    /// True when only a SAM administrator may run it on a server (people only; not in the agent scope).
    pub admin_only: bool,
}

const fn w(name: &'static str, scope: &'static str, kind: Kind, family: &'static str, usage: &'static str, admin_only: bool) -> Wired {
    Wired { name, scope, kind, family, usage, admin_only }
}

use Kind::{Capture, Commit, Preview, Read};

pub const WIRED: &[Wired] = &[
    w("top-down", "workspace", Read, "Top Down Estimation", "DB ID [NEW_JSON]", false),
    w("top-down-compare", "workspace", Read, "Top Down Estimation", "DB ID REQUEST.json", false),
    w("preview-top-down", "workspace", Preview, "Top Down Estimation", "DB ID REQUEST.json", false),
    w("commit-top-down", "workspace", Commit, "Top Down Estimation", "DB ID REQUEST.json APPROVAL_CODE", false),
    w("tracking", "workspace", Read, "Tracking Layouts", "DB ID [LAYOUT [NEW_JSON]] [--text]", false),
    w("admin-categories", "workspace", Read, "Admin Categories", "DB", false),
    w("preview-admin-categories", "workspace", Preview, "Admin Categories", "DB REQUEST.json", true),
    w("commit-admin-categories", "workspace", Commit, "Admin Categories", "DB REQUEST.json APPROVAL_CODE", true),
    w("admin-preferences", "workspace", Read, "Admin Preferences", "DB", false),
    w("preview-admin-preferences", "workspace", Preview, "Admin Preferences", "DB REQUEST.json", true),
    w("commit-admin-preferences", "workspace", Commit, "Admin Preferences", "DB REQUEST.json APPROVAL_CODE", true),
    w("funding-dictionary", "workspace", Read, "Enterprise Funding Sources", "DB", false),
    w("preview-funding-dictionary", "workspace", Preview, "Enterprise Funding Sources", "DB REQUEST.json", true),
    w("commit-funding-dictionary", "workspace", Commit, "Enterprise Funding Sources", "DB REQUEST.json APPROVAL_CODE", true),
    w("financial-period-calendars", "workspace", Read, "Financial Period Calendars", "DB", false),
    w("top-down", "lan", Read, "Top Down Estimation", "ORIGIN ID [NEW_JSON]", false),
    w("top-down-compare", "lan", Read, "Top Down Estimation", "ORIGIN ID REQUEST.json", false),
    w("preview-top-down", "lan", Preview, "Top Down Estimation", "ORIGIN ID REQUEST.json", false),
    w("commit-top-down", "lan", Commit, "Top Down Estimation", "ORIGIN ID REQUEST.json APPROVAL_CODE", false),
    w("tracking", "lan", Read, "Tracking Layouts", "ORIGIN ID [LAYOUT [NEW_JSON]] [--text]", false),
    w("admin-categories", "lan", Read, "Admin Categories", "ORIGIN", false),
    w("preview-admin-categories", "lan", Preview, "Admin Categories", "ORIGIN REQUEST.json", true),
    w("commit-admin-categories", "lan", Commit, "Admin Categories", "ORIGIN REQUEST.json APPROVAL_CODE", true),
    w("admin-preferences", "lan", Read, "Admin Preferences", "ORIGIN", true),
    w("preview-admin-preferences", "lan", Preview, "Admin Preferences", "ORIGIN REQUEST.json", true),
    w("commit-admin-preferences", "lan", Commit, "Admin Preferences", "ORIGIN REQUEST.json APPROVAL_CODE", true),
    w("funding-dictionary", "lan", Read, "Enterprise Funding Sources", "ORIGIN", false),
    w("preview-funding-dictionary", "lan", Preview, "Enterprise Funding Sources", "ORIGIN REQUEST.json", true),
    w("commit-funding-dictionary", "lan", Commit, "Enterprise Funding Sources", "ORIGIN REQUEST.json APPROVAL_CODE", true),
    w("financial-period-calendars", "lan", Read, "Financial Period Calendars", "ORIGIN", false),
    w("mail", "lan", Read, "E-Mail Settings", "ORIGIN", false),
    w("preview-mail", "lan", Preview, "E-Mail Settings", "ORIGIN CHANGE.json", false),
    w("commit-mail", "lan", Commit, "E-Mail Settings", "ORIGIN CHANGE.json APPROVAL_CODE", false),
    w("mail-captured", "lan", Read, "E-Mail Settings", "ORIGIN", false),
    w("mail-test", "lan", Capture, "E-Mail Settings", "ORIGIN REQUEST.json", false),
];

/// The help text for these commands, generated from `WIRED`.
pub fn help() -> String {
    let mut out = String::from(
        "\nTop Down Estimation, Tracking, Admin Categories, Admin Preferences, E-Mail, Funding Sources and Financial Period Calendars:\n",
);
    for scope in ["workspace", "lan"] {
        for c in WIRED.iter().filter(|c| c.scope == scope) {
            out.push_str(&format!("  {scope} {} {}{}\n", c.name, c.usage, if c.admin_only { "  (administrator)" } else { "" }));
        }
    }
    out.push_str(
        "  Each preview-X prints the exact lines and a APPROVAL_CODE and writes nothing; commit-X takes the same request file and\n  that fingerprint and saves only if it still matches what is saved now. Top Down REQUEST.json is {\"expected_revision\":N,\"op\":{\"operation\":\"set_wbs_weight\"|\"set_activity_weight\"|\"save_estimate\"|\"remove_estimate\"|\"apply\"|\"apply_saved\"|\"apply_estimate\"|\"save_estimate_as\"|\"apply_history\"|\"remove_history\",...}}.\n  Admin Categories, Admin Preferences and Funding REQUEST.json files are the same change the desktop dialogs send. E-Mail CHANGE.json is {\"expected_revision\",\"settings\",\"password\":{\"action\":\"keep\"|\"clear\"|\"set\",\"value\"}}; mail-test records a message in the local capture list and sends nothing.\n",
);
    out
}

fn request<T: DeserializeOwned>(file: &str) -> Result<T, String> {
    sam_compare::read_json(Path::new(file))
}

fn emit(value: &impl serde::Serialize, output: Option<&str>) -> Result<(), String> {
    match output {
        None => super::print_json(value),
        Some(file) => super::write_new(Path::new(file), &serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?),
    }
}

fn server(e: sam_lan_client::RequestError) -> String {
    e.to_string()
}

/// `None` for the Preview command, the fingerprint for the Commit command.
fn approval<'a>(op: &str, preview_name: &str, tail: &[&'a str]) -> Result<Option<&'a str>, String> {
    match (op == preview_name, tail) {
        (true, []) => Ok(None),
        (false, [sha]) => Ok(Some(*sha)),
        _ => Err(format!(
            "Use {preview_name} ... REQUEST.json, then {} ... REQUEST.json APPROVAL_CODE.",
            preview_name.replacen("preview-", "commit-", 1)
)),
    }
}

fn split_text<'a>(args: &[&'a str]) -> (Vec<&'a str>, bool) {
    (args.iter().copied().filter(|a| *a != "--text").collect(), args.contains(&"--text"))
}

/// Lean Preview of a top-down request: the fingerprint, the units and costs before and after, and the stored
/// weights and estimates after the change. The whole project state is not repeated.
fn top_down_preview(current: &Session, request: &top_down_network::Request, staged: &Session) -> Result<serde_json::Value, String> {
    let preview = top_down_network::preview(staged)?;
    Ok(serde_json::json!({
        "expected_revision": request.expected_revision,
        "preview_sha256": preview.preview_sha256,
        "compare": top_down::compare_op(current.document(), &request.op)?,
        "store_after": top_down::store(staged.document())?,
        "writes_assignments": top_down_network::writes_assignments(&request.op),
    }))
}

fn tracking_output(session: &Session, tail: &[&str], text: bool) -> Result<u8, String> {
    match tail {
        [] => emit(&serde_json::json!({ "tracking_layouts": session.tracking_layout_names() }), None)?,
        [layout, rest @ ..] if rest.len() <= 1 => {
            let report = tracking::report(session, layout)?;
            if text {
                let table = tracking::to_text(&report);
                match rest.first() {
                    None => print!("{table}"),
                    Some(file) => super::write_new(Path::new(file), table.as_bytes())?,
                }
            } else {
                emit(&report, rest.first().copied())?;
            }
        }
        _ => return Err("Use tracking DB ID [LAYOUT [NEW_JSON]] [--text].".into()),
    }
    Ok(0)
}

/// Local commands; `None` when `args` is not one of them.
pub fn workspace(args: &[&str]) -> Option<Result<u8, String>> {
    let name = *args.first()?;
    if !WIRED.iter().any(|c| c.scope == "workspace" && c.name == name) {
        return None;
    }
    Some(workspace_run(args))
}

fn workspace_run(args: &[&str]) -> Result<u8, String> {
    let open = |path: &str| Workspace::open_read_only(Path::new(path));
    match args {
        ["top-down", path, id, tail @ ..] if tail.len() <= 1 => {
            let session = Session::open(&open(path)?, id)?;
            emit(
                &serde_json::json!({ "revision": session.revision(), "top_down": top_down::store(session.document())? }),
                tail.first().copied(),
)?;
        }
        ["top-down-compare", path, id, file] => {
            let session = Session::open(&open(path)?, id)?;
            let req: top_down_network::Request = request(file)?;
            emit(&top_down::compare_op(session.document(), &req.op)?, None)?;
        }
        [op @ ("preview-top-down" | "commit-top-down"), path, id, file, tail @ ..] => {
            let approved = approval(op, "preview-top-down", tail)?;
            let store = open(path)?;
            let current = Session::open(&store, id)?;
            let req: top_down_network::Request = request(file)?;
            let staged = top_down_network::stage(ProjectRevision { revision: current.revision(), state: current.state().clone() }, &req)?;
            let preview = top_down_network::preview(&staged)?;
            let Some(approved) = approved else {
                emit(&top_down_preview(&current, &req, &staged)?, None)?;
                return Ok(0);
            };
            if approved != preview.preview_sha256 {
                return Err("The project changed since this Top Down Preview. Run the Preview again. Nothing was saved.".into());
            }
            drop(store);
            let revision = Workspace::open(Path::new(path))?.save_project_group([(staged.revision(), staged.state(), staged.dirty())])?[0];
            emit(&serde_json::json!({ "saved": true, "revision": revision }), None)?;
        }
        ["tracking", rest @ ..] => {
            let (rest, text) = split_text(rest);
            let [path, id, tail @ ..] = rest.as_slice() else {
                return Err("Use tracking DB ID [LAYOUT [NEW_JSON]] [--text].".into());
            };
            return tracking_output(&Session::open(&open(path)?, id)?, tail, text);
        }
        ["admin-categories", path] => emit(&admin_categories::read(&open(path)?)?, None)?,
        ["preview-admin-categories", path, file] => {
            let (preview, refusals) = admin_categories::preview_in_workspace(&open(path)?, &request(file)?)?;
            let mut shown = serde_json::to_value(&preview).map_err(|e| e.to_string())?;
            shown["refusals"] = serde_json::json!(refusals);
            emit(&shown, None)?;
        }
        ["commit-admin-categories", path, file, sha] => {
            let commit = PreviewCommit { request: request(file)?, preview_sha256: (*sha).into() };
            emit(&admin_categories::commit_in_workspace(&mut Workspace::open(Path::new(path))?, commit)?, None)?;
        }
        ["admin-preferences", path] => emit(&admin_preferences::read(&open(path)?)?, None)?,
        ["preview-admin-preferences", path, file] => {
            emit(&admin_preferences::preview(&open(path)?, &request(file)?)?, None)?;
        }
        ["commit-admin-preferences", path, file, sha] => {
            let commit = PreviewCommit { request: request(file)?, preview_sha256: (*sha).into() };
            emit(&admin_preferences::commit(&mut Workspace::open(Path::new(path))?, commit)?, None)?;
        }
        ["funding-dictionary", path] => emit(&finance_dictionary::read(&open(path)?)?, None)?,
        ["financial-period-calendars", path] => {
            let saved = finance_dictionary::read(&open(path)?)?;
            emit(&serde_json::json!({ "revision": saved.revision, "period_calendars": saved.dictionary.period_calendars }), None)?;
        }
        ["preview-funding-dictionary", path, file] => {
            emit(&finance_dictionary::preview(&open(path)?, &request(file)?)?, None)?;
        }
        ["commit-funding-dictionary", path, file, sha] => {
            let commit = PreviewCommit { request: request(file)?, preview_sha256: (*sha).into() };
            emit(&finance_dictionary::commit_in_workspace(&mut Workspace::open(Path::new(path))?, commit)?, None)?;
        }
        _ => return Err("Check the argument list: sam-scheduler help workspace shows every workspace command with its arguments.".into()),
    }
    Ok(0)
}

/// Shared-server commands; `None` when `args` is not one of them.
pub fn lan(args: &[&str]) -> Option<Result<u8, String>> {
    let name = *args.first()?;
    if !WIRED.iter().any(|c| c.scope == "lan" && c.name == name) {
        return None;
    }
    Some(lan_run(args))
}

fn open_shared(origin: &str, id: &str) -> Result<Session, String> {
    let opened = Client::from_env(origin)?.open(id).map_err(server)?.project;
    Session::from_persisted_state(opened.state, opened.revision)
}

fn lan_run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["top-down", origin, id, tail @ ..] if tail.len() <= 1 => {
            let session = open_shared(origin, id)?;
            emit(
                &serde_json::json!({ "revision": session.revision(), "top_down": top_down::store(session.document())? }),
                tail.first().copied(),
)?;
        }
        ["top-down-compare", origin, id, file] => {
            let session = open_shared(origin, id)?;
            let req: top_down_network::Request = request(file)?;
            emit(&top_down::compare_op(session.document(), &req.op)?, None)?;
        }
        ["preview-top-down", origin, id, file] => {
            let client = Client::from_env(origin)?;
            let current = open_shared(origin, id)?;
            let req: top_down_network::Request = request(file)?;
            let shown = client.preview_top_down(id, &req).map_err(server)?;
            let staged = Session::from_persisted_state(shown.project.state, shown.project.revision)?;
            let mut lean = top_down_preview(&current, &req, &staged)?;
            lean["preview_sha256"] = shown.preview_sha256.into();
            emit(&lean, None)?;
        }
        ["commit-top-down", origin, id, file, sha] => {
            let commit = PreviewCommit { request: request::<top_down_network::Request>(file)?, preview_sha256: (*sha).into() };
            let saved = Client::from_env(origin)?.commit_top_down(id, &commit).map_err(server)?;
            emit(&serde_json::json!({ "saved": true, "revision": saved.revision }), None)?;
        }
        ["tracking", rest @ ..] => {
            let (rest, text) = split_text(rest);
            let [origin, id, tail @ ..] = rest.as_slice() else {
                return Err("Use tracking ORIGIN ID [LAYOUT [NEW_JSON]] [--text].".into());
            };
            return tracking_output(&open_shared(origin, id)?, tail, text);
        }
        ["admin-categories", origin] => emit(&Client::from_env(origin)?.admin_categories().map_err(server)?, None)?,
        ["preview-admin-categories", origin, file] => {
            let review = Client::from_env(origin)?.preview_admin_categories(&request(file)?).map_err(server)?;
            let mut shown = serde_json::to_value(&review.preview).map_err(|e| e.to_string())?;
            shown["refusals"] = serde_json::json!(review.refusals);
            emit(&shown, None)?;
        }
        ["commit-admin-categories", origin, file, sha] => {
            let commit = PreviewCommit { request: request(file)?, preview_sha256: (*sha).into() };
            emit(&Client::from_env(origin)?.commit_admin_categories(&commit).map_err(server)?, None)?;
        }
        ["admin-preferences", origin] => {
            let saved: serde_json::Value = Client::from_env(origin)?.admin_get("/api/v1/admin/preferences").map_err(server)?;
            emit(&saved, None)?;
        }
        ["preview-admin-preferences", origin, file] => {
            let shown: serde_json::Value = Client::from_env(origin)?
.admin_post("/api/v1/admin/preferences-preview", &request::<admin_preferences::Request>(file)?)
.map_err(server)?;
            emit(&shown, None)?;
        }
        ["commit-admin-preferences", origin, file, sha] => {
            let commit = PreviewCommit { request: request::<admin_preferences::Request>(file)?, preview_sha256: (*sha).into() };
            let answer: serde_json::Value =
                Client::from_env(origin)?.admin_post("/api/v1/admin/preferences", &commit).map_err(server)?;
            emit(&answer["after"], None)?;
        }
        ["funding-dictionary", origin] => emit(&Client::from_env(origin)?.funding_dictionary().map_err(server)?, None)?,
        ["financial-period-calendars", origin] => {
            let saved = Client::from_env(origin)?.funding_dictionary().map_err(server)?;
            emit(&serde_json::json!({ "revision": saved.revision, "period_calendars": saved.dictionary.period_calendars }), None)?;
        }
        ["preview-funding-dictionary", origin, file] => {
            emit(&Client::from_env(origin)?.preview_funding_dictionary(&request(file)?).map_err(server)?, None)?;
        }
        ["commit-funding-dictionary", origin, file, sha] => {
            let commit = PreviewCommit { request: request(file)?, preview_sha256: (*sha).into() };
            emit(&Client::from_env(origin)?.commit_funding_dictionary(&commit).map_err(server)?, None)?;
        }
        ["mail", origin] => {
            let mail: sam_domain::mail_settings::Mail = Client::from_env(origin)?.account_get("/api/v1/me/mail").map_err(server)?;
            emit(&mail, None)?;
        }
        [op @ ("preview-mail" | "commit-mail"), origin, file, tail @ ..] => {
            let approved = approval(op, "preview-mail", tail)?;
            let client = Client::from_env(origin)?;
            let change: sam_domain::mail_settings::Change = request(file)?;
            let before: sam_domain::mail_settings::Mail = client.account_get("/api/v1/me/mail").map_err(server)?;
            let Some(approved) = approved else {
                emit(&mail_review::preview_against(&before, &change)?, None)?;
                return Ok(0);
            };
            mail_review::check_commit(&before, &PreviewCommit { request: change.clone(), preview_sha256: approved.into() })?;
            let saved: serde_json::Value = client.account_post("/api/v1/me/mail", &change).map_err(server)?;
            emit(&saved, None)?;
        }
        ["mail-captured", origin] => {
            let list: serde_json::Value = Client::from_env(origin)?.account_get("/api/v1/me/mail/test").map_err(server)?;
            emit(&list, None)?;
        }
        ["mail-test", origin, file] => {
            let sent: serde_json::Value = Client::from_env(origin)?
.account_post("/api/v1/me/mail/test", &request::<sam_domain::mail_settings::TestMessage>(file)?)
.map_err(server)?;
            emit(&sent, None)?;
        }
        _ => return Err("Check the argument list with lan help.".into()),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_write_has_a_preview_of_the_same_family_and_scope() {
        for commit in WIRED.iter().filter(|c| c.kind == Kind::Commit) {
            let preview = commit.name.replacen("commit-", "preview-", 1);
            assert!(
                WIRED.iter().any(|p| p.kind == Kind::Preview && p.name == preview && p.scope == commit.scope && p.family == commit.family),
                "{} {} has no Preview",
                commit.scope,
                commit.name
);
        }
    }

    #[test]
    fn commands_are_unique_per_scope_and_administration_writes_are_marked() {
        for (i, a) in WIRED.iter().enumerate() {
            assert!(!WIRED[i + 1..].iter().any(|b| b.scope == a.scope && b.name == a.name), "{} {} is listed twice", a.scope, a.name);
            if a.kind != Kind::Read && a.family.starts_with("Admin") || a.family.contains("Funding") && a.kind != Kind::Read {
                assert!(a.admin_only, "{} {} writes administration data", a.scope, a.name);
            }
        }
    }

    #[test]
    fn help_lists_every_command_and_unknown_words_fall_through() {
        let text = help();
        for c in WIRED {
            assert!(text.contains(&format!("{} {} {}", c.scope, c.name, c.usage)));
        }
        assert!(workspace(&["schedule", "DB"]).is_none());
        assert!(lan(&["schedule", "ORIGIN"]).is_none());
    }

    #[test]
    fn a_commit_needs_its_fingerprint_and_a_preview_must_not_have_one() {
        assert_eq!(approval("preview-top-down", "preview-top-down", &[]).unwrap(), None);
        assert_eq!(approval("commit-top-down", "preview-top-down", &["abc"]).unwrap(), Some("abc"));
        assert!(approval("commit-top-down", "preview-top-down", &[]).is_err());
        assert!(approval("preview-top-down", "preview-top-down", &["abc"]).is_err());
    }
}
