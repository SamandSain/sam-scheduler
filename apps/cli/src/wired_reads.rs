//! Shared-server twins of workspace-only commands. Each read opens the
//! shared project the way `lan open` does and answers from the very same session methods the `workspace` command of
//! the same name uses, so a local and a shared project give the same answer in the same shape. The writes are the
//! shared server's existing reviewed routes: Project Details (`project-record`) and, for administrators, the
//! Currencies and Enterprise Codes dictionaries. Notes, steps and issues are saved through `preview-network` and
//! `preview-controls`, which the shared commands already have.
//!
//! The same table style as `wired.rs`: `WIRED_READS` lists every command so the agent registry can describe them.
use crate::wired::{Kind, Wired};
use sam_commands::{lan::PreviewCommit, Session};
use sam_domain::baselines::BaselineSlot;
use sam_lan_client::Client;
use serde::de::DeserializeOwned;
use std::path::Path;

const fn w(name: &'static str, kind: Kind, family: &'static str, usage: &'static str, admin_only: bool) -> Wired {
    Wired { name, scope: "lan", kind, family, usage, admin_only }
}

use Kind::{Commit, Preview, Read};

pub const WIRED_READS: &[Wired] = &[
    w("issues", Read, "Issues", "ORIGIN ID", false),
    w("notes", Read, "Notebook", "ORIGIN ID", false),
    w("steps", Read, "Steps", "ORIGIN ID", false),
    w("step-summary", Read, "Steps", "ORIGIN ID", false),
    w("expenses", Read, "Expenses", "ORIGIN ID", false),
    w("baselines", Read, "Baselines", "ORIGIN ID", false),
    w("compare-baseline", Read, "Baselines", "ORIGIN ID SLOT", false),
    w("saved-earned-value", Read, "Earned Value", "ORIGIN ID", false),
    w("earned-value", Read, "Earned Value", "ORIGIN ID REQUEST.json", false),
    w("planned-value", Read, "Earned Value", "ORIGIN ID REQUEST.json", false),
    w("wbs-planned-value", Read, "Earned Value", "ORIGIN ID REQUEST.json", false),
    w("saved-schedule-indicators", Read, "Schedule Indicators", "ORIGIN ID", false),
    w("schedule-indicators", Read, "Schedule Indicators", "ORIGIN ID REQUEST.json", false),
    w("saved-wbs-schedule-indicators", Read, "Schedule Indicators", "ORIGIN ID", false),
    w("wbs-schedule-indicators", Read, "Schedule Indicators", "ORIGIN ID REQUEST.json", false),
    w("project-record", Read, "Project Details", "ORIGIN ID", false),
    w("preview-project-record", Preview, "Project Details", "ORIGIN ID REQUEST.json", false),
    w("commit-project-record", Commit, "Project Details", "ORIGIN ID REQUEST.json PREVIEW_SHA256", false),
    w("currency-dictionary", Read, "Currencies", "ORIGIN", false),
    w("preview-currency-dictionary", Preview, "Currencies", "ORIGIN REQUEST.json", true),
    w("commit-currency-dictionary", Commit, "Currencies", "ORIGIN REQUEST.json PREVIEW_SHA256", true),
    w("enterprise-codes", Read, "Enterprise Codes", "ORIGIN", false),
    w("preview-enterprise-codes", Preview, "Enterprise Codes", "ORIGIN REQUEST.json", true),
    w("commit-enterprise-codes", Commit, "Enterprise Codes", "ORIGIN REQUEST.json PREVIEW_SHA256", true),
];

/// The help lines for these commands, generated from `WIRED_READS`.
pub fn help() -> String {
    let mut out = String::from("\nShared twins of local reads and the shared Project Details, Currencies and Enterprise Codes reviewed saves:\n");
    for c in WIRED_READS {
        out.push_str(&format!("  lan {} {}{}\n", c.name, c.usage, if c.admin_only { "  (administrator)" } else { "" }));
    }
    out
}

fn request<T: DeserializeOwned>(file: &str) -> Result<T, String> {
    sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)
}

fn server(e: sam_lan_client::RequestError) -> String {
    e.to_string()
}

fn show(value: &impl serde::Serialize) -> Result<u8, String> {
    super::print_json(value)?;
    Ok(0)
}

fn slot(word: &str) -> Result<BaselineSlot, String> {
    match word {
        "project" => Ok(BaselineSlot::Project),
        "primary" => Ok(BaselineSlot::Primary),
        "secondary" => Ok(BaselineSlot::Secondary),
        "tertiary" => Ok(BaselineSlot::Tertiary),
        _ => Err("Baseline slot must be project, primary, secondary or tertiary".into()),
    }
}

fn open_shared(origin: &str, id: &str) -> Result<Session, String> {
    let opened = Client::from_env(origin)?.open(id).map_err(server)?.project;
    Session::from_persisted_state(opened.state, opened.revision)
}

/// Shared-server commands; `None` when `args` is not one of them.
pub fn lan(args: &[&str]) -> Option<Result<u8, String>> {
    let name = *args.first()?;
    if !WIRED_READS.iter().any(|c| c.name == name) {
        return None;
    }
    Some(run(args))
}

fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["issues", origin, id] => {
            let s = open_shared(origin, id)?;
            show(&serde_json::json!({"revision": s.revision(), "records": s.document().project_issues}))
        }
        ["notes", origin, id] => {
            let s = open_shared(origin, id)?;
            show(&serde_json::json!({"revision": s.revision(), "records": s.document().activity_notes}))
        }
        ["steps", origin, id] => {
            let s = open_shared(origin, id)?;
            show(&serde_json::json!({"revision": s.revision(), "records": s.document().activity_steps}))
        }
        ["step-summary", origin, id] => {
            let s = open_shared(origin, id)?;
            let rows = sam_domain::activity_steps::summarize_document(s.document())?;
            show(&serde_json::json!({"revision": s.revision(), "activities": rows}))
        }
        ["expenses", origin, id] => show(&open_shared(origin, id)?.expense_report()?),
        ["baselines", origin, id] => {
            let s = open_shared(origin, id)?;
            show(&serde_json::json!({
                "revision": s.revision(), "baselines": s.list_baselines(),
                "assignments": s.state().baseline_assignments, "unassigned_slot": "current_project",
            }))
        }
        ["compare-baseline", origin, id, word] => show(&open_shared(origin, id)?.compare_baseline(slot(word)?)?),
        ["saved-earned-value", origin, id] => show(&open_shared(origin, id)?.saved_earned_value()?),
        ["earned-value", origin, id, file] => show(&open_shared(origin, id)?.earned_value(&request(file)?)?),
        ["planned-value", origin, id, file] => show(&open_shared(origin, id)?.planned_value(&request(file)?)?),
        ["wbs-planned-value", origin, id, file] => show(&open_shared(origin, id)?.wbs_planned_value(&request(file)?)?),
        ["saved-schedule-indicators", origin, id] => show(&open_shared(origin, id)?.saved_schedule_indicators()?),
        ["schedule-indicators", origin, id, file] => show(&open_shared(origin, id)?.schedule_indicators(&request(file)?)?),
        ["saved-wbs-schedule-indicators", origin, id] => show(&open_shared(origin, id)?.saved_wbs_schedule_indicators()?),
        ["wbs-schedule-indicators", origin, id, file] => {
            show(&open_shared(origin, id)?.wbs_schedule_indicator_inputs(&request(file)?)?)
        }
        ["project-record", origin, id] => {
            let s = open_shared(origin, id)?;
            show(&serde_json::json!({"revision": s.revision(), "details": sam_commands::project_record::Details::of(s.document())}))
        }
        ["preview-project-record", origin, id, file] => {
            let shown = Client::from_env(origin)?
.preview_project_record(id, &request::<sam_commands::project_record::Request>(file)?)
.map_err(server)?;
            show(&shown)
        }
        ["commit-project-record", origin, id, file, sha] => {
            let commit = PreviewCommit { request: request::<sam_commands::project_record::Request>(file)?, preview_sha256: (*sha).into() };
            let saved = Client::from_env(origin)?.commit_project_record(id, &commit).map_err(server)?;
            show(&serde_json::json!({"saved": true, "revision": saved.revision}))
        }
        ["currency-dictionary", origin] => show(&Client::from_env(origin)?.currency_dictionary().map_err(server)?),
        ["preview-currency-dictionary", origin, file] => {
            let shown: serde_json::Value = Client::from_env(origin)?
.admin_post("/api/v1/admin/currencies-preview", &request::<sam_commands::currencies::Request>(file)?)
.map_err(server)?;
            show(&shown)
        }
        ["commit-currency-dictionary", origin, file, sha] => {
            let commit = PreviewCommit { request: request::<sam_commands::currencies::Request>(file)?, preview_sha256: (*sha).into() };
            let answer: serde_json::Value = Client::from_env(origin)?.admin_post("/api/v1/admin/currencies", &commit).map_err(server)?;
            show(&answer)
        }
        ["enterprise-codes", origin] => show(&Client::from_env(origin)?.enterprise_codes().map_err(server)?),
        ["preview-enterprise-codes", origin, file] => {
            let shown: serde_json::Value = Client::from_env(origin)?
.admin_post("/api/v1/admin/enterprise-codes-preview", &request::<serde_json::Value>(file)?)
.map_err(server)?;
            show(&shown)
        }
        ["commit-enterprise-codes", origin, file, sha] => {
            let commit = PreviewCommit { request: request::<serde_json::Value>(file)?, preview_sha256: (*sha).into() };
            let answer: serde_json::Value = Client::from_env(origin)?.admin_post("/api/v1/admin/enterprise-codes", &commit).map_err(server)?;
            show(&answer)
        }
        _ => Err("Check the argument list with lan help.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_unique_and_do_not_shadow_the_first_batch() {
        for (i, a) in WIRED_READS.iter().enumerate() {
            assert!(!WIRED_READS[i + 1..].iter().any(|b| b.name == a.name), "{} is listed twice", a.name);
            assert!(!crate::wired::WIRED.iter().any(|b| b.scope == "lan" && b.name == a.name), "{} is in both tables", a.name);
        }
    }

    #[test]
    fn every_write_has_a_preview_and_dictionary_writes_are_administrator_only() {
        for commit in WIRED_READS.iter().filter(|c| c.kind == Kind::Commit) {
            let preview = commit.name.replacen("commit-", "preview-", 1);
            assert!(WIRED_READS.iter().any(|p| p.kind == Kind::Preview && p.name == preview && p.family == commit.family));
            assert_eq!(commit.admin_only, commit.family != "Project Details");
        }
    }

    #[test]
    fn baseline_slots_and_unknown_words() {
        assert!(slot("primary").is_ok());
        assert!(slot("fourth").is_err());
        assert!(lan(&["schedule", "ORIGIN"]).is_none());
    }
}
