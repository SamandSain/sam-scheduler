//! Exclusive project access and check-out / check-in from the command line (ADMINISTRATION-004 and -005, SAM only).
//! `access` works on a standalone SQLite workspace (the holder is SAM_ACTOR, else the operating system user); the
//! `lan-` forms work on SAM's own server through the account in SAM_LAN_TOKEN. The rules are crates/storage
//! locks.rs; this file only parses and prints.
use sam_lan_client::Client;
use sam_storage::{
    Workspace,
    checkout_transfer::{Baselines, Review},
    locks::{self, Lock, LockKind},
};
use std::path::Path;

pub const HELP: &str = "Project access (SAM only):
  access status WORKSPACE_DB PROJECT_ID
  access take-exclusive WORKSPACE_DB PROJECT_ID [--approve APPROVAL_CODE]
  access check-out WORKSPACE_DB PROJECT_ID NEW_COPY.json [--baselines all|none|ID,ID] [--approve APPROVAL_CODE]
  access check-in WORKSPACE_DB COPY.json [--approve APPROVAL_CODE]
  access release WORKSPACE_DB PROJECT_ID [--approve APPROVAL_CODE]
  access break WORKSPACE_DB PROJECT_ID [--approve APPROVAL_CODE]
  access lan-status SERVER_ORIGIN PROJECT_ID
  access lan-take-exclusive SERVER_ORIGIN PROJECT_ID [--approve APPROVAL_CODE]
  access lan-check-out SERVER_ORIGIN PROJECT_ID NEW_COPY.json [--baselines all|none|ID,ID] [--approve APPROVAL_CODE]
  access lan-check-in SERVER_ORIGIN COPY.json [--approve APPROVAL_CODE]
  access lan-release SERVER_ORIGIN PROJECT_ID [--approve APPROVAL_CODE]
  access lan-break SERVER_ORIGIN PROJECT_ID [--approve APPROVAL_CODE]
Every command that changes a lock, a check-out or a check-in is two steps: the first run shows what would change and an approval code and saves nothing; the same command again with --approve CODE added at the end saves exactly that.
Exclusive access lets only its holder commit; others can still open and read. A check-out writes the project to a copy
file (COPY.json) and an editable workspace beside it (COPY.work.db, edit it with the workspace commands or the desktop's
Open Workspace) and lets nobody commit the project until the copy is checked in or the check-out is released. A check-in
sends the work database's current project when COPY.work.db exists, otherwise the copy file's own project. Nothing expires. In a standalone
file anyone with the file may break a lock; on a server only an administrator may.";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

fn kind_words(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "open exclusively",
        LockKind::CheckedOut => "checked out",
    }
}

fn describe(project: &str, kind: &str, holder: &str, base: i64, yours: bool) -> String {
    let who = if yours { format!("you ({holder})") } else { holder.to_owned() };
    let words = LockKind::parse(kind).map_or_else(|| kind.to_owned(), |k| kind_words(k).to_owned());
    format!("{project} is {words} by {who}, from revision {base}.")
}

fn local_lock_line(lock: &Lock) -> String {
    describe(&lock.project_id, lock.kind.id(), &lock.holder, lock.base_revision, lock.holder == locks::local_actor())
}

fn options<'a>(mut args: &'a [&'a str], checkout: bool) -> Result<(Baselines, Option<&'a str>), String> {
    let mut baselines = Baselines::All;
    if let ["--baselines", value, rest @ ..] = args {
        if !checkout {
            return Err("Baseline selection belongs to check-out.".into());
        }
        baselines = Baselines::parse(value)?;
        args = rest;
    }
    match args {
        [] => Ok((baselines, None)),
        ["--approve"] => Err(super::direct_review::needs_value("--approve")),
        ["--approve", digest] => Ok((baselines, Some(digest))),
        [word] if !word.starts_with('-') => Err(super::direct_review::not_a_code(word)),
        _ => Err(if checkout {
            "The words after the command do not fit. The options are --baselines all|none|ID,ID, then --approve CODE (the code the Preview printed). Nothing was saved. sam-scheduler help access shows the usage.".into()
        } else {
            "The words after the command do not fit. The only option is --approve CODE (the code the Preview printed). Nothing was saved. sam-scheduler help access shows the usage.".into()
        }),
    }
}

/// the lock at once, while every other change is two steps).
fn lock_approval<'a>(args: &'a [&'a str]) -> Result<Option<&'a str>, String> {
    match args {
        [] => Ok(None),
        ["--approve"] => Err(super::direct_review::needs_value("--approve")),
        ["--approve", code] => Ok(Some(code)),
        [word] if !word.starts_with('-') => Err(super::direct_review::not_a_code(word)),
        _ => Err("The words after the project do not fit. The only option is --approve CODE (the code the Preview printed). Nothing was saved. sam-scheduler help access shows the usage.".into()),
    }
}

/// The two steps of one lock change, in the words and the code every other command uses. `state` is the lock as it is now, so
/// a lock that changed after the Preview refuses the code.
fn lock_two_steps(action: &str, target: &str, id: &str, state: &str, line: String, approval: Option<&str>) -> Result<bool, String> {
    super::direct_review::confirmed(action, &[line], &(target, id, state), approval)
}

/// A lock as one line of text, for the code to bind to.
fn lock_state(lock: Option<(&str, &str, i64)>) -> String {
    match lock {
        None => "no lock".to_owned(),
        Some((kind, holder, base)) => format!("{kind} by {holder} from revision {base}"),
    }
}

/// A path as people write it: without the `\\?\` prefix Windows adds to a full path.
fn plain_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix("\\\\?\\").map(str::to_owned).unwrap_or(text)
}

fn approve(review: &Review, approved: Option<&str>) -> Result<bool, String> {
    let digest = review.digest()?;
    match approved {
        Some(value) if value == digest => Ok(true),
        Some(value) if !super::direct_review::is_code(value) => Err(super::direct_review::not_a_code(value)),
        Some(_) => Err(super::direct_review::REFUSED.into()),
        None => {
            println!(
                "{}\nNothing was saved. approval_code: {digest}\nTo save exactly this, run the same command again with --approve {digest} added at the end.",
                review.sentence().replace("\\\\?\\", "")
);
            Ok(false)
        }
    }
}

fn release_note(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "others can commit again.",
        LockKind::CheckedOut => "the checked-out copy is abandoned and its changes will not be accepted.",
    }
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    let actor = locks::local_actor();
    match args {
        ["status", db, id] => {
            let store = Workspace::open_read_only(Path::new(db))?;
            let head = store.load(id)?.revision;
            match store.project_lock(id)? {
                None => println!("{id} is open to everyone at revision {head}."),
                Some(lock) => println!("{} The project is at revision {head}.", local_lock_line(&lock)),
            }
        }
        ["take-exclusive", db, id, rest @ ..] => {
            let approval = lock_approval(rest)?;
            let store = Workspace::open_read_only(Path::new(db))?;
            let now = store.project_lock(id)?;
            // The Preview refuses what the save refuses: the same lock
            // rules run on the lock held now.
            locks::acquire(now.as_ref(), id, LockKind::Exclusive, &actor, store.load(id)?.revision).map_err(|refusal| refusal.message())?;
            let state = lock_state(now.as_ref().map(|l| (l.kind.id(), l.holder.as_str(), l.base_revision)));
            let line = format!("Open {id} exclusively for {actor}: only {actor} can commit it until the lock is released or broken. The project's data does not change.");
            if !lock_two_steps("access-take-exclusive", db, id, &state, line, approval)? {
                return Ok(0);
            }
            let lock = Workspace::open(Path::new(db))?.take_project_lock(id, LockKind::Exclusive, &actor)?;
            println!("{}", local_lock_line(&lock));
        }
        ["check-out", db, id, copy, args @ ..] => {
            let (baselines, approved) = options(args, true)?;
            let stage = Workspace::open_read_only(Path::new(db))?
.preview_check_out(id, &actor, Path::new(copy), baselines)?;
            if approve(stage.review(), approved)? {
                let review = stage.review().clone();
                let work = Workspace::open(Path::new(db))?.commit_check_out(&review, stage, &actor)?;
                println!("Checked out {id} at revision {}. Open {} to edit.", review.source.revision, plain_path(&work));
            }
        }
        ["check-in", db, copy, args @ ..] => {
            let (_, approved) = options(args, false)?;
            let stage = Workspace::open_read_only(Path::new(db))?.preview_check_in_copy(Path::new(copy), &actor)?;
            if approve(stage.review(), approved)? {
                let review = stage.review().clone();
                let revision = Workspace::open(Path::new(db))?.commit_check_in(&review, stage, &actor)?;
                if revision == review.source.revision {
                    println!("Checked in {}. The copy held no change, so no revision was saved: the project stays at revision {revision} and the check-out is released.", review.source.project);
                } else {
                    println!("Checked in {} as revision {revision}.", review.source.project);
                }
            }
        }
        [op @ ("release" | "break"), db, id, rest @ ..] => {
            let approval = lock_approval(rest)?;
            let force = *op == "break";
            let now = Workspace::open_read_only(Path::new(db))?.project_lock(id)?;
            let Some(held) = now else {
                return Err(format!("{id} has no access lock, so there is nothing to {op}. Nothing was saved."));
            };
            // The Preview refuses what the save refuses: only the holder releases; a break is anyone's.
            locks::release(Some(&held), &actor, force).map_err(|refusal| refusal.message())?;
            let state = lock_state(Some((held.kind.id(), held.holder.as_str(), held.base_revision)));
            let line = format!("{} the lock on {id} held by {}: {}", if force { "Break" } else { "Release" }, held.holder, release_note(held.kind));
            if !lock_two_steps(if force { "access-break" } else { "access-release" }, db, id, &state, line, approval)? {
                return Ok(0);
            }
            let lock = Workspace::open(Path::new(db))?.release_project_lock(id, &actor, force)?;
            if force {
                println!("Broke the lock on {} held by {}: {}", lock.project_id, lock.holder, release_note(lock.kind));
            } else {
                println!("Released {}: {}", lock.project_id, release_note(lock.kind));
            }
        }
        ["lan-status", origin, id] => {
            let status = Client::from_env(origin)?.lock_status(id).map_err(|e| e.to_string())?;
            match status.lock {
                None => println!("{id} is open to everyone at revision {}.", status.revision),
                Some(l) => println!(
                    "{} The project is at revision {}.",
                    describe(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours),
                    status.revision
),
            }
        }
        ["lan-take-exclusive", origin, id, rest @ ..] => {
            let approval = lock_approval(rest)?;
            let now = Client::from_env(origin)?.lock_status(id).map_err(|e| e.to_string())?.lock;
            // The Preview refuses what the server would: a lock someone else holds.
            if let Some(held) = now.as_ref().filter(|l| !l.yours) {
                return Err(format!("{id} is locked by {} ({}). Ask them to release it, or an administrator to break it. Nothing was saved.", held.holder, held.kind));
            }
            if now.as_ref().is_some_and(|l| l.yours && l.kind == "checked_out") {
                return Err(format!("{} Nothing was saved.", sam_storage::locks::Refusal::CheckedOutByYou.message()));
            }
            let state = lock_state(now.as_ref().map(|l| (l.kind.as_str(), l.holder.as_str(), l.base_revision)));
            let line = format!("Open {id} exclusively for your account on the server: only you can commit it until the lock is released or broken. The project's data does not change.");
            if !lock_two_steps("access-lan-take-exclusive", origin, id, &state, line, approval)? {
                return Ok(0);
            }
            let l = Client::from_env(origin)?.take_exclusive(id).map_err(|e| e.to_string())?.lock;
            println!("{}", describe(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours));
        }
        ["lan-check-out", origin, id, copy, args @ ..] => {
            let (baselines, approved) = options(args, true)?;
            let client = Client::from_env(origin)?;
            let stage = client.preview_checkout(id, Path::new(copy), baselines)?;
            if approve(stage.review(), approved)? {
                let revision = stage.review().source.revision;
                let work = client.commit_checkout(&stage.review().digest()?, stage)?;
                println!("Checked out {id} at revision {revision}. Open {} to edit.", plain_path(&work));
            }
        }
        ["lan-check-in", origin, copy, args @ ..] => {
            let (_, approved) = options(args, false)?;
            let client = Client::from_env(origin)?;
            let stage = client.preview_checkin(Path::new(copy))?;
            if approve(stage.review(), approved)? {
                let id = stage.review().source.project.clone();
                let done = client.commit_checkin(&stage.review().digest()?, stage)?;
                if done.unchanged {
                    println!("Nothing was changed: the copy of {id} has no changes since the check-out, so no revision was saved and {id} stays at revision {}. The project is released.", done.revision);
                } else {
                    println!("Checked in {id} as revision {}.", done.revision);
                }
            }
        }
        ["lan-release" | "lan-break", origin, id, rest @ ..] => {
            let approval = lock_approval(rest)?;
            let force = args[0] == "lan-break";
            let now = Client::from_env(origin)?.lock_status(id).map_err(|e| e.to_string())?.lock;
            let Some(held) = now else {
                return Err(format!("{id} has no access lock, so there is nothing to {}. Nothing was saved.", if force { "break" } else { "release" }));
            };
            // Only the holder releases (a break is checked by the server against the account's administration rights).
            if !force && !held.yours {
                return Err(format!("{id} is locked by {}, so only they can release it; an administrator can break it.", held.holder));
            }
            if force {
                // The Preview runs the save's check: only an administrator breaks a lock.
                if let Err(refused) = Client::from_env(origin)?.admin_get::<serde_json::Value>("/api/v1/admin/jobs")
                    && refused.status == Some(403)
                {
                    // The holder is told to release it, not to ask themselves.
                    let next = if held.yours { "You hold it yourself: release it with lan-release, or ask an administrator.".to_string() } else { format!("Ask the holder, {}, to release it with lan-release, or ask an administrator.", held.holder) };
                    return Err(format!("Only a server administrator can break the lock on {id}; this account is not one, so the lock stays. {next} Nothing was saved."));
                }
            }
            let state = lock_state(Some((held.kind.as_str(), held.holder.as_str(), held.base_revision)));
            let line = format!("{} the lock on {id} held by {}.", if force { "Break" } else { "Release" }, held.holder);
            if !lock_two_steps(if force { "access-lan-break" } else { "access-lan-release" }, origin, id, &state, line, approval)? {
                return Ok(0);
            }
            if force {
                let released = Client::from_env(origin)?.break_lock(id).map_err(|e| e.to_string())?.released;
                println!("Broke the lock on {} held by {}.", released.project_id, released.holder);
                return Ok(0);
            }
            let released = Client::from_env(origin)?.release_lock(id).map_err(|e| e.to_string())?.released;
            let kind = LockKind::parse(&released.kind).unwrap_or(LockKind::Exclusive);
            println!("Released {}: {}", released.project_id, release_note(kind));
        }
        _ => return Err(super::unknown_command("access", args, HELP)),
    }
    Ok(0)
}
