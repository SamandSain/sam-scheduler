//! Deliberate offline shared editing from the command line (ADMINISTRATION-019, second half; SAM only). SAM's own
//! server and cache: the database Cloud Connect "Work Offline" behaviour is documented but not captured, so nothing
//! here claims parity. The rules are `sam_storage::offline` (the cache file, sign-in check, allowed and
//! unavailable operations, reconciliation) and the server's offline routes through `sam_lan_client`; this file only
//! parses arguments and prints.
//!
//! Account and token come from SAM_LAN_ACCOUNT and SAM_LAN_TOKEN. The cache folder is SAM_OFFLINE_DIR (default
//! `sam-offline` in the current folder). Every command that reads the cache signs in to it first with the same
//! account and token the copy was taken with; that check needs no server, so it works after a restart.
use sam_lan_client::Client;
use sam_storage::{
    checkout_copy::CheckoutCopy,
    offline::{self, OfflineCache, Operation, SignIn},
};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
};

pub const HELP: &str = "Offline editing of a shared project (work on a copy with no server connection, then reconcile):
  offline admin SERVER_ORIGIN [enable-project|disable-project|enable-account|disable-account ID]
  offline status SERVER_ORIGIN PROJECT_ID
  offline take SERVER_ORIGIN PROJECT_ID
  offline sign-in SERVER_ORIGIN PROJECT_ID
  offline show SERVER_ORIGIN PROJECT_ID
  offline can OPERATION_ID
  offline work SERVER_ORIGIN PROJECT_ID NEW_COPY.json
  offline save SERVER_ORIGIN PROJECT_ID COPY.json
  offline reconnect SERVER_ORIGIN PROJECT_ID [PATH=mine|theirs ...]
  offline cancel SERVER_ORIGIN PROJECT_ID
An administrator enables offline editing for a project and for each account (admin). `take` copies the project into a
cache file and keeps only a verifier of the account's token. After a restart `sign-in` and `show` need no server.
`work` writes the cached project to a copy file and an editable workspace beside it (edit it with the workspace commands or
the desktop's Open Workspace); `save` puts that workspace's project back into the cache. `can` says whether an
operation works offline (read-cached-project, edit-cached-project, save-to-cache work; open-other-project,
project-group, project-lock, commit-to-server, server-administration and server-history need the server). `reconnect`
reconciles with the shared project as it is now: changes to different things merge; changes to the same thing are listed
and nothing is saved until each is given a choice (PATH=mine or PATH=theirs, the path as listed). SAM_LAN_ACCOUNT and
SAM_LAN_TOKEN name the account; SAM_OFFLINE_DIR is the cache folder (default sam-offline).";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

fn cache_dir() -> PathBuf {
    env::var_os("SAM_OFFLINE_DIR").map_or_else(|| PathBuf::from("sam-offline"), PathBuf::from)
}

fn account_and_token() -> Result<(String, String), String> {
    let account = env::var("SAM_LAN_ACCOUNT").map_err(|_| "SAM_LAN_ACCOUNT must name the SAM account the offline copy belongs to.".to_string())?;
    let token = env::var("SAM_LAN_TOKEN").map_err(|_| "SAM_LAN_TOKEN must be set to this SAM account's token.".to_string())?;
    if account.trim().is_empty() {
        return Err("SAM_LAN_ACCOUNT must name the SAM account the offline copy belongs to.".into());
    }
    Ok((account, token))
}

/// Read the cache and sign in to it (no server).
fn signed_in_cache(origin: &str, id: &str) -> Result<OfflineCache, String> {
    let (account, token) = account_and_token()?;
    let cache = OfflineCache::read(&cache_dir(), origin, id)?
.ok_or_else(|| format!("There is no offline copy of {id} from {origin}. Take one while online with: offline take {origin} {id}"))?;
    match cache.sign_in(&account, &token) {
        SignIn::Ok => Ok(cache),
        other => Err(OfflineCache::sign_in_sentence(&other).to_owned()),
    }
}

fn print_operations(operations: impl Iterator<Item = (String, String, bool)>) {
    for (id, label, available) in operations {
        println!("  {id}: {} ({label})", if available { "works offline" } else { "needs the server" });
    }
}

fn print_conflicts(conflicts: &[sam_lan_client::offline::WireConflict]) {
    for c in conflicts {
        println!("  {} - {}", c.path, c.sentence);
    }
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    match args {
        ["admin", origin, tail @ ..] => {
            let client = Client::from_env(origin)?;
            let listing = match tail {
                [] => client.admin_offline().map_err(|e| e.to_string())?,
                ["enable-project", id] => client.admin_offline_project(id, true).map_err(|e| e.to_string())?,
                ["disable-project", id] => client.admin_offline_project(id, false).map_err(|e| e.to_string())?,
                ["enable-account", id] => client.admin_offline_account(id, true).map_err(|e| e.to_string())?,
                ["disable-account", id] => client.admin_offline_account(id, false).map_err(|e| e.to_string())?,
                _ => return Err("offline admin SERVER_ORIGIN [enable-project|disable-project|enable-account|disable-account ID]".into()),
            };
            println!("Projects enabled for offline editing: {}", if listing.projects.is_empty() { "none".into() } else { listing.projects.join(", ") });
            println!("Accounts enabled for offline editing: {}", if listing.accounts.is_empty() { "none".into() } else { listing.accounts.join(", ") });
            for s in &listing.sessions {
                println!("Open offline session: {} by {} from revision {}.", s.project_id, s.account_id, s.base_revision);
            }
            if listing.sessions.is_empty() {
                println!("No offline sessions are open.");
            }
        }
        ["status", origin, id] => {
            let status = Client::from_env(origin)?.offline_status(id).map_err(|e| e.to_string())?;
            println!("{id} is at revision {}.", status.revision);
            println!(
                "Offline editing: project {}; this account {}.",
                if status.project_enabled { "enabled" } else { "not enabled" },
                if status.account_eligible { "eligible" } else { "not eligible" }
);
            match status.session_base_revision {
                Some(base) => println!("You have an offline session open from revision {base}."),
                None if status.can_work_offline => println!("You can take an offline copy: offline take {origin} {id}"),
                None => println!("You cannot work offline on this project; ask an administrator to enable the project and your account."),
            }
            print_operations(status.operations.iter().map(|o| (o.id.clone(), o.label.clone(), o.available_offline)));
            for h in &status.history {
                println!(
                    "Reconciled by {}: copy taken at revision {}, project was at {}, saved as {}; {} offline changes, {} conflicts settled.",
                    h.account, h.base_revision, h.head_before, h.saved_revision, h.offline_changes, h.conflicts_settled.len()
);
                print_conflicts(&h.conflicts_settled);
            }
        }
        ["take", origin, id] => {
            let (account, token) = account_and_token()?;
            if OfflineCache::read(&cache_dir(), origin, id)?.is_some() {
                return Err(format!(
                    "There is already an offline copy of {id}. Reconnect or cancel it first; taking another would lose its offline edits."
));
            }
            let started = Client::from_env(origin)?.offline_start(id).map_err(|e| e.to_string())?;
            let cache = OfflineCache::new(origin, &account, &token, started.base_revision, started.project.state);
            let path = cache.write(&cache_dir()).map_err(|e| {
                format!("{e} The offline session is open on the server; run offline cancel {origin} {id} to give it up.")
            })?;
            println!(
                "Took an offline copy of {id} at revision {} into {}. Projects in the copy: {}.",
                started.base_revision,
                path.display(),
                started.scope.join(", ")
);
            println!("Unavailable while offline:");
            print_operations(started.operations.iter().filter(|o| !o.available_offline).map(|o| (o.id.clone(), o.label.clone(), false)));
        }
        ["sign-in", origin, id] => {
            let cache = signed_in_cache(origin, id)?;
            println!("{} Copy of {id} taken at revision {}; {}.", OfflineCache::sign_in_sentence(&SignIn::Ok), cache.base_revision,
                if cache.edited { "edited offline" } else { "not edited yet" });
        }
        ["show", origin, id] => {
            let cache = signed_in_cache(origin, id)?;
            println!(
                "Offline copy of {id} from {origin}: taken at revision {}, {}. Projects in the copy: {}.",
                cache.base_revision,
                if cache.edited { "edited offline" } else { "not edited yet" },
                cache.scope.join(", ")
);
            print_operations(Operation::ALL.iter().map(|o| (o.id().to_owned(), o.label().to_owned(), offline::check_operation(*o).is_ok())));
        }
        ["can", operation] => {
            let found = Operation::ALL.iter().find(|o| o.id() == *operation).ok_or_else(|| {
                format!("Unknown operation {operation}. Choose one of: {}.", Operation::ALL.iter().map(|o| o.id()).collect::<Vec<_>>().join(", "))
            })?;
            match offline::check_operation(*found) {
                Ok(()) => println!("You can {} while working offline.", found.label()),
                Err(sentence) => {
                    println!("{sentence}");
                    return Ok(1);
                }
            }
        }
        ["work", origin, id, copy] => {
            let cache = signed_in_cache(origin, id)?;
            cache.open(id)?;
            let path = Path::new(copy);
            if path.exists() {
                return Err(format!("{} already exists. Choose a new file name; nothing was written.", path.display()));
            }
            let copy_file = CheckoutCopy::new(Some((*origin).to_owned()), cache.base_revision, cache.working.clone());
            copy_file.write_new(path)?;
            let work = copy_file.create_work(path)?;
            println!(
                "Wrote the offline copy of {id} to {} with the editable workspace {}. Edit it, then run: offline save {origin} {id} {}",
                path.display(),
                work.display(),
                path.display()
);
        }
        ["save", origin, id, copy] => {
            let mut cache = signed_in_cache(origin, id)?;
            let copy_file = CheckoutCopy::read(Path::new(copy))?;
            copy_file.require_origin(Some(origin))?;
            if copy_file.project_id != *id || copy_file.base_revision != cache.base_revision {
                return Err("This copy file was not made from this offline copy. Nothing was saved.".into());
            }
            let (state, _) = copy_file.state_to_check_in(Path::new(copy))?;
            cache.edit(state)?;
            let path = cache.write(&cache_dir())?;
            println!("Saved the edited copy of {id} to the offline cache {}. Reconnect when you are back online.", path.display());
        }
        ["reconnect", origin, id, choices @ ..] => {
            let cache = signed_in_cache(origin, id)?;
            let mut raw = BTreeMap::new();
            for choice in choices {
                let (path, side) = choice.rsplit_once('=').ok_or_else(|| format!("{choice} is not PATH=mine or PATH=theirs."))?;
                raw.insert(path.to_owned(), side.to_owned());
            }
            let choices = offline::parse_choices(&raw)?;
            let client = Client::from_env(origin)?;
            let older_server = client.reconnect_server_warning(&cache.working, cache.base_revision);
            let answer = client
.offline_reconnect(id, cache.base_revision, &cache.working, &choices)
.map_err(|e| e.to_string())?;
            println!("{}", answer.sentence);
            print_conflicts(&answer.conflicts);
            if answer.reconciled {
                OfflineCache::remove(&cache_dir(), origin, id)?;
                println!("{}", answer.closing_line(id));
                // A reconnect that saved nothing has no uncalculated merge to warn about.
                if let Some(warning) = older_server.filter(|_| !answer.changed_nothing()) {
                    println!("Warning: {warning}");
                }
            } else {
                println!("Nothing was saved and the offline cache is kept. Run reconnect again with a choice for each of:");
                for path in &answer.unresolved {
                    println!("  {path}=mine or {path}=theirs");
                }
                return Ok(2);
            }
        }
        ["cancel", origin, id] => {
            let _ = signed_in_cache(origin, id)?;
            let cancelled = Client::from_env(origin)?.offline_cancel(id).map_err(|e| e.to_string())?.cancelled;
            OfflineCache::remove(&cache_dir(), origin, id)?;
            println!(
                "{} The offline copy and its edits were removed; the shared project is untouched.",
                if cancelled { "The offline session was closed." } else { "The server had no open offline session." }
);
        }
        _ => return Err(super::unknown_command("offline", args, HELP)),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_answers_each_operation_and_refuses_an_unknown_one() {
        assert_eq!(run_inner(&["can", "edit-cached-project"]), Ok(0));
        assert_eq!(run_inner(&["can", "save-to-cache"]), Ok(0));
        for refused in ["open-other-project", "project-group", "project-lock", "commit-to-server", "server-administration", "server-history"] {
            assert_eq!(run_inner(&["can", refused]), Ok(1), "{refused}");
        }
        assert!(run_inner(&["can", "fly"]).unwrap_err().contains("Unknown operation"));
    }

    #[test]
    fn an_unknown_command_is_named_and_a_short_command_gets_its_own_usage() {
        let unknown = run_inner(&["nonsense"]).unwrap_err();
        assert!(unknown.contains("`offline nonsense` is not a command SAM reads"), "{unknown}");
        assert!(unknown.contains("sam-scheduler help all") && !unknown.contains("SERVER_ORIGIN"), "{unknown}");
        let short = run_inner(&["take"]).unwrap_err();
        assert!(short.contains("offline take SERVER_ORIGIN PROJECT_ID") && !short.contains("offline admin"), "{short}");
    }
}
